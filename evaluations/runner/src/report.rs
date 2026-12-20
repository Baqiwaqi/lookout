use crate::scenario::{Expected, Turn};
use anyhow::Result;
use lookout::Reply;
use std::{fmt, time::Duration};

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

#[derive(Default)]
pub struct Report {
    scenarios: Count,
    turns: Count,
    points: Count,
    answers: Count,
    observations: Count,
    valid_replies: Count,
    elapsed: Duration,
}

impl Report {
    pub fn record_turn(
        &mut self,
        name: &str,
        turn: &Turn,
        observed: bool,
        reply: Result<Reply>,
        elapsed: Duration,
    ) -> bool {
        let matched = match (&turn.expect, &reply) {
            (Expected::Point(target), Ok(Reply::Highlight { point, .. })) => target.contains(point),
            (Expected::Answer(expected), Ok(Reply::Answer(text) | Reply::Stuck(text))) => {
                text.trim() == expected.trim()
            }
            _ => false,
        };
        match turn.expect {
            Expected::Point(_) => self.points.record(matched),
            Expected::Answer(_) => self.answers.record(matched),
        }
        let correct_observation = observed == turn.expect_observation;
        let passed = matched && correct_observation;
        self.observations.record(correct_observation);
        self.valid_replies.record(reply.is_ok());
        self.turns.record(passed);
        self.elapsed += elapsed;

        let status = if passed { "PASS" } else { "FAIL" };
        println!("{status} {name} ({} ms)", elapsed.as_millis());
        if observed && !turn.expect_observation {
            println!("  The model requested an unnecessary image.");
        } else if !observed && turn.expect_observation {
            println!("  The turn required an image but the model never requested one.");
        }
        if !matched {
            println!("  Expected {}", turn.expect);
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
        passed
    }

    pub fn record_scenario(&mut self, passed: bool) {
        self.scenarios.record(passed);
    }

    pub fn passed(&self) -> bool {
        self.scenarios.passed == self.scenarios.total
    }

    pub fn print_summary(&self) {
        println!("\nScenarios {}   Turns {}", self.scenarios, self.turns);
        println!(
            "Point hits {}   Answer matches {}",
            self.points, self.answers
        );
        println!(
            "Correct observation decisions {}   Valid replies {}",
            self.observations, self.valid_replies
        );
        println!(
            "Mean turn latency {} ms",
            (self.elapsed / self.turns.total).as_millis()
        );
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
