use super::{Icon, Outbox};
use dioxus::prelude::*;
use gloo_timers::future::TimeoutFuture;
use js_sys::Date;
use protocol::{Clock, FromBrowser, Phase, TimerAction};

fn time_text(clock: Clock, received: f64) -> String {
    if clock.state == Phase::Idle {
        return "Idle".into();
    }
    if clock.state == Phase::Closed {
        return "Ended".into();
    }
    let since_tick = if clock.state == Phase::Running {
        (Date::now() - received).max(0.0) as i64
    } else {
        0
    };
    let ms = (clock.remaining_ms - since_tick).max(0);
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

fn duration(minutes: &str, seconds: &str) -> Option<u32> {
    let mins = minutes.parse::<u32>().ok()?;
    let secs = seconds.parse::<u32>().ok()?;
    if secs >= 60 {
        return None;
    }
    mins.checked_mul(60)?.checked_add(secs).filter(|v| *v > 0)
}

#[component]
pub fn Timer(source: Signal<(Clock, f64)>, outbox: Outbox) -> Element {
    let mut minutes = use_signal(|| "30".to_owned());
    let mut seconds = use_signal(|| "0".to_owned());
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
    let paused = clock.state == Phase::Paused;
    let offline = outbox.read().is_none();
    let total = duration(&minutes.read(), &seconds.read());
    let send = move |action| {
        if let Some(tx) = outbox.peek().as_ref() {
            let _ = tx.unbounded_send(FromBrowser::Practice {
                expected_id: clock.timer_id(),
                action,
            });
        }
    };
    let closed = clock.state == Phase::Closed;
    let reset_title = if clock.session.is_some() {
        "Reset timer and stop sharing with Codex"
    } else {
        "Reset timer"
    };
    rsx! {
        div { class:"timer-tools",
            div {class:"timer", class:if expired{"expired"}, role:"timer",
                Icon {path:"M21 13a9 9 0 1 1-18 0 9 9 0 0 1 18 0M12 9v4l3 2M10 1h4M19 5l1-1" }
                "{text}"
            }
            if clock.session.is_some() {
                span {class:"timer-owner",title:"Linked to a Codex interview", "Codex"}
            }
            if clock.state != Phase::Idle {
                if paused {span{class:"paused", "Paused"}}
                if let Some(practice) = clock.practice.filter(|_| clock.state == Phase::Expired) {
                    button { title:"Restart timer", "aria-label":"Restart timer",disabled:offline,
                        onclick:move |_|send(TimerAction::Start{duration_seconds:practice.duration_seconds}),
                        Icon{path:"M6 4l13 8-13 8z"}
                    }
                } else if paused {
                    button { title:"Resume timer", "aria-label":"Resume timer",disabled:offline,
                        onclick:move |_|send(TimerAction::Resume), Icon{path:"M6 4l13 8-13 8z"}
                    }
                } else if clock.state == Phase::Running && !expired {
                    button { title:"Pause timer", "aria-label":"Pause timer",disabled:offline,
                        onclick:move |_|send(TimerAction::Pause), Icon{path:"M8 5v14M16 5v14"}
                    }
                }
                button { title:reset_title, "aria-label":"Reset timer",disabled:offline,
                    onclick:move |_|send(TimerAction::Reset),Icon{path:"M3 4v6h6M3 10a9 9 0 1 1 2 8"}
                }
            }
            if clock.state == Phase::Idle || closed {
                button { class:"timer-setup", "popovertarget":"solo-panel", disabled:offline,
                    if closed {"New practice timer"} else {"Set timer"}
                }
                form {
                    id:"solo-panel", "popover":"auto", "aria-label":"Practice timer",
                    onsubmit: move |e| {
                        e.prevent_default();
                        if let Some(duration_seconds) = total {
                            send(TimerAction::Start{duration_seconds});
                        }
                    },
                    div {class:"solo-heading",
                        strong {"Practice timer"}
                        button {r#type:"button","popovertarget":"solo-panel","popovertargetaction":"hide","aria-label":"Close timer settings",
                            Icon{path:"M6 6l12 12M6 18 18 6"}
                        }
                    }
                    if closed {p {"Starting solo practice stops sharing work with the previous chat. Your board and code stay here."}}
                    div {class:"presets",
                        for n in [15,30,45,60] {
                            button {key:"{n}", r#type:"button", "aria-pressed":total==Some(n*60),
                                onclick:move |_| {minutes.set(n.to_string());seconds.set("0".into());},
                                "{n} min"
                            }
                        }
                    }
                    div {class:"duration",
                        label {"Minutes"
                            input {r#type:"number",min:"0",step:"1",required:true,value:"{minutes}",
                                oninput:move |e|minutes.set(e.value())}
                        }
                        label {"Seconds"
                            input {r#type:"number",min:"0",max:"59",step:"1",required:true,value:"{seconds}",
                                oninput:move |e|seconds.set(e.value())}
                        }
                    }
                    button {class:"solo-start", r#type:"submit",disabled:offline || total.is_none(),
                        Icon{path:"M6 4l13 8-13 8z"} "Start timer"
                    }
                }
            }
        }
    }
}
