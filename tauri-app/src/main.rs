mod files;
mod home;
mod ipc;
mod settings;
mod shell;
mod tasks;
mod tools;
mod ui;

use gloo_events::EventListener;
use gloo_timers::callback::Timeout;
use ipc::*;
use serde_json::{json, Value};
use shell::*;
use ui::*;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::spawn_local;
use web_sys::{HtmlInputElement, HtmlSelectElement, HtmlTextAreaElement};
use yew::prelude::*;

type Link = yew::html::Scope<App>;
type Action = Box<dyn FnOnce(&mut App, &Link)>;
struct Msg(Action);

#[derive(Default)]
struct App {
    section: String,
    collapsed: bool,
    config: Value,
    accounts: Vec<Value>,
    llm: Value,
    home: home::State,
    settings: settings::State,
    tasks: tasks::State,
    tools: tools::State,
    files: files::State,
    shell: shell::State,
    listeners: Vec<EventListener>,
    window_timer: Option<Timeout>,
    relogin: Option<Relogin>,
}

fn navigate(a: &mut App, l: &Link, section: &str) {
    if a.section == "settings" && section != "settings" {
        settings::leave(a)
    }
    a.section = section.into();
    a.shell.bell = false;
    match section {
        "home" | "search" | "askai" => home::enter(a, l),
        "files" | "bookmarks" => files::enter(a, l),
        "settings" => settings::enter(a, l),
        "tasks" => tasks::refresh(a, l),
        "tools" => tools::enter(a, l),
        _ => {}
    }
    if let Some(panel) = document().get_element_by_id("content") {
        panel.set_scroll_top(0)
    }
}

fn preferences(a: &App, l: &Link) {
    language(s(&a.config, "language"));
    let dark = match s(&a.config, "theme") {
        "dark" => true,
        "light" => false,
        _ => window()
            .match_media("(prefers-color-scheme: dark)")
            .ok()
            .flatten()
            .is_some_and(|m| m.matches()),
    };
    let _ = document()
        .document_element()
        .unwrap()
        .class_list()
        .toggle_with_force("dark", dark);
    request(
        l,
        "set_tray_menu_labels",
        json!({"openLabel":t("tray.open"),"quitLabel":t("tray.quit")}),
        |_, _, _| {},
    );
}

fn save_config(a: &mut App, l: &Link) {
    if !a.config.is_object() {
        return;
    }
    preferences(a, l);
    call(l, "save_config", json!({"config":a.config}), |_, _, _| {});
}

fn reload(a: &mut App, l: &Link) {
    call(l, "get_config", json!({}), |a, l, config| {
        let first = a.config.is_null();
        a.config = config;
        preferences(a, l);
        if first {
            restore_window(a.config["window"].clone());
        }
    });
    call(l, "get_accounts", json!({}), |a, l, data| {
        a.accounts = list(&data).to_vec();
        files::hub::sync(a, l);
        if matches!(a.section.as_str(), "home" | "askai" | "search") {
            home::enter(a, l)
        }
    });
    call(l, "get_llm_config", json!({}), |a, _, data| a.llm = data);
    tasks::refresh(a, l);
}

impl Component for App {
    type Message = Msg;
    type Properties = ();
    fn create(ctx: &Context<Self>) -> Self {
        let l = ctx.link();
        let collapsed = window()
            .local_storage()
            .ok()
            .flatten()
            .and_then(|s| s.get_item("sidebar-collapsed").ok().flatten())
            .as_deref()
            == Some("1");
        let mut app = App {
            section: "home".into(),
            collapsed,
            ..Default::default()
        };
        language("system");
        files::install(&mut app, l);
        listen(l, "progress-event", tasks::event);
        listen(l, "catalog-event", tools::event);
        listen(l, "llm-chat-event", |a, l, data| {
            home::event(a, l, data.clone());
            files::event(a, l, data)
        });
        listen(l, "update-download-progress", |a, _, data| {
            a.shell.progress = data
        });
        listen(l, "close-guard-requested", |a, _, _| a.shell.guard = true);
        for name in ["tauri://move", "tauri://resize"] {
            listen(l, name, window_changed);
        }
        let link = l.clone();
        app.listeners
            .push(EventListener::new(&document(), "keydown", move |e| {
                let event = e.unchecked_ref::<KeyboardEvent>().clone();
                if let Some(el) = event
                    .target()
                    .and_then(|t| t.dyn_into::<web_sys::HtmlElement>().ok())
                {
                    if matches!(el.tag_name().as_str(), "TEXTAREA" | "INPUT" | "SELECT")
                        || el.is_content_editable()
                    {
                        return;
                    }
                }
                dispatch(&link, move |a, l| {
                    if event.key() == "Escape" {
                        a.shell.guard = false;
                        a.shell.bell = false;
                    }
                    if a.section == "files" {
                        files::keydown(a, l, &event);
                    }
                });
            }));
        if let Ok(Some(media)) = window().match_media("(prefers-color-scheme: dark)") {
            let link = l.clone();
            app.listeners
                .push(EventListener::new(&media, "change", move |_| {
                    dispatch(&link, |a, l| preferences(a, l))
                }));
        }
        let link = l.clone();
        Timeout::new(3000, move || {
            dispatch(&link, |a, l| check_update(a, l, true))
        })
        .forget();
        reload(&mut app, l);
        app
    }
    fn rendered(&mut self, _: &Context<Self>, _: bool) {
        home::chat::rendered(self)
    }
    fn update(&mut self, ctx: &Context<Self>, msg: Msg) -> bool {
        (msg.0)(self, ctx.link());
        true
    }
    fn view(&self, ctx: &Context<Self>) -> Html {
        let l = ctx.link();
        let page = match self.section.as_str() {
            "files" | "bookmarks" => files::view(self, l),
            "tasks" => tasks::view(self, l),
            "settings" => settings::view(self, l),
            "tools" => tools::view(self, l),
            _ => home::view(self, l),
        };
        html! {<div class="flex h-screen w-screen overflow-hidden bg-background text-foreground">
            {sidebar(self,l)}
            <main class="flex min-w-0 flex-1 flex-col overflow-hidden">
                <div class="flex shrink-0 items-center justify-end px-3 pt-2">{bell(self,l)}</div>
                <div id="content" class="min-h-0 flex-1 overflow-y-auto overflow-x-hidden p-6 pt-2">{page}</div>
            </main>
            {overlays(self,l)}
        </div>}
    }
}

fn main() {
    yew::Renderer::<App>::with_root(document().get_element_by_id("root").unwrap()).render();
}
