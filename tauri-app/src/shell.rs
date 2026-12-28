use crate::*;

#[derive(Default)]
pub struct State {
    pub bell: bool,
    pub guard: bool,
    pub progress: Value,
    busy: bool,
    update: Value,
    checking: bool,
    bubble: bool,
    downloading: bool,
    alerts: Vec<(String, f64)>,
    unread: usize,
    toasts: Vec<(usize, String, String)>,
    next: usize,
}

pub fn sidebar(a: &App, l: &Link) -> Html {
    let collapsed = a.collapsed;
    let toggle = click(l, |a, _| {
        a.collapsed = !a.collapsed;
        if let Ok(Some(storage)) = window().local_storage() {
            let _ = storage.set_item("sidebar-collapsed", if a.collapsed { "1" } else { "0" });
        }
    });
    let items = [
        ("home", "home", "house"),
        ("askai", "askai", "message-circle"),
        ("search", "search", "search"),
        ("files", "files", "folder-open"),
        ("bookmarks", "bookmarks", "bookmark"),
        ("tasks", "taskManager", "download"),
        ("tools", "tools", "wrench"),
        ("settings", "settings", "settings"),
    ];
    html! {<aside class={format!("flex flex-col shrink-0 border-r border-border bg-card {}", if collapsed{"w-14"}else{"w-56"})}>
        <div class={if collapsed{"flex justify-center py-3 mb-1"}else{"flex items-center justify-between px-4 py-4"}}>
            if !collapsed {<h1 class="text-lg font-semibold">{"ShareOneList"}</h1>}
            <button class="icon-btn" onclick={toggle} title={t(if collapsed{"nav.expand"}else{"nav.collapse"})}>{icon(if collapsed{"panel-left-open"}else{"panel-left-close"},16)}</button>
        </div>
        <nav class="flex-1 px-2 space-y-1">
        {for items.into_iter().map(|(id,key,glyph)|{
            let label=t(&format!("nav.{key}"));
            let active=a.section==id;
            html!{<button title={label.clone()} aria-label={label.clone()} aria-current={active.then_some("page")}
                class={format!("flex items-center gap-3 w-full rounded-md text-sm font-medium transition-colors duration-150 {} {}", if collapsed{"justify-center p-2.5"}else{"px-3 py-2"}, if active{"bg-accent text-accent-foreground"}else{"text-muted-foreground hover:bg-accent/50 hover:text-foreground"})}
                onclick={click(l,move |a,l|navigate(a,l,id))}>{icon(glyph,16)}if !collapsed{<span>{label.clone()}</span>}</button>}
        })}
        </nav>
    </aside>}
}

pub fn alert(a: &mut App, message: String) {
    a.shell.alerts.insert(0, (message, js_sys::Date::now()));
    a.shell.alerts.truncate(50);
    a.shell.unread = (a.shell.unread + 1).min(50);
}

pub fn notify(a: &mut App, l: &Link, kind: &str, message: impl Into<String>) {
    a.shell.next += 1;
    let id = a.shell.next;
    a.shell.toasts.push((id, kind.into(), message.into()));
    let link = l.clone();
    Timeout::new(if kind == "error" { 6500 } else { 3200 }, move || {
        dispatch(&link, move |a, _| {
            a.shell.toasts.retain(|(n, _, _)| *n != id)
        })
    })
    .forget();
}

pub fn bell(a: &App, l: &Link) -> Html {
    html! {<div class="relative">
        <button class="icon-btn relative" title={t("notifications.title")} onclick={click(l,|a,_|{a.shell.bell=!a.shell.bell;a.shell.unread=0;})}>
            {icon("bell",18)}
            if a.shell.unread>0 {<span class="absolute right-0 top-0 rounded-full bg-destructive text-white px-1 text-xs">{a.shell.unread}</span>}
        </button>
        if a.shell.bell {
            <div class="fixed inset-0 z-40" onclick={click(l,|a,_|a.shell.bell=false)}></div>
            <section class="panel absolute right-0 top-full z-50 shadow-lg w-80 max-h-96 overflow-auto">
                <div class="flex justify-between items-center"><strong>{t("notifications.title")}</strong><button class="text-muted-foreground text-xs" onclick={click(l,|a,_|a.shell.alerts.clear())}>{t("notifications.clear")}</button></div>
                if a.shell.alerts.is_empty(){ <p class="py-5 text-center text-muted-foreground">{t("notifications.empty")}</p> }
                {for a.shell.alerts.iter().map(|(message,at)|{
                    let n=((js_sys::Date::now()-at)/60000.0) as u64;
                    let when=match n{0=>t("notifications.justNow"),1..=59=>tr("notifications.minutesAgo",&[("count",&n.to_string())]),60..=1439=>tr("notifications.hoursAgo",&[("count",&(n/60).to_string())]),_=>tr("notifications.daysAgo",&[("count",&(n/1440).to_string())])};
                    html!{<div class="border-t py-2 break-words">{message.clone()}<p class="text-muted-foreground text-xs">{when}</p></div>}
                })}
            </section>
        }
    </div>}
}

