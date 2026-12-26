use super::{Icon, Ui, widgets};
use dioxus::prelude::*;
use protocol::{FromBrowser, Language, RunReport, RunState, RustAction};

pub struct Output {
    action: RustAction,
    report: RunReport,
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
            || self.formatting.peek().is_some()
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
        let original = (action == RustAction::Format).then(|| source.clone());
        if tx
            .unbounded_send(FromBrowser::Rust { action, source })
            .is_err()
        {
            return;
        }
        if original.is_some() {
            self.formatting.set(original);
        } else {
            self.output.set(Some(Output {
                action,
                report: RunReport::default(),
                changed: false,
            }));
        }
    }

    pub fn run_update(&mut self, mut report: RunReport) {
        if self.formatting.peek().is_none() {
            if let Some(output) = self.output.write().as_mut() {
                output.report = report;
            }
            return;
        }
        if report.state.busy() {
            return;
        }
        // CodeMirror calls source_changed synchronously. Release all signal
        // borrows before applying the transaction, keeping prior run output.
        let original = self.formatting.write().take().unwrap();
        let formatted = std::mem::take(&mut report.stdout);
        if report.state == RunState::Success {
            match widgets::apply_format(&original, &formatted) {
                Ok(true) => {
                    if self
                        .output
                        .peek()
                        .as_ref()
                        .is_some_and(|o| o.action == RustAction::Format)
                    {
                        self.output.set(None);
                    }
                    return;
                }
                Ok(false) => report.state = RunState::Failed("Skipped".into()),
                Err(_) => report.state = RunState::Failed("Could not apply formatting".into()),
            }
        }
        let changed = !widgets::source().is_ok_and(|s| s == original);
        self.output.set(Some(Output {
            action: RustAction::Format,
            report,
            changed,
        }));
    }

    pub fn source_changed(&mut self) {
        if self.output.peek().as_ref().is_some_and(|o| !o.changed) {
            self.output.write().as_mut().unwrap().changed = true;
        }
    }

    pub fn interrupt_run(&mut self) {
        if self.formatting.peek().is_some() {
            self.run_update(RunReport {
                state: RunState::Failed("Connection lost".into()),
                ..Default::default()
            });
            return;
        }
        if let Some(output) = self.output.write().as_mut().filter(|o| o.busy()) {
            output.report.state = RunState::Failed("Connection lost".into());
        }
    }
}

#[component]
pub fn Actions(mut ui: Ui, busy: bool) -> Element {
    let offline = ui.outbox.read().is_none();
    rsx! {
        button { class:"format", disabled:offline || busy, "aria-label":"Format",
            title:"Format with rustfmt", onclick:move |_|ui.start_rust(RustAction::Format),
            Icon {path:"M4 5h16M8 10h12M8 15h8M4 20h12M3 10l2 2.5L3 15"}
            span {"Format"}
        }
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
        RunState::Formatting => ("working", "Formatting…"),
        RunState::Running => ("working", "Running…"),
        RunState::Success => ("success", "Success"),
        RunState::Stopped => ("stopped", "Stopped"),
        RunState::Failed(message) => ("failure", message.as_str()),
    };
    let title = match run.action {
        RustAction::Run => "Run",
        RustAction::Compile => "Compile",
        RustAction::Test => "Test",
        RustAction::Format => "Format",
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
                    (if run.action == RustAction::Format { "rustfmt" } else { "Compiler" }, &report.compiler, !run.changed),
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
