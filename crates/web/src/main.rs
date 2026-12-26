mod sync;
mod widgets;

use dioxus::prelude::*;
use gloo_timers::future::TimeoutFuture;
use js_sys::Date;
use protocol::{Clock, Language, Phase, Stamp};

fn main() {
    dioxus::launch(app);
}

#[derive(Clone, Copy)]
struct Ui {
    clock: Signal<(Clock, f64)>,
    connected: Signal<bool>,
    dirty: Signal<bool>,
    saving: Signal<bool>,
    last: Signal<Option<Stamp>>,
    blocked: Signal<&'static str>,
    warning: Signal<&'static str>,
    mode: Signal<String>,
    cursor: Signal<String>,
    language: Signal<Language>,
}

#[component]
fn Icon(path: &'static str) -> Element {
    rsx! {svg { width: "16", height:"16", view_box: "0 0 24 24", fill:"none", stroke:"currentColor", stroke_width:"1.75", stroke_linecap:"round",stroke_linejoin:"round","aria-hidden":"true",
        path { d:path }
    }}
}

fn time_text(clock: Clock, received: f64) -> String {
    if clock.state == Phase::Idle {
        return "Idle".into();
    }
    let ms = (clock.remaining_ms - (Date::now() - received).max(0.0) as i64).max(0);
    if ms == 0 {
        return "Time’s up".into();
    }
    let seconds = (ms + 999) / 1000;
    let short = format!("{:02}:{:02}", seconds / 60 % 60, seconds % 60);
    if seconds >= 3600 {
        format!("{:02}:{short}", seconds / 3600)
    } else {
        short
    }
}

#[component]
fn Timer(source: Signal<(Clock, f64)>) -> Element {
    let mut tick = use_signal(|| 0_u32);
    use_future(move || async move {
        loop {
            TimeoutFuture::new(200).await;
            tick += 1;
        }
    });
    let _ = tick();
    let (clock, received) = source();
    let text = time_text(clock, received);
    let expired = text == "Time’s up";
    rsx! {
        div { class:"timer", class:if expired{"expired"}, role:"timer",
            Icon {path:"M21 13a9 9 0 1 1-18 0 9 9 0 0 1 18 0M12 9v4l3 2M10 1h4M19 5l1-1" }
            "{text}"
        }
    }
}

fn captured(last: Option<Stamp>) -> String {
    let Some(s) = last else {
        return "Last captured  —".into();
    };
    let d = Date::new(&wasm_bindgen::JsValue::from_f64(s.utc_ms as f64));
    format!(
        "Last captured  {:02}:{:02}:{:02}   ·   Board r{}   ·   Code r{}",
        d.get_hours(),
        d.get_minutes(),
        d.get_seconds(),
        s.rev.board,
        s.rev.code
    )
}

