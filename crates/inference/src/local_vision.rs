use crate::Chat;
use anyhow::{Result, ensure};
use lookout::{
    Decision, Exchange, Frame, Input, Model, Point, Step, StepOutcome, View, plain_line,
};
use std::{process::Stdio, sync::Mutex, time::Duration};
use tokio::{io::AsyncWriteExt, process::Command, time::timeout};

pub struct LocalVision<'a> {
    pub fallback: Option<&'a Chat>,
    pub exclude: &'a Mutex<Option<[f64; 4]>>,
}

enum Match {
    One(Point),
    None,
    Many,
}

impl LocalVision<'_> {
    fn visible(&self, frame: &Frame, point: &Point) -> bool {
        let x = f64::from(point.x) / f64::from(frame.width);
        let y = f64::from(point.y) / f64::from(frame.height);
        let exclude = *self.exclude.lock().unwrap();
        !exclude.is_some_and(|[left, top, right, bottom]| {
            (left..right).contains(&x) && (top..bottom).contains(&y)
        })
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

    fn match_label(&self, frame: &Frame, words: &str, label: String) -> Option<Decision> {
        match self.find_visible(frame, words, &label) {
            Match::One(point) => Some(Decision::Point(point, label)),
            Match::Many => Some(Decision::Answer(
                "Several labels match. Try a more specific name.".into(),
            )),
            Match::None => None,
        }
    }

    fn match_clause(
        &self,
        frame: &Frame,
        clause: &Clause<'_>,
        ocr: Option<&str>,
    ) -> Option<Decision> {
        let Some(words) = ocr else {
            return Some(Decision::Stuck(
                "Local text recognition failed. Check Tesseract and its English language data."
                    .into(),
            ));
        };
        match self.find_visible(frame, words, clause.label) {
            Match::One(point) => Some(clause.propose(point)),
            Match::Many => Some(Decision::Stuck(format!(
                "Several labels match {:?}. Try a more specific name.",
                clause.label
            ))),
            Match::None => None,
        }
    }

    async fn command_fallback(&self, frame: &Frame, label: &str) -> Result<Option<Point>> {
        let Some(model) = self.fallback else {
            return Ok(None);
        };
        let prompt = format!(
            "Point to the requested target. Ignore Lookout itself and its preview. If the target is missing or ambiguous, say so without pointing. Request: {label}"
        );
        let decision = model
            .decide(&[], &prompt, &[], View::Observed(frame))
            .await?;
        Ok(match decision {
            Decision::Point(point, _) if self.visible(frame, &point) => Some(point),
            _ => None,
        })
    }

    async fn run_command(&self, body: &str, steps: &[Step], frame: &Frame) -> Result<Decision> {
        let clause = match next_clause(body, steps) {
            Ok(clause) => clause,
            Err(answer) => return Ok(answer),
        };
        let ocr = timeout(Duration::from_secs(3), read_words(frame))
            .await
            .ok()
            .and_then(Result::ok);
        if let Some(decision) = self.match_clause(frame, &clause, ocr.as_deref()) {
            return Ok(decision);
        }
        Ok(match self.command_fallback(frame, clause.label).await? {
            Some(point) => clause.propose(point),
            None => Decision::Stuck(format!(
                "No matching label found for {:?}. Try the exact words on screen.",
                clause.label
            )),
        })
    }

    async fn locate(&self, question: &str, frame: &Frame) -> Result<Decision> {
        let label = target(question);
        let ocr = timeout(Duration::from_secs(3), read_words(frame)).await;
        if let Ok(Ok(words)) = &ocr
            && let Some(result) = self.match_label(frame, words, label)
        {
            return Ok(result);
        }
        let Some(model) = self.fallback else {
            return Ok(Decision::Answer(
                if matches!(ocr, Ok(Ok(_))) {
                    "No matching label found. Try the exact words on screen."
                } else {
                    "Local text recognition failed. Check Tesseract and its English language data."
                }
                .into(),
            ));
        };
        let prompt = format!(
            "Point to the requested target. Ignore Lookout itself and its preview. If the target is missing or ambiguous, say so without pointing. Request: {question}"
        );
        let decision = model
            .decide(&[], &prompt, &[], View::Observed(frame))
            .await?;
        if let Decision::Point(point, _) = &decision
            && !self.visible(frame, point)
        {
            return Ok(Decision::Answer(
                "Move Lookout away from the target and try again.".into(),
            ));
        }
        Ok(decision)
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
        match view {
            View::Available => Ok(Decision::Observe),
            View::Observed(frame) => match command_body(question) {
                Some(body) => self.run_command(body, steps, frame).await,
                None => self.locate(question, frame).await,
            },
            View::Disabled => anyhow::bail!("Pointing requires a screenshot"),
        }
    }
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

const SEPS: [&str; 7] = [
    ", and then ",
    " and then ",
    ", then ",
    " then ",
    ", and ",
    "; ",
    ", ",
];

const ROLES: [&str; 6] = [" button", " field", " box", " link", " tab", " menu"];

#[derive(Debug, PartialEq, Eq)]
enum Action<'a> {
    Click,
    Type(&'a str),
    Enter,
}

#[derive(Debug, PartialEq, Eq)]
struct Clause<'a> {
    label: &'a str,
    action: Action<'a>,
}

