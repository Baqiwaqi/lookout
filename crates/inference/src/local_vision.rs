use crate::Chat;
use anyhow::{Result, ensure};
use lookout::{
    Decision, Exchange, Frame, Input, Model, Point, Step, StepOutcome, View, plain_line,
};
use std::{process::Stdio, sync::Mutex, time::Duration};
use tokio::{io::AsyncWriteExt, process::Command, time::timeout};

const RECOGNITION_FAILED: &str =
    "Local text recognition failed. Check Tesseract and its English language data.";

const CLAUSE_SEPARATORS: [&str; 7] = [
    ", and then ",
    " and then ",
    ", then ",
    " then ",
    ", and ",
    "; ",
    ", ",
];

const TARGET_ROLES: [&str; 6] = [" button", " field", " box", " link", " tab", " menu"];

pub struct LocalVision<'a> {
    pub fallback: Option<&'a Chat>,
    pub exclude: &'a Mutex<Option<[f64; 4]>>,
}

impl LocalVision<'_> {
    async fn run_command(&self, body: &str, steps: &[Step], view: View<'_>) -> Result<Decision> {
        let (target, frame) = match (next_clause(body, steps), view) {
            (Err(open @ Decision::Open(_)), _) => return Ok(open),
            (Ok(target), View::Observed(frame)) => (target, frame),
            (Err(answer), View::Observed(_)) => return Ok(answer),
            _ => return Ok(Decision::Observe),
        };
        let words = recognize_words(frame).await;
        if let Some(decision) = self.match_clause(frame, &target, words.as_deref()) {
            return Ok(decision);
        }
        Ok(match self.command_fallback(frame, target.label).await? {
            Some(point) => target.propose(point),
            None => Decision::Stuck(format!(
                "No matching label found for {:?}. Try the exact words on screen.",
                target.label
            )),
        })
    }

    fn match_clause(
        &self,
        frame: &Frame,
        target: &Target<'_>,
        words: Option<&str>,
    ) -> Option<Decision> {
        let Some(words) = words else {
            return Some(Decision::Stuck(RECOGNITION_FAILED.into()));
        };
        match self.find_visible(frame, words, target.label) {
            Match::One(point) => Some(target.propose(point)),
            Match::Many => Some(Decision::Stuck(format!(
                "Several labels match {:?}. Try a more specific name.",
                target.label
            ))),
            Match::None => None,
        }
    }

    fn find_visible(&self, frame: &Frame, words: &str, label: &str) -> Match {
        let mut hits = find_labels(words, label)
            .into_iter()
            .filter(|point| self.visible(frame, point));
        let Some(point) = hits.next() else {
            return Match::None;
        };
        if hits.next().is_some() {
            Match::Many
        } else {
            Match::One(point)
        }
    }

    fn visible(&self, frame: &Frame, point: &Point) -> bool {
        let x = f64::from(point.x) / f64::from(frame.width);
        let y = f64::from(point.y) / f64::from(frame.height);
        let exclude = *self.exclude.lock().unwrap();
        !exclude.is_some_and(|[left, top, right, bottom]| {
            (left..right).contains(&x) && (top..bottom).contains(&y)
        })
    }

    async fn command_fallback(&self, frame: &Frame, label: &str) -> Result<Option<Point>> {
        let Some(model) = self.fallback else {
            return Ok(None);
        };
        Ok(match ask_to_point(model, frame, label).await? {
            Decision::Point(point, _) if self.visible(frame, &point) => Some(point),
            _ => None,
        })
    }

    async fn locate(&self, question: &str, frame: &Frame) -> Result<Decision> {
        let label = target(question);
        let words = recognize_words(frame).await;
        if let Some(words) = &words
            && let Some(result) = self.match_label(frame, words, label)
        {
            return Ok(result);
        }
        let Some(model) = self.fallback else {
            return Ok(Decision::Answer(
                if words.is_some() {
                    "No matching label found. Try the exact words on screen."
                } else {
                    RECOGNITION_FAILED
                }
                .into(),
            ));
        };
        let decision = ask_to_point(model, frame, question).await?;
        if let Decision::Point(point, _) = &decision
            && !self.visible(frame, point)
        {
            return Ok(Decision::Answer(
                "Move Lookout away from the target and try again.".into(),
            ));
        }
        Ok(decision)
    }

    fn match_label(&self, frame: &Frame, words: &str, label: String) -> Option<Decision> {
        match self.find_visible(frame, words, &label) {
            Match::One(point) => Some(Decision::Point(point, label)),
            Match::Many => Some(Decision::Answer(
                "Several labels match. Try a more specific name.".into(),
            )),
            Match::None => None,
        }
    }
}

