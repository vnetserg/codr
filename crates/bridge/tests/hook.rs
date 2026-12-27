use std::process::{Command, Stdio};

#[test]
fn unbound_interview_requests_are_silent_without_a_server() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_bridge"))
        .arg("hook")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let event = serde_json::json!({
        "hook_event_name": "UserPromptSubmit",
        "session_id": "other",
        "turn_id": "t",
        "prompt": "$mock-interview Start mock interview\nGive me a 30-minute interview."
    });
    serde_json::to_writer(child.stdin.take().unwrap(), &event).unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    assert!(out.stdout.is_empty());
}
