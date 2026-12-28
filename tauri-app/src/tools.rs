use crate::*;
use std::collections::HashMap;
#[derive(Default)]
pub struct State {
    page: &'static str,
    url: String,
    parsed: String,
    file: String,
    kind: String,
    rpc: String,
    secret: String,
    busy: bool,
    drives: Vec<Value>,
    selected: Value,
    remove: Value,
    usage: Value,
    search: bool,
    keyword: String,
    hits: Vec<Value>,
    tree: HashMap<String, Vec<Value>>,
    progress: HashMap<String, Value>,
    revision: u32,
    loading: std::collections::HashSet<String>,
}
pub fn enter(a: &mut App, l: &Link) {
    a.tools.secret.clear();
    a.tools.remove = Value::Null;
    if a.tools.page == "sitemap" {
        a.tools.hits.clear();
        a.tools.drives.clear();
        a.tools.tree.clear();
        a.tools.usage = Value::Null;
        if !in_scope(&a.accounts, &a.tools.selected) {
            a.tools.selected = Value::Null
        }
        refresh(a, l)
    }
}
fn in_scope(accounts: &[Value], drive: &Value) -> bool {
    accounts.iter().any(|acc| {
        acc["homeAccountId"] == drive["accountId"] && acc["cloudType"] == drive["cloudEnv"]
    })
}
fn refresh(a: &mut App, l: &Link) {
    a.tools.revision = a.tools.revision.wrapping_add(1);
    let revision = a.tools.revision;
    call(l, "catalog_status", json!({}), move |a, l, v| {
        if a.tools.revision != revision || a.tools.page != "sitemap" {
            return;
        }
        a.tools.drives = list(&v)
            .iter()
            .filter(|d| in_scope(&a.accounts, d))
            .cloned()
            .collect();
        let selected = key(&a.tools.selected);
        a.tools.selected = a
            .tools
            .drives
            .iter()
            .find(|d| key(d) == selected)
            .cloned()
            .unwrap_or_default();
        a.tools
            .progress
            .retain(|_, v| matches!(s(v, "status"), "indexing" | "seeding"));
        a.tools.tree.clear();
        a.tools.loading.clear();
        if !a.tools.selected.is_null() {
            load_tree(a, l, String::new())
        }
    });
    // The usage ledger can include signed-out accounts. Request only the
    // current accounts, and never keep their recent questions in UI state.
    let ids: std::collections::HashSet<_> = a
        .accounts
        .iter()
        .map(|v| s(v, "homeAccountId").to_owned())
        .collect();
    let link = l.clone();
    spawn_local(async move {
        let results = futures_util::future::join_all(
            ids.iter()
                .map(|id| invoke("catalog_usage_recent", json!({"accountId":id}))),
        )
        .await;
        let mut totals = json!({});
        for field in ["browse", "search", "grounding", "groundingRead"] {
            totals[field] = json!(results
                .iter()
                .flatten()
                .filter_map(|v| v[field].as_u64())
                .sum::<u64>());
        }
        dispatch(&link, move |a, _| {
            if a.tools.revision == revision {
                a.tools.usage = totals
            }
        })
    });
}
fn key(v: &Value) -> String {
    format!("{}|{}", s(v, "accountId"), s(v, "driveId"))
}
pub fn event(a: &mut App, l: &Link, data: Value) {
    if a.tools.page != "sitemap" {
        return;
    }
    if matches!(s(&data, "status"), "ready" | "failed" | "cancelled") {
        refresh(a, l)
    }
    a.tools.progress.insert(key(&data), data);
}