impl Model for LocalVision<'_> {
    async fn decide(
        &self,
        _: &[Exchange],
        question: &str,
        steps: &[Step],
        view: View<'_>,
    ) -> Result<Decision> {
        match (view, command_body(question)) {
            (View::Disabled, _) => anyhow::bail!("Pointing requires a screenshot"),
            (_, Some(body)) => self.run_command(body, steps, view).await,
            (View::Available, None) => Ok(Decision::Observe),
            (View::Observed(frame), None) => self.locate(question, frame).await,
        }
    }
}

enum Match {
    One(Point),
    None,
    Many,
}

#[derive(Debug, PartialEq, Eq)]
enum Action<'a> {
    Click,
    Type(&'a str),
    Enter,
    Open,
}

#[derive(Debug, PartialEq, Eq)]
struct Clause<'a> {
    label: &'a str,
    action: Action<'a>,
}

impl<'a> Clause<'a> {
    fn into_target(self) -> Result<Target<'a>, Decision> {
        let input = match self.action {
            Action::Click => Input::Click,
            Action::Type(text) => Input::Type(text.to_owned()),
            Action::Enter => Input::Enter,
            Action::Open => return Err(Decision::Open(self.label.to_owned())),
        };
        Ok(Target {
            label: self.label,
            input,
        })
    }

    fn field(&self) -> Option<&'a str> {
        (self.action != Action::Open).then_some(self.label)
    }
}

#[derive(Debug, PartialEq)]
struct Target<'a> {
    label: &'a str,
    input: Input,
}

impl Target<'_> {
    fn propose(&self, point: Point) -> Decision {
        Decision::Propose(point, self.label.to_owned(), self.input.clone())
    }
}

struct Word<'a> {
    row: &'a str,
    text: &'a str,
    x: u32,
    y: u32,
    right: u32,
    bottom: u32,
    confidence: f32,
}

fn command_body(question: &str) -> Option<&str> {
    let trimmed = question.trim();
    let body = trimmed.strip_suffix(['.', '!', '?']).unwrap_or(trimmed);
    ["click ", "press ", "type ", "open "]
        .into_iter()
        .any(|prefix| strip_prefix_ignoring_case(body, prefix).is_some())
        .then_some(body)
}

fn next_clause<'a>(body: &'a str, steps: &[Step]) -> Result<Target<'a>, Decision> {
    let clauses = parse_clauses(body).ok_or_else(|| {
        Decision::Answer(
            "Use a command like: Open Chrome, click Search, type Amsterdam, then press Enter."
                .into(),
        )
    })?;
    let next = steps
        .iter()
        .filter(|step| step.outcome == StepOutcome::Executed)
        .count();
    clauses
        .into_iter()
        .nth(next)
        .ok_or_else(|| Decision::Answer("Done: all steps were confirmed.".into()))?
        .into_target()
}

fn parse_clauses(body: &str) -> Option<Vec<Clause<'_>>> {
    let mut clauses = Vec::new();
    for raw in split_clauses(body)? {
        let clause = parse_clause(raw, clauses.last())?;
        clauses.push(clause);
    }
    (!clauses.is_empty()).then_some(clauses)
}

fn split_clauses(input: &str) -> Option<Vec<&str>> {
    let mut clauses = Vec::new();
    let mut start = 0;
    let mut skip_until = 0;
    let mut in_quotes = false;
    for (index, character) in input.char_indices() {
        if index < skip_until {
            continue;
        }
        if character == '"' {
            in_quotes = !in_quotes;
            continue;
        }
        if !in_quotes
            && let Some(separator) = CLAUSE_SEPARATORS
                .into_iter()
                .find(|separator| strip_prefix_ignoring_case(&input[index..], separator).is_some())
        {
            clauses.push(&input[start..index]);
            start = index + separator.len();
            skip_until = start;
        }
    }
    if in_quotes {
        return None;
    }
    clauses.push(&input[start..]);
    Some(clauses)
}

