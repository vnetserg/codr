use super::Ui;
use js_sys::Promise;
use protocol::{Language, Work};
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;

#[wasm_bindgen(js_namespace = CodrWidgets)]
extern "C" {
    #[wasm_bindgen(catch)]
    fn mount(json: &str, callback: &JsValue) -> Result<Promise, JsValue>;
    #[wasm_bindgen(catch)]
    fn capture() -> Result<String, JsValue>;
    #[wasm_bindgen(catch)]
    pub fn source() -> Result<String, JsValue>;
    #[wasm_bindgen(catch, js_name=applyFormat)]
    pub fn apply_format(original: &str, formatted: &str) -> Result<bool, JsValue>;
    #[wasm_bindgen(js_name=jumpTo)]
    pub fn jump_to(line: u32, column: u32);
    #[wasm_bindgen(catch)]
    fn render(scene: &str) -> Result<Promise, JsValue>;
    #[wasm_bindgen(catch)]
    fn dispose() -> Result<(), JsValue>;
    #[wasm_bindgen(catch,js_name=setVim)]
    pub fn vim(on: bool) -> Result<(), JsValue>;
    #[wasm_bindgen(catch,js_name=setLanguage)]
    fn set_language(lang: &str) -> Result<(), JsValue>;
}

pub fn language(lang: Language) -> Result<(), JsValue> {
    set_language(match lang {
        Language::Rust => "rust",
        Language::Text => "text",
    })
}

pub fn read() -> Result<Work, JsValue> {
    serde_json::from_str(&capture()?).map_err(|_| JsValue::from_str("bad capture"))
}

pub async fn png(work: &Work) -> Result<String, JsValue> {
    let promise = render(&work.scene.to_string())?;
    JsFuture::from(promise)
        .await?
        .as_string()
        .ok_or(JsValue::NULL)
}

pub struct Widgets {
    _callback: Closure<dyn FnMut(String, String)>,
    hide: Closure<dyn FnMut()>,
}

impl Widgets {
    pub async fn restore(
        work: &Work,
        mut ui: Ui,
        hide: impl FnMut() + 'static,
    ) -> Result<Self, JsValue> {
        use dioxus::prelude::*;
        let callback =
            Closure::<dyn FnMut(String, String)>::new(move |event: String, value: String| {
                match event.as_str() {
                    "edit" => {
                        ui.dirty.set(true);
                        if value == "code" {
                            ui.source_changed();
                        }
                    }
                    "run" => ui.start_rust(protocol::RustAction::Run),
                    "mode" => ui.mode.set(value),
                    "cursor" => ui.cursor.set(value),
                    _ => {}
                }
            });
        let widgets = Self {
            _callback: callback,
            hide: Closure::new(hide),
        };
        web_sys::window()
            .unwrap()
            .add_event_listener_with_callback("pagehide", widgets.hide.as_ref().unchecked_ref())?;
        let data = serde_json::to_string(work).map_err(|_| JsValue::NULL)?;
        JsFuture::from(mount(&data, widgets._callback.as_ref())?).await?;
        Ok(widgets)
    }
}
impl Drop for Widgets {
    fn drop(&mut self) {
        let _ = web_sys::window()
            .unwrap()
            .remove_event_listener_with_callback("pagehide", self.hide.as_ref().unchecked_ref());
        let _ = dispose();
    }
}