impl Clause<'_> {
    fn propose(&self, point: Point) -> Decision {
        let input = match self.action {
            Action::Click => Input::Click,
            Action::Type(text) => Input::Type(text.to_owned()),
            Action::Enter => Input::Enter,
        };
        Decision::Propose(point, self.label.to_owned(), input)
    }
}

fn strip_prefix_ci<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &text[prefix.len()..])
}

fn strip_suffix_ci<'a>(text: &'a str, suffix: &str) -> Option<&'a str> {
    let start = text.len().checked_sub(suffix.len())?;
    let tail = text.get(start..)?;
    tail.eq_ignore_ascii_case(suffix).then(|| &text[..start])
}

fn parse_quoted(text: &str) -> Option<(&str, &str)> {
    let rest = text.strip_prefix('"')?;
    let end = rest.find('"')?;
    Some((&rest[..end], &rest[end + 1..]))
}

fn parse_target(raw: &str) -> Option<&str> {
    let trimmed = raw.trim();
    let after_the = strip_prefix_ci(trimmed, "the ").map_or(trimmed, str::trim_start);
    let label = if after_the.starts_with('"') {
        let (quoted, rest) = parse_quoted(after_the)?;
        if !rest.trim().is_empty() {
            return None;
        }
        quoted
    } else {
        ROLES
            .into_iter()
            .find_map(|role| strip_suffix_ci(after_the, role))
            .unwrap_or(after_the)
            .trim()
    };
    let count = label.split_whitespace().count();
    (count > 0 && count <= 12).then_some(label)
}

fn command_body(question: &str) -> Option<&str> {
    let trimmed = question.trim();
    let body = trimmed.strip_suffix(['.', '!', '?']).unwrap_or(trimmed);
    ["click ", "press ", "type "]
        .into_iter()
        .any(|prefix| strip_prefix_ci(body, prefix).is_some())
        .then_some(body)
}

fn split_clauses(input: &str) -> Option<Vec<&str>> {
    let mut clauses = Vec::new();
    let mut start = 0;
    let mut skip_until = 0;
    let mut in_quotes = false;
    for (idx, ch) in input.char_indices() {
        if idx < skip_until {
            continue;
        }
        if ch == '"' {
            in_quotes = !in_quotes;
            continue;
        }
        if !in_quotes
            && let Some(sep) = SEPS
                .into_iter()
                .find(|sep| strip_prefix_ci(&input[idx..], sep).is_some())
        {
            clauses.push(&input[start..idx]);
            start = idx + sep.len();
            skip_until = start;
        }
    }
    if in_quotes {
        return None;
    }
    clauses.push(&input[start..]);
    Some(clauses)
}

