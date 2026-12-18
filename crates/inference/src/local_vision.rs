use crate::Chat;
use anyhow::{Result, ensure};
use lookout::{Decision, Exchange, Frame, Model, Point, View};
use std::{process::Stdio, time::Duration};
use tokio::{io::AsyncWriteExt, process::Command, time::timeout};

pub struct LocalVision<'a> {
    pub fallback: Option<&'a Chat>,
    pub exclude: Option<[f64; 4]>,
}

impl LocalVision<'_> {
    fn visible(&self, frame: &Frame, point: &Point) -> bool {
        let x = f64::from(point.x) / f64::from(frame.width);
        let y = f64::from(point.y) / f64::from(frame.height);
        !self.exclude.is_some_and(|[left, top, right, bottom]| {
            (left..right).contains(&x) && (top..bottom).contains(&y)
        })
    }

    fn match_label(&self, frame: &Frame, words: &str, label: String) -> Option<Decision> {
        let mut hits = find_labels(words, &label)
            .into_iter()
            .filter(|point| self.visible(frame, point));
        let point = hits.next()?;
        if hits.next().is_some() {
            return Some(Decision::Answer(
                "Several labels match. Try a more specific name.".into(),
            ));
        }
        Some(Decision::Point(point, label))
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
        let decision = model.decide(&[], &prompt, View::Observed(frame)).await?;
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
    async fn decide(&self, _: &[Exchange], question: &str, view: View<'_>) -> Result<Decision> {
        match view {
            View::Available => Ok(Decision::Observe),
            View::Observed(frame) => self.locate(question, frame).await,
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

fn strip_prefix<'a>(text: &'a str, prefixes: &[&str]) -> &'a str {
    prefixes
        .iter()
        .find_map(|prefix| text.strip_prefix(prefix))
        .unwrap_or(text)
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
    let request = strip_prefix(clause, &["can you ", "could you ", "would you "]);
    let request = request.strip_prefix("please ").unwrap_or(request);
    let name = strip_prefix(
        request,
        &[
            "point to ",
            "point at ",
            "point out ",
            "where is ",
            "where are ",
            "where's ",
            "where’s ",
            "where can i find ",
            "find ",
            "show me ",
            "locate ",
        ],
    );
    if name == request {
        let label = lower.strip_suffix(" button").unwrap_or(&lower);
        return clean[..label.len()].to_owned();
    }
    let name = name.strip_prefix("the ").unwrap_or(name);
    let start = lower.len() - name.len();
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
        assert_eq!(target("Search button"), "Search");
        assert_eq!(
            target("Can you please point at the Search button?"),
            "Search"
        );
        assert_eq!(target("Where can I find Extensions?"), "Extensions");
        assert_eq!(target("Where’s the Save As button?"), "Save As");
        assert_eq!(find_labels(WORDS, "save AS"), vec![Point { x: 130, y: 28 }]);
        assert!(find_labels(WORDS, "Sav").is_empty());
        assert!(find_labels(&WORDS.replace("98.2", "42"), "Save").is_empty());
        assert!(find_labels(&WORDS.replace("1\t2\t140", "2\t2\t140"), "Save As").is_empty());
    }

    #[test]
    fn ambiguous_labels_do_not_point_and_the_lookout_window_is_excluded() {
        let mut model = LocalVision {
            fallback: None,
            exclude: None,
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
        model.exclude = Some([0.0, 0.0, 0.25, 1.0]);
        assert!(matches!(
            model.match_label(&frame, &words, "Save".into()),
            Some(Decision::Point(Point { x: 115, y: 28 }, _))
        ));
    }

    #[tokio::test]
    async fn pointing_needs_an_approved_frame() {
        let model = LocalVision {
            fallback: None,
            exclude: None,
        };
        assert!(model.decide(&[], "Search", View::Disabled).await.is_err());
        assert!(matches!(
            model.decide(&[], "Search", View::Available).await,
            Ok(Decision::Observe)
        ));
    }
}
