use anyhow::{Context, Result, ensure};
use lookout::{Capture, Frame, Input, Point, Proposal, plain_line};
use lookout_observation::Source;
use serde::Deserialize;
use std::{
    fmt, fs,
    path::{Path, PathBuf},
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Scenario {
    #[serde(skip)]
    pub name: String,
    #[serde(default)]
    pub turns: Vec<Turn>,
    #[serde(default)]
    pub task: Option<Task>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Task {
    pub question: String,
    pub steps: Vec<TaskStep>,
}

impl Task {
    async fn prepare(&mut self, directory: &Path) -> Result<()> {
        ensure!(!self.question.trim().is_empty(), "Empty question");
        ensure!(!self.steps.is_empty(), "Expected at least one step");
        let last = self.steps.len() - 1;
        for (index, step) in self.steps.iter_mut().enumerate() {
            step.prepare(directory, &self.question, index == last)
                .await
                .with_context(|| format!("Step {} ({})", index + 1, step.image.display()))?;
        }
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct TaskStep {
    pub image: PathBuf,
    pub expect: Action,
}

impl TaskStep {
    async fn prepare(&mut self, directory: &Path, question: &str, last: bool) -> Result<()> {
        let terminal = matches!(self.expect, Action::Done | Action::Stuck);
        ensure!(terminal == last, "Only the last step may be done or stuck");
        let frame = prepare_image(&mut self.image, directory).await?;
        match &self.expect {
            Action::Click(target) | Action::Enter(target) => target.ensure_fits(&frame)?,
            Action::Type { target, text } => {
                target.ensure_fits(&frame)?;
                ensure!(plain_line(text), "Typed text must be a plain line");
                ensure!(
                    question.contains(text.as_str()),
                    "Typed text must appear in the question"
                );
            }
            Action::Open(application) => ensure!(
                plain_line(application) && question.contains(application.as_str()),
                "The application must be one line from the question"
            ),
            Action::Done | Action::Stuck => {}
        }
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Action {
    Click(Target),
    Type { target: Target, text: String },
    Enter(Target),
    Open(String),
    Done,
    Stuck,
}

impl Action {
    pub(crate) fn matches(&self, proposal: &Proposal) -> bool {
        match (self, &proposal.input) {
            (Self::Click(target), Input::Click) | (Self::Enter(target), Input::Enter) => {
                target.contains(&proposal.point)
            }
            (Self::Type { target, text }, Input::Type(actual)) => {
                target.contains(&proposal.point) && actual == text
            }
            _ => false,
        }
    }

    pub(crate) fn opens(&self, application: &str) -> bool {
        matches!(self, Self::Open(expected) if expected.eq_ignore_ascii_case(application))
    }
}

impl fmt::Display for Action {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Click(target) => write!(f, "click in {target}"),
            Self::Type { target, text } => write!(f, "type {text:?} in {target}"),
            Self::Enter(target) => write!(f, "enter in {target}"),
            Self::Open(application) => write!(f, "open {application:?}"),
            Self::Done => write!(f, "done"),
            Self::Stuck => write!(f, "stuck"),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Turn {
    pub question: String,
    pub image: PathBuf,
    pub expect_observation: bool,
    pub expect: Expected,
}

impl Turn {
    async fn prepare(&mut self, directory: &Path) -> Result<()> {
        ensure!(!self.question.trim().is_empty(), "Empty question");
        let frame = prepare_image(&mut self.image, directory).await?;
        match &self.expect {
            Expected::Answer(answer) => ensure!(!answer.trim().is_empty(), "Empty expected answer"),
            Expected::Point(target) => {
                ensure!(self.expect_observation, "Pointing requires an observation");
                target.ensure_fits(&frame)?;
            }
        }
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Expected {
    Point(Target),
    Answer(String),
}

impl fmt::Display for Expected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Answer(text) => write!(f, "answer {text:?}"),
            Self::Point(target) => write!(f, "a point inside {target}"),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Target {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

impl Target {
    pub(crate) fn contains(&self, point: &Point) -> bool {
        (self.x..self.x + self.width).contains(&point.x)
            && (self.y..self.y + self.height).contains(&point.y)
    }

    fn ensure_fits(&self, frame: &Frame) -> Result<()> {
        ensure!(
            self.fits(frame.width, frame.height),
            "Target must fit inside the {} × {} image",
            frame.width,
            frame.height
        );
        Ok(())
    }

    fn fits(&self, width: u32, height: u32) -> bool {
        self.width > 0
            && self.height > 0
            && self.x.checked_add(self.width).is_some_and(|x| x <= width)
            && self.y.checked_add(self.height).is_some_and(|y| y <= height)
    }
}

impl fmt::Display for Target {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "the {} × {} target starting at ({}, {})",
            self.width, self.height, self.x, self.y
        )
    }
}

pub(crate) async fn load_scenarios() -> Result<Vec<Scenario>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scenarios");
    let mut scenarios = Vec::new();
    for entry in fs::read_dir(&root)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            let directory = entry.path();
            let scenario = load_scenario(&entry)
                .await
                .with_context(|| directory.display().to_string())?;
            scenarios.push(scenario);
        }
    }
    ensure!(!scenarios.is_empty(), "No scenarios in {}", root.display());
    scenarios.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(scenarios)
}

async fn load_scenario(entry: &fs::DirEntry) -> Result<Scenario> {
    let directory = entry.path();
    let file = directory.join("scenario.json");
    ensure!(
        file.symlink_metadata()?.is_file(),
        "Expected a regular scenario.json"
    );
    let mut scenario: Scenario = serde_json::from_slice(&fs::read(file)?)?;
    scenario.name = entry.file_name().to_string_lossy().into_owned();
    ensure!(
        scenario.turns.is_empty() != scenario.task.is_none(),
        "Expected either turns or task"
    );
    for (index, turn) in scenario.turns.iter_mut().enumerate() {
        turn.prepare(&directory)
            .await
            .with_context(|| format!("Turn {} ({})", index + 1, turn.image.display()))?;
    }
    if let Some(task) = &mut scenario.task {
        task.prepare(&directory).await?;
    }
    Ok(scenario)
}

async fn prepare_image(image: &mut PathBuf, directory: &Path) -> Result<Frame> {
    ensure!(
        image.file_name() == Some(image.as_os_str())
            && image.extension().is_some_and(|ext| ext == "png"),
        "Expected a PNG filename in the scenario directory"
    );
    *image = directory.join(&*image);
    ensure!(
        image.symlink_metadata()?.is_file(),
        "Expected a regular PNG file"
    );
    Source::File(image.clone()).capture().await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target() -> Target {
        Target {
            x: 2,
            y: 4,
            width: 5,
            height: 6,
        }
    }

    #[test]
    fn target_includes_its_top_and_left_edges_and_excludes_bottom_and_right() {
        let target = target();
        assert!(target.contains(&Point { x: 2, y: 4 }));
        assert!(target.contains(&Point { x: 6, y: 9 }));
        assert!(!target.contains(&Point { x: 7, y: 4 }));
        assert!(!target.contains(&Point { x: 2, y: 10 }));
        assert!(!target.contains(&Point { x: 1, y: 4 }));
        assert!(!target.contains(&Point { x: 2, y: 3 }));
    }

    #[test]
    fn target_fits_only_an_image_that_holds_all_of_it() {
        let target = target();
        assert!(target.fits(7, 10));
        assert!(!target.fits(6, 10));
        assert!(!target.fits(7, 9));
    }

    #[test]
    fn overflowing_and_empty_targets_never_fit() {
        let overflow = Target {
            x: u32::MAX,
            ..target()
        };
        let empty = Target {
            height: 0,
            ..target()
        };
        assert!(!overflow.fits(7, 10));
        assert!(!empty.fits(7, 10));
    }

    #[test]
    fn an_open_step_matches_only_the_expected_application() {
        let open = Action::Open("Cabinet".into());
        assert!(open.opens("Cabinet"));
        assert!(open.opens("cabinet"));
        assert!(!open.opens("Cabinet Pro"));
        assert!(!Action::Click(target()).opens("Cabinet"));
    }
}