fn parse_enter<'a>(rest: &'a str, prev: Option<&Clause<'a>>) -> Option<Option<Clause<'a>>> {
    let rest = rest.trim_start();
    let after_key = strip_prefix_ci(rest, "enter").or_else(|| strip_prefix_ci(rest, "return"))?;
    if after_key.trim().is_empty() {
        let label = prev.map(|clause| match clause.action {
            Action::Type(text) => text,
            Action::Click | Action::Enter => clause.label,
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
        .find_map(|prep| strip_prefix_ci(tail, prep))?;
    Some(parse_target(target_rest).map(|label| Clause {
        label,
        action: Action::Enter,
    }))
}

fn parse_click(rest: &str) -> Option<Clause<'_>> {
    let rest = rest.trim_start();
    let rest = strip_prefix_ci(rest, "on ").map_or(rest, str::trim_start);
    Some(Clause {
        label: parse_target(rest)?,
        action: Action::Click,
    })
}

fn parse_type<'a>(rest: &'a str, prev: Option<&Clause<'a>>) -> Option<Clause<'a>> {
    let rest = rest.trim_start();
    let (text, explicit_label) = if rest.starts_with('"') {
        let (text, after) = parse_quoted(rest)?;
        if after.trim().is_empty() {
            (text, None)
        } else {
            if !after.chars().next()?.is_whitespace() {
                return None;
            }
            let tail = after.trim_start();
            let target_rest = ["into ", "in "]
                .into_iter()
                .find_map(|prep| strip_prefix_ci(tail, prep))?;
            (text, Some(parse_target(target_rest)?))
        }
    } else {
        let lower = rest.to_ascii_lowercase();
        let split = [" into ", " in "]
            .into_iter()
            .filter_map(|kw| lower.rfind(kw).map(|idx| (idx, idx + kw.len())))
            .max_by_key(|(idx, _)| *idx);
        match split {
            Some((end, target_start)) => (
                rest[..end].trim(),
                Some(parse_target(&rest[target_start..])?),
            ),
            None => (rest.trim(), None),
        }
    };
    if !plain_line(text) {
        return None;
    }
    let label = explicit_label.or_else(|| prev.map(|clause| clause.label))?;
    Some(Clause {
        label,
        action: Action::Type(text),
    })
}

fn parse_clause<'a>(raw: &'a str, prev: Option<&Clause<'a>>) -> Option<Clause<'a>> {
    let raw = raw.trim();
    if let Some(rest) = strip_prefix_ci(raw, "type ") {
        return parse_type(rest, prev);
    }
    if let Some(rest) = strip_prefix_ci(raw, "press ") {
        if let Some(enter) = parse_enter(rest, prev) {
            return enter;
        }
        return parse_click(rest);
    }
    if let Some(rest) = strip_prefix_ci(raw, "click ") {
        return parse_click(rest);
    }
    None
}

fn parse_clauses(body: &str) -> Option<Vec<Clause<'_>>> {
    let mut clauses = Vec::new();
    for raw in split_clauses(body)? {
        let clause = parse_clause(raw, clauses.last())?;
        clauses.push(clause);
    }
    (!clauses.is_empty()).then_some(clauses)
}

fn next_clause<'a>(body: &'a str, steps: &[Step]) -> Result<Clause<'a>, Decision> {
    let clauses = parse_clauses(body).ok_or_else(|| {
        Decision::Answer(
            "Use a command like: Click Search, type Amsterdam, then press Enter.".into(),
        )
    })?;
    let next = steps
        .iter()
        .filter(|step| step.outcome == StepOutcome::Executed)
        .count();
    clauses
        .into_iter()
        .nth(next)
        .ok_or_else(|| Decision::Answer("Done: all steps were confirmed.".into()))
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

struct Word<'a> {
    row: &'a str,
    text: &'a str,
    x: u32,
    y: u32,
    right: u32,
    bottom: u32,
    confidence: f32,
}

fn word(line: &str) -> Option<Word<'_>> {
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

