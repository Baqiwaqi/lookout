mod report;
mod scenario;

use anyhow::{Context, Result};
use clap::Parser;
use lookout::{Model, Session, TurnEvent};
use lookout_inference::Chat;
use lookout_observation::Source;
use report::Report;
use scenario::{Scenario, load_scenarios};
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
        println!(
            "Validated {} scenarios ({turns} turns) offline. Use --live to evaluate a model.",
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

async fn evaluate(model: &impl Model, scenarios: &[Scenario]) -> Report {
    let mut report = Report::default();
    for scenario in scenarios {
        let mut session = Session::default();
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
        report.record_scenario(passed);
    }
    report
}

#[cfg(test)]
mod tests;
