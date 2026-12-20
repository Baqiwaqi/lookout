use super::*;
use lookout::{Decision, Exchange, Input, Point, Step, View};
use std::sync::{Mutex, OnceLock};

#[derive(Default)]
struct FixtureModel {
    before_menu: OnceLock<Vec<u8>>,
    task_frames: Mutex<Vec<Vec<u8>>>,
}

impl Model for FixtureModel {
    async fn decide(
        &self,
        history: &[Exchange],
        question: &str,
        steps: &[Step],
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
        if question.starts_with("Click Search") {
            let mut seen = self.task_frames.lock().unwrap();
            assert_eq!(seen.len(), steps.len());
            if let Some(previous) = seen.last() {
                assert!(previous != &frame.png);
            }
            seen.push(frame.png.clone());
            return Ok(match steps.len() {
                0 => Decision::Propose(Point { x: 688, y: 101 }, "Search".into(), Input::Click),
                1 => Decision::Propose(
                    Point { x: 625, y: 100 },
                    "Search".into(),
                    Input::Type("Budget".into()),
                ),
                2 => Decision::Propose(Point { x: 625, y: 100 }, "Search".into(), Input::Enter),
                3 => Decision::Answer("Found Budget.xlsx".into()),
                step => panic!("Unexpected task step {step}"),
            });
        }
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

struct ScriptedTask {
    wrong_action: bool,
    wrong_ending: bool,
}

impl Model for ScriptedTask {
    async fn decide(
        &self,
        _history: &[Exchange],
        _question: &str,
        steps: &[Step],
        view: View<'_>,
    ) -> Result<Decision> {
        if matches!(view, View::Available) {
            return Ok(Decision::Observe);
        }
        Ok(match steps.len() {
            0 => Decision::Propose(Point { x: 688, y: 101 }, "Search".into(), Input::Click),
            1 if self.wrong_action => Decision::Propose(
                Point { x: 625, y: 100 },
                "Search".into(),
                Input::Type("Other".into()),
            ),
            1 => Decision::Propose(
                Point { x: 625, y: 100 },
                "Search".into(),
                Input::Type("Budget".into()),
            ),
            2 => Decision::Propose(Point { x: 625, y: 100 }, "Search".into(), Input::Enter),
            3 if self.wrong_ending => Decision::Stuck("Could not confirm results".into()),
            3 => Decision::Answer("Found Budget.xlsx".into()),
            step => panic!("Unexpected task step {step}"),
        })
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
        "search-task",
    ];
    let mut scenarios = load_scenarios().await?;
    scenarios.retain(|scenario| scripted.contains(&scenario.name.as_str()));
    assert_eq!(scenarios.len(), scripted.len());
    let report = evaluate(&FixtureModel::default(), &scenarios).await;
    assert!(report.passed());
    assert!(
        report
            .format_summary()
            .contains("Task steps 3/3   Task endings 1/1")
    );
    Ok(())
}

#[tokio::test]
async fn wrong_task_action_fails_scenario_and_counts_steps_and_ending() -> Result<()> {
    let mut scenarios = load_scenarios().await?;
    scenarios.retain(|scenario| scenario.name == "search-task");
    let model = ScriptedTask {
        wrong_action: true,
        wrong_ending: false,
    };
    let report = evaluate(&model, &scenarios).await;
    assert!(!report.passed());
    let summary = report.format_summary();
    assert!(summary.contains("Scenarios 0/1   Turns 0/1"), "{summary}");
    assert!(
        summary.contains("Task steps 1/3   Task endings 0/1"),
        "{summary}"
    );
    Ok(())
}

#[tokio::test]
async fn wrong_task_ending_fails_scenario_and_counts_ending() -> Result<()> {
    let mut scenarios = load_scenarios().await?;
    scenarios.retain(|scenario| scenario.name == "search-task");
    let model = ScriptedTask {
        wrong_action: false,
        wrong_ending: true,
    };
    let report = evaluate(&model, &scenarios).await;
    assert!(!report.passed());
    let summary = report.format_summary();
    assert!(summary.contains("Scenarios 0/1   Turns 0/1"), "{summary}");
    assert!(
        summary.contains("Task steps 3/3   Task endings 0/1"),
        "{summary}"
    );
    Ok(())
}
