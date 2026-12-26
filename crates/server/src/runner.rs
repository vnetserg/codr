//! One explicit Rust playground action from the active editor.
use anyhow::{Context, Result, bail};
use protocol::{RunReport, RunState, RustAction};
use std::{path::Path, process::Stdio, time::Duration};
use tokio::{io::AsyncReadExt, process::Command, sync::watch, time::Instant};

const OUTPUT_LIMIT: usize = 128 * 1024;
const COMPILE_TIME: Duration = Duration::from_secs(30);
const RUN_TIME: Duration = Duration::from_secs(10);

pub type Session = watch::Receiver<RunReport>;

pub fn start(action: RustAction, source: String) -> Session {
    let mut report = RunReport::default();
    if action == RustAction::Format {
        report.state = RunState::Formatting;
    }
    let (tx, rx) = watch::channel(report);
    tokio::spawn(async move {
        // Stop, a closed tab and a failed WebSocket all drop the sole receiver.
        tokio::select! {
            biased;
            _ = tx.closed() => (),
            result = execute(&tx, action, source) => {
                tx.send_modify(|report| report.state = match result {
                    Ok(()) => RunState::Success,
                    Err(e) => RunState::Failed(format!("{e:#}")),
                });
            }
        }
    });
    rx
}

async fn execute(tx: &watch::Sender<RunReport>, action: RustAction, source: String) -> Result<()> {
    let dir = tempfile::Builder::new().prefix("codr-").tempdir()?;
    tokio::fs::write(dir.path().join("main.rs"), source).await?;
    if action == RustAction::Format {
        // Stdin restricts rustfmt to the editor buffer, even with mod declarations.
        let mut rustfmt = Command::new("rustfmt");
        rustfmt.args(["--edition=2024", "--color=never", "--emit=stdout"]);
        return stage(tx, rustfmt, dir.path(), RUN_TIME).await;
    }
    let program = dir
        .path()
        .join(format!("playground{}", std::env::consts::EXE_SUFFIX));
    let mut rustc = Command::new("rustc");
    rustc.args([
        "--edition=2024",
        "--color=never",
        "--crate-name=playground",
        "main.rs",
    ]);
    if action == RustAction::Compile {
        rustc.arg("--crate-type=lib");
    } else {
        rustc.arg("-o").arg(&program);
        if action == RustAction::Test {
            rustc.arg("--test");
        }
    }
    stage(tx, rustc, dir.path(), COMPILE_TIME).await?;
    if action != RustAction::Compile {
        tx.send_modify(|r| r.state = RunState::Running);
        stage(tx, Command::new(program), dir.path(), RUN_TIME).await?;
    }
    Ok(())
}

// The linker and any ordinary child processes should stop with their parent.
#[cfg(unix)]
struct ProcessGroup(rustix::process::Pid);

#[cfg(unix)]
impl Drop for ProcessGroup {
    fn drop(&mut self) {
        use rustix::process::{Signal, kill_process_group};
        let _ = kill_process_group(self.0, Signal::KILL);
    }
}

