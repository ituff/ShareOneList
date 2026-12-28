use super::*;
use gloo_timers::future::TimeoutFuture;
use web_sys::{HtmlIFrameElement, MessageEvent};

#[derive(Default)]
pub(super) struct Player {
    pub item: Value,
    siblings: Vec<Value>,
    url: String,
    content: String,
    embed: bool,
    err: String,
    blocked: bool,
    capture: String,
    stream: Option<StreamProgress>,
    exporting: bool,
    dialog: bool,
    request: String,
    minutes: String,
    status: String,
}

#[derive(Default)]
struct StreamProgress {
    // The player can announce a new capture while this download is running.
    capture: String,
    progress: Value,
}

impl StreamProgress {
    fn segments(&self) -> Option<(u64, u64)> {
        let v = &self.progress;
        match (v["done"].as_u64(), v["total"].as_u64()) {
            (Some(done), Some(total)) if total > 0 => Some((done.min(total), total)),
            _ => None,
        }
    }

    fn cancel(&self, id: u32) {
        if !self.capture.is_empty() {
            if let Some(w) = frame(id) {
                send(&w, json!({"type":"SOL_CANCEL","captureId":self.capture}))
            }
        }
    }

    fn label(&self) -> String {
        let v = &self.progress;
        match s(v, "phase") {
            "manifest" => t("preview.streamManifest"),
            "parsing" => t("preview.streamParsing"),
            "retry" => {
                let retry = tr(
                    "preview.streamRetry",
                    &[
                        ("seconds", &v["seconds"].to_string()),
                        ("attempt", &v["attempt"].to_string()),
                    ],
                );
                match v["status"].as_u64() {
                    Some(code) if code > 0 => format!("HTTP {code} · {retry}"),
                    _ => retry,
                }
            }
            "repair" => tr(
                "preview.streamRepair",
                &[("count", &v["count"].to_string())],
            ),
            "muxing" => t("preview.streamMuxing"),
            "building" => t("preview.streamBuilding"),
            "saving" => t("preview.streamSaving"),
            "segments" => t("preview.streamSegments"),
            _ => t("preview.streamPreparing"),
        }
    }

    fn view(&self) -> Html {
        let segments = self.segments();
        let percent = segments.map(|(done, total)| done as u128 * 100 / total as u128);
        html! {
            <div class="shrink-0 space-y-1.5 border-b px-3 py-2 text-xs">
                <div class="flex flex-wrap items-center gap-x-3 gap-y-1">
                    <span>{self.label()}</span>
                    if let (Some((done, total)), Some(percent)) = (segments, percent) {
                        <span class="tabular-nums text-muted-foreground">{format!("{done} / {total}")}</span>
                        <strong class="tabular-nums">{format!("{percent}%")}</strong>
                    }
                    <span class="ml-auto text-muted-foreground">{t("preview.streamKeepOpen")}</span>
                </div>
                <div role="progressbar" aria-label={t("preview.streamDownload")}
                    aria-valuenow={percent.map(|n| n.to_string())}
                    class="h-1.5 overflow-hidden rounded bg-muted">
                    if let Some(percent) = percent {
                        <div class="h-full rounded bg-blue-600 transition-[width]" style={format!("width:{percent}%")}></div>
                    } else {
                        <div class="h-full w-1/3 rounded bg-blue-600 motion-safe:animate-[stream-pending_1.2s_ease-in-out_infinite_alternate]"></div>
                    }
                </div>
            </div>
        }
    }
}

