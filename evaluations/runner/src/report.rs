use crate::scenario::{Action, Expected, TaskStep, Turn};
use anyhow::Result;
use lookout::{Ending, Reply, Task};
use std::{fmt, time::Duration};

#[derive(Default)]
pub(crate) struct Report {
    scenarios: Count,
    turns: Count,
    points: Count,
    answers: Count,
    task_steps: Count,
    task_endings: Count,
    observations: Count,
    valid_replies: Count,
    elapsed: Duration,
}

impl Report {
    pub(crate) fn record_turn(
        &mut self,
        name: &str,
        turn: &Turn,
        observed: bool,
        reply: Result<Reply>,
        elapsed: Duration,
    ) -> bool {
        let matched = reply_matches(&turn.expect, &reply);
        match turn.expect {
            Expected::Point(_) => self.points.record(matched),
            Expected::Answer(_) => self.answers.record(matched),
        }
        let correct_observation = observed == turn.expect_observation;
        let passed = matched && correct_observation;
        self.observations.record(correct_observation);
        self.valid_replies.record(reply.is_ok());
        self.record_outcome(passed, elapsed);

        print_status(name, passed, elapsed);
        print_observation_mistake(observed, turn.expect_observation);
        if !matched {
            print_reply_mismatch(&turn.expect, reply);
        }
        passed
    }

    pub(crate) fn record_task(
        &mut self,
        name: &str,
        steps: &[TaskStep],
        matched: &[bool],
        outcome: &Task,
        elapsed: Duration,
    ) -> bool {
        let expected_actions = steps.len() - 1;
        let expected_ending = &steps[expected_actions].expect;
        self.record_task_steps(expected_actions, matched);
        let actions_ok = matched.len() == expected_actions && matched.iter().all(|&ok| ok);
        let ending_ok = ending_matches(expected_ending, outcome.ending);
        self.task_endings.record(ending_ok);
        let passed = actions_ok && ending_ok;
        self.record_outcome(passed, elapsed);

        print_status(name, passed, elapsed);
        print_step_mismatches(steps, matched);
        if matched.len() < expected_actions {
            println!(
                "  Expected {expected_actions} actions, received {}",
                matched.len()
            );
        }
        if !ending_ok {
            println!(
                "  Expected ending {expected_ending}, received {:?}",
                outcome.ending
            );
        }
        passed
    }

    pub(crate) fn record_scenario(&mut self, passed: bool) {
        self.scenarios.record(passed);
    }

    pub(crate) fn passed(&self) -> bool {
        self.scenarios.passed == self.scenarios.total
    }

    pub(crate) fn print_summary(&self) {
        print!("{}", self.format_summary());
    }

    pub(crate) fn format_summary(&self) -> String {
        format!(
            "\nScenarios {}   Turns {}\nPoint hits {}   Answer matches {}\nTask steps {}   Task endings {}\nCorrect observation decisions {}   Valid replies {}\nMean turn latency {} ms\n",
            self.scenarios,
            self.turns,
            self.points,
            self.answers,
            self.task_steps,
            self.task_endings,
            self.observations,
            self.valid_replies,
            (self.elapsed / self.turns.total).as_millis()
        )
    }

    fn record_outcome(&mut self, passed: bool, elapsed: Duration) {
        self.turns.record(passed);
        self.elapsed += elapsed;
    }

    fn record_task_steps(&mut self, expected_actions: usize, matched: &[bool]) {
        for index in 0..expected_actions.max(matched.len()) {
            self.task_steps
                .record(matched.get(index).copied().unwrap_or(false));
        }
    }
}

#[derive(Default)]
struct Count {
    passed: u32,
    total: u32,
}

impl Count {
    fn record(&mut self, passed: bool) {
        self.total += 1;
        self.passed += u32::from(passed);
    }
}

impl fmt::Display for Count {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.passed, self.total)
    }
}

fn reply_matches(expected: &Expected, reply: &Result<Reply>) -> bool {
    match (expected, reply) {
        (Expected::Point(target), Ok(Reply::Highlight { point, .. })) => target.contains(point),
        (Expected::Answer(expected), Ok(Reply::Answer(text) | Reply::Stuck(text))) => {
            text.trim() == expected.trim()
        }
        _ => false,
    }
}

fn print_status(name: &str, passed: bool, elapsed: Duration) {
    let status = if passed { "PASS" } else { "FAIL" };
    println!("{status} {name} ({} ms)", elapsed.as_millis());
}

fn print_observation_mistake(observed: bool, expect_observation: bool) {
    if observed && !expect_observation {
        println!("  The model requested an unnecessary image.");
    } else if !observed && expect_observation {
        println!("  The turn required an image but the model never requested one.");
    }
}

fn print_reply_mismatch(expected: &Expected, reply: Result<Reply>) {
    println!("  Expected {expected}");
    match reply {
        Ok(Reply::Answer(text) | Reply::Stuck(text)) => {
            println!("  Received answer {text:?}")
        }
        Ok(Reply::Highlight { point, .. }) => {
            println!("  Received point ({}, {})", point.x, point.y);
        }
        Err(error) => println!("  Turn failed with {:?}", format!("{error:#}")),
    }
}

fn ending_matches(expected: &Action, ending: Ending) -> bool {
    matches!(
        (expected, ending),
        (Action::Done, Ending::Done) | (Action::Stuck, Ending::Stuck)
    )
}

fn print_step_mismatches(steps: &[TaskStep], matched: &[bool]) {
    for (index, &ok) in matched.iter().enumerate() {
        if !ok {
            println!(
                "  Step {} did not match expected {}",
                index + 1,
                steps[index].expect
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scenario::Scenario;
    use lookout::{Frame, Point};

    #[test]
    fn pointing_to_delete_is_a_valid_reply_but_misses_search() {
        let search: Scenario =
            serde_json::from_str(include_str!("../../scenarios/find-search/scenario.json"))
                .unwrap();
        let reply = Reply::Highlight {
            frame: Frame {
                png: vec![],
                width: 900,
                height: 560,
            },
            point: Point { x: 811, y: 101 },
            exact: None,
            input: None,
            text: "Search".into(),
        };
        let mut report = Report::default();
        assert!(!report.record_turn(
            "find-search",
            &search.turns[0],
            true,
            Ok(reply),
            Duration::ZERO
        ));
        assert_eq!(report.points.to_string(), "0/1");
        assert_eq!(report.valid_replies.to_string(), "1/1");
    }

    #[test]
    fn observation_answer_and_validity_are_scored_independently() {
        let general: Scenario = serde_json::from_str(include_str!(
            "../../scenarios/general-question/scenario.json"
        ))
        .unwrap();
        let turn = &general.turns[0];
        let mut report = Report::default();
        for (observed, reply) in [
            (true, Ok(Reply::Answer("8".into()))),
            (false, Ok(Reply::Answer("18".into()))),
            (false, Err(anyhow::anyhow!("Invalid reply"))),
        ] {
            assert!(!report.record_turn("general-question", turn, observed, reply, Duration::ZERO));
        }
        assert_eq!(report.answers.to_string(), "1/3");
        assert_eq!(report.observations.to_string(), "2/3");
        assert_eq!(report.valid_replies.to_string(), "2/3");
        assert_eq!(report.turns.to_string(), "0/3");
    }
}