fn parse_clause<'a>(raw: &'a str, previous: Option<&Clause<'a>>) -> Option<Clause<'a>> {
    let raw = raw.trim();
    if let Some(rest) = strip_prefix_ignoring_case(raw, "type ") {
        return parse_type(rest, previous);
    }
    if let Some(rest) = strip_prefix_ignoring_case(raw, "press ") {
        if let Some(enter) = parse_enter(rest, previous) {
            return enter;
        }
        return parse_click(rest);
    }
    if let Some(rest) = strip_prefix_ignoring_case(raw, "click ") {
        return parse_click(rest);
    }
    if let Some(rest) = strip_prefix_ignoring_case(raw, "open ") {
        return parse_open(rest);
    }
    None
}

fn parse_type<'a>(rest: &'a str, previous: Option<&Clause<'a>>) -> Option<Clause<'a>> {
    let rest = rest.trim_start();
    let (text, explicit_label) = if rest.starts_with('"') {
        quoted_text_and_target(rest)?
    } else {
        unquoted_text_and_target(rest)?
    };
    if !plain_line(text) {
        return None;
    }
    let label = explicit_label.or_else(|| previous.and_then(Clause::field))?;
    Some(Clause {
        label,
        action: Action::Type(text),
    })
}

fn quoted_text_and_target(rest: &str) -> Option<(&str, Option<&str>)> {
    let (text, after) = parse_quoted(rest)?;
    if after.trim().is_empty() {
        return Some((text, None));
    }
    if !after.chars().next()?.is_whitespace() {
        return None;
    }
    let tail = after.trim_start();
    let target_rest = ["into ", "in "]
        .into_iter()
        .find_map(|preposition| strip_prefix_ignoring_case(tail, preposition))?;
    Some((text, Some(parse_target(target_rest)?)))
}

fn unquoted_text_and_target(rest: &str) -> Option<(&str, Option<&str>)> {
    let lower = rest.to_ascii_lowercase();
    let split = [" into ", " in "]
        .into_iter()
        .filter_map(|keyword| {
            lower
                .rfind(keyword)
                .map(|index| (index, index + keyword.len()))
        })
        .max_by_key(|(index, _)| *index);
    Some(match split {
        Some((end, target_start)) => (
            rest[..end].trim(),
            Some(parse_target(&rest[target_start..])?),
        ),
        None => (rest.trim(), None),
    })
}

fn parse_enter<'a>(rest: &'a str, previous: Option<&Clause<'a>>) -> Option<Option<Clause<'a>>> {
    let rest = rest.trim_start();
    let after_key = strip_prefix_ignoring_case(rest, "enter")
        .or_else(|| strip_prefix_ignoring_case(rest, "return"))?;
    if after_key.trim().is_empty() {
        let label = previous.and_then(|clause| match clause.action {
            Action::Type(text) => Some(text),
            Action::Click | Action::Enter | Action::Open => clause.field(),
        });
        return Some(label.map(|label| Clause {
            label,
            action: Action::Enter,
        }));
    }
    if !after_key.chars().next()?.is_whitespace() {
        return None;
    }
    let tail = after_key.trim_start();
    let target_rest = ["into ", "in ", "on "]
        .into_iter()
        .find_map(|preposition| strip_prefix_ignoring_case(tail, preposition))?;
    Some(parse_target(target_rest).map(|label| Clause {
        label,
        action: Action::Enter,
    }))
}

fn parse_click(rest: &str) -> Option<Clause<'_>> {
    let rest = rest.trim_start();
    let rest = strip_prefix_ignoring_case(rest, "on ").map_or(rest, str::trim_start);
    Some(Clause {
        label: parse_target(rest)?,
        action: Action::Click,
    })
}

fn parse_open(rest: &str) -> Option<Clause<'_>> {
    Some(Clause {
        label: parse_target(rest)?,
        action: Action::Open,
    })
}