pub fn check_update(a: &mut App, l: &Link, silent: bool) {
    if a.shell.checking || a.shell.downloading {
        return;
    }
    a.shell.checking = true;
    let channel = a.config["updateChannel"].clone();
    request(
        l,
        "check_update",
        json!({"channel":channel}),
        move |a, l, res| {
            a.shell.checking = false;
            if a.config["updateChannel"] != channel {
                return;
            }
            match res {
                Ok(v) if !v.is_null() => {
                    a.shell.update = v;
                    a.shell.bubble = silent;
                    if silent {
                        alert(
                            a,
                            tr(
                                "update.bubbleTitle",
                                &[("version", s(&a.shell.update, "version"))],
                            ),
                        );
                    }
                }
                Ok(_) => {
                    a.shell.update = Value::Null;
                    if !silent {
                        notify(a, l, "info", t("update.upToDate"))
                    }
                }
                Err(e) => {
                    if !silent {
                        notify(a, l, "error", e)
                    }
                }
            }
        },
    );
}

fn update_card(a: &App, l: &Link) -> Html {
    let state = &a.shell;
    if state.update.is_null() {
        return Html::default();
    }
    let progress = &state.progress;
    let total = progress["total"].as_u64().unwrap_or_default();
    let transferred = progress["transferred"].as_u64().unwrap_or_default();
    let speed = progress["speed"].as_u64().unwrap_or_default();
    html! {<>
        <h3 class="font-semibold">{tr("update.bubbleTitle",&[("version",s(&state.update,"version"))])}</h3>
        <div class="whitespace-pre-wrap text-sm max-h-44 overflow-y-auto">{s(&state.update,"changelog").to_owned()}</div>
        if state.downloading{
            <progress class="w-full" value={transferred.to_string()} max={total.max(1).to_string()} />
            <p>{format!("{} {} / {} · {}/s",t("update.downloading"),size(transferred),size(total),size(speed))}</p>
        }else{
            <button class="primary" onclick={click(l,|a,l|{
                a.shell.downloading=true;a.shell.progress=Value::Null;
                request(l,"perform_update",json!({"version":a.shell.update["version"],"channel":a.config["updateChannel"]}),|a,l,r|{
                    a.shell.downloading=false;
                    match r{
                        Ok(_)=>{a.shell.bubble=false;alert(a,t("update.installerReady"));notify(a,l,"success",t("update.installerReady"))}
                        Err(e)=>{alert(a,e.clone());notify(a,l,"error",e)}
                    }
                });
            })}>{t("update.updateNow")}</button>
        }
    </>}
}

pub fn update_view(a: &App, l: &Link) -> Html {
    html! {<section class="panel space-y-3">
        <div class="flex items-center justify-between">
            <span>{format!("{}  {}",t("settings.version"),env!("CARGO_PKG_VERSION"))}</span>
            <button class="btn" disabled={a.shell.checking||a.shell.downloading} onclick={click(l,|a,l|check_update(a,l,false))}>{icon("refresh-cw",15)}{t("settings.checkUpdate")}</button>
        </div>
        <label class="flex items-center gap-3">{t("settings.updateChannel")}
            <select class="field" disabled={a.shell.downloading} onchange={change(l,|a,l,v|{
                a.config["updateChannel"]=json!(v);a.shell.update=Value::Null;a.shell.bubble=false;save_config(a,l);
            })}>
                {for [("stable","settings.channelStable"),("beta","settings.channelBeta")].into_iter().map(|(v,k)|html!{<option value={v} selected={a.config["updateChannel"]==v}>{t(k)}</option>})}
            </select>
        </label>
        {update_card(a,l)}
    </section>}
}

