use super::*;
use axum::{
    extract::ws::{Message, WebSocket, WebSocketUpgrade},
    http::HeaderMap,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use store::Saved;

pub struct Job {
    pub ticket: Ticket,
    pub done: oneshot::Sender<Capture>,
}

pub async fn upgrade(
    State(app): State<Arc<App>>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> Result<Response, StatusCode> {
    if !headers.contains_key(header::ORIGIN) {
        return Err(StatusCode::FORBIDDEN);
    }
    Ok(ws
        .max_message_size(32 * 1024 * 1024)
        .on_upgrade(move |mut socket| async move {
            let Ok(_lease) = app.lease.try_lock() else {
                let _ = send(&mut socket, ToBrowser::Duplicate).await;
                return;
            };
            let _ = run(&app, &mut socket).await;
            *app.editor.lock().unwrap() = None;
        }))
}

async fn send(socket: &mut WebSocket, msg: ToBrowser) -> Result<()> {
    timeout(
        Duration::from_secs(5),
        socket.send(Message::Text(serde_json::to_string(&msg)?.into())),
    )
    .await??;
    Ok(())
}

fn tick(app: &App) -> ToBrowser {
    let store = app.store.lock().unwrap();
    ToBrowser::Tick {
        clock: store.clock(app.now()),
        last_capture: store.round().and_then(|r| r.last_capture),
    }
}

async fn run(app: &App, socket: &mut WebSocket) -> Result<()> {
    let saved = app.store.lock().unwrap().saved.clone();
    send(
        socket,
        ToBrowser::Hello {
            workspace: saved.workspace,
            document: saved.document,
        },
    )
    .await?;
    let (tx, mut rx) = mpsc::channel::<Job>(1);
    let mut pending: Option<Job> = None;
    let mut frozen: Option<Saved> = None;
    let mut ticks = tokio::time::interval(Duration::from_millis(400));
    let mut ready = false;
    let mut execution: Option<runner::Session> = None;
    let connected = Instant::now();
    loop {
        let message = tokio::select! {
            report = async {
                let rx = execution.as_mut().unwrap();
                if rx.changed().await.is_err() {
                    return RunReport {
                        state: RunState::Failed("Runner disconnected".into()),
                        ..Default::default()
                    };
                }
                rx.borrow_and_update().clone()
            }, if execution.is_some() => {
                if !report.state.busy() {
                    execution = None;
                }
                send(socket, ToBrowser::RunUpdate(report)).await?;
                continue;
            }
            _ = ticks.tick() => {
                ensure!(ready || connected.elapsed() < Duration::from_secs(15));
                send(socket, tick(app)).await?;
                continue;
            }
            Some(job) = rx.recv() => {
                send(socket, ToBrowser::Capture(job.ticket)).await?;
                pending = Some(job);
                frozen = None;
                continue;
            }
            msg = socket.recv() => msg,
        };
        let Some(Ok(msg)) = message else {
            break;
        };
        if matches!(msg, Message::Close(_)) {
            break;
        }
        let Message::Text(data) = msg else {
            continue;
        };
        let msg: FromBrowser = serde_json::from_str(&data)?;
        let freeze = if let FromBrowser::Freeze(ticket, _) = &msg {
            Some(*ticket)
        } else {
            None
        };
        // A timed-out job loses its receiver. Late replies cannot save or publish.
        let valid = |ticket: Ticket| {
            pending
                .as_ref()
                .is_some_and(|p| p.ticket == ticket && !p.done.is_closed())
        };
        match msg {
            FromBrowser::Ready => {
                ready = true;
                *app.editor.lock().unwrap() = Some(tx.clone());
            }
            FromBrowser::Rust { action, source } if ready && execution.is_none() => {
                execution = Some(runner::start(action, source));
            }
            FromBrowser::Stop => {
                if let Some(rx) = execution.take() {
                    let mut report = rx.borrow().clone();
                    drop(rx);
                    if report.state.busy() {
                        report.state = RunState::Stopped;
                    }
                    send(socket, ToBrowser::RunUpdate(report)).await?;
                }
            }
            FromBrowser::Practice {
                expected_id,
                action,
            } => {
                let result = if ready {
                    app.store
                        .lock()
                        .unwrap()
                        .timer_action(expected_id, action, app.now())
                } else {
                    Err(Fault::NotReady)
                };
                if let Err(fault) = result {
                    send(socket, ToBrowser::TimerError(fault)).await?;
                }
                send(socket, tick(app)).await?;
            }
            FromBrowser::Freeze(ticket, _) if !valid(ticket) || frozen.is_some() => continue,
            FromBrowser::Save(doc) | FromBrowser::Freeze(_, doc) => {
                let rev = doc.rev;
                let save = app.store.lock().unwrap().save(doc, app.now());
                if save.is_err() {
                    send(socket, ToBrowser::Conflict).await?;
                    break;
                }
                send(socket, ToBrowser::Ack(rev)).await?;
                if let Some(ticket) = freeze {
                    let (saved, png) = {
                        let store = app.store.lock().unwrap();
                        (store.saved.clone(), snapshot::cached(&store, rev.board))
                    };
                    if png.is_some() {
                        let _ = pending.take().unwrap().done.send(Capture {
                            saved,
                            png,
                            freshness: Freshness::Fresh,
                        });
                    } else {
                        frozen = Some(saved);
                        send(socket, ToBrowser::Render(ticket)).await?;
                    }
                }
            }
            FromBrowser::Rendered(ticket, rev, data)
                if valid(ticket) && frozen.as_ref().is_some_and(|s| s.document.rev == rev) =>
            {
                let png = STANDARD
                    .decode(data)
                    .ok()
                    .filter(|v| v.starts_with(b"\x89PNG\r\n\x1a\n"));
                let freshness = if png.is_some() {
                    Freshness::Fresh
                } else {
                    Freshness::ExportFailed
                };
                let _ = pending.take().unwrap().done.send(Capture {
                    saved: frozen.take().unwrap(),
                    png,
                    freshness,
                });
            }
            FromBrowser::Failed(ticket) if valid(ticket) => {
                let saved = frozen
                    .take()
                    .unwrap_or_else(|| app.store.lock().unwrap().saved.clone());
                let _ = pending.take().unwrap().done.send(Capture {
                    saved,
                    png: None,
                    freshness: Freshness::ExportFailed,
                });
            }
            _ => {}
        }
    }
    Ok(())
}
