//! The only bridge between the Rust webview and Tauri. Values crossing IPC
//! must be plain objects (not the JavaScript Maps used by serde by default).
use crate::*;
use serde::Serialize;
use wasm_bindgen::{closure::Closure, prelude::wasm_bindgen};

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(catch, js_namespace = ["window", "__TAURI__", "core"], js_name = invoke)]
    async fn invoke_raw(command: &str, args: JsValue) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(catch, js_namespace = ["window", "__TAURI__", "event"], js_name = listen)]
    async fn listen_raw(event: &str, handler: &js_sys::Function) -> Result<JsValue, JsValue>;
}

fn error_message(e: JsValue) -> String {
    for key in ["message", "error"] {
        if let Some(message) = js_sys::Reflect::get(&e, &key.into())
            .ok()
            .and_then(|v| v.as_string())
        {
            return message;
        }
    }
    e.as_string().unwrap_or_else(|| t("errors.unknownError"))
}

struct Failure {
    message: String,
    auth: bool,
}

impl Failure {
    fn decode(error: JsValue) -> Self {
        let message = error_message(error.clone());
        let tag = js_sys::Reflect::get(&error, &"type".into())
            .ok()
            .and_then(|v| v.as_string());
        let lower = message.to_ascii_lowercase();
        let auth = tag.as_deref() == Some("Auth")
            || [
                "token expired",
                "please re-login",
                "please login",
                "no active session",
                "re-authenticate",
            ]
            .iter()
            .any(|needle| lower.contains(needle));
        Self { message, auth }
    }
}

pub struct Relogin {
    pub cloud: String,
    pub task: Option<String>,
}

pub async fn invoke(command: &str, args: Value) -> Result<Value, String> {
    invoke_detailed(command, args).await.map_err(|e| e.message)
}

async fn invoke_detailed(command: &str, args: Value) -> Result<Value, Failure> {
    let args = args
        .serialize(&serde_wasm_bindgen::Serializer::json_compatible())
        .map_err(|e| Failure {
            message: e.to_string(),
            auth: false,
        })?;
    let result = invoke_raw(command, args).await.map_err(Failure::decode)?;
    if result.is_undefined() || result.is_null() {
        return Ok(Value::Null);
    }
    serde_wasm_bindgen::from_value(result).map_err(|e| Failure {
        message: e.to_string(),
        auth: false,
    })
}

pub fn request(
    l: &Link,
    command: &'static str,
    args: Value,
    done: impl FnOnce(&mut App, &Link, Result<Value, String>) + 'static,
) {
    let link = l.clone();
    spawn_local(async move {
        let cloud = s(&args, "cloudEnv").to_owned();
        let task = (command == "resume_download").then(|| s(&args, "taskId").to_owned());
        let result = invoke_detailed(command, args).await;
        dispatch(&link, move |a, l| {
            let result = result.map_err(|e| {
                if e.auth
                    && !cloud.is_empty()
                    && a.relogin.is_none()
                    && !matches!(
                        command,
                        "login"
                            | "refresh_account_type"
                            | "get_thumbnail_url"
                            | "get_item_size"
                            | "catalog_register_drive"
                    )
                {
                    a.relogin = Some(Relogin { cloud, task });
                }
                e.message
            });
            done(a, l, result)
        });
    })
}

pub fn call(
    l: &Link,
    command: &'static str,
    args: Value,
    done: impl FnOnce(&mut App, &Link, Value) + 'static,
) {
    request(l, command, args, move |a, l, result| match result {
        Ok(data) => done(a, l, data),
        Err(err) => notify(a, l, "error", err),
    });
}

pub fn listen(l: &Link, name: &'static str, handle: fn(&mut App, &Link, Value)) {
    let link = l.clone();
    spawn_local(async move {
        let callback = Closure::<dyn Fn(JsValue)>::new(move |event: JsValue| {
            let Ok(payload) = js_sys::Reflect::get(&event, &"payload".into()) else {
                return;
            };
            let data = serde_wasm_bindgen::from_value(payload).unwrap_or_default();
            dispatch(&link, move |a, l| handle(a, l, data));
        });
        // These subscriptions share the lifetime of the single Tauri window.
        match listen_raw(name, callback.as_ref().unchecked_ref()).await {
            Ok(_) => callback.forget(),
            Err(e) => web_sys::console::error_1(&e),
        }
    })
}

pub fn copy(l: &Link, data: String) {
    let link = l.clone();
    spawn_local(async move {
        let result = wasm_bindgen_futures::JsFuture::from(
            window().navigator().clipboard().write_text(&data),
        )
        .await;
        dispatch(&link, move |a, l| match result {
            Ok(_) => notify(a, l, "success", t("success.copied")),
            Err(e) => notify(a, l, "error", error_message(e)),
        });
    })
}
