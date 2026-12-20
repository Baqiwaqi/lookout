use serde_json::Value;
use std::{path::Path, process::Command};

struct PackageRules {
    directory: &'static str,
    dependencies: &'static [&'static str],
    build_dependencies: &'static [&'static str],
    dev_dependencies: &'static [&'static str],
}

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
                "build" => rules.build_dependencies,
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