pub(super) fn kind(item: &Value) -> &'static str {
    let name = s(item, "name").to_lowercase();
    if item["isFolder"] == true {
        return "";
    }
    match name.rsplit_once('.').map(|v| v.1).unwrap_or_default() {
        "png" | "jpg" | "jpeg" | "gif" | "bmp" | "svg" | "webp" => "image",
        "docx" | "doc" | "xlsx" | "xls" | "pptx" | "ppt" | "pdf" => "doc",
        "mp4" | "mkv" | "avi" | "mov" | "wmv" | "webm" | "m4v" | "3gp" | "flv" => "video",
        "txt" | "md" | "markdown" | "log" | "ini" | "cfg" | "conf" | "csv" | "ts" | "tsx"
        | "js" | "jsx" | "py" | "rs" | "java" | "c" | "cpp" | "h" | "hpp" | "cs" | "go" | "rb"
        | "php" | "html" | "css" | "scss" | "json" | "yaml" | "yml" | "toml" | "xml" | "sh"
        | "sql" | "kt" | "swift" => "text",
        _ => "",
    }
}
impl Player {
    pub fn new(item: Value, siblings: Vec<Value>) -> Self {
        Self {
            item,
            siblings,
            ..Default::default()
        }
    }
}
fn player(a: &mut App, id: u32) -> Option<&mut Player> {
    a.files.find(id)?.preview.as_mut()
}
pub(super) fn adjacent(tab: &mut Tab, l: &Link, next: bool) {
    let Some(p) = tab.preview.as_mut() else {
        return;
    };
    let Some(i) = p.siblings.iter().position(|v| v["id"] == p.item["id"]) else {
        return;
    };
    let len = p.siblings.len();
    let i = if next {
        (i + 1) % len
    } else {
        (i + len - 1) % len
    };
    p.item = p.siblings[i].clone();
    tab.title = s(&p.item, "name").into();
    load(tab, l)
}
pub(super) fn load(tab: &mut Tab, l: &Link) {
    let mut args = tab.context();
    let Some(p) = tab.preview.as_mut() else {
        return;
    };
    tab.revision += 1;
    let (id, revision) = (tab.id, tab.revision);
    args["itemId"] = p.item["id"].clone();
    let ty = kind(&p.item);
    p.url.clear();
    p.err.clear();
    p.content.clear();
    p.embed = false;
    p.capture.clear();
    tab.loading = false;
    if ty == "image" && !s(&p.item, "downloadUrl").is_empty() {
        p.url = s(&p.item, "downloadUrl").into();
        return;
    }
    if ty == "video" {
        request(l, "probe_download_allowed", args.clone(), move |a, _, r| {
            if let Some(p) = player(a, id) {
                p.blocked = matches!(r,Ok(v) if v==false)
            }
        });
    }
    tab.loading = true;
    request(
        l,
        if ty == "text" {
            "get_text_content"
        } else {
            "get_preview_url"
        },
        args,
        move |a, _, r| {
            let Some(tab) = a.files.find(id).filter(|t| t.revision == revision) else {
                return;
            };
            tab.loading = false;
            let Some(p) = tab.preview.as_mut() else {
                return;
            };
            match r {
                Ok(v) if ty == "text" => p.content = text(&v).into(),
                Ok(v) => {
                    p.url = text(&v).into();
                    p.embed = true
                }
                Err(_) if ty == "video" && !s(&p.item, "downloadUrl").is_empty() => {
                    p.url = s(&p.item, "downloadUrl").into()
                }
                Err(_) if ty != "text" && !s(&p.item, "webUrl").is_empty() => {
                    let url = s(&p.item, "webUrl");
                    p.url = format!("{}{}web=1", url, if url.contains('?') { "&" } else { "?" });
                    p.embed = true;
                }
                Err(e) => p.err = e,
            }
        },
    )
}

