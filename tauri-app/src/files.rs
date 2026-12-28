//! Account hub and file browser. Async responses are scoped to a tab and a
//! revision, so navigating away never replaces another folder's listing.
use crate::*;
use std::collections::{HashMap, HashSet};
pub(crate) mod hub;
mod operations;
mod preview;

#[derive(Default)]
pub struct State {
    tabs: Vec<Tab>,
    current: Option<usize>,
    serial: u32,
    hub: hub::Hub,
    menu: Option<(i32, i32, Value)>,
    dialog: Option<operations::Dialog>,
    bookmarks: Vec<Value>,
    dragging: bool,
}
#[derive(Default)]
struct Tab {
    id: u32,
    cloud: String,
    account: String,
    drive: String,
    title: String,
    crumbs: Vec<Value>,
    forward: Vec<Value>,
    items: Vec<Value>,
    recordings: bool,
    preview: Option<preview::Player>,
    layout: &'static str,
    sort: &'static str,
    reverse: bool,
    query: String,
    local: bool,
    selected: HashSet<String>,
    anchor: Option<usize>,
    selecting: bool,
    revision: u32,
    loading: bool,
    error: String,
    visible: usize,
    debounce: Option<Timeout>,
    thumbs: HashMap<String, String>,
    pending_uploads: HashMap<String, String>,
    upload_refresh: Option<Timeout>,
    hydrated: HashSet<String>,
}
impl Tab {
    fn context(&self) -> Value {
        json!({"driveId":self.drive,"cloudEnv":self.cloud,"homeAccountId":self.account})
    }
    fn folder(&self) -> &str {
        self.crumbs.last().map(|v| s(v, "id")).unwrap_or("root")
    }
    fn clear_selection(&mut self) {
        self.selected.clear();
        self.anchor = None;
    }
    fn sort_items(&mut self) {
        let (key, reverse) = (self.sort, self.reverse);
        #[cfg(target_arch = "wasm32")]
        let collator = {
            let options = js_sys::Object::new();
            let _ = js_sys::Reflect::set(&options, &"sensitivity".into(), &"base".into());
            js_sys::Intl::Collator::new(&js_sys::Array::new(), &options).compare()
        };
        self.items.sort_by(|a, b| {
            let order = match key {
                #[cfg(target_arch = "wasm32")]
                "modified" => {
                    let timestamp = |v: &Value| js_sys::Date::parse(s(v, "lastModified")) as i64;
                    timestamp(a).cmp(&timestamp(b))
                }
                #[cfg(not(target_arch = "wasm32"))]
                "modified" => s(a, "lastModified").cmp(s(b, "lastModified")),
                "size" => a["size"]
                    .as_u64()
                    .unwrap_or_default()
                    .cmp(&b["size"].as_u64().unwrap_or_default()),
                #[cfg(target_arch = "wasm32")]
                _ => collator
                    .call2(
                        &JsValue::UNDEFINED,
                        &s(a, "name").into(),
                        &s(b, "name").into(),
                    )
                    .ok()
                    .and_then(|v| v.as_f64())
                    .and_then(|n| n.partial_cmp(&0.0))
                    .unwrap_or(std::cmp::Ordering::Equal),
                #[cfg(not(target_arch = "wasm32"))]
                _ => s(a, "name")
                    .to_lowercase()
                    .cmp(&s(b, "name").to_lowercase()),
            };
            (b["isFolder"] == true)
                .cmp(&(a["isFolder"] == true))
                .then(if reverse { order.reverse() } else { order })
        });
    }
}

