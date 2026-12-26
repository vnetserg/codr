use std::{
    io::Write,
    process::{Command, Stdio},
};
#[test]
fn normal_chats_never_require_a_server() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_bridge"))
        .arg("hook")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(br#"{"hook_event_name":"UserPromptSubmit","session_id":"other","turn_id":"t","prompt":"Document this: Start mock interview"}"#).unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    assert!(out.stdout.is_empty());
}