fn find_labels(tsv: &str, name: &str) -> Vec<Point> {
    let parts: Vec<_> = name.split_whitespace().collect();
    if parts.is_empty() || parts.len() > 12 {
        return Vec::new();
    }
    let words: Vec<_> = tsv.lines().filter_map(word).collect();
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

#[cfg(test)]
mod tests {
    use super::*;

    const WORDS: &str =
        "5\t1\t1\t1\t1\t1\t100\t20\t30\t16\t98.2\tSave\n5\t1\t1\t1\t1\t2\t140\t20\t20\t16\t92\tAs";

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
        let model = LocalVision {
            fallback: None,
            exclude: &exclude,
        };
        let frame = Frame {
            width: 200,
            height: 100,
            png: vec![],
        };
        let words = format!("{WORDS}\n{}", WORDS.replace("\t100\t", "\t10\t"));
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
        let model = LocalVision {
            fallback: None,
            exclude: &exclude,
        };
        let frame = Frame {
            width: 200,
            height: 100,
            png: vec![],
        };
        let words = format!("{WORDS}\n{}", WORDS.replace("\t100\t", "\t10\t"));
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
    fn parses_command_grammar_and_inherits_targets() {
        let cmd = "Click Search, type Amsterdam, then press Enter.";
        let body = command_body(cmd).unwrap();
        assert_eq!(
            parse_clauses(body),
            Some(vec![
                Clause {
                    label: "Search",
                    action: Action::Click
                },
                Clause {
                    label: "Search",
                    action: Action::Type("Amsterdam")
                },
                Clause {
                    label: "Amsterdam",
                    action: Action::Enter
                },
            ])
        );
        assert!(cmd.contains("Amsterdam"));

        assert_eq!(
            parse_clauses(command_body(r#"type "a, b" into Notes"#).unwrap()),
            Some(vec![Clause {
                label: "Notes",
                action: Action::Type("a, b")
            }])
        );
        assert_eq!(
            parse_clauses(command_body("Click Search, and then press Return").unwrap()),
            Some(vec![
                Clause {
                    label: "Search",
                    action: Action::Click
                },
                Clause {
                    label: "Search",
                    action: Action::Enter
                },
            ])
        );
        assert_eq!(
            parse_clauses(command_body("Press Save").unwrap()),
            Some(vec![Clause {
                label: "Save",
                action: Action::Click
            }])
        );
        assert_eq!(
            parse_clauses(command_body("click on the Search button!").unwrap()),
            Some(vec![Clause {
                label: "Search",
                action: Action::Click
            }])
        );
        assert_eq!(
            parse_clauses(command_body("type live in Paris into the Bio field").unwrap()),
            Some(vec![Clause {
                label: "Bio",
                action: Action::Type("live in Paris")
            }])
        );
        assert_eq!(
            parse_clauses(command_body("press Enter in Search").unwrap()),
            Some(vec![Clause {
                label: "Search",
                action: Action::Enter
            }])
        );
        assert_eq!(
            parse_clauses(command_body("press Enterprise").unwrap()),
            Some(vec![Clause {
                label: "Enterprise",
                action: Action::Click
            }])
        );
        assert_eq!(
            parse_clauses(command_body("press Enter code").unwrap()),
            Some(vec![Clause {
                label: "Enter code",
                action: Action::Click
            }])
        );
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
    fn command_steps_inherit_targets_retry_stale_and_finish() {
        let model = LocalVision {
            fallback: None,
            exclude: &Mutex::new(None),
        };
        let frame = Frame {
            width: 300,
            height: 100,
            png: vec![],
        };
        let body = command_body("Click Search, type Amsterdam, then press Enter").unwrap();
        let search_tsv = "5\t1\t1\t1\t1\t1\t10\t20\t40\t16\t95\tSearch";
        let amsterdam_tsv = "5\t1\t1\t1\t1\t1\t10\t20\t60\t16\t95\tAmsterdam";
        let first = next_clause(body, &[]).unwrap();
        assert_eq!(
            model.match_clause(&frame, &first, Some(search_tsv)),
            Some(Decision::Propose(
                Point { x: 30, y: 28 },
                "Search".into(),
                Input::Click
            ))
        );
        let stale = vec![Step {
            input: Input::Click,
            text: "Search".into(),
            outcome: StepOutcome::Stale,
        }];
        let retry = next_clause(body, &stale).unwrap();
        assert_eq!(retry, first);

        let clicked = vec![Step {
            input: Input::Click,
            text: "Search".into(),
            outcome: StepOutcome::Executed,
        }];
        let second = next_clause(body, &clicked).unwrap();
        assert_eq!(
            model.match_clause(&frame, &second, Some(search_tsv)),
            Some(Decision::Propose(
                Point { x: 30, y: 28 },
                "Search".into(),
                Input::Type("Amsterdam".into())
            ))
        );

        let typed = vec![
            Step {
                input: Input::Click,
                text: "Search".into(),
                outcome: StepOutcome::Executed,
            },
            Step {
                input: Input::Type("Amsterdam".into()),
                text: "Search".into(),
                outcome: StepOutcome::Executed,
            },
        ];
        let third = next_clause(body, &typed).unwrap();
        assert_eq!(third.label, "Amsterdam");
        assert_eq!(
            model.match_clause(&frame, &third, Some(amsterdam_tsv)),
            Some(Decision::Propose(
                Point { x: 40, y: 28 },
                "Amsterdam".into(),
                Input::Enter
            ))
        );

        let done = vec![
            Step {
                input: Input::Click,
                text: "Search".into(),
                outcome: StepOutcome::Executed,
            },
            Step {
                input: Input::Type("Amsterdam".into()),
                text: "Search".into(),
                outcome: StepOutcome::Executed,
            },
            Step {
                input: Input::Enter,
                text: "Amsterdam".into(),
                outcome: StepOutcome::Executed,
            },
        ];
        assert_eq!(
            next_clause(body, &done),
            Err(Decision::Answer("Done: all steps were confirmed.".into()))
        );
        assert_eq!(
            next_clause("type x", &[]),
            Err(Decision::Answer(
                "Use a command like: Click Search, type Amsterdam, then press Enter.".into()
            ))
        );
        let duplicate = format!("{WORDS}\n{}", WORDS.replace("\t100\t", "\t10\t"));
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
        let model = LocalVision {
            fallback: None,
            exclude: &Mutex::new(None),
        };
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
}
