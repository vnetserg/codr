use super::*;

#[test]
fn start_is_owned_idempotent_and_deadline_survives_restart() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open(dir.path()).unwrap();
    let owner = Id::new_v4();
    let key = Id::new_v4();
    let h = store.launch(owner, key, 10);
    assert_eq!(h, store.launch(owner, key, 11));
    let s = store.start(h, 60, 20).unwrap();
    assert_eq!(s.deadline_utc_ms, 60020);
    assert_eq!(store.start(h, 90, 30).unwrap().id, s.id);
    let other = Id::new_v4();
    let another = store.launch(other, Id::new_v4(), 40);
    assert_eq!(store.start(another, 50, 45).unwrap_err(), Fault::Busy);
    drop(store);
    let mut store = Store::open(dir.path()).unwrap();
    assert_eq!(store.clock(60019).remaining_ms, 1);
    assert_eq!(
        store.finish(owner, s.id, 60019).unwrap_err(),
        Fault::StillRunning
    );
    assert_eq!(
        store.finish(other, s.id, 60020).unwrap_err(),
        Fault::WrongThread
    );
    assert!(store.finish(owner, s.id, 60020).unwrap());
    assert!(!store.finish(owner, s.id, 60021).unwrap());
    assert_eq!(store.start(h, 60, 60022).unwrap().id, s.id);
    let h2 = store.launch(other, Id::new_v4(), 60023);
    assert_ne!(store.start(h2, 1, 60024).unwrap().id, s.id);
    assert_eq!(
        store.finish(owner, s.id, 60025).unwrap_err(),
        Fault::WrongThread
    );
}

#[test]
fn old_handle_and_late_work_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open(dir.path()).unwrap();
    let h = store.launch(Id::new_v4(), Id::new_v4(), 1);
    assert_eq!(
        store.start(h, 30, 900001).unwrap_err(),
        Fault::InvalidHandle
    );
    let before = store.saved.document.clone();
    let mut new = before.clone();
    new.rev.code = 2;
    new.work.code = "final".into();
    store.save(new, 200).unwrap();
    assert!(store.save(before, 201).is_err());
    assert_eq!(store.saved.document.work.code, "final");
}

#[test]
#[cfg(unix)]
fn data_is_private_and_symlinked_stores_are_refused() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let temp = tempfile::tempdir().unwrap();
    let data = temp.path().join(".codr");
    let store = Store::open(&data).unwrap();
    assert_eq!(
        std::fs::metadata(&data).unwrap().permissions().mode() & 0o077,
        0
    );
    assert!(Store::open(&data).is_err());
    drop(store);
    let linked = temp.path().join("link");
    symlink(data, &linked).unwrap();
    assert!(Store::open(&linked).is_err());
}

#[tokio::test]
async fn retry_after_browser_disconnect_recovers_session_without_restarting() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open(dir.path()).unwrap();
    let now = utc_ms();
    let handle = store.launch(Id::new_v4(), Id::new_v4(), now);
    let first = store.start(handle, 60, now).unwrap();
    let app = App {
        auth: auth::Auth::new(4317),
        store: Mutex::new(store),
        editor: Mutex::new(None),
        lease: tokio::sync::Mutex::new(()),
        epoch: now,
        boot: Instant::now(),
        host: "127.0.0.1:4317".into(),
    };
    let retry = app.dispatch(Request {
        sent_utc_ms: now,
        command: Command::Start {
            handle,
            duration_seconds: 30,
        },
    });
    let Ok(Reply::Started { clock }) = timeout(Duration::from_secs(1), retry).await.unwrap() else {
        panic!("retry failed")
    };
    assert_eq!(clock.session.unwrap().id, first.id);
    assert_eq!(
        clock.session.unwrap().deadline_utc_ms,
        first.deadline_utc_ms
    );
}

#[test]
fn solo_timer_freezes_exact_remainder_and_survives_restart() {
    use PracticeAction::*;
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open(dir.path()).unwrap();
    let start = Start {
        duration_seconds: 90,
    };
    assert_eq!(
        store.practice(
            None,
            Start {
                duration_seconds: 0
            },
            0
        ),
        Err(Fault::Invalid)
    );
    store.practice(None, start, 100).unwrap();
    let id = store.clock(100).practice.unwrap().id;
    assert!(store.round().is_none());
    assert_eq!(store.clock(101).remaining_ms, 89_999);
    assert_eq!(store.practice(None, start, 200), Err(Fault::Busy));
    store.practice(Some(id), Pause, 1323).unwrap();
    assert_eq!(store.clock(5000).remaining_ms, 88_777);
    drop(store);

    let mut store = Store::open(dir.path()).unwrap();
    assert_eq!(store.clock(200_000).state, Phase::Paused);
    assert_eq!(store.clock(200_000).elapsed_ms, 1223);
    let handle = store.launch(Id::new_v4(), Id::new_v4(), 200_000);
    assert_eq!(store.start(handle, 60, 200_000).unwrap_err(), Fault::Busy);
    store.practice(Some(id), Resume, 200_000).unwrap();
    drop(store);
    let mut store = Store::open(dir.path()).unwrap();
    assert_eq!(store.clock(288_776).remaining_ms, 1);
    assert_eq!(store.clock(288_777).state, Phase::Expired);
    assert!(store.practice(Some(id), Pause, 288_777).is_err());
    store.practice(Some(id), start, 300_000).unwrap();
    let next = store.clock(300_000).practice.unwrap().id;
    assert_ne!(next, id);
    assert!(store.practice(Some(id), Reset, 300_001).is_err());
    store.practice(Some(next), Reset, 300_002).unwrap();
    assert_eq!(store.clock(300_003).state, Phase::Idle);
    drop(store);
    assert_eq!(
        Store::open(dir.path()).unwrap().clock(300_005).state,
        Phase::Idle
    );
}

#[test]
fn browser_cannot_modify_a_codex_timer_even_at_zero() {
    use PracticeAction::*;
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open(dir.path()).unwrap();
    let owner = Id::new_v4();
    let handle = store.launch(owner, Id::new_v4(), 100);
    let session = store.start(handle, 1, 100).unwrap();
    let id = Some(session.id);
    let start = Start {
        duration_seconds: 60,
    };
    for now in [200, 1100] {
        for action in [start, Pause, Resume, Reset] {
            assert_eq!(store.practice(id, action, now), Err(Fault::Busy));
        }
        assert_eq!(store.clock(now).session.unwrap().deadline_utc_ms, 1100);
        assert_eq!(store.round().unwrap().owner, owner);
    }
    store.finish(owner, session.id, 1100).unwrap();
    assert!(store.practice(id, Reset, 1101).is_err());
    store.practice(id, start, 1102).unwrap();
    assert!(store.round().is_none());
    assert_eq!(
        store.finish(owner, session.id, 1103).unwrap_err(),
        Fault::WrongThread
    );
}
