use anyhow::{Result, bail, ensure};
use protocol::*;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Serialize, Deserialize)]
pub struct Round {
    pub owner: Id,
    key: Id,
    handle: Id,
    pub session: Session,
    pub last_capture: Option<Stamp>,
}

// Keep the original Codex JSON shape so existing bindings and deadlines
// survive upgrades. Only a Codex round has an owner for the hook to match.
#[derive(Clone, Copy, Default, Serialize, Deserialize)]
#[serde(untagged)]
enum Timer {
    Codex(Round),
    Practice(Practice),
    #[default]
    Idle,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Saved {
    pub workspace: Id,
    pub document: Document,
    pub utc_ms: i64,
}

impl Saved {
    pub fn stamp(&self) -> Stamp {
        Stamp {
            rev: self.document.rev,
            utc_ms: self.utc_ms,
        }
    }
}

struct Launch {
    owner: Id,
    key: Id,
    handle: Id,
    expires: i64,
}

pub struct Store {
    pub root: PathBuf,
    pub saved: Saved,
    timer: Timer,
    launches: Vec<Launch>,
    lock: fs::File,
}

impl Drop for Store {
    fn drop(&mut self) {
        // A concurrent process spawn can briefly hold a copy of the file
        // descriptor until exec. Release the lock as soon as the store closes.
        let _ = self.lock.unlock();
    }
}

pub fn read<T: DeserializeOwned>(path: &Path) -> Result<T> {
    ensure!(path.is_file() && !path.is_symlink(), "invalid file");
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}

pub fn write(path: &Path, value: &impl Serialize) -> Result<()> {
    let tmp = path.with_file_name(format!("{}.tmp", Id::new_v4()));
    let mut f = fs::File::create_new(&tmp)?;
    f.write_all(&serde_json::to_vec(value)?)?;
    fs::rename(tmp, path)?;
    Ok(())
}

pub fn private_dir(dir: &Path) -> Result<()> {
    ensure!(!dir.is_symlink(), "refusing symlink");
    if !dir.try_exists()? {
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.create(dir)?;
    }
    Ok(())
}

impl Store {
    pub fn open(root: &Path) -> Result<Self> {
        private_dir(root)?;
        private_dir(&root.join("snapshots"))?;
        let lock = root.join("lock");
        ensure!(!lock.is_symlink(), "invalid lock");
        let lock = fs::File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .open(lock)?;
        lock.try_lock()?;
        let path = root.join("work.json");
        let saved = if path.try_exists()? {
            read(&path)?
        } else {
            let saved = Saved {
                workspace: Id::new_v4(),
                document: Document::default(),
                utc_ms: super::utc_ms(),
            };
            write(&path, &saved)?;
            saved
        };
        let path = root.join("round.json");
        let timer = if path.try_exists()? {
            read(&path)?
        } else {
            Timer::Idle
        };
        Ok(Self {
            root: root.to_owned(),
            saved,
            timer,
            launches: vec![],
            lock,
        })
    }
    pub fn round(&self) -> Option<Round> {
        match self.timer {
            Timer::Codex(r) => Some(r),
            _ => None,
        }
    }

    pub fn clock(&self, now: i64) -> Clock {
        match self.timer {
            Timer::Codex(r) => Clock::at(Some(&r.session), now),
            Timer::Practice(p) => Clock::solo(p, now),
            Timer::Idle => Clock::at(None, now),
        }
    }

    pub fn timer_action(
        &mut self,
        expected_id: Option<Id>,
        action: TimerAction,
        now: i64,
    ) -> Result<(), Fault> {
        use TimerAction::*;
        let clock = self.clock(now);
        if expected_id != clock.timer_id() {
            return Err(Fault::Busy);
        }
        let next = match (self.timer, action) {
            (Timer::Codex(r), Start { .. }) if !r.session.closed => return Err(Fault::Busy),
            (_, Start { duration_seconds }) => {
                if matches!(clock.state, Phase::Running | Phase::Paused) {
                    return Err(Fault::Busy);
                }
                if duration_seconds == 0 {
                    return Err(Fault::Invalid);
                }
                Timer::Practice(Practice {
                    id: Id::new_v4(),
                    duration_seconds,
                    countdown: Countdown::Running {
                        deadline_utc_ms: now + i64::from(duration_seconds) * 1000,
                    },
                })
            }
            (Timer::Practice(mut p), Pause) if clock.state == Phase::Running => {
                p.countdown = Countdown::Paused {
                    remaining_ms: clock.remaining_ms,
                };
                Timer::Practice(p)
            }
            (Timer::Practice(mut p), Resume) if clock.state == Phase::Paused => {
                p.countdown = Countdown::Running {
                    deadline_utc_ms: now + clock.remaining_ms,
                };
                Timer::Practice(p)
            }
            (Timer::Codex(mut r), Pause) if clock.state == Phase::Running => {
                r.session.paused_at_utc_ms = Some(now);
                Timer::Codex(r)
            }
            (Timer::Codex(mut r), Resume) if clock.state == Phase::Paused => {
                let session = &mut r.session;
                let paused_at = session.paused_at_utc_ms.take().ok_or(Fault::Busy)?;
                session.deadline_utc_ms =
                    now.checked_add(clock.remaining_ms).ok_or(Fault::Invalid)?;
                // Preserve the original start time and exclude every break from elapsed time.
                session.paused_ms += now - paused_at;
                Timer::Codex(r)
            }
            (Timer::Codex(mut r), Stop) => {
                let session = &mut r.session;
                let stopped_at = session.paused_at_utc_ms.take().unwrap_or(now);
                session.deadline_utc_ms = session.deadline_utc_ms.min(stopped_at);
                session.closed = true;
                Timer::Codex(r)
            }
            (Timer::Practice(_) | Timer::Codex(_), Reset) => Timer::Idle,
            _ => return Err(Fault::Busy),
        };
        self.store_timer(next)?;
        if matches!(action, Start { .. }) {
            self.launches.clear();
        }
        Ok(())
    }

