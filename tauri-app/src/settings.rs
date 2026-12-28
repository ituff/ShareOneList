use crate::*;
mod backup;
mod models;
mod mounts;

#[derive(Default)]
pub struct State {
    tab: String,
    revision: u32,
    autostart: bool,
    backup: backup::State,
    models: models::State,
    mounts: mounts::State,
}
/// Clear unsaved secrets on navigation. Late responses from the old form
/// must never repopulate fields in a newly opened tab.
pub fn leave(a: &mut App) {
    let state = &mut a.settings;
    state.revision = state.revision.wrapping_add(1);
    state.backup = Default::default();
    state.models = Default::default();
    state.mounts = Default::default();
}

pub fn open(a: &mut App, l: &Link, tab: &str) {
    if a.settings.tab != tab {
        leave(a);
    }
    a.settings.tab = match tab {
        "llm" | "memory" => "ai",
        "webdav" => "mount",
        _ => tab,
    }
    .into();
    navigate(a, l, "settings");
}
pub fn enter(a: &mut App, l: &Link) {
    if a.settings.tab.is_empty() {
        a.settings.tab = "appearance".into()
    }
    match a.settings.tab.as_str() {
        "general" => call(l, "plugin:autostart|is_enabled", json!({}), |a, _, v| {
            a.settings.autostart = v == true
        }),
        "mount" => mounts::refresh(l),
        "backup" => backup::refresh(l),
        "ai" => models::refresh(l),
        _ => {}
    }
}
pub fn view(a: &App, l: &Link) -> Html {
    let tab = a.settings.tab.as_str();
    let config = &a.config;
    html! {<div class="space-y-5">
        <div><h2 class="text-2xl font-bold">{t("settings.title")}</h2><p class="text-muted-foreground">{t("settings.description")}</p></div>
        <nav class="flex flex-wrap gap-1 border-b">
            {for [("appearance","Appearance"),("general","General"),("downloads","Downloads"),("ai","AI"),("backup","Backup"),("mount","Mount"),("about","About")].into_iter().map(|(id,label)|html!{
                <button class={format!("rounded-t-md border border-b-0 px-4 py-2 text-sm font-medium transition-colors {}",if tab==id{"border-border bg-card text-foreground"}else{"border-transparent text-muted-foreground hover:text-foreground"})} onclick={click(l,move|a,l|open(a,l,id))}>{t(&format!("settings.tab{label}"))}</button>
            })}
        </nav>
        {match tab{
            "ai"=>models::view(a,l),
            "backup"=>backup::view(a,l),
            "mount"=>mounts::view(a,l),
            "general"=>html!{<section class="panel space-y-4">
                <h3>{t("settings.general")}</h3>
                <label class="block"><input type="checkbox" class="mr-2" checked={config["closeToTray"]==true} onchange={change(l,|a,l,v|{a.config["closeToTray"]=json!(v=="true");save_config(a,l)})}/>
                    {t("settings.closeToTray")}<p class="text-xs ml-6 text-muted-foreground">{t("settings.closeToTrayHint")}</p>
                </label>
                <label class="block"><input type="checkbox" class="mr-2" checked={a.settings.autostart} onchange={change(l,|_,l,v|{
                    call(l,if v=="true"{"plugin:autostart|enable"}else{"plugin:autostart|disable"},json!({}),move|a,_,_|a.settings.autostart=v=="true");
                })}/>{t("settings.autostart")}<p class="text-xs ml-6 text-muted-foreground">{t("settings.autostartHint")}</p></label>
            </section>},
            "downloads"=>html!{<section class="panel space-y-3">
                <h3>{t("settings.downloads")}</h3>
                <label class="flex gap-3 items-center">{t("settings.segmentConcurrency")}
                    <select class="field" onchange={change(l,|a,l,v|{a.config["segmentDownloadConcurrency"]=json!(v.parse::<u64>().unwrap_or(4));save_config(a,l)})}>
                        {for [1,4,8,16].into_iter().map(|n|html!{<option value={n.to_string()} selected={config["segmentDownloadConcurrency"]==n}>{tr("settings.segmentConcurrencyOption",&[("count",&n.to_string())])}</option>})}
                    </select>
                </label><p class="text-xs text-muted-foreground">{t("settings.segmentConcurrencyHint")}</p>
            </section>},
            "about"=>html!{<>
                <section class="panel space-y-3"><h3>{t("settings.about")}</h3><p>{t("settings.aboutDescription")}</p>
                <div class="flex items-center justify-between rounded-md bg-muted/40 px-3 py-2"><span class="text-muted-foreground">{t("settings.github")}</span>
                <button class="font-medium hover:underline" onclick={click(l,|_,l|call(l,"plugin:shell|open",json!({"path":"https://github.com/ituff/ShareOneList"}),|_,_,_|{}))}>{"github.com/ituff/ShareOneList"}</button></div></section>
                {update_view(a,l)}
                <section class="panel space-y-3"><h3>{t("settings.followTitle")}</h3><p>{t("settings.followDescription")}</p><img src="wechat-qrcode.png" alt={t("settings.followTitle")} class="w-40 rounded-md border"/></section>
            </>},
            _=>html!{<>
                <section class="panel space-y-3">
                    <h3>{t("settings.appearance")}</h3>
                    <div class="flex flex-wrap gap-3">{for [("light","Light","sun"),("dark","Dark","moon"),("system","System","monitor")].into_iter().map(|(id,name,glyph)|html!{
                        <button class={if config["theme"]==id{"primary"}else{"btn"}} onclick={click(l,move|a,l|{a.config["theme"]=json!(id);save_config(a,l)})}>
                            {icon(glyph,16)}{t(&format!("settings.theme{name}"))}
                        </button>
                    })}</div>
                </section>
                <section class="panel space-y-3">
                    <h3>{t("settings.language")}</h3>
                    <select class="field w-60" onchange={change(l,|a,l,v|{a.config["language"]=json!(v);save_config(a,l)})}>
                        {for [("system",t("settings.languageSystem")),("en-US","English".into()),("zh-CN","简体中文".into()),("ja-JP","日本語".into()),("de-DE","Deutsch".into())].into_iter().map(|(id,label)|html!{<option value={id} selected={config["language"]==id}>{label}</option>})}
                    </select>
                </section>
            </>}
        }}
    </div>}
}