fn parse_target(raw: &str) -> Option<&str> {
    let trimmed = raw.trim();
    let after_the = strip_prefix_ignoring_case(trimmed, "the ").map_or(trimmed, str::trim_start);
    let label = if after_the.starts_with('"') {
        let (quoted, rest) = parse_quoted(after_the)?;
        if !rest.trim().is_empty() {
            return None;
        }
        quoted
    } else {
        TARGET_ROLES
            .into_iter()
            .find_map(|role| strip_suffix_ignoring_case(after_the, role))
            .unwrap_or(after_the)
            .trim()
    };
    let count = label.split_whitespace().count();
    (count > 0 && count <= 12).then_some(label)
}

fn strip_prefix_ignoring_case<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &text[prefix.len()..])
}

fn parse_quoted(text: &str) -> Option<(&str, &str)> {
    let rest = text.strip_prefix('"')?;
    let end = rest.find('"')?;
    Some((&rest[..end], &rest[end + 1..]))
}

fn strip_suffix_ignoring_case<'a>(text: &'a str, suffix: &str) -> Option<&'a str> {
    let start = text.len().checked_sub(suffix.len())?;
    let tail = text.get(start..)?;
    tail.eq_ignore_ascii_case(suffix).then(|| &text[..start])
}

async fn recognize_words(frame: &Frame) -> Option<String> {
    timeout(Duration::from_secs(3), read_words(frame))
        .await
        .ok()
        .and_then(Result::ok)
}

async fn read_words(frame: &Frame) -> Result<String> {
    let mut child = Command::new("tesseract")
        .args(["stdin", "stdout", "--psm", "11", "tsv"])
        .env("OMP_THREAD_LIMIT", "1")
        .env_remove("LOOKOUT_API_KEY")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()?;
    child.stdin.take().unwrap().write_all(&frame.png).await?;
    let result = child.wait_with_output().await?;
    ensure!(result.status.success(), "Text recognition failed");
    Ok(String::from_utf8(result.stdout)?)
}

fn find_labels(tsv: &str, name: &str) -> Vec<Point> {
    let parts: Vec<_> = name.split_whitespace().collect();
    if parts.is_empty() || parts.len() > 12 {
        return Vec::new();
    }
    let words: Vec<_> = tsv.lines().filter_map(parse_word).collect();
    words
        .windows(parts.len())
        .filter_map(|group| {
            let first = &group[0];
            let last = group.last()?;
            group
                .iter()
                .zip(&parts)
                .all(|(item, part)| {
                    item.row == first.row
                        && item.confidence >= 70.0
                        && item.text.eq_ignore_ascii_case(part)
                })
                .then(|| Point {
                    x: first.x.midpoint(last.right),
                    y: first.y.midpoint(last.bottom),
                })
        })
        .collect()
}

fn parse_word(line: &str) -> Option<Word<'_>> {
    let fields = line.splitn(12, '\t').collect::<Vec<_>>();
    if fields.len() != 12 || fields[0] != "5" {
        return None;
    }
    let x = fields[6].parse::<u32>().ok()?;
    let y = fields[7].parse::<u32>().ok()?;
    Some(Word {
        row: line.rsplitn(8, '\t').last()?,
        text: fields[11],
        x,
        y,
        right: x.checked_add(fields[8].parse().ok()?)?,
        bottom: y.checked_add(fields[9].parse().ok()?)?,
        confidence: fields[10].parse().ok()?,
    })
}

async fn ask_to_point(model: &Chat, frame: &Frame, request: &str) -> Result<Decision> {
    let prompt = format!(
        "Point to the requested target. Ignore Lookout itself and its preview. If the target is missing or ambiguous, say so without pointing. Request: {request}"
    );
    model.decide(&[], &prompt, &[], View::Observed(frame)).await
}

