mod report;
mod scenario;

use anyhow::{Context, Result};
use clap::Parser;
use lookout::{Model, Proposal, Screen, Session, StepOutcome, TurnEvent};
use lookout_inference::Chat;
use lookout_observation::Source;
use report::Report;
use scenario::{Scenario, TaskStep, load_scenarios};
use std::{process::ExitCode, time::Instant};

#[derive(Parser)]
#[command(about = "Validate Lookout scenarios offline or evaluate a model with --live")]
struct Args {
    #[arg(
        long,
        help = "Send scenario questions and requested fixture images to the configured model"
    )]
    live: bool,
    #[arg(long, env = "LOOKOUT_MODEL", required_if_eq("live", "true"))]
    model: Option<String>,
    #[arg(
        long,
        env = "LOOKOUT_BASE_URL",
        default_value = "http://127.0.0.1:11434/v1"
    )]
    base_url: String,
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<ExitCode> {
    let args = Args::parse();
    let scenarios = load_scenarios().await?;
    if !args.live {
        let turns: usize = scenarios.iter().map(|s| s.turns.len()).sum();
        let tasks = scenarios.iter().filter(|s| s.task.is_some()).count();
        let task_word = if tasks == 1 { "task" } else { "tasks" };
        println!(
            "Validated {} scenarios ({turns} turns, {tasks} {task_word}) offline. Use --live to evaluate a model.",
            scenarios.len()
        );
        return Ok(ExitCode::SUCCESS);
    }

    let model = Chat::new(
        &args.base_url,
        args.model.context("Set LOOKOUT_MODEL or pass --model")?,
        std::env::var("LOOKOUT_API_KEY").ok(),
    )?;
    let report = evaluate(&model, &scenarios).await;
    report.print_summary();
    Ok(if report.passed() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

struct Frames<'a> {
    steps: &'a [TaskStep],
    index: usize,
    source: Source,
    matched: Vec<bool>,
}

impl<'a> Frames<'a> {
    fn new(steps: &'a [TaskStep]) -> Self {
        Self {
            steps,
            index: 0,
            source: Source::File(steps[0].image.clone()),
            matched: Vec::new(),
        }
    }
}

impl Screen for Frames<'_> {
    type Source = Source;

    fn source(&self) -> Option<&Self::Source> {
        Some(&self.source)
    }

    async fn act(&mut self, proposal: Proposal) -> StepOutcome {
        let ok = self
            .steps
            .get(self.index)
            .is_some_and(|step| step.expect.matches(&proposal));
        self.matched.push(ok);
        if ok {
            StepOutcome::Executed
        } else {
            StepOutcome::Declined
        }
    }

    async fn refresh(&mut self) -> bool {
        let next = self.index + 1;
        let Some(step) = self.steps.get(next) else {
            return false;
        };
        self.index = next;
        self.source = Source::File(step.image.clone());
        true
    }
}

async fn evaluate(model: &impl Model, scenarios: &[Scenario]) -> Report {
    let mut report = Report::default();
    for scenario in scenarios {
        let mut session = Session::default();
        let passed = if let Some(task) = &scenario.task {
            let mut frames = Frames::new(&task.steps);
            let start = Instant::now();
            let outcome = session
                .run_task(
                    model,
                    &mut frames,
                    &task.question,
                    std::future::pending(),
                    |_| {},
                )
                .await;
            let elapsed = start.elapsed();
            report.record_task(
                &scenario.name,
                &task.steps,
                &frames.matched,
                &outcome,
                elapsed,
            )
        } else {
            let mut passed = true;
            for (index, turn) in scenario.turns.iter().enumerate() {
                let source = Source::File(turn.image.clone());
                let mut observed = false;
                let start = Instant::now();
                let reply = session
                    .ask(model, Some(&source), &turn.question, |event| {
                        observed |= event == TurnEvent::Capturing;
                    })
                    .await;
                let elapsed = start.elapsed();
                let name = format!("{} #{}", scenario.name, index + 1);
                passed &= report.record_turn(&name, turn, observed, reply, elapsed);
            }
            passed
        };
        report.record_scenario(passed);
    }
    report
}

#[cfg(test)]
mod tests;