pub fn view(a: &App, l: &Link) -> Html {
    let state = &a.tools;
    if state.page.is_empty() {
        return html! {<div class="space-y-5">
            <div><h2 class="text-2xl font-bold">{t("tools.title")}</h2><p class="text-muted-foreground">{t("tools.description")}</p></div>
            <div class="grid gap-3 sm:grid-cols-2">
            {for [("download-assistant","download"),("sitemap","map")].into_iter().map(|(name,glyph)|html!{
                <button class="panel text-left flex items-center gap-3 hover:bg-accent/50 hover:border-primary/50" onclick={click(l,move |a,l|{
                    a.tools.page=name;
                    if name=="sitemap"{refresh(a,l)}
                    if a.tools.kind.is_empty(){set_kind(a,"aria2".into())}
                })}>
                    <span class="flex size-10 items-center justify-center rounded-md bg-primary/10">{icon(glyph,20)}</span>
                    <span class="min-w-0"><strong class="block">{t(&format!("tools.cards.{name}.title"))}</strong>
                    <span class="block truncate text-xs text-muted-foreground">{t(&format!("tools.cards.{name}.description"))}</span></span>
                </button>
            })}
            </div>
        </div>};
    }
    html! {<div class="space-y-4">
        <button class="btn" onclick={click(l,|a,_|{a.tools.page="";a.tools.secret.clear();a.tools.url.clear();a.tools.parsed.clear();a.tools.file.clear()})}>{icon("arrow-left",15)}{t("tools.backToMenu")}</button>
        if state.page=="sitemap"{{sitemap(state,l)}}else{{download(state,l)}}
    </div>}
}
fn set_kind(a: &mut App, k: String) {
    a.tools.secret.clear();
    a.tools.rpc = match k.as_str() {
        "aria2" => "http://localhost:6800/jsonrpc",
        "motrix" => "http://localhost:16800/jsonrpc",
        _ => "",
    }
    .into();
    a.tools.kind = k;
}
fn parse(a: &mut App, l: &Link) {
    let url = a.tools.url.trim().to_string();
    a.tools.parsed.clear();
    a.tools.file.clear();
    if url.is_empty() {
        return notify(a, l, "error", t("errors.cannotBeEmpty"));
    }
    call(
        l,
        "parse_sharepoint_url",
        json!({"url":url}),
        move |a, l, v| {
            if a.tools.url.trim() != url {
                return;
            }
            if v.is_null() {
                notify(a, l, "error", t("errors.parameterError"));
                return;
            }
            a.tools.parsed = text(&v).into();
            if let Some(name) = url
                .split(['?', '#'])
                .next()
                .and_then(|path| path.rsplit('/').next())
                .filter(|v| v.contains('.') && !v.starts_with('_'))
            {
                a.tools.file = js_sys::decode_uri_component(name)
                    .ok()
                    .and_then(|s| s.as_string())
                    .unwrap_or_else(|| name.into());
            }
        },
    );
}
fn download(x: &State, l: &Link) -> Html {
    html! {<>
        <h2 class="text-2xl font-bold">{t("tools.cards.download-assistant.title")}</h2>
        <section class="panel space-y-3">
            <h3>{t("tools.shareLink")}</h3>
            <div class="flex gap-2"><input class="field flex-1" type="url" placeholder="https://…" value={x.url.clone()} oninput={input(l,|a,_,v|{a.tools.url=v;a.tools.parsed.clear()})} onkeydown={handler(l,|a,l,e:KeyboardEvent|if e.key()=="Enter"{parse(a,l)})}/>
            <button class="primary" disabled={x.url.trim().is_empty()} onclick={click(l,parse)}>{t("tools.parseLink")}</button></div>
            if !x.parsed.is_empty(){
                <div class="flex items-center gap-2"><span>{t("tools.parseResult")}</span><input class="field flex-1" readonly=true value={x.parsed.clone()}/><button class="btn" onclick={click(l,|a,l|copy(l,a.tools.parsed.clone()))}>{t("tools.copyLink")}</button></div>
            }
        </section>
        <section class="panel space-y-3">
            <h3>{t("tools.downloadTool")}</h3>
            <select class="field" onchange={change(l,|a,_,k|set_kind(a,k))}>
                {for [("aria2","Aria2"),("motrix","Motrix"),("idm","IDM")].into_iter().map(|(v,name)|html!{<option value={v} selected={x.kind==v}>{name}</option>})}
            </select>
            <label class="block">{t(if x.kind=="idm"{"tools.idmPath"}else{"tools.rpcAddress"})}<input class="field block w-full mt-1" value={x.rpc.clone()} oninput={input(l,|a,_,v|a.tools.rpc=v)}/></label>
            if x.kind!="idm"{
                <label class="block">{t("tools.rpcSecret")}<input class="field block w-full mt-1" type="password" value={x.secret.clone()} oninput={input(l,|a,_,v|a.tools.secret=v)}/></label>
            }
            <input class="field w-full" placeholder={t("properties.filename")} value={x.file.clone()} oninput={input(l,|a,_,v|a.tools.file=v)}/>
            <button class="primary" disabled={x.parsed.is_empty()||x.busy} onclick={click(l,|a,l|{
                let x=&mut a.tools; x.busy=true;
                let config=json!({"downloaderType":x.kind,"rpcUrl":x.rpc,"secret":(!x.secret.is_empty()).then_some(&x.secret),"downloadUrl":x.parsed,"fileName":if x.file.is_empty(){"download"}else{&x.file}});
                request(l,"push_to_downloader",json!({"config":config}),|a,l,r|{
                    a.tools.busy=false;
                    match r{Ok(_)=>notify(a,l,"success",t("success.success")),Err(e)=>notify(a,l,"error",e)}
                });
            })}>{t("tools.pushDownload")}</button>
        </section>
    </>}
}

