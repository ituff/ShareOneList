use super::*;

#[derive(Default)]
pub(super) struct Hub {
    account: Value,
    quota: Value,
    site: Value,
    entries: Value,
    pub(super) modal: &'static str,
    edit: Value,
    alias: String,
    icon: String,
    busy: bool,
}

const ICONS: [(&str, &str, &str); 12] = [
    ("cloud-sky", "cloud", "text-sky-500"),
    ("cloud-orange", "cloud", "text-orange-500"),
    ("globe-blue", "globe", "text-blue-500"),
    ("briefcase-purple", "briefcase", "text-purple-500"),
    ("user-teal", "user-round", "text-teal-500"),
    ("star-amber", "star", "text-amber-500"),
    ("heart-rose", "heart", "text-rose-500"),
    ("rocket-indigo", "rocket", "text-indigo-500"),
    ("leaf-green", "leaf", "text-green-500"),
    ("sun-yellow", "sun", "text-yellow-500"),
    ("music-pink", "music", "text-pink-500"),
    ("camera-cyan", "camera", "text-cyan-500"),
];

fn label(acc: &Value) -> String {
    let name = account_name(acc);
    if name.is_empty() {
        kind(acc)
    } else {
        name
    }
}
fn kind(acc: &Value) -> String {
    t(if acc["cloudType"] == "china" {
        "accounts.cloudChina"
    } else {
        match s(acc, "accountType") {
            "personal" => "accounts.cloudGlobalPersonal",
            "organization" => "accounts.cloudGlobalOrganization",
            _ => "accounts.cloudGlobal",
        }
    })
}

fn register(l: &Link, acc: &Value, drive: &str, name: &str, site: Option<&str>) {
    if drive.is_empty() {
        return;
    }
    request(
        l,
        "catalog_register_drive",
        json!({"accountId":acc["homeAccountId"],"cloudEnv":acc["cloudType"],
        "driveId":drive,"kind":if site.is_some(){"documentLibrary"}else{"onedrive"},"name":name,"siteName":site.unwrap_or_default()}),
        |_, _, _| {},
    )
}

pub(crate) fn sync(a: &mut App, l: &Link) {
    for acc in &a.accounts {
        register(l, acc, s(acc, "driveId"), &label(acc), None);
        if acc["cloudType"] == "global" && acc["accountType"].is_null() {
            let id = acc["homeAccountId"].clone();
            request(
                l,
                "refresh_account_type",
                json!({"cloudEnv":"global","homeAccountId":id}),
                move |a, _, r| {
                    if let (Ok(kind), Some(acc)) = (
                        r,
                        a.accounts
                            .iter_mut()
                            .find(|v| v["homeAccountId"] == id && v["cloudType"] == "global"),
                    ) {
                        acc["accountType"] = kind.clone();
                        if a.files.hub.account["homeAccountId"] == id
                            && a.files.hub.account["cloudType"] == "global"
                        {
                            a.files.hub.account["accountType"] = kind
                        }
                    }
                },
            )
        }
    }
}

