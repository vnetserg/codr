use super::{Icon, Ui, widgets};
use dioxus::prelude::*;
use protocol::{FromBrowser, Language, RunReport, RunState, RustAction};

pub struct Output {
    action: RustAction,
    pub report: RunReport,
    changed: bool,
}

impl Output {
    pub fn busy(&self) -> bool {
        self.report.state.busy()
    }
}

impl Ui {
    pub fn start_rust(&mut self, action: RustAction) {
        if *self.language.peek() != Language::Rust
            || self.output.peek().as_ref().is_some_and(Output::busy)
        {
            return;
        }
        let Some(tx) = self.outbox.peek().clone() else {
            return;
        };
        // Read the live buffer even if the autosave tick hasn't fired yet.
        let Ok(source) = widgets::source() else {
            self.warning.set("Could not read the editor");
            return;
        };
        if tx
            .unbounded_send(FromBrowser::Rust { action, source })
            .is_ok()
        {
            self.output.set(Some(Output {
                action,
                report: RunReport::default(),
                changed: false,
            }));
        }
    }

    pub fn source_changed(&mut self) {
        if self.output.peek().as_ref().is_some_and(|o| !o.changed) {
            self.output.write().as_mut().unwrap().changed = true;
        }
    }

    pub fn interrupt_run(&mut self) {
        if let Some(output) = self.output.write().as_mut().filter(|o| o.busy()) {
            output.report.state = RunState::Failed("Connection lost".into());
        }
    }
}

#[component]
pub fn Actions(mut ui: Ui, busy: bool) -> Element {
    let offline = ui.outbox.read().is_none();
    rsx! {
        div { class:"rust-actions",
            if busy {
                button { class:"stop", disabled:offline,
                    onclick:move |_| {
                        if let Some(tx) = ui.outbox.peek().as_ref() {
                            let _ = tx.unbounded_send(FromBrowser::Stop);
                        }
                    },
                    Icon { path:"M6 6h12v12H6z" }
                    "Stop"
                }
            } else {
                button { disabled:offline, title:"Compile and run locally (⌘/Ctrl+Enter)",
                    "aria-keyshortcuts":"Meta+Enter Control+Enter",
                    onclick:move |_| ui.start_rust(RustAction::Run),
                    Icon { path:"M6 4l13 8-13 8z" }
                    "Run"
                }
                button { class:"more", disabled:offline, "aria-label":"More Rust actions",
                    title:"More Rust actions", "popovertarget":"rust-menu",
                    Icon { path:"M6 9l6 6 6-6" }
                }
                div { id:"rust-menu", "popover":"auto",
                    for (action, label, detail) in [
                        (RustAction::Compile, "Compile", "Build a library without running it"),
                        (RustAction::Test, "Test", "Run #[test] functions"),
                    ] {
                        button { key:"{label}", disabled:offline, "aria-label":label,
                            "popovertarget":"rust-menu", "popovertargetaction":"hide",
                            onclick:move |_| ui.start_rust(action),
                            strong {"{label}"}
                            span {"{detail}"}
                        }
                    }
                }
            }
        }
    }
}

fn location(line: &str) -> Option<(&str, u32, u32)> {
    let (indent, coordinates) = line.split_once("--> main.rs:")?;
    if !indent.trim().is_empty() {
        return None;
    }
    let (row, column) = coordinates.trim_end().split_once(':')?;
    Some((indent, row.parse().ok()?, column.parse().ok()?))
}

// Link only rustc's location lines. Program stdout and stderr stay literal.
fn diagnostics(text: &str) -> Element {
    rsx! {
        for line in text.split_inclusive('\n') {
            if let Some((indent, row, column)) = location(line) {
                "{indent}--> "
                button {onclick:move |_|widgets::jump_to(row, column),
                    "main.rs:{row}:{column}"
                }
                "\n"
            } else {
                "{line}"
            }
        }
    }
}

#[component]
pub fn Console(mut output: Signal<Option<Output>>) -> Element {
    let current = output.read();
    let Some(run) = current.as_ref() else {
        return rsx! {};
    };
    let report = &run.report;
    let (tone, status) = match &report.state {
        RunState::Compiling => ("working", "Compiling…"),
        RunState::Running => ("working", "Running…"),
        RunState::Success => ("success", "Success"),
        RunState::Stopped => ("stopped", "Stopped"),
        RunState::Failed(message) => ("failure", message.as_str()),
    };
    let title = match run.action {
        RustAction::Run => "Run",
        RustAction::Compile => "Compile",
        RustAction::Test => "Test",
    };
    rsx! {
        section {class:"console", role:"region", "aria-label":"Rust output",
            div {class:"result-bar",
                strong {"{title}"}
                span {class:"result {tone}", role:"status", title:status, "{status}"}
                if run.changed {span {class:"changed","Source changed"}}
                if !run.busy() {
                    button { title:"Close output", "aria-label":"Close output",
                        onclick:move |_|output.set(None),
                        Icon {path:"M6 6l12 12M6 18 18 6"}
                    }
                }
            }
            div {class:"transcript",tabindex:0,
                for (label, text, link) in [
                    ("Compiler", &report.compiler, !run.changed),
                    ("Stdout", &report.stdout, false),
                    ("Stderr", &report.stderr, false),
                ] {
                    if !text.is_empty() {
                        div { key:"{label}", class:"stream",
                            span {"{label}"}
                            pre { if link { {diagnostics(text)} } else { "{text}" } }
                        }
                    }
                }
                if report.state == RunState::Success && report.stdout.is_empty() && report.stderr.is_empty() {
                    if run.action == RustAction::Compile {
                        span {"Library compiled."}
                    } else {
                        span {"Program finished without output."}
                    }
                }
            }
        }
    }
}