fn load_tree(a: &mut App, l: &Link, path: String) {
    let d = &a.tools.selected;
    if d.is_null() || !in_scope(&a.accounts, d) || !a.tools.loading.insert(path.clone()) {
        return;
    }
    let drive = key(d);
    let revision = a.tools.revision;
    request(
        l,
        "catalog_tree",
        json!({"accountId":d["accountId"],"driveId":d["driveId"],"parentPath":path}),
        move |a, l, result| {
            if key(&a.tools.selected) != drive || a.tools.revision != revision {
                return;
            }
            a.tools.loading.remove(&path);
            match result {
                Ok(data) => {
                    a.tools.tree.insert(path, list(&data).to_vec());
                }
                Err(e) => {
                    a.tools.tree.insert(path, Vec::new());
                    notify(a, l, "error", e)
                }
            }
        },
    )
}
fn search(a: &mut App, l: &Link) {
    let q = a.tools.keyword.trim().to_owned();
    a.tools.hits.clear();
    if q.is_empty() {
        return;
    }
    let accounts: Vec<_> = a
        .accounts
        .iter()
        .map(|acc| json!({"accountId":acc["homeAccountId"],"cloudEnv":acc["cloudType"]}))
        .collect();
    if accounts.is_empty() {
        return;
    }
    call(
        l,
        "catalog_query",
        json!({"keywords":[q],"accounts":accounts,"limit":50}),
        move |a, _, v| {
            if q == a.tools.keyword.trim() {
                a.tools.hits = list(&v)
                    .iter()
                    .filter(|d| in_scope(&a.accounts, d))
                    .cloned()
                    .collect()
            }
        },
    );
}
fn tree(x: &State, l: &Link, path: &str, depth: usize) -> Html {
    if depth > 48 {
        return Html::default();
    }
    let Some(children) = x.tree.get(path) else {
        return html! {<p>{t("sitemap.loading")}</p>};
    };
    if children.is_empty() {
        return html! {<p class="text-muted-foreground">{t("sitemap.emptyFolder")}</p>};
    }
    html! {<div class="space-y-1">{for children.iter().map(|v|{
        let sub=s(v,"path").to_owned();
        let open=x.tree.contains_key(&sub)||x.loading.contains(&sub);
        let visits=v["visitCount"].as_u64().unwrap_or_default();
        let heat=match visits{0=>"",1..=4=>"bg-primary/10",_=>"bg-primary/20"};
        let folder=v["kind"]=="folder"&&sub!=path;
        let p=sub.clone();
        html!{<div>
            <button class={classes!("flex","w-full","items-center","gap-2","rounded","py-1","px-2","text-left",heat)} disabled={!folder||x.loading.contains(&sub)}
                title={sub.clone()} aria-expanded={folder.then(||open.to_string())}
                onclick={click(l,move|a,l|{if a.tools.tree.remove(&p).is_none(){load_tree(a,l,p.clone())}})}>
                if folder {{icon(if open{"chevron-down"}else{"chevron-right"},13)}}
                {icon(if folder{"folder"}else{"file"},15)}<span class="min-w-0 flex-1 truncate">{s(v,"name").to_owned()}</span>
                if visits>0 {<span class="text-xs text-primary">{format!("🔥×{visits}")}</span>}
            </button>
            if folder&&open{<div class="pl-5 border-l">{tree(x,l,&sub,depth+1)}</div>}
        </div>}
    })}</div>}
}
fn status_label(d: &Value) -> String {
    let status = s(d, "status");
    let key = format!("sitemap.status.{status}");
    let label = t(&key);
    if label == key {
        status.into()
    } else {
        label
    }
}
fn sitemap(x: &State, l: &Link) -> Html {
    let count = |k: &str| x.usage[k].as_u64().unwrap_or(0);
    let d = &x.selected;
    let status = x.progress.get(&key(d)).unwrap_or(d);
    html! {<>
        <h2 class="text-2xl font-bold">{t("sitemap.title")}</h2>
        <p class="text-muted-foreground text-sm">{t("sitemap.description")}</p>
        <div class="flex gap-3 flex-wrap text-sm">
            {for [("Browse",count("browse")),("Search",count("search")+count("grounding")),("Read",count("groundingRead"))].into_iter().map(|(k,n)|html!{<span class="panel">{tr(&format!("sitemap.summary{k}"),&[("count",&n.to_string())])}</span>})}
        </div>
        <div class="flex gap-2">
            <button class={if !x.search{"primary"}else{"btn"}} onclick={click(l,|a,_|a.tools.search=false)}>{t("sitemap.treeMode")}</button>
            <button class={if x.search{"primary"}else{"btn"}} onclick={click(l,|a,_|a.tools.search=true)}>{t("sitemap.searchMode")}</button>
            <button class="icon-btn" title={t("files.refresh")} onclick={click(l,refresh)}>{icon("refresh-cw",16)}</button>
        </div>
        if x.search{
            <div class="flex gap-2"><input class="field flex-1" value={x.keyword.clone()} placeholder={t("sitemap.searchPlaceholder")} oninput={input(l,|a,_,v|{a.tools.keyword=v;a.tools.hits.clear()})} onkeydown={handler(l,|a,l,e:KeyboardEvent|if e.key()=="Enter"{search(a,l)})}/><button class="primary" onclick={click(l,search)}>{t("nav.search")}</button></div>
            {for x.hits.iter().map(|hit|{
                let h=hit.clone();
                html!{<button class="block w-full panel text-left hover:bg-accent" onclick={click(l,move |a,l|files::open(a,l,s(&h,"cloudEnv"),s(&h,"accountId"),s(&h,"driveId"),s(&h,"driveName"),json!({"id":h["itemId"],"name":h["name"],"isFolder":h["kind"]=="folder"})))}>
                    {s(hit,"name").to_owned()}<p class="text-muted-foreground text-xs">{s(hit,"driveName")}{" · "}{s(hit,"path").to_owned()}</p>
                </button>}
            })}
        }else{
            <div class="flex gap-4">
                <div class="w-60 space-y-2">
                    if x.drives.is_empty(){<p>{t("sitemap.noDrives")}</p>}
                    {for x.drives.iter().map(|drive|{
                        let current=drive.clone();
                        let progress=x.progress.get(&key(drive)).unwrap_or(drive);
                        let name=if s(drive,"siteName").is_empty(){s(drive,"name").to_owned()}else{format!("{} / {}",s(drive,"siteName"),s(drive,"name"))};
                        html!{<button class={format!("w-full panel text-left {}",if key(d)==key(drive){"bg-accent"}else{"hover:bg-accent/50"})}
                            onclick={click(l,move|a,l|{a.tools.selected=current.clone();a.tools.tree.clear();a.tools.loading.clear();load_tree(a,l,String::new())})}>
                            <div class="flex items-center justify-between gap-2">
                                <strong class="truncate">{name}</strong>
                                <span class="rounded bg-muted px-1 py-0.5 text-xs">{status_label(progress)}</span>
                            </div>
                            <p class="truncate text-xs text-muted-foreground">{s(drive,"accountId")}{" · "}{tr("sitemap.nodeCount",&[("count",&drive["nodeCount"].to_string())])}</p>
                            if progress["status"]=="indexing"{
                                <progress class="h-1 w-full accent-primary"/>
                                <p class="truncate text-xs text-muted-foreground">{s(progress,"currentPath")}</p>
                            }
                        </button>}
                    })}
                </div>
                <section class="panel flex-1 min-w-0 space-y-3">
                    if d.is_null(){<p>{t("sitemap.selectDrive")}</p>}else{
                        <div class="flex items-center flex-wrap gap-2">
                            <span class="mr-auto">{status_label(status)}</span>
                            <button class="btn" onclick={click(l,|a,l|{
                                let d=&a.tools.selected;
                                let cancel=a.tools.progress.get(&key(d)).unwrap_or(d)["status"]=="indexing";
                                call(l,if cancel{"catalog_cancel_index"}else{"catalog_reindex"},json!({"accountId":d["accountId"],"cloudEnv":d["cloudEnv"],"driveId":d["driveId"],"maxDepth":5}),|a,l,_|refresh(a,l));
                            })}>{t(if status["status"]=="indexing"{"sitemap.cancelIndex"}else{"sitemap.deepIndex"})}</button>
                            <button class="btn" onclick={click(l,|a,_|a.tools.remove=a.tools.selected.clone())}>{t("sitemap.unregister")}</button>
                        </div>
                        {tree(x,l,"",0)}
                    }
                </section>
            </div>
        }
        if !x.remove.is_null(){
            <div class="overlay"><section class="modal space-y-4" role="alertdialog" aria-modal="true">
                <h3>{t("sitemap.unregister")}</h3>
                <p>{tr("sitemap.confirmRemove",&[("name",s(&x.remove,"name"))])}</p>
                <div class="flex justify-end gap-2">
                    <button class="btn" autofocus=true onclick={click(l,|a,_|a.tools.remove=Value::Null)}>{t("dialogs.cancel")}</button>
                    <button class="danger" onclick={click(l,|a,l|{
                        let target=a.tools.remove.take();
                        if in_scope(&a.accounts,&target){
                            call(l,"catalog_unregister_drive",json!({"accountId":target["accountId"],"driveId":target["driveId"]}),move|a,l,_|{
                                if key(&a.tools.selected)==key(&target){a.tools.selected=Value::Null}
                                a.tools.progress.remove(&key(&target));refresh(a,l)
                            })
                        }
                    })}>{t("sitemap.unregister")}</button>
                </div>
            </section></div>
        }
    </>}
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn catalog_scope_requires_account_and_cloud() {
        let accounts = vec![json!({"homeAccountId":"example","cloudType":"global"})];
        assert!(in_scope(
            &accounts,
            &json!({"accountId":"example","cloudEnv":"global"})
        ));
        assert!(!in_scope(
            &accounts,
            &json!({"accountId":"example","cloudEnv":"china"})
        ));
        assert!(!in_scope(
            &accounts,
            &json!({"accountId":"other","cloudEnv":"global"})
        ));
    }
}