fn app() -> Element {
    let mut ui = Ui {
        clock: use_signal(|| (Clock::at(None, 0), 0.0)),
        connected: use_signal(|| false),
        dirty: use_signal(|| false),
        saving: use_signal(|| false),
        last: use_signal(|| None),
        blocked: use_signal(|| ""),
        warning: use_signal(|| ""),
        mode: use_signal(|| "normal".to_owned()),
        cursor: use_signal(|| "Ln 1   Col 1".to_owned()),
        language: use_signal(|| Language::Rust),
    };
    use_future(move || sync::run(ui));
    let mut layout = use_signal(|| "Split");
    let mut width = use_signal(|| 54.0);
    let mut drag = use_signal(|| false);
    let connected = (ui.connected)();
    let status = if connected { "Connected" } else { "Offline" };
    let save = if (ui.dirty)() || (ui.saving)() {
        if connected { "Saving…" } else { "Unsynced" }
    } else if connected {
        "Saved"
    } else {
        "Waiting"
    };
    let last = captured((ui.last)());
    let file = match (ui.language)() {
        Language::Rust => "main.rs",
        Language::Go => "main.go",
        Language::Text => "notes.txt",
    };
    let lang = match (ui.language)() {
        Language::Rust => "rust",
        Language::Go => "go",
        Language::Text => "text",
    };
    let blocked = (ui.blocked)();
    let warning = (ui.warning)();
    let mode = (ui.mode)();
    let cursor = (ui.cursor)();
    let vim = mode != "off";
    let active = layout();
    rsx! {
        header {
            div {class:"brand",
                svg {width: "27",height:"27",view_box:"0 0 32 32",fill:"none","aria-hidden":"true",
                    rect {width:"32",height:"32",rx:"9",fill:"#205e52"}
                    path{d:"M15 8 7 16 15 24M24 8 16 16 24 24",stroke:"#b7f4cf",stroke_width:"3.5",stroke_linecap:"round",stroke_linejoin:"round"}
                }
                "Codr"
                span {class:"workspace", "Interview workspace"}
            }
            nav { "aria-label":"Layout",
                for (name,icon) in [("Board","M4 4h16v13H4zM12 17v4M8 21h8M8 12l3-3 3 2 2-3"),("Code","M7 7l-5 5 5 5M17 7l5 5-5 5M14 4l-4 16"),("Split","M3 4h18v16H3zM12 4v16")]{
                    button{key:"{name}","aria-pressed":active==name,onclick:move |_|layout.set(name),
                        Icon {path:icon} "{name}"
                    }
                }
            }
            div {class:"right",
                div {class:"status",class:if !connected{"offline"}, i{} "{status}" }
                div {class:"save",Icon{path:"M6 18a5 5 0 0 1-1-10 7 7 0 0 1 14 2 4 4 0 0 1 0 8M9 16l2 2 5-5"} "{save}"}
                Timer{source:ui.clock}
            }
        }
        main {class:"{active}",style:"--left: {width}%;",
            section {class:"panel board", "aria-label":"Drawing board", div{id:"board"} }
            div{class:"divider",role:"separator", "aria-orientation":"vertical", "aria-label":"Resize panels",tabindex:0,
                onpointerdown:move|e|{e.prevent_default();drag.set(true);},
                onkeydown:move |e|{
                    let v=width();
                    match e.key(){Key::ArrowLeft=>width.set((v-2.0_f64).max(28.0)),Key::ArrowRight=>width.set((v+2.0_f64).min(72.0)),_=>{}}
                },
                span{}
            }
            section {class:"panel code", "aria-label":"Coding pad",
                div {class:"filebar",
                    div {class:"file",Icon{path:"M14 2H5v20h14V7l-5-5zm0 0v6h5M10 12l-2 2 2 2M14 12l2 2-2 2"} "{file}"}
                    label {class:"vim","Vim"
                        button {role:"switch","aria-label":"Vim","aria-checked":vim,
                            onclick:move |_|if widgets::vim(!vim).is_err(){ui.warning.set("Vim update failed");},i{} }
                    }
                    select {"aria-label":"Language",value:"{lang}",
                        onchange:move|e|{
                            let l=match e.value().as_str(){"rust"=>Language::Rust,"go"=>Language::Go,_=>Language::Text};
                            if widgets::language(l).is_ok(){ui.language.set(l);}else{ui.warning.set("Language update failed");}
                        },
                        option{value:"rust","Rust"}option{value:"go","Go"}option{value:"text","Plain text"}
                    }
                }
                div{id:"code"}
                div {class:"codefoot",span{class:"mode",if vim{"{mode}"}else{"Vim off"}} span{"{cursor}"} }
            }
            if drag(){
                div{class:"drag",
                    onpointermove:move |e|{
                        if let Ok(w)=web_sys::window().unwrap().inner_width(){
                            width.set((e.client_coordinates().x/w.as_f64().unwrap()*100.0).clamp(28.0,72.0));
                        }
                    },
                    onpointerup:move |_|drag.set(false),onpointerleave:move |_|drag.set(false),onpointercancel:move |_|drag.set(false)
                }
            }
            if !blocked.is_empty(){div{class:"blocked",role:"alert","{blocked}"}}
        }
        footer {
            Icon{path:"M3 8V3M3 8h5M3 8a10 10 0 1 1 0 8M12 7v5l3 2"}
            "{last}"
            if !warning.is_empty(){strong{"{warning}"}}
            span {Icon{path:"M5 10h14v11H5zM8 10V7a4 4 0 0 1 8 0v3"}"Local workspace"}
        }
    }
}
