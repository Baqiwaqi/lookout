use super::*;
use lookout::{Decision, Exchange, Point, Step, View};
use std::sync::OnceLock;

#[derive(Default)]
struct FixtureModel {
    before_menu: OnceLock<Vec<u8>>,
}

impl Model for FixtureModel {
    async fn decide(
        &self,
        history: &[Exchange],
        question: &str,
        _steps: &[Step],
        view: View<'_>,
    ) -> Result<Decision> {
        if question.starts_with("I opened") {
            assert_eq!(history.len(), 1);
            assert!(history[0].question.contains("PDF"));
            assert_eq!(history[0].answer, "File");
            assert!(!question.contains("PDF"));
        } else {
            assert!(history.is_empty());
        }

        if question.starts_with("How many bits") {
            assert!(matches!(view, View::Available));
            return Ok(Decision::Answer("8".into()));
        }
        let frame = match view {
            View::Available => return Ok(Decision::Observe),
            View::Observed(frame) => frame,
            View::Disabled => panic!("Expected an image to be available"),
        };
        if question.contains("File menu") {
            self.before_menu.set(frame.png.clone()).unwrap();
            Ok(Decision::Point(Point { x: 47, y: 73 }, "File".into()))
        } else if question.starts_with("I opened") {
            assert!(self.before_menu.get().unwrap() != &frame.png);
            Ok(Decision::Point(Point { x: 150, y: 321 }, "PDF".into()))
        } else if question.contains("Search") {
            Ok(Decision::Point(Point { x: 688, y: 101 }, "Search".into()))
        } else if question.contains("Print") {
            Ok(Decision::Answer("Not visible".into()))
        } else if question.contains("upload") {
            Ok(Decision::Answer("The file exceeds the 10 MB limit.".into()))
        } else {
            panic!("Unexpected fixture question {question:?}");
        }
    }
}

#[tokio::test]
async fn scenarios_start_fresh_and_follow_ups_use_text_history_and_a_new_image() -> Result<()> {
    let scripted = [
        "explain-error",
        "export-document",
        "find-search",
        "general-question",
        "missing-button",
    ];
    let mut scenarios = load_scenarios().await?;
    scenarios.retain(|scenario| scripted.contains(&scenario.name.as_str()));
    assert_eq!(scenarios.len(), scripted.len());
    let report = evaluate(&FixtureModel::default(), &scenarios).await;
    assert!(report.passed());
    Ok(())
}