pub(super) fn select(a: &mut App, l: &Link, acc: Value) {
    let id = acc["homeAccountId"].clone();
    let cloud = acc["cloudType"].clone();
    if !s(&acc, "driveId").is_empty() {
        request(
            l,
            "get_drive_quota",
            json!({"driveId":acc["driveId"],"cloudEnv":acc["cloudType"]}),
            move |a, _, r| {
                if a.files.hub.account["homeAccountId"] == id
                    && a.files.hub.account["cloudType"] == cloud
                {
                    a.files.hub.quota = r.unwrap_or(json!(false))
                }
            },
        );
    }
    a.files.hub = Hub {
        account: acc,
        ..Default::default()
    };
}
fn browse(a: &mut App, l: &Link, site: Value) {
    a.files.serial += 1;
    let serial = a.files.serial;
    let h = &mut a.files.hub;
    h.site = site.clone();
    h.entries = json!(false);
    let acc = &h.account;
    let id = acc["homeAccountId"].clone();
    request(
        l,
        if site.is_null() {
            "get_sharepoint_sites"
        } else {
            "get_site_drives"
        },
        json!({"cloudEnv":acc["cloudType"],"homeAccountId":id,"siteId":site["id"]}),
        move |a, l, r| {
            let h = &mut a.files.hub;
            if a.files.serial != serial
                || h.account["homeAccountId"] != id
                || h.site != site
                || h.entries != false
            {
                return;
            }
            match r {
                Ok(v) => {
                    if !site.is_null() {
                        for drive in list(&v) {
                            register(
                                l,
                                &h.account,
                                s(drive, "id"),
                                s(drive, "name"),
                                Some(s(&site, "displayName")),
                            );
                        }
                    }
                    h.entries = v
                }
                Err(e) => h.entries = Value::String(e),
            }
        },
    );
}
fn service(a: &mut App, l: &Link, which: &str) {
    let acc = &a.files.hub.account;
    let (cloud, id, drive, name) = (
        s(acc, "cloudType").to_owned(),
        s(acc, "homeAccountId").to_owned(),
        s(acc, "driveId").to_owned(),
        label(acc),
    );
    match which {
        "sharePoint" => browse(a, l, Value::Null),
        "meetingRecordings" => {
            if let Some(i) = a
                .files
                .tabs
                .iter()
                .position(|t| t.recordings && t.account == id)
            {
                a.files.focus(Some(i))
            } else {
                start(
                    a,
                    l,
                    Tab {
                        title: t("recordings.title"),
                        account: id,
                        cloud,
                        recordings: true,
                        ..Default::default()
                    },
                )
            }
        }
        _ if drive.is_empty() => notify(a, l, "error", t("driveHub.noOneDriveDesc")),
        _ => open(a, l, &cloud, &id, &drive, &name, Value::Null),
    }
}
fn submit(a: &mut App, l: &Link) {
    let h = &mut a.files.hub;
    if h.busy {
        return;
    }
    h.busy = true;
    let mut args = json!({"cloudEnv":h.edit["cloudType"]});
    let mode = h.modal;
    let alias = h.alias.trim().to_owned();
    let cmd = match mode {
        "addAccount" => "login",
        "removeAccount" => {
            args["homeAccountId"] = h.edit["homeAccountId"].clone();
            "logout"
        }
        _ => {
            args["homeAccountId"] = h.edit["homeAccountId"].clone();
            args["alias"] = json!(Some(&alias).filter(|x| !x.is_empty()));
            args["icon"] = json!(Some(&h.icon).filter(|x| !x.is_empty()));
            "update_account"
        }
    };
    let id = args["homeAccountId"].clone();
    let cloud = args["cloudEnv"].clone();
    request(l, cmd, args, move |a, l, r| {
        a.files.hub.busy = false;
        let data = match r {
            Ok(v) => v,
            Err(e) => {
                notify(a, l, "error", e);
                return;
            }
        };
        a.files.hub = Hub::default();
        if mode == "addAccount" {
            if a.accounts.iter().any(|v| {
                v["homeAccountId"] == data["homeAccountId"] && v["cloudType"] == data["cloudEnv"]
            }) {
                notify(a, l, "info", t("accounts.alreadyConnected"));
            } else if !alias.is_empty() {
                request(
                    l,
                    "update_account",
                    json!({"cloudEnv":data["cloudEnv"],"homeAccountId":data["homeAccountId"],"alias":alias,"icon":null}),
                    |a, l, r| {
                        if let Err(e) = r {
                            notify(a, l, "error", e)
                        }
                        reload(a, l)
                    },
                );
                return;
            }
        } else if mode == "removeAccount" {
            a.files.tabs.retain_mut(|tab| {
                if tab.account != id || tab.cloud != cloud {
                    return true;
                }
                if let Some(p) = tab.preview.as_mut() {
                    preview::close(tab.id, p, l)
                }
                false
            });
            a.files.focus(None);
            a.home = Default::default();
        } else {
            notify(a, l, "success", t("accounts.editSaved"))
        }
        reload(a, l)
    });
}
fn modal(h: &Hub, l: &Link) -> Html {
    let add = h.modal == "addAccount";
    html! {<div class="overlay"><div class="modal space-y-4">
        <h3 class="text-lg font-semibold">{t(&format!("accounts.{}",h.modal))}</h3>
        if add{
            <label class="block">{t("accounts.cloudType")}<select class="field w-full" onchange={change(l,|a,_,v|a.files.hub.edit["cloudType"]=json!(v))}>
                <option value="global">{t("accounts.cloudGlobal")}</option><option value="china">{t("accounts.cloudChina")}</option></select></label>
        }else{<strong>{account_name(&h.edit)}</strong>}
        if h.modal!="removeAccount"{
            <label class="block">{t(if add{"accounts.displayName"}else{"accounts.aliasLabel"})}<input class="field w-full" value={h.alias.clone()} placeholder={t(if add{"accounts.displayNamePlaceholder"}else{"accounts.aliasPlaceholder"})} oninput={input(l,|a,_,v|a.files.hub.alias=v)}/></label>
            if !add{
                <p>{t("accounts.iconLabel")}</p><div class="flex flex-wrap gap-1">
                {for ICONS.into_iter().map(|(id,sym,color)|html!{<button class={classes!("icon-btn",color,(h.icon==id).then_some("bg-muted ring-1 ring-primary"))} onclick={click(l,move |a,_|{
                    let h=&mut a.files.hub;h.icon=if h.icon==id{String::new()}else{id.into()}
                })}>{icon(sym,24)}</button>})}</div>
                <p class="text-xs text-muted-foreground">{t("accounts.iconHint")}</p>
            }
        }
        <div class="flex justify-end gap-2">
            <button class="btn" disabled={h.busy} onclick={click(l,|a,_|a.files.hub.modal="")}>{t("dialogs.cancel")}</button>
            <button class={if h.modal=="removeAccount"{"danger"}else{"primary"}} disabled={h.busy} onclick={click(l,submit)}>{if h.busy{t("preview.loading")}else{t("dialogs.confirm")}}</button>
        </div>
    </div></div>}
}
fn accounts(a: &App, l: &Link) -> Html {
    let h = &a.files.hub;
    html! {<div class="space-y-5">
        <div class="flex items-center justify-between"><h2 class="text-lg font-semibold">{t("files.title")}</h2>
            <button class="primary" onclick={click(l,|a,_|a.files.hub=Hub{modal:"addAccount",edit:json!({"cloudType":"global"}),..Default::default()})}>{icon("plus",16)}{t("accounts.addAccount")}</button>
        </div>
        if a.accounts.is_empty(){<p class="rounded-lg border border-dashed p-8 text-center text-sm text-muted-foreground">{t("accounts.addAccount")}</p>}
        <div class="space-y-2">
        {for a.accounts.iter().map(|acc|{
            let (_,sym,color)=ICONS.iter().find(|(id,_,_)|*id==s(acc,"icon")).copied().unwrap_or(if acc["cloudType"]=="china"{ICONS[1]}else{ICONS[2]});
            let entry=acc.clone();
            html!{<div class="flex items-center justify-between rounded-lg border bg-card px-4 py-3 transition-colors hover:bg-accent/30">
                <button class="flex min-w-0 flex-1 select-none items-center gap-3 text-left" onclick={handler(l,move |a,l,e:MouseEvent|{
                    // Keyboard activation has a click count of zero.
                    if e.detail()==0 || e.detail()==2{select(a,l,entry.clone())}
                })}>
                    <span class={color}>{icon(sym,20)}</span>
                    <span class="min-w-0"><span class="block truncate text-sm font-medium">{label(acc)}</span><span class="block text-xs text-muted-foreground">{kind(acc)}</span></span>
                </button>
                <div class="flex items-center gap-1">
                {for [("editAccount","pencil"),("removeAccount","trash-2")].into_iter().map(|(action,sym)|{
                    let entry=acc.clone();
                    html!{<button class="icon-btn" title={t(&format!("accounts.{action}"))} onclick={click(l,move |a,_|a.files.hub=Hub{modal:action,edit:entry.clone(),alias:s(&entry,"alias").into(),icon:s(&entry,"icon").into(),..Default::default()})}>{icon(sym,15)}</button>}
                })}</div>
            </div>}
        })}
        </div>
        if !h.modal.is_empty(){{modal(h,l)}}
    </div>}
}
pub(super) fn view(a: &App, l: &Link) -> Html {
    let h = &a.files.hub;
    let acc = &h.account;
    if acc.is_null() {
        return accounts(a, l);
    }
    let personal = acc["accountType"] == "personal" && acc["cloudType"] == "global";
    let q = &h.quota;
    html! {<div class="space-y-4">
        <div class="flex items-center gap-3">
            <button class="icon-btn" title={t("files.back")} onclick={click(l,|a,l|{
                let h=&mut a.files.hub;
                if !h.site.is_null(){browse(a,l,Value::Null)}
                else if !h.entries.is_null(){h.entries=Value::Null}
                else{a.files.focus(None)}
            })}>{icon("arrow-left",20)}</button>
            <h3 class="text-lg font-semibold">{label(acc)}</h3><span class="rounded-full border px-2 py-1 text-xs text-muted-foreground">{kind(acc)}</span>
            {s(&h.site,"displayName")}
        </div>
        if h.entries.is_null(){
            <div class="grid grid-cols-2 gap-4 sm:grid-cols-3">
            {for [("oneDrive","hard-drive","text-blue-500",true),("sharePoint","building-2","text-purple-500",!personal),("meetingRecordings","video","text-red-500",!personal&&acc["cloudType"]=="global")].into_iter().filter(|e|e.3).map(|(id,sym,color,_)|html!{
                <button class="flex flex-col items-center gap-3 rounded-lg border bg-card p-6 hover:border-primary/50 hover:bg-accent/30" onclick={click(l,move|a,l|service(a,l,id))}>
                    <span class={color}>{icon(sym,40)}</span><span class="text-sm font-medium">{t(&format!("driveHub.{id}"))}</span>
                </button>
            })}</div>
            if q.is_object(){
                <div class="panel space-y-3"><div class="flex justify-between text-sm">
                    {for ["used","remaining","total"].into_iter().map(|key|html!{<span>{t(&format!("storage.{key}"))}{" "}{size(q[key].as_u64().unwrap_or_default())}</span>})}
                </div><progress class="w-full accent-primary" max={q["total"].to_string()} value={q["used"].to_string()}/></div>
            }else if q==false{<p>{t("storage.unavailable")}</p>}
        }else if h.entries==false{<p>{t("preview.loading")}</p>}
        else if let Some(error)=h.entries.as_str(){
            <div class="space-y-3 p-8 text-center"><p class="text-destructive">{error}</p>
            <button class="btn" onclick={click(l,|a,l|{let site=a.files.hub.site.clone();browse(a,l,site)})}>{t("errors.retryAction")}</button></div>
        }
        else if list(&h.entries).is_empty(){<p>{t("driveHub.noSharePointDesc")}</p>}
        else{
            <div class="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
            {for list(&h.entries).iter().map(|v|{
                let entry=v.clone();
                html!{<button class="panel flex items-center gap-3 text-left hover:bg-muted" onclick={click(l,move|a,l|{
                    let h=&a.files.hub;
                    if h.site.is_null(){browse(a,l,entry.clone())}
                    else{
                        let acc=h.account.clone();
                        open(a,l,s(&acc,"cloudType"),s(&acc,"homeAccountId"),s(&entry,"id"),s(&entry,"name"),Value::Null)
                    }
                })}>{icon(if h.site.is_null(){"building-2"}else{"folder"},22)}{if h.site.is_null(){s(v,"displayName")}else{s(v,"name")}}</button>}
            })}</div>
        }
    </div>}
}
