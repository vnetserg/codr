mod auth;
mod editor;
mod runner;
mod snapshot;
mod store;
#[cfg(test)]
mod tests;

use anyhow::{Result, ensure};
use axum::{
    Router,
    extract::{Request as HttpRequest, State},
    http::{HeaderValue, Method, StatusCode, header},
    middleware::{self, Next},
    response::Response,
    routing::get,
};
use protocol::*;
use snapshot::Capture;
use std::{
    fs,
    io::Write,
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use store::Store;
use tokio::{
    sync::{mpsc, oneshot},
    time::{sleep, timeout},
};
use tower_http::services::ServeDir;

fn utc_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
}

struct App {
    auth: auth::Auth,
    store: Mutex<Store>,
    editor: Mutex<Option<mpsc::Sender<editor::Job>>>,
    lease: tokio::sync::Mutex<()>,
    epoch: i64,
    boot: Instant,
    localhost: String,
    loopback: String,
}

impl App {
    fn now(&self) -> i64 {
        self.epoch + self.boot.elapsed().as_millis() as i64
    }
    fn ready(&self) -> bool {
        self.editor
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|tx| !tx.is_closed())
    }

    async fn capture(&self, session_id: Id) -> Capture {
        let tx = self.editor.lock().unwrap().clone();
        let mut freshness = Freshness::Disconnected;
        if let Some(tx) = tx {
            let (done, rx) = oneshot::channel();
            let ticket = Ticket {
                request_id: Id::new_v4(),
                session_id,
            };
            if tx.try_send(editor::Job { ticket, done }).is_ok() {
                match timeout(Duration::from_secs(4), rx).await {
                    Ok(Ok(result)) => return result,
                    Err(_) => freshness = Freshness::Timeout,
                    _ => {}
                }
            }
        }
        let store = self.store.lock().unwrap();
        Capture {
            saved: store.saved.clone(),
            png: snapshot::cached(&store, store.saved.document.rev.board),
            freshness,
        }
    }

    async fn dispatch(&self, req: Request) -> Result<Reply, Fault> {
        // Translate ingress time to the monotonic timeline, including queue delay.
        let age = utc_ms().saturating_sub(req.sent_utc_ms).max(0);
        if age > 6500 {
            return Err(Fault::Offline);
        }
        let now = self.now();
        if let Command::Snapshot { owner, turn } = req.command {
            let (clock, session_id, id) = {
                let s = self.store.lock().unwrap();
                let r = s
                    .round()
                    .filter(|r| r.owner == owner)
                    .ok_or(Fault::WrongThread)?;
                let id = snapshot::snapshot_id(r.session.id, turn);
                if let Some(snapshot) =
                    snapshot::previous(&s.root, id).map_err(|_| Fault::Storage)?
                {
                    return Ok(Reply::Snapshot { snapshot });
                }
                (s.clock(now - age), r.session.id, id)
            };
            let capture = self.capture(session_id).await;
            let mut s = self.store.lock().unwrap();
            // The browser may have reset or replaced the round during export.
            if s.round().is_none_or(|r| r.session.id != session_id) {
                return Err(Fault::WrongThread);
            }
            let snapshot = snapshot::publish(&mut s, id, clock, self.now(), capture)
                .map_err(|_| Fault::Storage)?;
            return Ok(Reply::Snapshot { snapshot });
        }
        if let Command::Start { handle, .. } = req.command {
            if let Some(session) = self.store.lock().unwrap().started(handle) {
                return Ok(Reply::Started {
                    clock: Clock::at(Some(&session), now),
                });
            }
            let limit = Instant::now() + Duration::from_millis((5000 - age).max(0) as u64);
            while !self.ready() {
                if Instant::now() >= limit {
                    return Err(Fault::NotReady);
                }
                sleep(Duration::from_millis(40)).await;
            }
        }
        let now = self.now();
        let mut s = self.store.lock().unwrap();
        Ok(match req.command {
            Command::Doctor => Reply::Status {
                clock: s.clock(now),
                editor_ready: self.ready(),
                last_saved: s.saved.stamp(),
                last_capture: s.round().and_then(|r| r.last_capture),
            },
            Command::Launch { owner, key } => Reply::Launch {
                handle: s.launch(owner, key, now),
            },
            Command::Start {
                handle,
                duration_seconds,
            } => {
                s.start(handle, duration_seconds, now)?;
                Reply::Started {
                    clock: s.clock(now),
                }
            }
            Command::Timer {
                owner,
                session_id,
                action,
            } => {
                s.control_round(owner, session_id, action, now)?;
                Reply::Timer {
                    clock: s.clock(now),
                }
            }
            Command::Finish { owner, session_id } => {
                let closed_now = s.finish(owner, session_id, now)?;
                Reply::Finished {
                    clock: s.clock(now),
                    closed_now,
                }
            }
            Command::Snapshot { .. } => unreachable!(),
        })
    }

    // One consumer serializes transitions, deduplication and atomic publication.
    async fn inbox(self: Arc<Self>, dir: &Path) {
        loop {
            if let Ok(files) = fs::read_dir(dir) {
                for file in files.flatten() {
                    let path = file.path();
                    if path.extension().is_none_or(|v| v != "req")
                        || path
                            .file_stem()
                            .and_then(|v| v.to_str())
                            .and_then(|s| s.parse::<Id>().ok())
                            .is_none()
                    {
                        continue;
                    }
                    let req = store::read::<Request>(&path);
                    if fs::remove_file(&path).is_err() {
                        continue;
                    }
                    if let Ok(request) = req {
                        let reply = self.dispatch(request).await.unwrap_or_else(Into::into);
                        let _ = store::write(&path.with_extension("res"), &reply);
                    }
                }
            }
            sleep(Duration::from_millis(20)).await;
        }
    }
}

