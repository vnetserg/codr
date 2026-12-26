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
    pub round: Option<Round>,
    launches: Vec<Launch>,
    _lock: fs::File,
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

impl Store {
    pub fn open(root: &Path) -> Result<Self> {
        for dir in [root.to_owned(), root.join("inbox"), root.join("snapshots")] {
            ensure!(!dir.is_symlink(), "refusing symlink");
            if !dir.try_exists()? {
                let mut builder = fs::DirBuilder::new();
                #[cfg(unix)]
                std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
                builder.create(dir)?;
            }
        }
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
        let round = if path.try_exists()? {
            Some(read(&path)?)
        } else {
            None
        };
        Ok(Self {
            root: root.to_owned(),
            saved,
            round,
            launches: vec![],
            _lock: lock,
        })
    }
    pub fn clock(&self, now: i64) -> Clock {
        Clock::at(self.round.as_ref().map(|r| &r.session), now)
    }

    pub fn launch(&mut self, owner: Id, key: Id, now: i64) -> Id {
        self.launches.retain(|l| l.expires > now);
        if let Some(r) = self.round.filter(|r| r.owner == owner && r.key == key) {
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

    pub fn persist(&mut self, round: Round) -> Result<(), Fault> {
        write(&self.root.join("round.json"), &round).map_err(|_| Fault::Storage)?;
        self.round = Some(round);
        Ok(())
    }

    pub fn started(&self, handle: Id) -> Option<Session> {
        self.round.filter(|r| r.handle == handle).map(|r| r.session)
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
        if self.clock(now).state == Phase::Running {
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

    pub fn finish(&mut self, owner: Id, id: Id, now: i64) -> Result<bool, Fault> {
        let mut r = self
            .round
            .filter(|r| r.owner == owner && r.session.id == id)
            .ok_or(Fault::WrongThread)?;
        if r.session.closed {
            return Ok(false);
        }
        if self.clock(now).state != Phase::Expired {
            return Err(Fault::StillRunning);
        }
        r.session.closed = true;
        self.persist(r)?;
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
