use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
pub use uuid::Uuid as Id;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Idle,
    Running,
    Paused,
    Expired,
    Closed,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Session {
    pub id: Id,
    pub started_utc_ms: i64,
    pub deadline_utc_ms: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paused_at_utc_ms: Option<i64>,
    #[serde(default)]
    pub paused_ms: i64,
    pub closed: bool,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Practice {
    pub id: Id,
    pub duration_seconds: u32,
    pub countdown: Countdown,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Countdown {
    Running { deadline_utc_ms: i64 },
    Paused { remaining_ms: i64 },
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum TimerAction {
    Start { duration_seconds: u32 },
    Pause,
    Resume,
    Stop,
    Reset,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Clock {
    pub session: Option<Session>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub practice: Option<Practice>,
    pub observed_utc_ms: i64,
    pub elapsed_ms: i64,
    pub remaining_ms: i64,
    pub state: Phase,
}

impl Clock {
    pub fn timer_id(&self) -> Option<Id> {
        self.session
            .map(|s| s.id)
            .or_else(|| self.practice.map(|p| p.id))
    }

    pub fn solo(practice: Practice, now: i64) -> Self {
        let duration = i64::from(practice.duration_seconds) * 1000;
        let (remaining_ms, state) = match practice.countdown {
            Countdown::Paused { remaining_ms } => (remaining_ms, Phase::Paused),
            Countdown::Running { deadline_utc_ms } => {
                let left = (deadline_utc_ms - now).clamp(0, duration);
                (
                    left,
                    if left == 0 {
                        Phase::Expired
                    } else {
                        Phase::Running
                    },
                )
            }
        };
        Self {
            session: None,
            practice: Some(practice),
            observed_utc_ms: now,
            elapsed_ms: duration - remaining_ms,
            remaining_ms,
            state,
        }
    }

    pub fn at(session: Option<&Session>, now: i64) -> Self {
        let mut clock = Self {
            session: session.copied(),
            practice: None,
            observed_utc_ms: now,
            elapsed_ms: 0,
            remaining_ms: 0,
            state: Phase::Idle,
        };
        if let Some(s) = session {
            let effective_now = if s.closed {
                s.deadline_utc_ms
            } else {
                s.paused_at_utc_ms.unwrap_or(now)
            };
            clock.elapsed_ms = (effective_now - s.started_utc_ms - s.paused_ms).max(0);
            clock.remaining_ms = (s.deadline_utc_ms - effective_now).max(0);
            clock.state = if s.closed {
                Phase::Closed
            } else if s.paused_at_utc_ms.is_some() {
                Phase::Paused
            } else if clock.remaining_ms == 0 {
                Phase::Expired
            } else {
                Phase::Running
            };
        }
        clock
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    Rust,
    // Keep old workspaces, drafts and snapshots readable.
    #[serde(alias = "go")]
    Text,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Work {
    pub code: String,
    pub language: Language,
    pub scene: Value,
}
impl Default for Work {
    fn default() -> Self {
        Self {
            code: String::new(),
            language: Language::Rust,
            scene: json!({"type":"excalidraw","version":2,"elements":[],"appState":{"viewBackgroundColor":"#ffffff"},"files":{}}),
        }
    }
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Revision {
    pub code: u64,
    pub board: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Document {
    pub rev: Revision,
    pub work: Work,
}

impl Document {
    pub fn follows(&self, prev: &Self) -> bool {
        let valid = |new, old, same| new > old || (new == old && same);
        valid(
            self.rev.board,
            prev.rev.board,
            self.work.scene == prev.work.scene,
        ) && valid(
            self.rev.code,
            prev.rev.code,
            self.work.code == prev.work.code && self.work.language == prev.work.language,
        )
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Stamp {
    pub rev: Revision,
    pub utc_ms: i64,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Ticket {
    pub request_id: Id,
    pub session_id: Id,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum RustAction {
    Run,
    Compile,
    Test,
    Format,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub enum RunState {
    #[default]
    Compiling,
    Formatting,
    Running,
    Success,
    Stopped,
    Failed(String),
}

impl RunState {
    pub fn busy(&self) -> bool {
        matches!(self, Self::Compiling | Self::Formatting | Self::Running)
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RunReport {
    pub state: RunState,
    pub compiler: String,
    pub stdout: String,
    pub stderr: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub enum ToBrowser {
    Hello {
        workspace: Id,
        document: Document,
    },
    Tick {
        clock: Clock,
        last_capture: Option<Stamp>,
    },
    Ack(Revision),
    Capture(Ticket),
    Render(Ticket),
    TimerError(Fault),
    RunUpdate(RunReport),
    Duplicate,
    Conflict,
}

#[derive(Debug, Serialize, Deserialize)]
pub enum FromBrowser {
    Ready,
    Rust {
        action: RustAction,
        source: String,
    },
    Stop,
    Practice {
        expected_id: Option<Id>,
        action: TimerAction,
    },
    Save(Document),
    Freeze(Ticket, Document),
    Rendered(Ticket, Revision, String),
    Failed(Ticket),
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Request {
    pub sent_utc_ms: i64,
    pub command: Command,
}

#[derive(Debug, Serialize, Deserialize)]
pub enum Command {
    Doctor,
    Launch {
        owner: Id,
        key: Id,
    },
    Start {
        handle: Id,
        duration_seconds: i64,
    },
    Timer {
        owner: Id,
        session_id: Id,
        action: TimerAction,
    },
    Snapshot {
        owner: Id,
        turn: Id,
    },
    Finish {
        owner: Id,
        session_id: Id,
    },
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Freshness {
    Fresh,
    Disconnected,
    Timeout,
    ExportFailed,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Snapshot {
    pub snapshot_id: Id,
    pub submitted_utc_ms: i64,
    pub submitted_state: Phase,
    pub clock: Clock,
    pub last_saved: Stamp,
    pub language: Language,
    pub freshness: Freshness,
    pub has_png: bool,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Fault {
    Offline,
    Invalid,
    NotReady,
    Busy,
    WrongThread,
    InvalidHandle,
    StillRunning,
    Storage,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum Reply {
    Status {
        clock: Clock,
        editor_ready: bool,
        last_saved: Stamp,
        last_capture: Option<Stamp>,
    },
    Launch {
        handle: Id,
    },
    Started {
        clock: Clock,
    },
    Timer {
        clock: Clock,
    },
    Snapshot {
        snapshot: Snapshot,
    },
    Finished {
        clock: Clock,
        closed_now: bool,
    },
    Error {
        error: Fault,
    },
}

impl From<Fault> for Reply {
    fn from(error: Fault) -> Self {
        Self::Error { error }
    }
}
