use crate::*;
use futures_util::future::join_all;
pub(crate) mod chat;
mod context;

#[derive(Default)]
pub struct State {
    input: String,
    search: String,
    submitted: String,
    source: String,
    file_type: String,
    period: String,
    results: Vec<Value>,
    searching: bool,
    search_scope: Vec<(String, String)>,
    revision: u32,
    chat: chat::Chat,
}
pub fn enter(a: &mut App, l: &Link) {
    if a.section == "askai" {
        chat::enter(a, l)
    } else if a.section == "search"
        && !a.home.submitted.is_empty()
        && a.home.search_scope != scope(&a.accounts)
    {
        // Accounts can finish loading after the user has already searched.
        search_submitted(a, l);
    }
}
pub fn event(a: &mut App, l: &Link, data: Value) {
    chat::event(a, l, data)
}

pub fn path(item: &Value) -> String {
    let raw = s(&item["parentReference"], "path");
    let parent = raw
        .split_once("root:")
        .map(|p| p.1)
        .unwrap_or(raw)
        .trim_matches('/');
    let name = s(item, "name");
    if parent.is_empty() {
        name.into()
    } else {
        format!("{parent}/{name}")
    }
}
fn account_key(v: &Value) -> String {
    // Graph account records and chat context use different field names.
    let cloud = v["cloudType"].as_str().unwrap_or_else(|| s(v, "cloudEnv"));
    format!("{}:{}", s(v, "homeAccountId"), cloud)
}
fn scope(accounts: &[Value]) -> Vec<(String, String)> {
    accounts
        .iter()
        .map(|v| (account_key(v), s(v, "driveId").to_owned()))
        .collect()
}
fn open_result(a: &mut App, l: &Link, entry: &Value) {
    if !a.accounts.iter().any(|v| {
        v["homeAccountId"] == entry["homeAccountId"] && v["cloudType"] == entry["cloudEnv"]
    }) {
        notify(a, l, "error", t("errors.loginRequired"));
        return;
    }
    files::open(
        a,
        l,
        s(entry, "cloudEnv"),
        s(entry, "homeAccountId"),
        s(entry, "driveId"),
        s(entry, "accountName"),
        entry["item"].clone(),
    )
}
fn launch(a: &mut App, l: &Link, ai: bool) {
    if ai && a.home.chat.busy() && !a.home.input.trim().is_empty() {
        // Preserve the draft while the previous turn is still streaming.
        notify(a, l, "info", t("home.thinking"));
        return;
    }
    let query = std::mem::take(&mut a.home.input);
    if ai {
        if !query.trim().is_empty() {
            chat::fresh(a, l, query);
        }
        navigate(a, l, "askai")
    } else {
        a.home.search = query;
        a.home.submitted.clear();
        navigate(a, l, "search");
        search(a, l)
    }
}
fn guide(l: &Link) -> Html {
    html! {<div class="mt-8 w-full max-w-xl rounded-lg border border-dashed bg-card p-4 text-center">
        <p class="text-sm text-muted-foreground">{t("home.noModelGuide")}</p>
        <button class="primary mt-2" onclick={click(l,|a,l|settings::open(a,l,"ai"))}>{t("home.goToSettings")}</button>
    </div>}
}
fn landing(a: &App, l: &Link) -> Html {
    let models = chat::models(a);
    let q = &a.home.input;
    html! {<div class="flex h-full flex-col items-center justify-center px-8">
        <h2 class="text-2xl font-bold">{t("home.title")}</h2>
        <p class="mt-1 text-center text-muted-foreground">{t("home.welcome")}</p>
        <div class="mt-6 w-full max-w-xl">
            <input class="w-full rounded-xl border bg-background px-4 py-3 text-sm shadow-sm outline-none focus:ring-2 focus:ring-ring" placeholder={t("home.inputPlaceholder")} value={q.clone()}
            oninput={input(l,|a,_,v|a.home.input=v)}
            onkeydown={handler(l,|a,l,e:KeyboardEvent|if e.key()=="Enter"&&!e.is_composing()&&!a.home.input.trim().is_empty(){launch(a,l,e.shift_key())})}/>
            <div class="mt-3 flex justify-center gap-2">
                <button class="btn" onclick={click(l,|a,l|launch(a,l,false))}>{t("home.searchAction")}</button>
                <button class="primary" onclick={click(l,|a,l|launch(a,l,true))}>{t("home.askAiAction")}</button>
            </div>
            if !q.trim().is_empty()&&!models.is_empty(){
                <p class="mt-2 text-center text-xs text-muted-foreground">{tr("home.askWithModel",&[("model",&models[0].2)])}</p>
            }
            <p class="mt-3 text-center text-xs text-muted-foreground">{t("home.privacyNotice")}</p>
        </div>
        if !a.llm.is_null()&&models.is_empty(){{guide(l)}}
    </div>}
}
fn search(a: &mut App, l: &Link) {
    a.home.submitted = a.home.search.trim().into();
    search_submitted(a, l)
}
fn search_submitted(a: &mut App, l: &Link) {
    let h = &mut a.home;
    h.revision += 1;
    h.search_scope = scope(&a.accounts);
    h.results.clear();
    h.source.clear();
    h.file_type.clear();
    h.period.clear();
    h.searching = !h.submitted.is_empty() && !a.accounts.is_empty();
    if !h.searching {
        return;
    }
    let rev = h.revision;
    let accounts = a.accounts.clone();
    let query = h.submitted.clone();
    let link = l.clone();
    spawn_local(async move {
        let results = join_all(
            accounts
                .iter()
                .map(|acc| context::search_drive(acc, &query)),
        )
        .await;
        dispatch(&link, move |a, l| {
            if a.home.revision != rev
                || a.home.submitted != query
                || scope(&a.accounts) != scope(&accounts)
            {
                return;
            }
            a.home.searching = false;
            for (acc, group) in accounts.iter().zip(results) {
                match group {
                    Ok(files) => {
                        context::record(acc, &files, &query, "search");
                        a.home.results.extend(files);
                    }
                    Err(e) => notify(a, l, "error", e),
                }
            }
        });
    })
}
fn category(item: &Value) -> &'static str {
    if item["isFolder"] == true {
        return "Folder";
    }
    match s(item, "name")
        .to_lowercase()
        .rsplit_once('.')
        .map(|(_, extension)| extension)
        .unwrap_or_default()
    {
        "pdf" | "doc" | "docx" | "txt" | "md" | "rtf" | "odt" | "log" => "Doc",
        "xls" | "xlsx" | "csv" | "ods" => "Sheet",
        "ppt" | "pptx" | "odp" => "Slide",
        "png" | "jpg" | "jpeg" | "gif" | "bmp" | "webp" | "svg" | "heic" | "tif" | "tiff" => {
            "Image"
        }
        _ => "Other",
    }
}
fn recent(item: &Value, period: &str) -> bool {
    if period.is_empty() {
        return true;
    }
    let modified = js_sys::Date::parse(s(item, "lastModified"));
    let now = js_sys::Date::new_0();
    let from = match period {
        "Today" => js_sys::Date::new_with_year_month_day(
            now.get_full_year(),
            now.get_month() as i32,
            now.get_date() as i32,
        )
        .get_time(),
        _ => {
            now.get_time()
                - 86400000.0
                    * match period {
                        "Week" => 7.0,
                        "Month" => 30.0,
                        _ => 365.0,
                    }
        }
    };
    modified >= from
}
fn results(a: &App, l: &Link) -> Html {
    let h = &a.home;
    let filtered: Vec<_> = h
        .results
        .iter()
        .filter(|v| {
            let item = &v["item"];
            (h.source.is_empty() || h.source == account_key(v))
                && (h.file_type.is_empty() || h.file_type == category(item))
                && recent(item, &h.period)
        })
        .collect();
    html! {<section class="mx-auto flex h-full max-w-5xl flex-col gap-4">
        <div class="flex items-center gap-3">
            <button class="icon-btn" title={t("home.back")} onclick={click(l,|a,l|navigate(a,l,"home"))}>{icon("arrow-left",18)}</button>
            <input type="search" class="field min-w-0 flex-1" placeholder={t("home.searchTabPlaceholder")} value={h.search.clone()} oninput={input(l,|a,_,v|a.home.search=v)}
                onkeydown={handler(l,|a,l,e:KeyboardEvent|if e.key()=="Enter"&&!e.is_composing(){search(a,l)})}/>
            <button class="primary" disabled={h.search.trim().is_empty()} onclick={click(l,search)}>{icon("search",16)}{t("home.searchAction")}</button>
        </div>
        if !h.submitted.is_empty(){<h2 class="text-lg font-semibold">{tr("home.searchResults",&[("query",&h.submitted)])}</h2>}
        if !h.results.is_empty(){
            <div class="flex flex-wrap gap-3 text-sm">
                <label>{t("home.filterSource")}<select class="field ml-1 max-w-56" onchange={change(l,|a,_,v|a.home.source=v)}>
                    <option value="" selected={h.source.is_empty()}>{t("home.filterAll")}</option>
                    {for a.accounts.iter().map(|v|html!{<option value={account_key(v)} selected={account_key(v)==h.source}>{account_name(v)}</option>})}
                </select></label>
                <label>{t("home.filterType")}<select class="field ml-1" onchange={change(l,|a,_,v|a.home.file_type=v)}>
                    <option value="" selected={h.file_type.is_empty()}>{t("home.filterAll")}</option>
                    {for ["Folder","Doc","Sheet","Slide","Image","Other"].into_iter().map(|key|html!{<option value={key} selected={h.file_type==key}>{t(&format!("home.type{key}"))}</option>})}
                </select></label>
                <label>{t("home.filterDate")}<select class="field ml-1" onchange={change(l,|a,_,v|a.home.period=v)}>
                    <option value="" selected={h.period.is_empty()}>{t("home.dateAll")}</option>
                    {for ["Today","Week","Month","Year"].into_iter().map(|key|html!{<option value={key} selected={h.period==key}>{t(&format!("home.date{key}"))}</option>})}
                </select></label>
            </div>
        }
        if filtered.is_empty(){<p class="m-auto text-center text-muted-foreground">{t(if h.searching{"home.searching"}else if h.submitted.is_empty(){"home.searchTabEmpty"}else if h.results.is_empty(){"home.noResults"}else{"home.noFilterResults"})}</p>}
        <div class="min-h-0 divide-y overflow-y-auto">
            {for filtered.iter().enumerate().map(|(i,entry)|{
                let item=&entry["item"];let target=(*entry).clone();
                html!{<div>
                    if i==0||account_key(filtered[i-1])!=account_key(entry){<h3 class="mt-4 px-3 py-2 text-sm font-semibold">{s(entry,"accountName")}</h3>}
                    <button class="flex w-full items-center gap-3 rounded-lg p-3 text-left hover:bg-accent" onclick={click(l,move |a,l|open_result(a,l,&target))}>
                        {icon(if item["isFolder"]==true{"folder"}else{"file"},19)}
                        <div class="min-w-0 flex-1"><p class="truncate text-sm font-medium">{s(item,"name")}</p><p class="truncate text-xs text-muted-foreground">{s(&item["parentReference"],"path")}</p></div>
                        <span class="text-xs text-muted-foreground">{date(s(item,"lastModified"))}</span>
                    </button>
                </div>}
            })}
        </div>
    </section>}
}
pub fn view(a: &App, l: &Link) -> Html {
    match a.section.as_str() {
        "askai" => chat::view(a, l),
        "search" => results(a, l),
        _ => landing(a, l),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_source_includes_cloud_and_account() {
        let global = json!({"homeAccountId":"me","cloudType":"global","driveId":"abc"});
        let china = json!({"homeAccountId":"me","cloudType":"china","driveId":"abc"});
        let result = json!({"homeAccountId":"me","cloudEnv":"china"});
        assert_eq!(account_key(&china), account_key(&result));
        assert_ne!(account_key(&global), account_key(&result));
        assert_ne!(scope(&[global]), scope(&[china]));
    }

    #[test]
    fn search_type_requires_an_extension_and_prioritizes_folders() {
        assert_eq!(category(&json!({"name":"Something.XLSX"})), "Sheet");
        assert_eq!(category(&json!({"name":"pdf"})), "Other");
        assert_eq!(
            category(&json!({"name":"docs.pdf","isFolder":true})),
            "Folder"
        );
    }
}
