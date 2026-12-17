use serde_json::Value;
use std::{path::Path, process::Command};

struct PackageRules {
    directory: &'static str,
    dependencies: &'static [&'static str],
    dev_dependencies: &'static [&'static str],
}

// Local dependencies are identified by directory, external ones by Cargo package name.
const PACKAGES: &[PackageRules] = &[
    PackageRules {
        directory: "crates/assistant",
        dependencies: &["anyhow"],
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
        ],
        dev_dependencies: &[],
    },
    PackageRules {
        directory: "crates/observation",
        dependencies: &["crates/assistant", "anyhow", "image", "tempfile", "tokio"],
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
        dev_dependencies: &["image", "serde_json", "tempfile"],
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
        dev_dependencies: &[],
    },
    PackageRules {
        directory: "tools/architecture",
        dependencies: &[],
        dev_dependencies: &["serde_json"],
    },
];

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

#[test]
fn workspace_dependencies_follow_directory_rules() {
    let metadata = workspace_metadata();
    let root = Path::new(metadata["workspace_root"].as_str().unwrap());
    let packages = metadata["packages"].as_array().unwrap();

    let desktop = root.join("apps/desktop/src-tauri/Cargo.toml");
    if desktop.exists() {
        assert!(
            packages
                .iter()
                .any(|p| Path::new(p["manifest_path"].as_str().unwrap()) == desktop),
            "Register the desktop host in the root Cargo workspace"
        );
    }

    for package in packages {
        let manifest = Path::new(package["manifest_path"].as_str().unwrap());
        let directory = manifest.parent().unwrap();
        let rules = PACKAGES
            .iter()
            .find(|p| root.join(p.directory) == directory)
            .unwrap_or_else(|| panic!("Missing dependency rules for {}", directory.display()));

        let package_root = directory.canonicalize().unwrap();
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

        for dependency in package["dependencies"].as_array().unwrap() {
            let kind = dependency["kind"].as_str().unwrap_or("normal");
            let allowed = match kind {
                "normal" => rules.dependencies,
                "dev" => rules.dev_dependencies,
                _ => &[],
            };
            let name = dependency["name"].as_str().unwrap();
            let permitted = match dependency["path"].as_str() {
                Some(path) => allowed
                    .iter()
                    .any(|entry| root.join(entry) == Path::new(path)),
                None => allowed.contains(&name),
            };
            assert!(
                permitted,
                "{} cannot take a {kind} dependency on {name}",
                rules.directory
            );
        }
    }
    assert_eq!(packages.len(), PACKAGES.len(), "Missing workspace member");
}
