//! Integration test for cycle-rotation backend selection.

use anyhow::Result;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::Command;
use tempfile::TempDir;

fn ralph_bin() -> &'static str {
    env!("CARGO_BIN_EXE_ralph")
}

fn write_executable(path: &std::path::Path, contents: &str) -> Result<()> {
    fs::write(path, contents)?;
    let mut perms = fs::metadata(path)?.permissions();
    perms.set_mode(0o755);
    fs::set_permissions(path, perms)?;
    Ok(())
}

#[test]
fn test_cycle_rotation_backend_selection() -> Result<()> {
    let temp_dir = TempDir::new()?;
    let temp_path = temp_dir.path();

    let bin_dir = temp_path.join("bin");
    fs::create_dir_all(&bin_dir)?;

    let log_path = temp_path.join("backend.log");

    let claude_script = format!(
        r#"#!/bin/sh
set -eu
log_file="{}"
events_file=$(cat .ralph/current-events)
printf "claude\n" >> "$log_file"
printf '{{"topic":"work.review.requested","payload":null,"ts":"2024-01-01T00:00:00Z"}}\n' >> "$events_file"
"#,
        log_path.display()
    );

    let codex_script = format!(
        r#"#!/bin/sh
set -eu
log_file="{}"
events_file=$(cat .ralph/current-events)
printf "codex\n" >> "$log_file"
printf '{{"topic":"LOOP_COMPLETE","payload":null,"ts":"2024-01-01T00:00:01Z"}}\n' >> "$events_file"
"#,
        log_path.display()
    );

    write_executable(&bin_dir.join("claude"), &claude_script)?;
    write_executable(&bin_dir.join("codex"), &codex_script)?;

    let config = r#"
event_loop:
  starting_event: "spec.start"
  completion_promise: "LOOP_COMPLETE"
  prompt: "Test prompt"
  max_iterations: 4
  max_runtime_seconds: 5

cli:
  backend: "codex"

rotation:
  mode: "cycle"
  cycle_events: ["review.approved"]
  groups:
    spec_flow:
      hats: ["spec_writer", "work_finished_reviewer"]
      cycles:
        - spec_writer: "claude"
          work_finished_reviewer: "codex"

hats:
  spec_writer:
    name: "Spec Writer"
    description: "Plans work"
    triggers: ["spec.start"]
    publishes: ["work.review.requested"]
    instructions: "Emit work.review.requested"

  work_finished_reviewer:
    name: "Work Finished Reviewer"
    description: "Final check"
    triggers: ["work.review.requested"]
    publishes: ["LOOP_COMPLETE"]
    instructions: "Emit LOOP_COMPLETE"

core:
  scratchpad: ".ralph/agent/scratchpad.md"
"#;

    fs::write(temp_path.join("ralph.yml"), config)?;

    let path_env = format!("{}:{}", bin_dir.display(), std::env::var("PATH")?);

    let output = Command::new(ralph_bin())
        .arg("run")
        .arg("--config")
        .arg(temp_path.join("ralph.yml"))
        .current_dir(temp_path)
        .env("PATH", path_env)
        .output()?;

    assert!(
        output.status.success(),
        "ralph run failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let log_contents = fs::read_to_string(&log_path)?;
    let entries: Vec<&str> = log_contents.lines().collect();

    assert_eq!(entries, vec!["claude", "claude", "codex"]);

    Ok(())
}