fn frame(id: u32) -> Option<web_sys::Window> {
    document()
        .get_element_by_id(&format!("preview-{id}"))?
        .dyn_into::<HtmlIFrameElement>()
        .ok()?
        .content_window()
}
fn send(frame: &web_sys::Window, message: Value) {
    if let Ok(v) = js_sys::JSON::parse(&message.to_string()) {
        let _ = frame.post_message(&v, "*");
    }
}
fn message(e: &Event, id: u32) -> Option<Value> {
    let event = e.dyn_ref::<MessageEvent>()?;
    let expected = frame(id)?;
    if !js_sys::Object::is(&event.source()?.into(), &expected) {
        return None;
    }
    let data: Value = serde_wasm_bindgen::from_value(event.data()).ok()?;
    s(&data, "type").starts_with("SOL_").then_some(data)
}
pub(super) fn install(a: &mut App, l: &Link) {
    let link = l.clone();
    a.listeners
        .push(EventListener::new(&window(), "message", move |e| {
            // Resolve by the source window rather than the currently visible tab.
            // Only the owning frame may advance a recording or answer a transcript request.
            let received = link.get_component().and_then(|a| {
                a.files
                    .tabs
                    .iter()
                    .filter(|tab| tab.preview.is_some())
                    .find_map(|tab| message(e, tab.id).map(|v| (tab.id, v)))
            });
            let Some((id, v)) = received else { return };
            dispatch(&link, move |a, l| {
                let Some(p) = player(a, id) else { return };
                if v["type"] == "SOL_CAPTURED" {
                    p.capture = s(&v, "captureId").into();
                    return;
                }
                let Some(stream) = p.stream.as_mut() else {
                    return;
                };
                if stream.capture.is_empty() || v["captureId"] != stream.capture {
                    return;
                }
                match s(&v, "type") {
                    "SOL_PROGRESS" => stream.progress = v,
                    "SOL_DONE" => {
                        p.stream = None;
                        notify(a, l, "success", t("preview.streamDone"))
                    }
                    "SOL_ERROR" => {
                        p.stream = None;
                        notify(
                            a,
                            l,
                            "error",
                            if v["isDrm"] == true {
                                t("preview.streamDrm")
                            } else {
                                format!("{} {}", t("preview.streamFailed"), s(&v, "message"))
                            },
                        )
                    }
                    _ => {}
                }
            })
        }));
}

