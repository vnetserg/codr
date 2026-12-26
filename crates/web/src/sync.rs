use super::{Ui, widgets};
use dioxus::prelude::*;
use futures_util::{FutureExt, SinkExt, StreamExt, select};
use gloo_net::websocket::{Message, futures::WebSocket};
use gloo_timers::future::{IntervalStream, TimeoutFuture};
use protocol::*;
use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::JsValue;

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Local {
    workspace: Id,
    ack: Revision,
    doc: protocol::Document,
}
fn storage() -> Result<web_sys::Storage, JsValue> {
    web_sys::window()
        .unwrap()
        .local_storage()?
        .ok_or(JsValue::NULL)
}
fn key(id: Id) -> String {
    format!("codr.pending.{id}")
}

impl Local {
    fn recover(workspace: Id, server: protocol::Document) -> Result<Self, &'static str> {
        let backup = storage()
            .and_then(|s| s.get_item(&key(workspace)))
            .ok()
            .flatten();
        if let Some(json) = backup {
            let local: Self = serde_json::from_str(&json)
                .map_err(|_| "Unreadable local edits. Back up browser storage before resetting.")?;
            if !server.follows(&local.doc) {
                if local.ack != server.rev || !local.doc.follows(&server) {
                    return Err(CONFLICT);
                }
                return Ok(local);
            }
        }
        Ok(Self {
            workspace,
            ack: server.rev,
            doc: server,
        })
    }

    fn flush(&mut self) -> Result<(), JsValue> {
        let work = widgets::read()?;
        if self.doc.work.scene != work.scene {
            self.doc.rev.board += 1;
        }
        if self.doc.work.code != work.code || self.doc.work.language != work.language {
            self.doc.rev.code += 1;
        }
        self.doc.work = work;
        Ok(())
    }

    fn backup(&self) -> Result<(), JsValue> {
        let s = storage()?;
        let key = key(self.workspace);
        if self.ack == self.doc.rev {
            s.remove_item(&key)
        } else {
            s.set_item(
                &key,
                &serde_json::to_string(self).map_err(|_| JsValue::NULL)?,
            )
        }
    }
}
const CONFLICT: &str = "Conflicting changes. Copy your work before reloading.";
struct Client {
    ui: Ui,
    local: Option<Rc<RefCell<Local>>>,
    widgets: Option<widgets::Widgets>,
}

async fn send(ws: &mut WebSocket, msg: FromBrowser) -> Result<(), ()> {
    ws.send(Message::Text(serde_json::to_string(&msg).map_err(|_| ())?))
        .await
        .map_err(|_| ())
}

