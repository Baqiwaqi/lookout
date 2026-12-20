use super::*;
use lookout::{Decision, Exchange, Frame, Input, Point, Step, View};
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
        assert_fixture_history(history, question);
        if question.starts_with("How many bits") {
            assert!(matches!(view, View::Available));
            return Ok(Decision::Answer("8".into()));
        }
        if question == "Open Cabinet" && steps.is_empty() {
            assert!(matches!(view, View::Available));
            return Ok(Decision::Open("cabinet".into()));
        }
        let frame = match view {
            View::Available => return Ok(Decision::Observe),
            View::Observed(frame) => frame,
            View::Disabled => panic!("Expected an image to be available"),
        };
        if question.starts_with("Click Search") {
            return Ok(self.search_task_decision(steps, frame));
        }
        if question == "Open Cabinet" {
            return Ok(Decision::Answer("Cabinet is open".into()));
        }
        self.turn_decision(question, frame)
    }
}

impl FixtureModel {
    fn search_task_decision(&self, steps: &[Step], frame: &Frame) -> Decision {
        let mut seen = self.task_frames.lock().unwrap();
        assert_eq!(seen.len(), steps.len());
        if let Some(previous) = seen.last() {
            assert!(previous != &frame.png);
        }
        seen.push(frame.png.clone());
        search_task_script(steps.len())
    }

    fn turn_decision(&self, question: &str, frame: &Frame) -> Result<Decision> {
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

enum Mistake {
    WrongAction,
    WrongEnding,
}

struct ScriptedTask {
    mistake: Mistake,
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
        Ok(match (steps.len(), &self.mistake) {
            (1, Mistake::WrongAction) => Decision::Propose(
                Point { x: 625, y: 100 },
                "Search".into(),
                Input::Type("Other".into()),
            ),
            (3, Mistake::WrongEnding) => Decision::Stuck("Could not confirm results".into()),
            (step, _) => search_task_script(step),
        })
    }
}

fn assert_fixture_history(history: &[Exchange], question: &str) {
    if question.starts_with("I opened") {
        assert_eq!(history.len(), 1);
        assert!(history[0].question.contains("PDF"));
        assert_eq!(history[0].answer, "File");
        assert!(!question.contains("PDF"));
    } else {
        assert!(history.is_empty());
    }
}

fn search_task_script(step: usize) -> Decision {
    match step {
        0 => Decision::Propose(Point { x: 688, y: 101 }, "Search".into(), Input::Click),
        1 => Decision::Propose(
            Point { x: 625, y: 100 },
            "Search".into(),
            Input::Type("Budget".into()),
        ),
        2 => Decision::Propose(Point { x: 625, y: 100 }, "Search".into(), Input::Enter),
        3 => Decision::Answer("Found Budget.xlsx".into()),
        step => panic!("Unexpected task step {step}"),
    }
}

async fn failed_search_task_summary(mistake: Mistake) -> Result<String> {
    let mut scenarios = load_scenarios().await?;
    scenarios.retain(|scenario| scenario.name == "search-task");
    let report = evaluate(&ScriptedTask { mistake }, &scenarios).await;
    assert!(!report.passed());
    Ok(report.format_summary())
}

#[tokio::test]
async fn scenarios_start_fresh_and_follow_ups_use_text_history_and_a_new_image() -> Result<()> {
    let scripted = [
        "explain-error",
        "export-document",
        "find-search",
        "general-question",
        "missing-button",
        "open-task",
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
            .contains("Task steps 4/4   Task endings 2/2")
    );
    Ok(())
}

#[tokio::test]
async fn wrong_task_action_fails_scenario_and_counts_steps_and_ending() -> Result<()> {
    let summary = failed_search_task_summary(Mistake::WrongAction).await?;
    assert!(summary.contains("Scenarios 0/1   Turns 0/1"), "{summary}");
    assert!(
        summary.contains("Task steps 1/3   Task endings 0/1"),
        "{summary}"
    );
    Ok(())
}

#[tokio::test]
async fn wrong_task_ending_fails_scenario_and_counts_ending() -> Result<()> {
    let summary = failed_search_task_summary(Mistake::WrongEnding).await?;
    assert!(summary.contains("Scenarios 0/1   Turns 0/1"), "{summary}");
    assert!(
        summary.contains("Task steps 3/3   Task endings 0/1"),
        "{summary}"
    );
    Ok(())
}
