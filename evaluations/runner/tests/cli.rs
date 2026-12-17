use std::process::Command;

#[test]
fn configuring_a_model_does_not_opt_in_to_live_evaluation() {
    let result = Command::new(env!("CARGO_BIN_EXE_lookout-eval"))
        .env("LOOKOUT_MODEL", "fixture")
        .env("LOOKOUT_BASE_URL", "invalid URL")
        .env_remove("LOOKOUT_API_KEY")
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
    assert!(
        String::from_utf8(result.stdout)
            .unwrap()
            .contains("offline")
    );
}