fn target(question: &str) -> String {
    let clean = question.trim().trim_end_matches(['?', '.', '!']);
    if let Some((_, rest)) = clean.split_once('"')
        && let Some((quoted, _)) = rest.split_once('"')
    {
        return quoted.trim().to_owned();
    }
    let lower = clean.to_ascii_lowercase();
    let clause = lower
        .rsplit(['.', '!', '?'])
        .next()
        .unwrap_or(&lower)
        .trim_start();
    let prefix = ["point to ", "where is ", "find ", "show me ", "locate "]
        .into_iter()
        .find(|prefix| clause.starts_with(prefix));
    let Some(prefix) = prefix else {
        return clean.to_owned();
    };
    let start = lower.len() - clause.len() + prefix.len();
    let start = if lower[start..].starts_with("the ") {
        start + 4
    } else {
        start
    };
    let name = &lower[start..];
    let end = [" button", " in ", " near ", " on ", " next to "]
        .iter()
        .filter_map(|suffix| name.find(suffix))
        .min()
        .unwrap_or(name.len());
    clean[start..start + end].trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use lookout::StepKind;

    const WORDS: &str =
        "5\t1\t1\t1\t1\t1\t100\t20\t30\t16\t98.2\tSave\n5\t1\t1\t1\t1\t2\t140\t20\t20\t16\t92\tAs";
    const COMMAND: &str = "Click Search, type Amsterdam, then press Enter";
    const SEARCH_WORDS: &str = "5\t1\t1\t1\t1\t1\t10\t20\t40\t16\t95\tSearch";

    fn vision(exclude: &Mutex<Option<[f64; 4]>>) -> LocalVision<'_> {
        LocalVision {
            fallback: None,
            exclude,
        }
    }

    fn blank_frame(width: u32, height: u32) -> Frame {
        Frame {
            width,
            height,
            png: vec![],
        }
    }

    fn two_saves() -> String {
        format!("{WORDS}\n{}", WORDS.replace("\t100\t", "\t10\t"))
    }

    fn clause<'a>(label: &'a str, action: Action<'a>) -> Clause<'a> {
        Clause { label, action }
    }

    fn parsed(command: &str) -> Option<Vec<Clause<'_>>> {
        parse_clauses(command_body_of(command))
    }

    fn step(input: Input, text: &str, outcome: StepOutcome) -> Step {
        Step {
            kind: StepKind::Input(input),
            text: text.into(),
            outcome,
        }
    }

    fn executed(input: Input, text: &str) -> Step {
        step(input, text, StepOutcome::Executed)
    }

    fn command_body_of(command: &str) -> &str {
        command_body(command).unwrap()
    }

    #[test]
    fn matches_whole_labels_on_one_line() {
        assert_eq!(target("Where is the Save As button?"), "Save As");
        assert_eq!(target("Show me \"Sign in\"."), "Sign in");
        assert_eq!(target("Sign in"), "Sign in");
        assert_eq!(find_labels(WORDS, "save AS"), vec![Point { x: 130, y: 28 }]);
        assert!(find_labels(WORDS, "Sav").is_empty());
        assert!(find_labels(&WORDS.replace("98.2", "42"), "Save").is_empty());
        assert!(find_labels(&WORDS.replace("1\t2\t140", "2\t2\t140"), "Save As").is_empty());
    }

    #[test]
    fn ambiguous_labels_do_not_point_and_the_lookout_window_is_excluded() {
        let exclude = Mutex::new(None);
        let model = vision(&exclude);
        let frame = blank_frame(200, 100);
        let words = two_saves();
        assert!(matches!(
            model.match_label(&frame, &words, "Save".into()),
            Some(Decision::Answer(_))
        ));
        *exclude.lock().unwrap() = Some([0.0, 0.0, 0.25, 1.0]);
        assert!(matches!(
            model.match_label(&frame, &words, "Save".into()),
            Some(Decision::Point(Point { x: 115, y: 28 }, _))
        ));
    }

    #[test]
    fn each_lookup_ignores_the_window_area_current_at_that_lookup() {
        let exclude = Mutex::new(Some([0.9, 0.0, 1.0, 0.1]));
        let model = vision(&exclude);
        let frame = blank_frame(200, 100);
        let words = two_saves();
        let save = next_clause("Press Save", &[]).unwrap();
        assert!(matches!(
            model.match_clause(&frame, &save, Some(&words)),
            Some(Decision::Stuck(_))
        ));
        *exclude.lock().unwrap() = Some([0.5, 0.0, 1.0, 1.0]);
        assert_eq!(
            model.match_clause(&frame, &save, Some(&words)),
            Some(Decision::Propose(
                Point { x: 25, y: 28 },
                "Save".into(),
                Input::Click
            ))
        );
    }

    #[test]
    fn splits_a_command_into_clauses_that_inherit_targets() {
        let command = "Click Search, type Amsterdam, then press Enter.";
        assert_eq!(
            parsed(command),
            Some(vec![
                clause("Search", Action::Click),
                clause("Search", Action::Type("Amsterdam")),
                clause("Amsterdam", Action::Enter),
            ])
        );
        assert!(command.contains("Amsterdam"));
        assert_eq!(
            parsed(r#"type "a, b" into Notes"#),
            Some(vec![clause("Notes", Action::Type("a, b"))])
        );
        assert_eq!(
            parsed("Click Search, and then press Return"),
            Some(vec![
                clause("Search", Action::Click),
                clause("Search", Action::Enter),
            ])
        );
    }

    #[test]
    fn parses_click_targets_after_click_or_press() {
        assert_eq!(
            parsed("Press Save"),
            Some(vec![clause("Save", Action::Click)])
        );
        assert_eq!(
            parsed("click on the Search button!"),
            Some(vec![clause("Search", Action::Click)])
        );
        assert_eq!(
            parsed("press Enterprise"),
            Some(vec![clause("Enterprise", Action::Click)])
        );
        assert_eq!(
            parsed("press Enter code"),
            Some(vec![clause("Enter code", Action::Click)])
        );
    }

    #[test]
    fn parses_explicit_typing_and_enter_targets() {
        assert_eq!(
            parsed("type live in Paris into the Bio field"),
            Some(vec![clause("Bio", Action::Type("live in Paris"))])
        );
        assert_eq!(
            parsed("press Enter in Search"),
            Some(vec![clause("Search", Action::Enter)])
        );
    }

    #[test]
    fn rejects_commands_without_a_target_or_a_single_line() {
        assert_eq!(parse_clauses("type x"), None);
        assert_eq!(parse_clauses("press"), None);
        assert_eq!(parse_clauses("press Return"), None);
        assert_eq!(parse_clauses("type \"a\nb\" into Notes"), None);
        assert_eq!(parse_clauses(r#"type "unclosed into Notes"#), None);
        assert_eq!(
            parse_clauses(
                "click one two three four five six seven eight nine ten eleven twelve thirteen"
            ),
            None
        );
        assert_eq!(command_body("Where is the Save button?"), None);
    }

    #[test]
    fn first_command_step_clicks_and_a_stale_step_retries_it() {
        let exclude = Mutex::new(None);
        let model = vision(&exclude);
        let frame = blank_frame(300, 100);
        let body = command_body_of(COMMAND);
        let first = next_clause(body, &[]).unwrap();
        assert_eq!(
            model.match_clause(&frame, &first, Some(SEARCH_WORDS)),
            Some(Decision::Propose(
                Point { x: 30, y: 28 },
                "Search".into(),
                Input::Click
            ))
        );
        let stale = vec![step(Input::Click, "Search", StepOutcome::Stale)];
        let retry = next_clause(body, &stale).unwrap();
        assert_eq!(retry, first);
    }

    #[test]
    fn typing_follows_an_executed_click_on_the_same_target() {
        let exclude = Mutex::new(None);
        let model = vision(&exclude);
        let frame = blank_frame(300, 100);
        let clicked = vec![executed(Input::Click, "Search")];
        let second = next_clause(command_body_of(COMMAND), &clicked).unwrap();
        assert_eq!(
            model.match_clause(&frame, &second, Some(SEARCH_WORDS)),
            Some(Decision::Propose(
                Point { x: 30, y: 28 },
                "Search".into(),
                Input::Type("Amsterdam".into())
            ))
        );
    }

    #[test]
    fn enter_after_typing_targets_the_typed_text() {
        let exclude = Mutex::new(None);
        let model = vision(&exclude);
        let frame = blank_frame(300, 100);
        let amsterdam_words = "5\t1\t1\t1\t1\t1\t10\t20\t60\t16\t95\tAmsterdam";
        let typed = vec![
            executed(Input::Click, "Search"),
            executed(Input::Type("Amsterdam".into()), "Search"),
        ];
        let third = next_clause(command_body_of(COMMAND), &typed).unwrap();
        assert_eq!(third.label, "Amsterdam");
        assert_eq!(
            model.match_clause(&frame, &third, Some(amsterdam_words)),
            Some(Decision::Propose(
                Point { x: 40, y: 28 },
                "Amsterdam".into(),
                Input::Enter
            ))
        );
    }

    #[test]
    fn command_finishes_after_all_steps_and_explains_unparsed_commands() {
        let done = vec![
            executed(Input::Click, "Search"),
            executed(Input::Type("Amsterdam".into()), "Search"),
            executed(Input::Enter, "Amsterdam"),
        ];
        assert_eq!(
            next_clause(command_body_of(COMMAND), &done),
            Err(Decision::Answer("Done: all steps were confirmed.".into()))
        );
        assert_eq!(
            next_clause("type x", &[]),
            Err(Decision::Answer(
                "Use a command like: Open Chrome, click Search, type Amsterdam, then press Enter."
                    .into()
            ))
        );
    }

    #[test]
    fn command_step_reports_duplicate_missing_and_unrecognized_labels() {
        let exclude = Mutex::new(None);
        let model = vision(&exclude);
        let frame = blank_frame(300, 100);
        let duplicate = two_saves();
        let save = next_clause("Press Save", &[]).unwrap();
        assert_eq!(
            model.match_clause(&frame, &save, Some(&duplicate)),
            Some(Decision::Stuck(
                "Several labels match \"Save\". Try a more specific name.".into()
            ))
        );
        assert_eq!(model.match_clause(&frame, &save, Some("")), None);
        assert_eq!(
            model.match_clause(&frame, &save, None),
            Some(Decision::Stuck(
                "Local text recognition failed. Check Tesseract and its English language data."
                    .into()
            ))
        );
    }

    #[tokio::test]
    async fn pointing_needs_an_approved_frame() {
        let exclude = Mutex::new(None);
        let model = vision(&exclude);
        assert!(
            model
                .decide(&[], "Search", &[], View::Disabled)
                .await
                .is_err()
        );
        assert!(matches!(
            model.decide(&[], "Search", &[], View::Available).await,
            Ok(Decision::Observe)
        ));
    }

    #[test]
    fn parses_an_open_clause_before_other_steps() {
        assert_eq!(
            parsed("Open Chrome, click Search, type Amsterdam, then press Enter"),
            Some(vec![
                clause("Chrome", Action::Open),
                clause("Search", Action::Click),
                clause("Search", Action::Type("Amsterdam")),
                clause("Amsterdam", Action::Enter),
            ])
        );
        assert_eq!(
            parsed(r#"open "Visual Studio Code""#),
            Some(vec![clause("Visual Studio Code", Action::Open)])
        );
    }

    #[test]
    fn rejects_open_without_a_name_and_steps_that_would_target_the_application() {
        assert_eq!(parse_clauses("open"), None);
        assert_eq!(parse_clauses("open  "), None);
        assert_eq!(parse_clauses(r#"open "Chrome"#), None);
        assert_eq!(parse_clauses(r#"open "Chrome" now"#), None);
        assert_eq!(parse_clauses("open Chrome, type Amsterdam"), None);
        assert_eq!(parse_clauses("open Chrome, press Enter"), None);
    }

    #[tokio::test]
    async fn an_open_step_needs_no_screenshot_but_never_runs_without_screen_access() {
        let exclude = Mutex::new(None);
        let model = vision(&exclude);
        let frame = blank_frame(300, 100);
        let command = "Open Chrome, click Search.";
        for view in [View::Available, View::Observed(&frame)] {
            let decision = model.decide(&[], command, &[], view).await;
            assert_eq!(decision.unwrap(), Decision::Open("Chrome".into()));
        }
        assert!(
            model
                .decide(&[], command, &[], View::Disabled)
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn the_step_after_an_executed_open_observes_the_screen() {
        let exclude = Mutex::new(None);
        let model = vision(&exclude);
        let command = "Open Chrome, click Search.";
        let opened = [Step {
            kind: StepKind::Open,
            text: "Chrome".into(),
            outcome: StepOutcome::Executed,
        }];
        let decision = model.decide(&[], command, &opened, View::Available).await;
        assert_eq!(decision.unwrap(), Decision::Observe);
        assert_eq!(
            next_clause(command_body_of(command), &opened),
            Ok(Target {
                label: "Search",
                input: Input::Click
            })
        );
    }
}