async fn local(
    State(app): State<Arc<App>>,
    req: HttpRequest,
    next: Next,
) -> Result<Response, StatusCode> {
    let host = req
        .headers()
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .ok_or(StatusCode::FORBIDDEN)?;
    if (host != app.localhost && host != app.loopback)
        || req
            .headers()
            .get(header::ORIGIN)
            .is_some_and(|v| *v != format!("http://{host}"))
    {
        return Err(StatusCode::FORBIDDEN);
    }
    // Only the token exchange is public. In particular, no WebSocket upgrade
    // or static file request reaches a handler without a current session.
    let login =
        req.method() == Method::GET && req.uri().path() == "/" && req.uri().query().is_some();
    let mut res = if login {
        app.auth.login(req.uri())
    } else if app.auth.authorized(req.headers()) {
        next.run(req).await
    } else {
        auth::Auth::denied()
    };
    res.headers_mut().insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    res.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    res.headers_mut().insert(header::CONTENT_SECURITY_POLICY,HeaderValue::from_static(
        "default-src 'self'; connect-src 'self' blob: data:; script-src 'self' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; font-src 'self' data: blob:; img-src 'self' blob: data:; worker-src 'self' blob:; frame-ancestors 'none'; frame-src 'none'; object-src 'none'; base-uri 'none'"));
    Ok(res)
}

#[tokio::main]
async fn main() -> Result<()> {
    let port = std::env::var("CODR_PORT")
        .unwrap_or_else(|_| "4317".into())
        .parse::<u16>()?;
    let assets = std::env::current_exe()?.parent().unwrap().join("site");
    ensure!(
        assets.join("index.html").is_file(),
        "package assets first (see README)"
    );
    let listener = tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port)).await?;
    let address = listener.local_addr()?;
    let store = Store::open(Path::new(".codr"))?;
    let inbox = bridge_inbox()?;
    store::private_dir(inbox)?;
    // The hook runs outside the server's environment. Publish the matching bridge
    // atomically, only after acquiring the workspace lock.
    let bridge = std::env::var("CODR_BRIDGE").unwrap_or_else(|_| "./target/release/bridge".into());
    let mut hint = tempfile::NamedTempFile::new_in(&store.root)?;
    writeln!(hint, "{bridge}")?;
    hint.persist(store.root.join("bridge-path"))?;
    let app = Arc::new(App {
        auth: auth::Auth::new(address.port()),
        store: Mutex::new(store),
        editor: Mutex::new(None),
        lease: tokio::sync::Mutex::new(()),
        epoch: utc_ms(),
        boot: Instant::now(),
        localhost: format!("localhost:{}", address.port()),
        // Keep the original origin available for browser drafts saved under 127.0.0.1.
        loopback: address.to_string(),
    });
    tokio::spawn(app.clone().inbox(inbox));
    let router = Router::new()
        .route("/ws", get(editor::upgrade))
        .fallback_service(ServeDir::new(assets))
        .with_state(app.clone())
        .layer(middleware::from_fn_with_state(app.clone(), local));
    println!("Codr   {}", app.auth.launch_url(&app.localhost));
    // Let Tokio drop active playground jobs (including their process guards
    // and temporary directories) on Ctrl-C and normal service shutdown.
    #[cfg(unix)]
    let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    let terminated = async {
        #[cfg(unix)]
        term.recv().await;
        #[cfg(not(unix))]
        std::future::pending::<()>().await;
    };
    tokio::select! {
        result = axum::serve(listener, router) => result?,
        result = tokio::signal::ctrl_c() => result?,
        _ = terminated => (),
    }
    Ok(())
}
