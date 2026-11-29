//! Talking to the app's Rust side through Tauri (commands and events), or to the
//! demo backend when the page runs in a plain browser.

use std::rc::Rc;

use serde::de::DeserializeOwned;
use serde_json::Value;
use wasm_bindgen::{JsValue, closure::Closure};
use wasm_bindgen_futures::JsFuture;

use crate::demo;
use crate::util::{js_call, js_err, js_get, window};

fn tauri() -> JsValue {
    js_get(&window(), "__TAURI__")
}

/// No Tauri around: the page is the demo (`trunk serve`, screenshots).
pub fn is_demo() -> bool {
    let t = tauri();
    t.is_undefined() || t.is_null()
}

fn to_js(v: &Value) -> JsValue {
    let ser = serde_wasm_bindgen::Serializer::json_compatible();
    serde::Serialize::serialize(v, &ser).unwrap_or(JsValue::NULL)
}

fn from_js(v: JsValue) -> Value {
    serde_wasm_bindgen::from_value(v).unwrap_or(Value::Null)
}

/// Calls a Tauri command and hands back its answer as it came (a JS value).
async fn invoke_js(cmd: &str, args: Value) -> Result<JsValue, String> {
    let core = js_get(&tauri(), "core");
    let promise = js_call(&core, "invoke", &[cmd.into(), to_js(&args)]).map_err(js_err)?;
    JsFuture::from(js_sys::Promise::from(promise)).await.map_err(js_err)
}

/// Calls a Tauri command. Errors come back as text (as the commands send them).
/// For small answers looked at by hand; lists go through `invoke`.
pub async fn invoke_value(cmd: &str, args: Value) -> Result<Value, String> {
    if is_demo() {
        return demo::invoke(cmd, args).await;
    }
    Ok(from_js(invoke_js(cmd, args).await?))
}

/// Calls a command and reads its answer as `T`. In the app the answer is read
/// straight from the JS value: going through a `serde_json::Value` first would build
/// every list of songs a second time, and memory the page once took is never given
/// back. (The demo backend answers in `Value`s, so there it is read from one.)
pub async fn invoke<T: DeserializeOwned>(cmd: &str, args: Value) -> Result<T, String> {
    if is_demo() {
        let v = demo::invoke(cmd, args).await?;
        return serde_json::from_value(v).map_err(|e| format!("odd answer to {cmd}: {e}"));
    }
    let out = invoke_js(cmd, args).await?;
    serde_wasm_bindgen::from_value(out).map_err(|e| format!("odd answer to {cmd}: {e}"))
}

/// For commands whose answer doesn't matter.
pub async fn invoke_unit(cmd: &str, args: Value) -> Result<(), String> {
    if is_demo() {
        return demo::invoke(cmd, args).await.map(|_| ());
    }
    invoke_js(cmd, args).await.map(|_| ())
}

pub type Listener = Rc<dyn Fn(Value)>;

/// Hands every `event` of the app to `handler`, as the JS event object.
fn listen_js(event: &str, handler: impl Fn(JsValue) + 'static) {
    let handler = Closure::<dyn Fn(JsValue)>::new(handler);
    let ev = js_get(&tauri(), "event");
    let _ = js_call(&ev, "listen", &[event.into(), handler.as_ref().clone()]);
    handler.forget();
}

/// Listens to an app event ("player", "update-progress") whose payload is small
/// and looked at by hand.
pub fn listen(event: &str, cb: impl Fn(Value) + 'static) {
    if is_demo() {
        demo::listen(event, Rc::new(cb));
        return;
    }
    listen_js(event, move |e| cb(from_js(js_get(&e, "payload"))));
}

/// Listens to an app event ("remote", "home") and reads its payload as `T`, straight
/// from the JS value like `invoke`. A payload that does not fit is ignored.
pub fn listen_as<T: DeserializeOwned + 'static>(event: &str, cb: impl Fn(T) + 'static) {
    if is_demo() {
        demo::listen(
            event,
            Rc::new(move |v| {
                if let Ok(t) = serde_json::from_value(v) {
                    cb(t);
                }
            }),
        );
        return;
    }
    listen_js(event, move |e| {
        if let Ok(t) = serde_wasm_bindgen::from_value(js_get(&e, "payload")) {
            cb(t);
        }
    });
}

// ---------- the window (frameless, so the page has the buttons) ----------

fn app_window() -> Option<JsValue> {
    if is_demo() {
        return None;
    }
    js_call(&js_get(&tauri(), "window"), "getCurrentWindow", &[]).ok()
}

pub fn window_call(method: &str) {
    if let Some(w) = app_window() {
        let _ = js_call(&w, method, &[]);
    }
}

/// Does the window fill the whole screen now? (Never in the demo: a browser tab is
/// not the app's window.)
pub async fn is_fullscreen() -> bool {
    let Some(w) = app_window() else { return false };
    match js_call(&w, "isFullscreen", &[]) {
        Ok(p) => JsFuture::from(js_sys::Promise::from(p)).await.ok().and_then(|v| v.as_bool()).unwrap_or(false),
        Err(_) => false,
    }
}

/// Makes the window fill the whole screen, or ends that. It is told which of the
/// two: flipping whatever it is now could leave the wrong one.
pub async fn set_fullscreen(on: bool) {
    let Some(w) = app_window() else { return };
    if let Ok(p) = js_call(&w, "setFullscreen", &[JsValue::from_bool(on)]) {
        let _ = JsFuture::from(js_sys::Promise::from(p)).await;
    }
}

pub fn has_window() -> bool {
    app_window().is_some()
}

pub async fn app_version() -> String {
    if is_demo() {
        return "demo".into();
    }
    let app = js_get(&tauri(), "app");
    match js_call(&app, "getVersion", &[]) {
        Ok(p) => JsFuture::from(js_sys::Promise::from(p))
            .await
            .ok()
            .and_then(|v| v.as_string())
            .unwrap_or_else(|| "?".into()),
        Err(_) => "?".into(),
    }
}

/// Copies text to the clipboard.
pub async fn copy_text(text: &str) -> bool {
    let clipboard = js_get(&js_get(&window(), "navigator"), "clipboard");
    match js_call(&clipboard, "writeText", &[text.into()]) {
        Ok(p) => JsFuture::from(js_sys::Promise::from(p)).await.is_ok(),
        Err(_) => false,
    }
}
