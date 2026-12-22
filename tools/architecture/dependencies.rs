use serde_json::Value;
use std::{
    path::{Path, PathBuf},
    process::Command,
};

const PACKAGES: &[PackageRules] = &[
    PackageRules {
        directory: "crates/assistant",
        dependencies: &["anyhow"],
        build_dependencies: &[],
        dev_dependencies: &["tokio"],
    },
    PackageRules {
        directory: "crates/inference",
        dependencies: &[
            "crates/assistant",
            "anyhow",
            "base64",
            "reqwest",
            "serde",
            "serde_json",
            "tempfile",
            "tokio",
        ],
        build_dependencies: &[],
        dev_dependencies: &["tokio"],
    },
    PackageRules {
        directory: "crates/observation",
        dependencies: &[
            "crates/assistant",
            "anyhow",
            "base64",
            "image",
            "tempfile",
            "tokio",
            "x11rb",
        ],
        build_dependencies: &[],
        dev_dependencies: &[],
    },
    PackageRules {
        directory: "apps/cli",
        dependencies: &[
            "crates/assistant",
            "crates/inference",
            "crates/observation",
            "anyhow",
            "clap",
            "tokio",
        ],
        build_dependencies: &[],
        dev_dependencies: &["image", "rustix", "serde_json", "tempfile"],
    },
    PackageRules {
        directory: "apps/desktop/src-tauri",
        dependencies: &[
            "crates/assistant",
            "crates/inference",
            "crates/observation",
            "gtk",
            "reqwest",
            "serde",
            "serde_json",
            "sha2",
            "tauri",
            "tempfile",
            "tokio",
            "transcribe-cpp",
            "x11rb",
        ],
        build_dependencies: &["tauri-build"],
        dev_dependencies: &["anyhow", "ts-rs"],
    },
    PackageRules {
        directory: "evaluations/runner",
        dependencies: &[
            "crates/assistant",
            "crates/inference",
            "crates/observation",
            "anyhow",
            "clap",
            "serde",
            "serde_json",
            "tokio",
        ],
        build_dependencies: &[],
        dev_dependencies: &[],
    },
    PackageRules {
        directory: "tools/architecture",
        dependencies: &[],
        build_dependencies: &[],
        dev_dependencies: &["ra-ap-rustc_lexer", "serde_json"],
    },
];

struct PackageRules {
    directory: &'static str,
    dependencies: &'static [&'static str],
    build_dependencies: &'static [&'static str],
    dev_dependencies: &'static [&'static str],
}

impl PackageRules {
    fn allowed(&self, kind: &str) -> &'static [&'static str] {
        match kind {
            "normal" => self.dependencies,
            "build" => self.build_dependencies,
            "dev" => self.dev_dependencies,
            _ => &[],
        }
    }
}

struct Workspace {
    root: PathBuf,
    packages: Vec<Value>,
}

impl Workspace {
    fn load() -> Self {
        let metadata = workspace_metadata();
        Self {
            root: PathBuf::from(metadata["workspace_root"].as_str().unwrap()),
            packages: metadata["packages"].as_array().unwrap().clone(),
        }
    }

    fn rules_for(&self, package: &Value) -> &'static PackageRules {
        let directory = package_directory(package);
        PACKAGES
            .iter()
            .find(|p| self.root.join(p.directory) == directory)
            .unwrap_or_else(|| panic!("Missing dependency rules for {}", directory.display()))
    }

    fn permits(&self, allowed: &[&str], dependency: &Value) -> bool {
        let name = dependency["name"].as_str().unwrap();
        match dependency["path"].as_str() {
            Some(path) => allowed
                .iter()
                .any(|entry| self.root.join(entry) == Path::new(path)),
            None => allowed.contains(&name),
        }
    }
}

fn workspace_metadata() -> Value {
    let output = Command::new(env!("CARGO"))
        .args([
            "metadata",
            "--offline",
            "--locked",
            "--format-version=1",
            "--no-deps",
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

fn package_directory(package: &Value) -> &Path {
    Path::new(package["manifest_path"].as_str().unwrap())
        .parent()
        .unwrap()
}

#[test]
fn every_workspace_member_has_dependency_rules() {
    let workspace = Workspace::load();
    for package in &workspace.packages {
        workspace.rules_for(package);
    }
    assert_eq!(
        workspace.packages.len(),
        PACKAGES.len(),
        "Missing workspace member"
    );
}

#[test]
fn cargo_targets_stay_inside_their_package() {
    let workspace = Workspace::load();
    for package in &workspace.packages {
        let rules = workspace.rules_for(package);
        let package_root = package_directory(package).canonicalize().unwrap();
        for target in package["targets"].as_array().unwrap() {
            let source = Path::new(target["src_path"].as_str().unwrap())
                .canonicalize()
                .expect("Cargo target must exist");
            assert!(
                source.starts_with(&package_root),
                "Keep {} targets inside their package, found {}",
                rules.directory,
                source.display()
            );
        }
    }
}

#[test]
fn workspace_dependencies_follow_directory_rules() {
    let workspace = Workspace::load();
    for package in &workspace.packages {
        let rules = workspace.rules_for(package);
        for dependency in package["dependencies"].as_array().unwrap() {
            let kind = dependency["kind"].as_str().unwrap_or("normal");
            let name = dependency["name"].as_str().unwrap();
            assert!(
                workspace.permits(rules.allowed(kind), dependency),
                "{} cannot take a {kind} dependency on {name}",
                rules.directory
            );
        }
    }
}