    pub fn launch(&mut self, owner: Id, key: Id, now: i64) -> Id {
        self.launches.retain(|l| l.expires > now);
        if let Some(r) = self.round().filter(|r| r.owner == owner && r.key == key) {
            return r.handle;
        }
        if let Some(l) = self
            .launches
            .iter()
            .find(|l| l.owner == owner && l.key == key)
        {
            return l.handle;
        }
        let handle = Id::new_v4();
        self.launches.push(Launch {
            owner,
            key,
            handle,
            expires: now + 600_000,
        });
        handle
    }

    fn store_timer(&mut self, timer: Timer) -> Result<(), Fault> {
        write(&self.root.join("round.json"), &timer).map_err(|_| Fault::Storage)?;
        self.timer = timer;
        Ok(())
    }

    pub fn persist(&mut self, round: Round) -> Result<(), Fault> {
        self.store_timer(Timer::Codex(round))
    }

    pub fn started(&self, handle: Id) -> Option<Session> {
        self.round()
            .filter(|r| r.handle == handle)
            .map(|r| r.session)
    }

    pub fn start(&mut self, handle: Id, duration: i64, now: i64) -> Result<Session, Fault> {
        if let Some(session) = self.started(handle) {
            return Ok(session);
        }
        let l = self
            .launches
            .iter()
            .find(|l| l.handle == handle && l.expires > now)
            .ok_or(Fault::InvalidHandle)?;
        if matches!(self.clock(now).state, Phase::Running | Phase::Paused) {
            return Err(Fault::Busy);
        }
        if duration <= 0 {
            return Err(Fault::Invalid);
        }
        let deadline = duration
            .checked_mul(1000)
            .and_then(|d| now.checked_add(d))
            .ok_or(Fault::Invalid)?;
        let session = Session {
            id: Id::new_v4(),
            started_utc_ms: now,
            deadline_utc_ms: deadline,
            paused_at_utc_ms: None,
            paused_ms: 0,
            closed: false,
        };
        self.persist(Round {
            owner: l.owner,
            key: l.key,
            handle,
            session,
            last_capture: None,
        })?;
        self.launches.clear();
        Ok(session)
    }

    fn owned_round(&self, owner: Id, id: Id) -> Result<Round, Fault> {
        self.round()
            .filter(|r| r.owner == owner && r.session.id == id)
            .ok_or(Fault::WrongThread)
    }

    pub fn control_round(
        &mut self,
        owner: Id,
        id: Id,
        action: TimerAction,
        now: i64,
    ) -> Result<(), Fault> {
        self.owned_round(owner, id)?;
        if matches!(action, TimerAction::Start { .. }) {
            return Err(Fault::Invalid);
        }
        self.timer_action(Some(id), action, now)
    }

    pub fn finish(&mut self, owner: Id, id: Id, now: i64) -> Result<bool, Fault> {
        let r = self.owned_round(owner, id)?;
        if r.session.closed {
            return Ok(false);
        }
        if self.clock(now).state != Phase::Expired {
            return Err(Fault::StillRunning);
        }
        self.timer_action(Some(id), TimerAction::Stop, now)?;
        Ok(true)
    }

    pub fn save(&mut self, document: Document, now: i64) -> Result<()> {
        if !document.follows(&self.saved.document) || !document.work.scene["elements"].is_array() {
            bail!("conflict");
        }
        if document.rev != self.saved.document.rev {
            let saved = Saved {
                workspace: self.saved.workspace,
                document,
                utc_ms: now,
            };
            write(&self.root.join("work.json"), &saved)?;
            self.saved = saved;
        }
        Ok(())
    }
}