pub fn overlays(a: &App, l: &Link) -> Html {
    html! {<>
        if a.shell.bubble {
            <section class="fixed bottom-5 right-5 max-w-sm z-40 panel shadow-lg space-y-2">
                <button class="float-right icon-btn" title={t("update.later")} onclick={click(l,|a,_|a.shell.bubble=false)}>{icon("x",15)}</button>
                {update_card(a,l)}
            </section>
        }else if a.shell.downloading{
            <button class="fixed bottom-5 right-5 btn shadow-lg z-40" title={t("update.backgroundTitle")} onclick={click(l,|a,_|a.shell.bubble=true)}>{icon("download",15)}{t("update.downloading")}</button>
        }
        if a.shell.guard {
            <div class="overlay"><div class="modal space-y-4"><h3>{t("closeGuard.title")}</h3><p>{t("closeGuard.message")}</p>
                <div class="flex flex-wrap justify-end gap-2">
                <button class="btn" onclick={click(l,|a,_|a.shell.guard=false)}>{t("dialogs.cancel")}</button>
                <button class="btn" disabled={a.shell.busy} onclick={click(l,|a,l|{a.shell.busy=true;call(l,"quit_application_command",json!({}),|a,_,_|a.shell.busy=false)})}>{t("closeGuard.unmountAndExit")}</button>
                <button class="primary" onclick={click(l,|a,l|{a.shell.guard=false;call(l,"plugin:window|hide",json!({"label":"main"}),|_,_,_|{})})}>{t("closeGuard.hideToTray")}</button>
                </div>
            </div></div>
        }
        if let Some(cloud)=a.relogin.as_ref().map(|r|r.cloud.clone()){
            <div class="overlay"><div class="modal space-y-4">
                <h3>{t("accounts.reLoginTitle")}</h3><p>{t("accounts.reLoginMessage")}</p>
                <div class="flex justify-end gap-2">
                    <button class="btn" disabled={a.shell.busy} onclick={click(l,|a,_|a.relogin=None)}>{t("dialogs.cancel")}</button>
                    <button class="primary" disabled={a.shell.busy} onclick={click(l,move |a,l|{
                        a.shell.busy=true;
                        request(l,"login",json!({"cloudEnv":cloud}),|a,l,res|{
                            a.shell.busy=false;
                            match res{Ok(_)=>{
                                let pending=a.relogin.take();
                                reload(a,l);
                                if let Some(id)=pending.and_then(|r|r.task){tasks::retry(a,l,&id)}
                                else if a.section=="files"{files::enter(a,l)}
                            },Err(e)=>notify(a,l,"error",e)}
                        });
                    })}>{t("accounts.reLoginAction")}</button>
                </div>
            </div></div>
        }
        <div class="fixed bottom-5 left-1/2 -translate-x-1/2 z-[100] space-y-2 max-w-md">
        {for a.shell.toasts.iter().map(|&(id,ref kind,ref msg)|html!{
            <button key={id} role="status" class={format!("panel flex items-center gap-2 shadow-lg text-left break-all {}",if kind=="error"{"text-destructive"}else{""})}
                onclick={click(l,move |a,_|a.shell.toasts.retain(|t|t.0!=id))}>{icon(if kind=="error"{"circle-alert"}else{"check-circle"},17)}{msg.clone()}</button>
        })}
        </div>
    </>}
}

pub fn restore_window(state: Value) {
    spawn_local(async move {
        let args = json!({"label":"main"});
        if state["isMaximized"] == true {
            let _ = invoke("plugin:window|maximize", args).await;
            return;
        }
        let (w, h) = (
            state["width"].as_i64().unwrap_or(1024).max(800),
            state["height"].as_i64().unwrap_or(768).max(600),
        );
        let (mut x, mut y) = (
            state["x"].as_i64().unwrap_or(0),
            state["y"].as_i64().unwrap_or(0),
        );
        let Ok(monitors) = invoke("plugin:window|available_monitors", json!({})).await else {
            return;
        };
        let bounds = |m: &Value| {
            (
                m["position"]["x"].as_i64().unwrap_or(0),
                m["position"]["y"].as_i64().unwrap_or(0),
                m["size"]["width"].as_i64().unwrap_or(0),
                m["size"]["height"].as_i64().unwrap_or(0),
            )
        };
        if !list(&monitors).iter().any(|m| {
            let (left, top, width, height) = bounds(m);
            x >= left && x < left + width && y >= top && y < top + height
        }) {
            if let Some(m) = list(&monitors).first() {
                let (left, top, width, height) = bounds(m);
                x = left + ((width - w) / 2).max(0);
                y = top + ((height - h) / 2).max(0);
            }
        }
        let _ = invoke(
            "plugin:window|set_size",
            json!({"label":"main","value":{"Physical":{"width":w,"height":h}}}),
        )
        .await;
        let _ = invoke(
            "plugin:window|set_position",
            json!({"label":"main","value":{"Physical":{"x":x,"y":y}}}),
        )
        .await;
    });
}

pub fn window_changed(a: &mut App, l: &Link, _: Value) {
    if a.config.is_null() {
        return;
    }
    let link = l.clone();
    a.window_timer = Some(Timeout::new(500, move || {
        spawn_local(async move {
            let args = json!({"label":"main"});
            let Ok(size) = invoke("plugin:window|inner_size", args.clone()).await else {
                return;
            };
            let Ok(pos) = invoke("plugin:window|outer_position", args.clone()).await else {
                return;
            };
            let Ok(maximized) = invoke("plugin:window|is_maximized", args).await else {
                return;
            };
            let value = json!({"x":pos["x"],"y":pos["y"],"width":size["width"],"height":size["height"],"isMaximized":maximized});
            dispatch(&link, move |a, l| {
                if value != a.config["window"] {
                    a.config["window"] = value;
                    call(l, "save_config", json!({"config":a.config}), |_, _, _| {});
                }
            });
        })
    }));
}