impl State {
    fn tab(&self) -> Option<&Tab> {
        self.tabs.get(self.current?)
    }
    fn active(&mut self) -> Option<&mut Tab> {
        self.tabs.get_mut(self.current?)
    }
    fn find(&mut self, id: u32) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|t| t.id == id)
    }
    fn focus(&mut self, index: Option<usize>) {
        self.current = index;
        self.menu = None;
        self.dialog = None;
        self.dragging = false;
        self.hub = Default::default();
    }
}
pub fn enter(a: &mut App, l: &Link) {
    a.files.menu = None;
    if let Ok(Some(storage)) = window().local_storage() {
        a.files.bookmarks = storage
            .get_item("shareonelist.bookmarks")
            .ok()
            .flatten()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
    }
    if let Some(tab) = a.files.active() {
        if !tab.error.is_empty() {
            load(tab, l)
        }
    }
}
pub fn event(a: &mut App, l: &Link, data: Value) {
    preview::event(a, l, data)
}
pub fn install(a: &mut App, l: &Link) {
    preview::install(a, l);
    listen(l, "tauri://drag-enter", |a, _, _| {
        a.files.dragging = a.section == "files"
    });
    listen(l, "tauri://drag-leave", |a, _, _| a.files.dragging = false);
    listen(l, "tauri://drag-drop", |a, l, v| {
        a.files.dragging = false;
        if a.section == "files" && a.files.dialog.is_none() {
            operations::upload(a, l, false, v["paths"].clone())
        }
    });
}
fn start(a: &mut App, l: &Link, mut tab: Tab) {
    if a.files.tabs.len() >= 10 {
        notify(a, l, "info", t("tabs.maxReached"));
        return;
    }
    a.files.serial += 1;
    tab.id = a.files.serial;
    tab.layout = "list";
    tab.sort = "name";
    if tab.preview.is_some() {
        preview::load(&mut tab, l)
    } else {
        load(&mut tab, l)
    }
    a.files.tabs.push(tab);
    a.files.focus(Some(a.files.tabs.len() - 1))
}
pub fn open(
    a: &mut App,
    l: &Link,
    cloud: &str,
    account: &str,
    drive: &str,
    title: &str,
    item: Value,
) {
    navigate(a, l, "files");
    let file = !item.is_null() && item["isFolder"] != true;
    let index = a.files.tabs.iter().position(|tab| {
        tab.account == account
            && tab.cloud == cloud
            && tab.drive == drive
            && !tab.recordings
            && match tab.preview.as_ref() {
                Some(p) => file && p.item["id"] == item["id"],
                None => !file,
            }
    });
    if let Some(i) = index {
        a.files.focus(Some(i));
        if !item.is_null() && !file {
            let tab = &mut a.files.tabs[i];
            tab.crumbs.clear();
            go(tab, l, item);
        }
        return;
    }
    let mut tab = Tab {
        cloud: cloud.into(),
        account: account.into(),
        drive: drive.into(),
        title: title.into(),
        ..Default::default()
    };
    if file {
        tab.title = s(&item, "name").into();
        let siblings = a
            .files
            .tab()
            .filter(|v| v.drive == drive)
            .map(|t| {
                t.items
                    .iter()
                    .filter(|i| preview::kind(i) == "image")
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        tab.preview = Some(preview::Player::new(item, siblings));
    } else if !item.is_null() {
        tab.crumbs.push(item)
    }
    start(a, l, tab)
}
fn close(a: &mut App, l: &Link, i: usize) {
    if i >= a.files.tabs.len() {
        return;
    }
    let mut tab = a.files.tabs.remove(i);
    if let Some(player) = tab.preview.as_mut() {
        preview::close(tab.id, player, l)
    }
    let current = a.files.current.and_then(|k| {
        if a.files.tabs.is_empty() {
            None
        } else {
            Some(if i < k {
                k - 1
            } else {
                k.min(a.files.tabs.len() - 1)
            })
        }
    });
    a.files.focus(current)
}
fn go(tab: &mut Tab, l: &Link, item: Value) {
    tab.crumbs.push(item);
    tab.forward.clear();
    tab.query.clear();
    load(tab, l)
}
fn back(a: &mut App, l: &Link, forward: bool) {
    let Some(tab) = a.files.active() else { return };
    if tab.preview.is_some() {
        if let Some(i) = a.files.current {
            close(a, l, i)
        }
        return;
    }
    if !tab.query.is_empty() {
        tab.query.clear()
    } else if forward {
        let Some(v) = tab.forward.pop() else { return };
        tab.crumbs.push(v)
    } else if let Some(v) = tab.crumbs.pop() {
        tab.forward.push(v)
    } else {
        let acc = a
            .accounts
            .iter()
            .find(|v| v["homeAccountId"] == tab.account && v["cloudType"] == tab.cloud)
            .cloned();
        a.files.focus(None);
        if let Some(acc) = acc {
            hub::select(a, l, acc)
        }
        return;
    }
    load(tab, l)
}
fn load(tab: &mut Tab, l: &Link) {
    tab.debounce = None;
    tab.upload_refresh = None;
    tab.hydrated.clear();
    tab.revision += 1;
    tab.loading = true;
    tab.error.clear();
    tab.visible = 200;
    tab.clear_selection();
    tab.items.clear();
    tab.thumbs.clear();
    let (id, rev) = (tab.id, tab.revision);
    let mut args = tab.context();
    let cmd = if tab.recordings {
        "get_meeting_recordings"
    } else if !tab.query.trim().is_empty() {
        args["query"] = json!(tab.query.trim());
        args["scope"] = json!(if tab.local { "local" } else { "global" });
        if tab.local {
            args["itemId"] = json!(tab.folder())
        }
        "search_files"
    } else {
        args["itemId"] = json!(tab.folder());
        "list_files"
    };
    request(l, cmd, args, move |a, l, r| {
        let Some(tab) = a.files.find(id).filter(|t| t.revision == rev) else {
            return;
        };
        tab.loading = false;
        let data = match r {
            Err(e) => {
                tab.error = e;
                return;
            }
            Ok(v) => v,
        };
        if tab.recordings {
            tab.items = list(&data)
                .iter()
                .map(|r| {
                    let mut item = r["item"].clone();
                    for k in ["driveId", "sourceType", "sourceName"] {
                        item[k] = r[k].clone()
                    }
                    item
                })
                .collect();
        } else {
            tab.items = list(&data).to_vec();
            tab.sort_items();
            let path = tab
                .crumbs
                .iter()
                .map(|v| s(v, "name"))
                .collect::<Vec<_>>()
                .join("/");
            let mut args = tab.context();
            args["accountId"] = json!(tab.account);
            let items:Vec<Value>=tab.items.iter().map(|v|{
                let name=s(v,"name");
                let full=if cmd=="search_files"{crate::home::path(v)}else if path.is_empty(){name.into()}else{format!("{path}/{name}")};
                json!({"name":name,"path":full,"itemId":v["id"],"kind":if v["isFolder"]==true{"folder"}else{"file"}})
            }).collect();
            let record = if cmd == "list_files" {
                args["folderPath"] = json!(path);
                args["folderName"] = json!(tab
                    .crumbs
                    .last()
                    .map(|v| s(v, "name"))
                    .unwrap_or(&tab.title));
                args["folderItemId"] = json!(tab.folder());
                args["items"] = json!(items);
                "catalog_record_browse"
            } else {
                args["hits"] = json!(items);
                args["source"] = json!("search");
                args["question"] = json!(tab.query);
                "catalog_record_hits"
            };
            if !items.is_empty() {
                request(l, record, args, |_, _, _| {})
            }
        }
        thumbnails(tab, l)
    });
}

// Only request metadata for visible rows. Drop responses for stale folders.
fn thumbnails(tab: &mut Tab, l: &Link) {
    let (id, rev) = (tab.id, tab.revision);
    let mut jobs = Vec::new();
    for item in tab.items.iter().take(tab.visible) {
        let key = s(item, "id").to_owned();
        if !tab.hydrated.insert(key.clone()) {
            continue;
        }
        let args = json!({"driveId":item["driveId"].as_str().unwrap_or(&tab.drive),"cloudEnv":tab.cloud,"itemId":key});
        let file_type = file_icon(item).0;
        if matches!(file_type, "file-image" | "file-video") {
            let fallback = if file_type == "file-image" {
                s(item, "downloadUrl").to_owned()
            } else {
                String::new()
            };
            jobs.push((key.clone(), args.clone(), Some(fallback)));
        }
        if item["size"].is_null() && !tab.recordings {
            jobs.push((key, args, None));
        }
    }
    if jobs.is_empty() {
        return;
    }
    let link = l.clone();
    spawn_local(async move {
        let mut queue = jobs.into_iter();
        while queue.len() > 0 {
            let results = futures_util::future::join_all(queue.by_ref().take(6).map(
                |(key, args, fallback)| async move {
                    let cmd = if fallback.is_some() {
                        "get_thumbnail_url"
                    } else {
                        "get_item_size"
                    };
                    let result = invoke(cmd, args).await.unwrap_or_default();
                    (key, result, fallback)
                },
            ))
            .await;
            if !link.get_component().is_some_and(|a| {
                a.files
                    .tabs
                    .iter()
                    .any(|tab| tab.id == id && tab.revision == rev)
            }) {
                break;
            }
            dispatch(&link, move |a, _| {
                let Some(tab) = a.files.find(id).filter(|t| t.revision == rev) else {
                    return;
                };
                for (key, data, fallback) in results {
                    if let Some(fallback) = fallback {
                        let url = data.as_str().unwrap_or(&fallback);
                        if url.starts_with("https://") {
                            tab.thumbs.insert(key, url.to_owned());
                        }
                    } else if data.is_u64() {
                        if let Some(item) = tab.items.iter_mut().find(|v| v["id"] == key) {
                            item["size"] = data;
                        }
                    }
                }
            });
        }
    })
}
fn file_icon(v: &Value) -> (&'static str, &'static str) {
    if v["isFolder"] == true {
        return ("folder", "text-yellow-500");
    }
    let name = s(v, "name").to_lowercase();
    let ext = name.rsplit_once('.').map(|s| s.1).unwrap_or("");
    let mime = s(v, "mimeType").to_ascii_lowercase();
    if mime.starts_with("image/")
        || matches!(
            ext,
            "png" | "jpg" | "jpeg" | "gif" | "bmp" | "svg" | "webp" | "ico" | "tiff" | "heic"
        )
    {
        ("file-image", "text-emerald-500")
    } else if mime.starts_with("video/") || preview::kind(v) == "video" {
        ("file-video", "text-purple-500")
    } else if mime.starts_with("audio/")
        || matches!(
            ext,
            "mp3" | "wav" | "flac" | "aac" | "ogg" | "wma" | "m4a" | "opus"
        )
    {
        ("file-audio", "text-pink-500")
    } else if mime.contains("zip")
        || mime.contains("compressed")
        || matches!(ext, "zip" | "rar" | "7z" | "tar" | "gz" | "bz2" | "xz")
    {
        ("file-archive", "text-amber-600")
    } else if mime == "application/pdf" || ext == "pdf" {
        ("file-text", "text-red-500")
    } else if mime.contains("wordprocessing")
        || mime.contains("msword")
        || matches!(ext, "doc" | "docx" | "odt" | "rtf")
    {
        ("file-text", "text-blue-600")
    } else if mime.contains("spreadsheet")
        || mime.contains("excel")
        || matches!(ext, "xls" | "xlsx" | "ods" | "csv")
    {
        ("file-spreadsheet", "text-green-600")
    } else if mime.contains("presentation")
        || mime.contains("powerpoint")
        || matches!(ext, "ppt" | "pptx" | "odp")
    {
        ("presentation", "text-orange-500")
    } else if matches!(
        ext,
        "ts" | "tsx"
            | "js"
            | "jsx"
            | "py"
            | "rs"
            | "java"
            | "c"
            | "cpp"
            | "h"
            | "hpp"
            | "cs"
            | "go"
            | "rb"
            | "php"
            | "html"
            | "css"
            | "scss"
            | "json"
            | "yaml"
            | "yml"
            | "toml"
            | "xml"
            | "sh"
            | "sql"
            | "kt"
            | "swift"
    ) {
        ("file-code", "text-cyan-600")
    } else if mime.starts_with("text/") || matches!(ext, "txt" | "md" | "markdown") {
        ("file-type-2", "text-slate-500")
    } else {
        ("file", "text-blue-500")
    }
}
fn activate(a: &mut App, l: &Link, item: Value) {
    if let Some(tab) = a
        .files
        .active()
        .filter(|t| !t.recordings && !t.query.trim().is_empty())
    {
        let parent = &item["parentReference"];
        let id = s(parent, "id");
        if !id.is_empty() {
            tab.query.clear();
            if id == tab.folder() {
                load(tab, l)
            } else if id == "root" {
                tab.crumbs.clear();
                tab.forward.clear();
                load(tab, l)
            } else {
                go(
                    tab,
                    l,
                    json!({"id":id,"name":parent["name"].as_str().unwrap_or("/")}),
                )
            }
            return;
        }
    }
    open_item(a, l, item)
}
fn open_item(a: &mut App, l: &Link, v: Value) {
    a.files.menu = None;
    let Some(tab) = a.files.active() else { return };
    if v["isFolder"] == true {
        go(tab, l, v);
        return;
    }
    if preview::kind(&v).is_empty() {
        operations::download(a, l, vec![v]);
        return;
    }
    let drive = v["driveId"].as_str().unwrap_or(&tab.drive).to_owned();
    let (cloud, acc) = (tab.cloud.clone(), tab.account.clone());
    open(a, l, &cloud, &acc, &drive, "", v);
}
fn select(tab: &mut Tab, index: usize, shift: bool, toggle: bool) {
    if let Some(start) = tab.anchor.filter(|i| shift && *i != index) {
        let checked = tab
            .items
            .get(start)
            .is_some_and(|item| tab.selected.contains(s(item, "id")));
        for item in tab
            .items
            .iter()
            .take(index.max(start) + 1)
            .skip(index.min(start))
        {
            if checked {
                tab.selected.insert(s(item, "id").into());
            } else {
                tab.selected.remove(s(item, "id"));
            }
        }
    } else if let Some(item) = tab.items.get(index) {
        let id = s(item, "id");
        if !toggle {
            tab.selected.clear()
        }
        if !tab.selected.remove(id) {
            tab.selected.insert(id.to_owned());
        }
        tab.anchor = Some(index);
    }
}

pub fn keydown(a: &mut App, l: &Link, e: &KeyboardEvent) {
    if e.key() == "Escape" {
        a.files.menu = None;
        if a.files.dialog.take().is_some() {
            return;
        }
        a.files.hub.modal = "";
        if let Some(player) = a.files.active().and_then(|tab| tab.preview.as_mut()) {
            preview::stop(player, l);
            return;
        }
        if let Some(tab) = a.files.active() {
            tab.clear_selection();
            tab.selecting = false
        }
        return;
    }
    if a.files.dialog.is_some() || a.files.hub.modal != "" {
        return;
    }
    let Some(tab) = a.files.active() else { return };
    let ctrl = e.ctrl_key() || e.meta_key();
    if tab.preview.is_some() {
        match e.key().as_str() {
            "ArrowLeft" => preview::adjacent(tab, l, false),
            "ArrowRight" => preview::adjacent(tab, l, true),
            "w" if ctrl => back(a, l, false),
            _ => {}
        }
        return;
    }
    let chosen = tab
        .items
        .iter()
        .find(|v| tab.selected.contains(s(v, "id")))
        .cloned();
    match e.key().as_str() {
        "a" if ctrl => {
            e.prevent_default();
            tab.selected = tab.items.iter().map(|v| s(v, "id").into()).collect()
        }
        "w" if ctrl => {
            if let Some(i) = a.files.current {
                close(a, l, i)
            }
        }
        "t" if ctrl => a.files.focus(None),
        "N" | "n" if ctrl && e.shift_key() && !tab.recordings => {
            e.prevent_default();
            operations::action(a, l, "createFolder", Value::Null)
        }
        "F5" => {
            e.prevent_default();
            load(tab, l)
        }
        "Backspace" => back(a, l, false),
        "ArrowLeft" | "ArrowRight" if e.alt_key() => back(a, l, e.key() == "ArrowRight"),
        "Enter" | "Delete" | "F2"
            if tab.selected.len() == 1 && (!tab.recordings || e.key() == "Enter") =>
        {
            if let Some(v) = chosen {
                match e.key().as_str() {
                    "Enter" => activate(a, l, v),
                    "F2" => operations::action(a, l, "rename", v),
                    _ => operations::action(a, l, "delete", v),
                }
            }
        }
        _ => {}
    }
}

pub fn view(a: &App, l: &Link) -> Html {
    if a.section == "bookmarks" {
        return operations::bookmarks(a, l);
    }
    let f = &a.files;
    html! {<div class="flex h-full flex-col gap-3" onclick={click(l,|a,_|a.files.menu=None)}>
        if !f.tabs.is_empty(){
        <div class="flex shrink-0 items-center overflow-x-auto border-b">
        {for f.tabs.iter().enumerate().map(|(i,v)|html!{
            <div class={classes!("flex","items-center","rounded-t-lg","px-2","text-sm",if f.current==Some(i){"bg-muted text-primary"}else{"text-muted-foreground hover:bg-accent"})}>
                <button class="flex max-w-44 items-center gap-2 truncate py-2" onclick={click(l,move|a,_|a.files.focus(Some(i)))}>{icon(if v.recordings{"video"}else if v.preview.is_some(){"file"}else{"folder"},16)}<span class="truncate">{&v.title}</span></button>
                <button class="icon-btn" title={t("tabs.close")} onclick={click(l,move|a,l|close(a,l,i))}>{icon("x",14)}</button>
            </div>
        })}
        <button class="icon-btn" title={t("tabs.newTab")} onclick={click(l,|a,_|a.files.focus(None))}>{icon("plus",18)}</button></div>
        }
        <div class="relative min-h-0 flex-1">

            {for f.tabs.iter().enumerate().map(|(index,tab)|html!{
                <div key={tab.id} class={classes!("absolute","inset-0","overflow-y-auto",(f.current!=Some(index)).then_some("hidden"))}>
                    {if tab.preview.is_some(){preview::view(a,l,tab)}else{browser(tab,l)}}
                </div>
            })}
            if f.current.is_none(){<div class="absolute inset-0 overflow-y-auto">{hub::view(a,l)}</div>}
        </div>
        if f.dragging && f.tab().is_some_and(|v|!v.recordings&&v.preview.is_none()) {<div class="pointer-events-none fixed inset-8 z-50 grid place-content-center rounded-xl border-2 border-dashed border-primary bg-background/90 text-xl">{t("files.dropToUpload")}</div>}
        {operations::overlays(a,l)}
    </div>}
}

fn browser(tab: &Tab, l: &Link) -> Html {
    let filter = tab.query.trim().to_lowercase();
    let matches: Vec<_> = tab
        .items
        .iter()
        .enumerate()
        .filter(|(_, v)| {
            !tab.recordings
                || t(if v["sourceType"] == "own" {
                    "recordings.sourceOwn"
                } else {
                    "recordings.sourceShared"
                })
                .to_lowercase()
                .contains(&filter)
                || ["name", "sourceName"]
                    .iter()
                    .any(|k| s(v, k).to_lowercase().contains(&filter))
        })
        .collect();
    let list_view = tab.layout == "list";
    html! {<section class="flex h-full flex-col gap-2 text-sm">
        <div class="flex flex-wrap items-center gap-1">
            <button title={t("files.back")} class="icon-btn" onclick={click(l,|a,l|back(a,l,false))}>{icon("arrow-left",18)}</button>
            if !tab.recordings{
                <button title={t("files.forward")} class="icon-btn" disabled={tab.forward.is_empty()} onclick={click(l,|a,l|back(a,l,true))}>{icon("arrow-right",18)}</button>
            }
            <button title={t("files.refresh")} class="icon-btn" onclick={click(l,|a,l|if let Some(t)=a.files.active(){load(t,l)})}>{icon("refresh-cw",16)}</button>
            <div class="flex min-w-32 flex-1 items-center overflow-x-auto whitespace-nowrap">
                {for std::iter::once(tab.title.as_str()).chain(tab.crumbs.iter().map(|v|s(v,"name"))).enumerate().map(|(i,name)|html!{
                    <><button class="rounded px-2 py-1 hover:bg-muted" onclick={click(l,move |a,l|if let Some(tab)=a.files.active(){
                        tab.crumbs.truncate(i);tab.forward.clear();tab.query.clear();load(tab,l)
                    })}>{name}</button>{icon("chevron-right",14)}</>
                })}
            </div>
            if !tab.recordings {
                <select class="field" onchange={change(l,|a,l,v|if let Some(tab)=a.files.active(){tab.local=v=="local";if !tab.query.is_empty(){load(tab,l)}})}>
                    <option value="global" selected={!tab.local}>{t("search.modeGlobal")}</option><option value="local" selected={tab.local}>{t("search.modeLocal")}</option>
                </select>
            }
            <input class="field w-56" type="search" value={tab.query.clone()} placeholder={t(if tab.recordings{"recordings.filterPlaceholder"}else{"search.placeholder"})}
                oninput={input(l,|a,l,v|if let Some(tab)=a.files.active(){
                    tab.query=v;
                    if !tab.recordings{
                        tab.revision+=1;let id=tab.id;let link=l.clone();
                        tab.debounce=Some(Timeout::new(300,move||dispatch(&link,move |a,l|if let Some(tab)=a.files.find(id){load(tab,l)})));
                    }
                })}/>
        </div>
        <div class="flex flex-wrap items-center gap-2">
            if !tab.recordings{
                <button class="btn" onclick={click(l,|a,l|operations::action(a,l,"createFolder",Value::Null))}>{icon("folder-plus",16)}{t("files.newFolder")}</button>
                {for [(false,"upload","fileOps.uploadFiles"),(true,"folder-up","fileOps.uploadFolder")].into_iter().map(|(dir,symbol,key)|html!{
                    <button class="btn" onclick={click(l,move |a,l|operations::upload(a,l,dir,Value::Null))}>{icon(symbol,16)}{t(key)}</button>
                })}
                <button class={if tab.selecting{"primary"}else{"btn"}} onclick={click(l,|a,_|if let Some(tab)=a.files.active(){tab.selecting=!tab.selecting;tab.clear_selection()})}>{icon("check-square",16)}{t("files.selectionMode")}</button>
                if tab.selecting||tab.selected.len()>1{
                    <button class="primary" disabled={tab.selected.is_empty()} onclick={click(l,|a,l|if let Some(tab)=a.files.tab(){
                        let chosen=tab.items.iter().filter(|v|tab.selected.contains(s(v,"id"))).cloned().collect();
                        operations::download(a,l,chosen)
                    })}>{icon("download",16)}{t("files.downloadSelected")}{format!(" ({})",tab.selected.len())}</button>
                }
            }
            <div class="ml-auto flex rounded-lg border p-0.5">
                {for [("list","list","files.layoutList"),("grid","grid-2x2","files.layoutGrid"),("gallery","gallery-horizontal","files.layoutGallery")].into_iter().filter(|(id,_,_)|!tab.recordings||*id!="gallery").map(|(id,sym,key)|html!{
                    <button class={classes!("icon-btn",(tab.layout==id).then_some("bg-muted text-primary"))} title={t(key)} onclick={click(l,move |a,l|if let Some(tab)=a.files.active(){tab.layout=id;thumbnails(tab,l)})}>{icon(sym,17)}</button>
                })}
            </div>
        </div>
        <div class="min-h-0 flex-1 overflow-y-auto rounded-lg border">
        if tab.loading {<div class="flex justify-center gap-3 p-12">{icon("loader-2",20)}{t(if tab.recordings{"recordings.loading"}else if !tab.query.is_empty(){"search.searching"}else{"preview.loading"})}</div>}
        else if !tab.error.is_empty(){<div class="space-y-3 p-8 text-center"><p class="text-destructive">{&tab.error}</p><button class="btn" onclick={click(l,|a,l|if let Some(t)=a.files.active(){load(t,l)})}>{t("errors.retryAction")}</button></div>}
        else if matches.is_empty(){<p class="p-12 text-center text-muted-foreground">{t(match (tab.recordings,tab.query.is_empty()){(true,true)=>"recordings.empty",(true,false)=>"recordings.noMatches",(false,true)=>"files.emptyFolder",_=>"search.noResults"})}</p>}
        else{
            if list_view{
            <div class="sticky top-0 z-10 flex items-center gap-3 border-b bg-card px-3 py-2 text-xs text-muted-foreground">
            if tab.selecting {<input type="checkbox" checked={tab.selected.len()==tab.items.len()} onchange={change(l,|a,_,v|if let Some(tab)=a.files.active(){
                tab.clear_selection();if v=="true"{tab.selected=tab.items.iter().map(|v|s(v,"id").into()).collect()}
            })}/>}
            {for [("name","flex-1"),("size","w-28"),("modified","w-44")].into_iter().map(|(key,width)|html!{
                <button class={classes!("flex","items-center","gap-1",width)} onclick={click(l,move|a,_|if let Some(tab)=a.files.active(){
                    tab.reverse=if tab.sort==key{!tab.reverse}else{key!="name"};tab.sort=key;tab.sort_items();tab.anchor=None
                })}>{t(&format!("fileBrowser.{key}"))}if tab.sort==key{{icon(if tab.reverse{"arrow-down"}else{"arrow-up"},13)}}</button>
            })}
            <div class="w-8"></div></div>}
            <div class={match tab.layout{"list"=>"divide-y","grid"=>"grid grid-cols-3 gap-3 p-3 md:grid-cols-5 xl:grid-cols-7",_=>"grid grid-cols-2 gap-4 p-3 lg:grid-cols-3"}}>
                {for matches.iter().take(tab.visible).map(|(i,v)|row(tab,l,*i,v))}
            </div>
            if matches.len()>tab.visible{<button class="btn m-3" onclick={click(l,|a,l|if let Some(t)=a.files.active(){t.visible+=200;thumbnails(t,l)})}>{t("files.loadMore")}</button>}
        }
        </div>
    </section>}
}
fn row(tab: &Tab, l: &Link, i: usize, v: &Value) -> Html {
    let key = s(v, "id");
    let selected = tab.selected.contains(key);
    let list_view = tab.layout == "list";
    let item = v.clone();
    let menu = handler(l, move |a, l, e: MouseEvent| {
        e.stop_propagation();
        e.prevent_default();
        if item["sourceType"].is_string() {
            open_item(a, l, item.clone())
        } else {
            a.files.menu = Some((e.client_x(), e.client_y(), item.clone()));
        }
    });
    let item = v.clone();
    let open = click(l, move |a, l| activate(a, l, item.clone()));
    let item = v.clone();
    let thumb = tab.thumbs.get(key);
    let (symbol, color) = file_icon(v);
    let tab_id = tab.id;
    let failed = key.to_owned();
    html! {<div class={classes!("group","flex","cursor-pointer","items-center","gap-3","px-3","py-2","hover:bg-accent",(!list_view).then_some("relative flex-col rounded-lg border"),selected.then_some("bg-primary/10"))}
        onclick={handler(l,move |a,l,e:MouseEvent|if let Some(tab)=a.files.active(){
            let toggle=tab.selecting||e.ctrl_key()||e.meta_key();
            if item["isFolder"]==true && !toggle && !e.shift_key() && tab.query.trim().is_empty(){
                go(tab,l,item.clone())
            }else{select(tab,i,e.shift_key()&&!tab.recordings,toggle&&!tab.recordings)}
        })} ondblclick={open.clone()} oncontextmenu={menu.clone()}>
        if tab.selecting {<input type="checkbox" checked={selected} readonly=true/>}
        if let Some(url)=thumb {<img loading="lazy" class={match tab.layout{"list"=>"h-5 w-5 shrink-0 rounded object-cover","grid"=>"h-20 w-full object-contain",_=>"h-44 w-full object-contain"}} src={url.clone()} alt=""
            onerror={handler(l,move|a,_,_:Event|if let Some(t)=a.files.find(tab_id){t.thumbs.remove(&failed);})}/>}
        else {<span class={color}>{icon(symbol,if list_view{20}else if tab.layout=="grid"{48}else{80})}</span>}
        <div class={if list_view{"min-w-0 flex-1"}else{"w-full text-center"}}>
            <div class="truncate" title={s(v,"name").to_owned()}>{s(v,"name")}</div>
            if tab.recordings {<small class="text-muted-foreground">{t(if v["sourceType"]=="own"{"recordings.sourceOwn"}else{"recordings.sourceShared"})}{" · "}{s(v,"sourceName")}</small>}
            else if !tab.query.is_empty(){<small class="block truncate text-muted-foreground">{crate::home::path(v)}</small>}
        </div>
        if list_view{
            <span class="w-28 text-xs text-muted-foreground">{v["size"].as_u64().map(size).unwrap_or_else(||"—".into())}</span>
            <span class="w-44 text-xs text-muted-foreground">{date(s(v,"lastModified"))}</span>
        }
        if tab.recordings && s(v,"webUrl").starts_with("https://"){
            <button title={t("preview.openInBrowser")} class={classes!("icon-btn",(!list_view).then_some("absolute right-10 top-1 bg-card/80"))} onclick={handler(l,{
                let url=s(v,"webUrl").to_owned();
                move |_,l,e:MouseEvent|{e.stop_propagation();call(l,"plugin:shell|open",json!({"path":url}),|_,_,_|{})}
            })}>{icon("external-link",16)}</button>
        }
        <button class={classes!("icon-btn","w-8",(!list_view).then_some("absolute right-1 top-1 bg-card/80"))} title={t(if tab.recordings{"recordings.play"}else{"files.title"})} onclick={menu}>{icon(if tab.recordings{"play"}else{"ellipsis"},16)}</button>
    </div>}
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn document_icons_use_extensions_and_mime() {
        assert_eq!(
            file_icon(&json!({"name":"budget.XLSX"})).0,
            "file-spreadsheet"
        );
        assert_eq!(
            file_icon(&json!({"name":"clip","mimeType":"video/mp4"})).0,
            "file-video"
        );
        assert_eq!(
            file_icon(&json!({"name":"docs.pdf","isFolder":true})).0,
            "folder"
        );
    }
    #[test]
    fn folder_first_and_range() {
        let mut t = Tab {
            items: vec![
                json!({"id":"1","size":1}),
                json!({"id":"2","size":10}),
                json!({"id":"3","isFolder":true}),
            ],
            sort: "size",
            reverse: true,
            ..Default::default()
        };
        t.sort_items();
        assert_eq!(t.items[0]["id"], "3");
        assert_eq!(t.items[1]["id"], "2");
        select(&mut t, 2, false, false);
        select(&mut t, 0, true, false);
        assert_eq!(t.selected.len(), 3);
        select(&mut t, 1, false, true);
        assert!(!t.selected.contains("2"));
        select(&mut t, 0, true, true);
        assert_eq!(t.selected, HashSet::from(["1".to_owned()]));
    }
}

pub fn uploaded(a: &mut App, l: &Link, task_id: &str) {
    for tab in &mut a.files.tabs {
        let Some(folder) = tab.pending_uploads.remove(task_id) else {
            continue;
        };
        if tab.folder() != folder || !tab.query.trim().is_empty() {
            continue;
        }
        let id = tab.id;
        let link = l.clone();
        tab.upload_refresh = Some(Timeout::new(450, move || {
            dispatch(&link, move |a, l| {
                if let Some(tab) = a
                    .files
                    .find(id)
                    .filter(|t| t.folder() == folder && t.query.trim().is_empty())
                {
                    load(tab, l)
                }
            })
        }));
        break;
    }
}