impl Client {
    async fn restore(&mut self, id: Id, doc: protocol::Document) -> Result<(), &'static str> {
        if let Some(local) = &self.local {
            let mut l = local.borrow_mut();
            if l.workspace != id || !l.doc.follows(&doc) {
                return Err(CONFLICT);
            }
            l.ack = doc.rev;
        } else {
            let l = Local::recover(id, doc)?;
            self.ui.language.set(l.doc.work.language);
            let work = l.doc.work.clone();
            let local = Rc::new(RefCell::new(l));
            self.local = Some(local.clone());
            self.widgets = Some(
                widgets::Widgets::restore(&work, self.ui, move || {
                    let mut l = local.borrow_mut();
                    if l.flush().is_ok() {
                        let _ = l.backup();
                    }
                })
                .await
                .map_err(|_| "Cannot mount editors. Check the packaged assets and reload.")?,
            );
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<protocol::Document, ()> {
        let mut l = self.local.as_ref().unwrap().borrow_mut();
        if l.flush().is_err() {
            self.ui.warning.set("Could not read the editors");
            return Err(());
        }
        self.ui.dirty.set(false);
        self.ui.saving.set(l.doc.rev != l.ack);
        if l.backup().is_err() {
            self.ui.warning.set("Browser backup unavailable");
        }
        Ok(l.doc.clone())
    }

    async fn connect(&mut self) -> Result<(), ()> {
        let location = web_sys::window().unwrap().location();
        let host = location.host().map_err(|_| ())?;
        let path = location.pathname().map_err(|_| ())?;
        let (base, _) = path.rsplit_once('/').ok_or(())?;
        let mut ws = WebSocket::open(&format!("ws://{host}{base}/ws")).map_err(|_| ())?;
        let (outbox, mut outgoing) = futures_channel::mpsc::unbounded();
        let mut pending = None;
        let mut autosave = IntervalStream::new(220).fuse();
        let mut heard = js_sys::Date::now();
        loop {
            let msg = select! {
                incoming=ws.next().fuse()=>{
                    let Some(Ok(Message::Text(raw)))=incoming else{return Err(());};
                    heard=js_sys::Date::now();
                    serde_json::from_str::<ToBrowser>(&raw).map_err(|_|())?
                },
                result=outgoing.next().fuse()=>{
                    if let Some(reply)=result {send(&mut ws,reply).await?;}
                    continue;
                },
                _=autosave.next()=>{
                    if js_sys::Date::now()-heard>6000.0{return Err(());}
                    if self.ui.outbox.peek().is_some() && *self.ui.dirty.peek(){
                        send(&mut ws,FromBrowser::Save(self.flush()?)).await?;
                    }
                    continue;
                }
            };
            match msg {
                ToBrowser::Hello {
                    workspace,
                    document,
                } => {
                    let rev = document.rev;
                    if let Err(message) = self.restore(workspace, document).await {
                        self.ui.blocked.set(message);
                        return Ok(());
                    }
                    let local = self.local.as_ref().unwrap().borrow().doc.clone();
                    if local.rev != rev || *self.ui.dirty.peek() {
                        send(&mut ws, FromBrowser::Save(self.flush()?)).await?;
                    }
                    send(&mut ws, FromBrowser::Ready).await?;
                }
                ToBrowser::Tick {
                    clock,
                    last_capture,
                } => {
                    self.ui.clock.set((clock, js_sys::Date::now()));
                    self.ui.last.set(last_capture);
                    if self.ui.outbox.peek().is_none() {
                        self.ui.outbox.set(Some(outbox.clone()));
                    }
                }
                ToBrowser::TimerError(error) => {
                    let msg = match error {
                        Fault::Storage => "Could not save timer",
                        Fault::Busy => "This timer action is unavailable.",
                        _ => "Could not update timer",
                    };
                    self.ui.warning.set(msg);
                    let mut warning = self.ui.warning;
                    spawn(async move {
                        TimeoutFuture::new(4000).await;
                        if *warning.peek() == msg {
                            warning.set("");
                        }
                    });
                }
                ToBrowser::RunUpdate(report) => self.ui.run_update(report),
                ToBrowser::Ack(rev) => {
                    let mut l = self.local.as_ref().unwrap().borrow_mut();
                    l.ack = rev;
                    self.ui.saving.set(l.doc.rev != rev);
                    let _ = l.backup();
                }
                ToBrowser::Capture(ticket) => match self.flush() {
                    Ok(doc) => {
                        pending = Some((ticket, doc.clone()));
                        send(&mut ws, FromBrowser::Freeze(ticket, doc)).await?;
                    }
                    Err(()) => send(&mut ws, FromBrowser::Failed(ticket)).await?,
                },
                ToBrowser::Render(ticket) => {
                    if let Some((_, doc)) = pending.take().filter(|(t, _)| *t == ticket) {
                        let tx = outbox.clone();
                        wasm_bindgen_futures::spawn_local(async move {
                            let reply = match widgets::png(&doc.work).await {
                                Ok(png) => FromBrowser::Rendered(ticket, doc.rev, png),
                                Err(_) => FromBrowser::Failed(ticket),
                            };
                            let _ = tx.unbounded_send(reply);
                        });
                    }
                }
                ToBrowser::Duplicate => {
                    self.ui
                        .blocked
                        .set("Open in another tab. Close that tab and reload here to edit.");
                    return Ok(());
                }
                ToBrowser::Conflict => {
                    self.ui.blocked.set(CONFLICT);
                    return Ok(());
                }
            }
        }
    }
}

pub async fn run(ui: Ui) {
    let mut client = Client {
        ui,
        local: None,
        widgets: None,
    };
    'connections: loop {
        let retry = client.connect().await.is_err();
        client.ui.outbox.set(None);
        client.ui.interrupt_run();
        if !retry {
            break;
        }
        if client.widgets.is_some() {
            let _ = client.flush();
        }
        // A failed WebSocket handshake hides its HTTP status. Check the page
        // before retrying so a revoked session doesn't reconnect forever.
        loop {
            TimeoutFuture::new(650).await;
            if let Ok(response) = gloo_net::http::Request::get("./").send().await {
                if matches!(response.status(), 401 | 403) {
                    client
                        .ui
                        .blocked
                        .set("Session expired. Open the new link printed by the server.");
                    break 'connections;
                }
                break;
            }
        }
    }
    // Keep editors alive so even conflicting work can be copied out.
    std::future::pending::<()>().await;
}
