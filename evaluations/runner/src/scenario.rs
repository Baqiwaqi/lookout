use anyhow::{Context, Result, ensure};
use lookout::{Capture, Point};
use lookout_observation::Source;
use serde::Deserialize;
use std::{
    fmt, fs,
    path::{Path, PathBuf},
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scenario {
    #[serde(skip)]
    pub name: String,
    pub turns: Vec<Turn>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Turn {
    pub question: String,
    pub image: PathBuf,
    pub expect_observation: bool,
    pub expect: Expected,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Expected {
    Point(Target),
    Answer(String),
}

impl fmt::Display for Expected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Answer(text) => write!(f, "answer {text:?}"),
            Self::Point(target) => write!(
                f,
                "a point inside the {} × {} target starting at ({}, {})",
                target.width, target.height, target.x, target.y
            ),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Target {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

impl Target {
    fn fits(&self, width: u32, height: u32) -> bool {
        self.width > 0
            && self.height > 0
            && self.x.checked_add(self.width).is_some_and(|x| x <= width)
            && self.y.checked_add(self.height).is_some_and(|y| y <= height)
    }

    pub fn contains(&self, point: &Point) -> bool {
        (self.x..self.x + self.width).contains(&point.x)
            && (self.y..self.y + self.height).contains(&point.y)
    }
}

pub async fn load_scenarios() -> Result<Vec<Scenario>> {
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
    ensure!(!scenario.turns.is_empty(), "Expected at least one turn");
    for (index, turn) in scenario.turns.iter_mut().enumerate() {
        turn.prepare(&directory)
            .await
            .with_context(|| format!("Turn {} ({})", index + 1, turn.image.display()))?;
    }
    Ok(scenario)
}

impl Turn {
    async fn prepare(&mut self, directory: &Path) -> Result<()> {
        ensure!(!self.question.trim().is_empty(), "Empty question");
        ensure!(
            self.image.file_name() == Some(self.image.as_os_str())
                && self.image.extension().is_some_and(|ext| ext == "png"),
            "Expected a PNG filename in the scenario directory"
        );
        self.image = directory.join(&self.image);
        ensure!(
            self.image.symlink_metadata()?.is_file(),
            "Expected a regular PNG file"
        );
        let frame = Source::File(self.image.clone()).capture().await?;
        match &self.expect {
            Expected::Answer(answer) => ensure!(!answer.trim().is_empty(), "Empty expected answer"),
            Expected::Point(target) => {
                ensure!(self.expect_observation, "Pointing requires an observation");
                ensure!(
                    target.fits(frame.width, frame.height),
                    "Target must fit inside the {} × {} image",
                    frame.width,
                    frame.height
                );
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_includes_its_top_and_left_edges_and_excludes_bottom_and_right() {
        let target = Target {
            x: 2,
            y: 4,
            width: 5,
            height: 6,
        };
        assert!(target.fits(7, 10));
        assert!(target.contains(&Point { x: 2, y: 4 }));
        assert!(target.contains(&Point { x: 6, y: 9 }));
        assert!(!target.contains(&Point { x: 7, y: 4 }));
        assert!(!target.contains(&Point { x: 2, y: 10 }));
        assert!(!target.contains(&Point { x: 1, y: 4 }));
        assert!(!target.contains(&Point { x: 2, y: 3 }));
        assert!(!target.fits(6, 10));
        assert!(!target.fits(7, 9));
        let overflow = Target {
            x: u32::MAX,
            ..target
        };
        let empty = Target {
            height: 0,
            ..target
        };
        assert!(!overflow.fits(7, 10));
        assert!(!empty.fits(7, 10));
    }
}