async fn ask_frame(id: u32, mut request: Value, timeout: u32) -> Option<Value> {
    let frame = frame(id)?;
    let rid = format!("{id}-{}-{}", js_sys::Date::now(), js_sys::Math::random());
    request["requestId"] = json!(rid);
    let response = std::rc::Rc::new(std::cell::RefCell::new(None));
    let out = response.clone();
    let _listener = EventListener::new(&window(), "message", move |e| {
        if let Some(v) = message(e, id) {
            if v["requestId"] == rid {
                out.replace(Some(v));
            }
        }
    });
    send(&frame, request);
    for _ in 0..timeout / 100 {
        TimeoutFuture::new(100).await;
        if let Some(value) = response.take() {
            return Some(value);
        }
    }
    None
}
async fn transcript(id: u32, args: Value, save: Option<Value>) -> Result<Value, String> {
    let embedded = frame(id).is_some();
    if let Some(v) = ask_frame(id, json!({"type":"SOL_TRANSCRIPT_FETCH"}), 8000).await {
        if v["status"] == "none" {
            return Err(t("preview.transcriptNotFound"));
        }
        if v["status"] == "ok" && v["url"].is_string() {
            if let Some(reply) = ask_frame(
                id,
                json!({"type":"SOL_TRANSCRIPT_DOWNLOAD","url":v["url"]}),
                20000,
            )
            .await
            {
                if reply["text"].is_string() {
                    return invoke(
                        if save.is_some() {
                            "export_transcript_text"
                        } else {
                            "convert_transcript_payload"
                        },
                        json!({"transcriptText":reply["text"],"savePath":save}),
                    )
                    .await;
                }
            }
        }
    }
    let mut args = args;
    let cmd = if let Some(path) = save {
        args["savePath"] = path;
        "export_recording_transcript"
    } else {
        "fetch_recording_transcript_text"
    };
    let result = invoke(cmd, args).await?;
    if result.is_null() {
        return Err(t(if embedded {
            "preview.transcriptNeedPlayback"
        } else {
            "preview.transcriptNotFound"
        }));
    }
    Ok(result)
}
fn stream(a: &mut App, l: &Link, id: u32) {
    let Some(p) = player(a, id) else { return };
    if let Some(stream) = p.stream.take() {
        stream.cancel(id);
        return;
    }
    if p.capture.is_empty() {
        notify(a, l, "info", t("preview.streamNeedCapture"));
        return;
    }
    let title = s(&p.item, "name").to_owned();
    let base = title.rsplit_once('.').map(|v| v.0).unwrap_or(&title);
    choose_path(a, l, format!("{base}.mp4"), move |a, l, path| {
        let Some(p) = player(a, id) else { return };
        p.stream = Some(StreamProgress::default());
        request(
            l,
            "begin_stream_download",
            json!({"savePath":path}),
            move |a, l, r| {
                let n = a.config["segmentDownloadConcurrency"].clone();
                let Some(p) = player(a, id) else { return };
                let Some(stream) = p.stream.as_mut() else {
                    return;
                };
                match (r, frame(id)) {
                    (Ok(v), Some(w)) => {
                        stream.capture.clone_from(&p.capture);
                        send(
                            &w,
                            json!({"type":"SOL_START","captureId":stream.capture,"port":v["port"],"uploadToken":v["uploadToken"],"concurrency":n}),
                        )
                    }
                    (Err(e), _) => {
                        p.stream = None;
                        notify(a, l, "error", e)
                    }
                    _ => p.stream = None,
                }
            },
        )
    });
}
fn choose_path(a: &App, l: &Link, name: String, f: impl FnOnce(&mut App, &Link, Value) + 'static) {
    let dir = s(&a.config, "lastDownloadPath");
    let path = if dir.is_empty() {
        name
    } else {
        format!("{dir}/{name}")
    };
    call(
        l,
        "plugin:dialog|save",
        json!({"options":{"defaultPath":path}}),
        move |a, l, path| {
            if !path.is_string() {
                return;
            }
            call(l, "plugin:path|dirname", json!({"path":path}), |a, l, v| {
                a.config["lastDownloadPath"] = v;
                save_config(a, l)
            });
            f(a, l, path)
        },
    )
}
fn export(a: &mut App, l: &Link, id: u32, docx: bool) {
    let Some(tab) = a.files.find(id) else { return };
    let mut args = tab.context();
    let Some(p) = tab.preview.as_ref() else {
        return;
    };
    args["itemId"] = p.item["id"].clone();
    let name = s(&p.item, "name");
    let base = name
        .rsplit_once('.')
        .map(|v| v.0)
        .unwrap_or(name)
        .to_owned();
    let markdown = p.minutes.clone();
    let file = if docx {
        format!("{base}{}.docx", t("preview.minutesFileSuffix"))
    } else {
        format!("{base}.txt")
    };
    choose_path(a, l, file, move |a, l, path| {
        if docx {
            call(
                l,
                "export_meeting_minutes_docx",
                json!({"savePath":path,"title":base,"markdown":markdown}),
                |a, l, _| notify(a, l, "success", t("preview.minutesSaved")),
            );
            return;
        }
        if let Some(p) = player(a, id) {
            p.exporting = true
        }
        let link = l.clone();
        spawn_local(async move {
            let r = transcript(id, args, Some(path)).await;
            dispatch(&link, move |a, l| {
                if let Some(p) = player(a, id) {
                    p.exporting = false
                }
                match r {
                    Ok(v) => notify(
                        a,
                        l,
                        "success",
                        tr(
                            "preview.transcriptSaved",
                            &[("count", &v["entryCount"].to_string())],
                        ),
                    ),
                    Err(e) => notify(a, l, "error", e),
                }
            })
        });
    })
}
fn minutes(a: &mut App, l: &Link, id: u32) {
    if !a.llm["config"]["defaultModel"].is_object() {
        notify(a, l, "info", t("preview.minutesNoDefaultModel"));
        return;
    }
    let Some(tab) = a.files.find(id) else { return };
    let mut args = tab.context();
    let Some(p) = tab.preview.as_mut() else {
        return;
    };
    stop(p, l);
    let rid = format!("minutes-{id}-{}", js_sys::Date::now());
    p.dialog = true;
    p.status = t("preview.minutesCollecting");
    p.minutes.clear();
    p.request = rid.clone();
    args["itemId"] = p.item["id"].clone();
    let title = tab.title.clone();
    let link = l.clone();
    spawn_local(async move {
        let result = transcript(id, args, None).await;
        dispatch(&link, move |a, l| {
            let Some(p) = player(a, id).filter(|p| p.request == rid) else {
                return;
            };
            match result {
                Ok(v) if !s(&v, "script").is_empty() => {
                    p.status = t("preview.minutesGenerating");
                    request(
                        l,
                        "llm_meeting_minutes",
                        json!({"requestId":rid,"meetingTitle":title,"transcriptScript":v["script"]}),
                        move |a, _, r| {
                            if let (Some(p), Err(e)) =
                                (player(a, id).filter(|p| p.request == rid), r)
                            {
                                p.request.clear();
                                p.status = e
                            }
                        },
                    )
                }
                other => {
                    p.request.clear();
                    p.status = other.err().unwrap_or_else(|| t("preview.minutesEmpty"))
                }
            }
        })
    });
}
pub(super) fn event(a: &mut App, _: &Link, v: Value) {
    let id = s(&v, "requestId");
    if id.is_empty() {
        return;
    }
    let Some(p) = a
        .files
        .tabs
        .iter_mut()
        .filter_map(|tab| tab.preview.as_mut())
        .find(|p| p.request == id)
    else {
        return;
    };
    match s(&v, "kind") {
        "delta" => p.minutes.push_str(s(&v, "delta")),
        "error" => {
            p.request.clear();
            p.status = format!("{} {}", t("preview.minutesFailed"), s(&v, "message"))
        }
        "done" => {
            p.request.clear();
            p.status = if p.minutes.is_empty() {
                t("preview.minutesEmpty")
            } else {
                String::new()
            }
        }
        _ => {}
    }
}
pub(super) fn close(id: u32, p: &mut Player, l: &Link) {
    if let Some(stream) = &p.stream {
        stream.cancel(id);
    }
    stop(p, l)
}
pub(super) fn stop(p: &mut Player, l: &Link) {
    if !p.request.is_empty() {
        request(
            l,
            "llm_chat_cancel",
            json!({"requestId":p.request}),
            |_, _, _| {},
        );
        p.request.clear()
    }
    p.dialog = false
}
pub(super) fn view(_a: &App, l: &Link, tab: &Tab) -> Html {
    let p = tab.preview.as_ref().unwrap();
    let id = tab.id;
    let ty = kind(&p.item);
    let title = tab.title.clone();
    let onerror = handler(l, move |a, _, _: Event| {
        if let Some(p) = player(a, id) {
            p.err = t("preview.loadFailed")
        }
    });
    let web = s(&p.item, "webUrl").to_owned();
    let lower = title.to_lowercase();
    let saving = p
        .stream
        .as_ref()
        .is_some_and(|s| s.progress["phase"] == "saving");
    html! {<div class="flex h-full flex-col overflow-hidden rounded-lg border" key={id}>
        <div class="flex flex-wrap items-center gap-2 border-b p-2">
            <button class="icon-btn" title={t("files.back")} onclick={click(l,|a,l|back(a,l,false))}>{icon("arrow-left",17)}</button>
            <strong class="min-w-32 flex-1 truncate text-sm">{&title}</strong>
            if ty=="image" && p.siblings.len()>1{
                {for [(false,"chevron-left","preview.previous"),(true,"chevron-right","preview.next")].into_iter().map(|(next,sym,key)|html!{
                    <button class="icon-btn" title={t(key)} onclick={click(l,move|a,l|if let Some(t)=a.files.find(id){adjacent(t,l,next)})}>{icon(sym,17)}</button>
                })}
            }
            if ty=="video"{
                if p.embed{<button class="btn" title={t("preview.streamDownload")} disabled={p.capture.is_empty() || saving} onclick={click(l,move|a,l|stream(a,l,id))}>{icon("video",15)}{t(if p.stream.is_none(){"preview.streamDownload"}else{"dialogs.cancel"})}</button>}
                <button class="btn" disabled={p.exporting} onclick={click(l,move|a,l|export(a,l,id,false))}>{t("preview.transcriptDownload")}</button>
                <button class="btn" onclick={click(l,move|a,l|minutes(a,l,id))}>{t("preview.minutesButton")}</button>
            }
            if web.starts_with("https://"){<button class="icon-btn" title={t("preview.openInBrowser")} onclick={click(l,move|_,l|call(l,"plugin:shell|open",json!({"path":web}),|_,_,_|{}))}>{icon("external-link",16)}</button>}
            <button class="primary" disabled={p.blocked && p.stream.is_some()} onclick={click(l,move|a,l|if let Some(p)=player(a,id){
                if p.blocked&&p.embed {notify(a,l,"info",t("preview.streamNotice"));stream(a,l,id)}
                else{let item=p.item.clone();operations::download(a,l,vec![item])}
            })}>{icon("download",15)}{t("fileOps.download")}</button>
        </div>
        if let Some(stream) = &p.stream { {stream.view()} }
        else if ty=="video"&&p.embed&&p.capture.is_empty(){<p class="p-2 text-xs text-muted-foreground">{t("preview.streamNeedCapture")}</p>}
        <div class="flex min-h-0 flex-1 items-center justify-center overflow-auto">
        if tab.loading { {t("preview.loading")} }
        else if !p.err.is_empty(){<div class="space-y-3 p-4 text-center"><p>{&p.err}</p><button class="btn" onclick={click(l,move |a,l|if let Some(t)=a.files.find(id){load(t,l)})}>{t("preview.retry")}</button></div>}
        else if ty=="text"{
            <div class="h-full w-full select-text overflow-auto p-5">
            if lower.ends_with(".md")||lower.ends_with(".markdown"){{markdown(&p.content)}}else{<pre class="whitespace-pre-wrap font-mono text-xs">{&p.content}</pre>}
            </div>
        }else if !p.url.starts_with("https://"){ {t("preview.loadFailed")} }
        else if ty=="image" && !p.embed{<img class="max-h-full max-w-full object-contain" src={p.url.clone()} alt={title} {onerror}/>}
        else if ty=="video" && !p.embed{<video class="max-h-full max-w-full" controls=true autoplay=true src={p.url.clone()} {onerror}/>}
        else{<iframe class="h-full w-full border-0 bg-white" {title} id={format!("preview-{id}")} data-player={id.to_string()} src={p.url.clone()} allow="autoplay; fullscreen; encrypted-media; picture-in-picture"></iframe>}
        </div>
        if p.dialog{
            <div class="overlay"><div class="modal flex max-h-[85vh] max-w-3xl flex-col gap-4">
                <h3 class="text-lg font-semibold">{t("preview.minutesTitle")}</h3>
                <div class="min-h-0 flex-1 select-text overflow-auto">{markdown(&p.minutes)}</div>
                <p class="text-sm text-muted-foreground">{&p.status}</p>
                <div class="flex justify-end gap-2">
                    if p.request.is_empty(){<button class="btn" onclick={click(l,move|a,l|minutes(a,l,id))}>{t("preview.minutesRetry")}</button>}
                    <button class="btn" onclick={click(l,move|a,l|if let Some(p)=player(a,id){stop(p,l)})}>{t("dialogs.close")}</button>
                    <button class="primary" disabled={!p.request.is_empty()||p.minutes.is_empty()} onclick={click(l,move |a,l|export(a,l,id,true))}>{t("preview.minutesDownload")}</button>
                </div>
            </div></div>
        }
    </div>}
}