async fn stage(
    tx: &watch::Sender<RunReport>,
    mut command: Command,
    dir: &Path,
    limit: Duration,
) -> Result<()> {
    let phase = tx.borrow().state.clone();
    let formatting = phase == RunState::Formatting;
    let compiling = phase == RunState::Compiling;
    let stdin = if formatting {
        Stdio::from(std::fs::File::open(dir.join("main.rs"))?)
    } else {
        Stdio::null()
    };
    #[cfg(unix)]
    command.process_group(0);
    let mut child = command
        .current_dir(dir)
        .stdin(stdin)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .context(if formatting {
            "Could not start rustfmt. Install it with rustup component add rustfmt"
        } else if compiling {
            "Could not start rustc"
        } else {
            "Could not start program"
        })?;
    #[cfg(unix)]
    let _group = ProcessGroup(rustix::process::Pid::from_raw(child.id().unwrap() as i32).unwrap());

    let mut out = child.stdout.take().unwrap();
    let mut err = child.stderr.take().unwrap();
    let (mut stdout, mut stderr) = (Vec::with_capacity(8192), Vec::with_capacity(8192));
    let (mut out_done, mut err_done) = (false, false);
    let mut status = None;
    let deadline = Instant::now() + limit;
    let mut next = Instant::now();
    let mut sent = 0;
    loop {
        // Publish bounded snapshots, not one WebSocket message per print.
        // Decode the complete buffers so a split UTF-8 character is preserved.
        let len = stdout.len() + stderr.len();
        let done = out_done && err_done && status.is_some();
        let now = Instant::now();
        let pending = !formatting && sent != len;
        let mut wake = deadline;
        if pending && (done || len > OUTPUT_LIMIT || now >= next || now >= deadline) {
            stdout.truncate(OUTPUT_LIMIT);
            stderr.truncate(OUTPUT_LIMIT - stdout.len());
            tx.send_modify(|r| {
                let out = String::from_utf8_lossy(&stdout);
                let err = String::from_utf8_lossy(&stderr);
                if compiling {
                    r.compiler = format!("{out}{err}");
                } else {
                    r.stdout = out.into_owned();
                    r.stderr = err.into_owned();
                }
            });
            sent = len;
            next = now + Duration::from_millis(80);
        } else if pending {
            wake = next.min(deadline);
        }
        if len > OUTPUT_LIMIT {
            bail!("Output exceeded 128 KiB");
        }
        if done {
            break;
        }
        if now >= deadline {
            bail!("Timed out after {} s", limit.as_secs());
        }
        tokio::select! {
            n = out.read_buf(&mut stdout), if !out_done => out_done = n? == 0,
            n = err.read_buf(&mut stderr), if !err_done => err_done = n? == 0,
            exit = child.wait(), if status.is_none() => status = Some(exit?),
            _ = tokio::time::sleep_until(wake) => (),
        }
    }
    let status = status.unwrap();
    // Never stream a partial replacement into the editor.
    if formatting {
        if !status.success() {
            tx.send_modify(|r| {
                r.compiler = String::from_utf8_lossy(&stderr).replace("<stdin>:", "main.rs:")
            });
            bail!("Format error");
        }
        let formatted = String::from_utf8(stdout)?;
        tx.send_modify(|r| r.stdout = formatted);
        return Ok(());
    }
    if !status.success() {
        if compiling {
            bail!("Compile error");
        } else if let Some(code) = status.code() {
            bail!("Exited with code {code}");
        }
        bail!("Program terminated ({status})");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn run(code: &str) -> RunReport {
        let mut rx = start(RustAction::Run, code.into());
        rx.wait_for(|r| !r.state.busy()).await.unwrap().clone()
    }

    #[tokio::test]
    async fn format_only_reads_the_buffer_and_never_returns_partial_edits() {
        let mut rx = start(
            RustAction::Format,
            "mod other;async fn f(){let x=1;}".into(),
        );
        let formatted = rx.wait_for(|r| !r.state.busy()).await.unwrap();
        assert_eq!(formatted.state, RunState::Success);
        assert_eq!(
            formatted.stdout,
            "mod other;\nasync fn f() {\n    let x = 1;\n}\n"
        );

        let mut rx = start(RustAction::Format, "fn broken() {".into());
        let error = rx.wait_for(|r| !r.state.busy()).await.unwrap();
        assert_eq!(error.state, RunState::Failed("Format error".into()));
        assert!(error.compiler.contains("main.rs:1:"));
        assert!(error.stdout.is_empty());
    }

    #[tokio::test]
    async fn compiler_warnings_program_streams_and_exit_status_are_distinct() {
        let report = run(r#"fn main() {
            let unused = 3;
            println!("42 °C");
            eprintln!("oops");
            std::process::exit(7);
        }"#)
        .await;
        assert_eq!(report.state, RunState::Failed("Exited with code 7".into()));
        assert!(report.compiler.contains("unused"));
        assert_eq!(report.stdout, "42 °C\n");
        assert_eq!(report.stderr, "oops\n");
    }

    #[tokio::test]
    async fn noisy_program_is_bounded() {
        let report = run(r#"fn main() { loop { println!("{}", "x".repeat(8192)); } }"#).await;
        assert_eq!(
            report.state,
            RunState::Failed("Output exceeded 128 KiB".into())
        );
        assert_eq!(report.stdout.len(), OUTPUT_LIMIT);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn process_deadline_is_enforced() {
        let (tx, _) = watch::channel(RunReport::default());
        let mut cmd = Command::new("sleep");
        cmd.arg("5");
        let err = stage(&tx, cmd, Path::new("."), Duration::from_secs(1))
            .await
            .unwrap_err();
        assert_eq!(err.to_string(), "Timed out after 1 s");
    }
}
