use crate::store::{self, Saved, Store};
use anyhow::{Result, ensure};
use protocol::*;
use serde_json::{Value, json};
use std::{fs, path::Path};

pub fn snapshot_id(session: Id, turn: Id) -> Id {
    let mut hash = blake3::Hasher::new();
    hash.update(session.as_bytes()).update(turn.as_bytes());
    Id::from_bytes(hash.finalize().as_bytes()[..16].try_into().unwrap())
}

fn summary(scene: &Value) -> Vec<Value> {
    scene["elements"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|e| e["isDeleted"] != true)
        .map(|e| {
            let mut item = json!({});
            for key in [
                "id",
                "type",
                "text",
                "x",
                "y",
                "width",
                "height",
                "angle",
                "containerId",
                "points",
            ] {
                if !e[key].is_null()
                    && (key != "points" || e["type"] == "arrow" || e["type"] == "line")
                {
                    item[key] = e[key].clone();
                }
            }
            for (key, name) in [("startBinding", "from"), ("endBinding", "to")] {
                if let Some(id) = e[key]["elementId"].as_str() {
                    item[name] = json!(id);
                }
            }
            item
        })
        .collect()
}

pub struct Capture {
    pub saved: Saved,
    pub png: Option<Vec<u8>>,
    pub freshness: Freshness,
}

// Only a matching board revision may supply a cached image, across code edits too.
pub fn cached(store: &Store, rev: u64) -> Option<Vec<u8>> {
    let key = store.root.join("render.json");
    let (version, id): (u64, Id) = store::read(&key).ok()?;
    if version != rev {
        return None;
    }
    let dir = store.root.join("snapshots").join(id.to_string());
    let path = dir.join("board.png");
    if dir.is_symlink() || path.is_symlink() {
        return None;
    }
    fs::read(path).ok()
}

pub fn previous(root: &Path, id: Id) -> Result<Option<Snapshot>> {
    let path = root.join("snapshots").join(id.to_string());
    ensure!(!path.is_symlink());
    if !path.try_exists()? {
        return Ok(None);
    }
    Ok(Some(store::read(&path.join("meta.json"))?))
}

pub fn publish(
    store: &mut Store,
    snapshot_id: Id,
    submitted: Clock,
    now: i64,
    capture: Capture,
) -> Result<Snapshot> {
    let mut round = store
        .round()
        .ok_or_else(|| anyhow::anyhow!("no active chat"))?;
    ensure!(submitted.session.unwrap().id == round.session.id);
    let stamp = capture.saved.stamp();
    let work = capture.saved.document.work;
    let snapshot = Snapshot {
        snapshot_id,
        submitted_utc_ms: submitted.observed_utc_ms,
        submitted_state: submitted.state,
        clock: store.clock(now),
        last_saved: stamp,
        language: work.language,
        freshness: capture.freshness,
        has_png: capture.png.is_some(),
    };
    let dir = store.root.join("snapshots");
    let tmp = dir.join(format!(".{}", Id::new_v4()));
    fs::create_dir(&tmp)?;
    fs::write(tmp.join("code.txt"), work.code.as_bytes())?;
    store::write(&tmp.join("scene.excalidraw"), &work.scene)?;
    store::write(&tmp.join("summary.json"), &summary(&work.scene))?;
    store::write(&tmp.join("meta.json"), &snapshot)?;
    if let Some(png) = capture.png {
        fs::write(tmp.join("board.png"), png)?;
    }
    fs::rename(tmp, dir.join(snapshot_id.to_string()))?;
    if snapshot.freshness == Freshness::Fresh {
        store::write(
            &store.root.join("render.json"),
            &(stamp.rev.board, snapshot_id),
        )?;
        round.last_capture = Some(Stamp {
            rev: stamp.rev,
            utc_ms: now,
        });
        store
            .persist(round)
            .map_err(|_| anyhow::anyhow!("could not save round"))?;
    }
    Ok(snapshot)
}
