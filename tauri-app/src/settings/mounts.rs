use crate::*;

#[derive(Default)]
pub(super) struct State {
    status: Value,
    diag: Value,
    busy: bool,
    creating: bool,
    account: usize,
    site_scope: bool,
    sites: Value,
    site: String,
    drives: Value,
    drive: String,
    root: String,
    letter: String,
    path: String,
    renaming: String,
    secret: Value,
}

fn label(key: &str) -> String {
    t(&format!("webdavMount.{key}"))
}

pub(super) fn refresh(l: &Link) {
    call(l, "webdav_status", json!({}), |a, _, v| {
        a.settings.mounts.status = v
    });
    call(l, "webdav_diagnose", json!({}), |a, _, v| {
        a.settings.mounts.diag = v
    });
}

fn error(raw: String) -> String {
    for (sentinel, key) in [
        ("duplicate_mount_id", "errDuplicateMountId"),
        ("duplicate_mount", "errDuplicate"),
        ("invalid_mount_id", "errInvalidMountId"),
        ("mount_not_found", "errNotFound"),
        ("server_not_running", "errServerDown"),
        ("no_free_drive_letter", "errNoLetter"),
        ("access_denied_check_diagnostics", "errAccessDenied"),
        ("invalid_credentials", "errCredentials"),
        ("webclient_error_check_diagnostics", "errWebclient"),
        ("fix_cancelled_or_failed", "errFixFailed"),
        ("gvfs_unavailable", "errGvfsUnavailable"),
        ("gvfs_failed", "errGvfsFailed"),
        ("platform_not_supported", "errPlatform"),
        ("mount_failed_macos_error", "errMountFailed"),
    ] {
        if raw.contains(sentinel) {
            return label(key);
        }
    }
    raw
}
fn run(a: &mut App, l: &Link, cmd: &'static str, args: Value, success: &'static str) {
    if a.settings.mounts.busy {
        return;
    }
    a.settings.mounts.busy = true;
    request(l, cmd, args, move |a, l, r| {
        let m = &mut a.settings.mounts;
        m.busy = false;
        match r {
            Ok(_) => {
                m.creating = false;
                m.renaming.clear();
                m.path.clear();
                m.secret = Value::Null;
                notify(a, l, "success", label(success));
                if cmd == "webdav_apply_fix" {
                    let l = l.clone();
                    Timeout::new(3000, move || refresh(&l)).forget();
                } else {
                    refresh(l)
                }
            }
            Err(e) => notify(a, l, "error", error(e)),
        }
    });
}

fn choose_site(a: &mut App, l: &Link, site: String) {
    let m = &mut a.settings.mounts;
    m.site = site.clone();
    m.drives = Value::Null;
    m.drive.clear();
    let idx = m.account;
    let Some(account) = a.accounts.get(idx) else {
        return;
    };
    if site.is_empty() {
        return;
    }
    call(
        l,
        "get_site_drives",
        json!({"cloudEnv":account["cloudType"],"homeAccountId":account["homeAccountId"],"siteId":site}),
        move |a, _, v| {
            let m = &mut a.settings.mounts;
            if m.account == idx && m.site == site {
                m.drive = s(&v[0], "id").into();
                m.drives = v;
            }
        },
    );
}
fn choose_scope(a: &mut App, l: &Link) {
    let m = &mut a.settings.mounts;
    let idx = m.account;
    m.sites = Value::Null;
    m.site.clear();
    m.drive.clear();
    m.drives = Value::Null;
    let Some(account) = a.accounts.get(idx) else {
        return;
    };
    if !m.site_scope {
        return;
    }
    call(
        l,
        "get_sharepoint_sites",
        json!({"cloudEnv":account["cloudType"],"homeAccountId":account["homeAccountId"]}),
        move |a, l, v| {
            if a.settings.mounts.account == idx && a.settings.mounts.site_scope {
                let id = s(&v[0], "id").to_owned();
                a.settings.mounts.sites = v;
                choose_site(a, l, id);
            }
        },
    );
}
fn mount_label(m: &State, account: &Value) -> String {
    if !m.site_scope {
        return account_name(account);
    }
    let site = list(&m.sites)
        .iter()
        .find(|v| s(v, "id") == m.site)
        .map(|v| s(v, "displayName"))
        .unwrap_or_default();
    let drive = list(&m.drives)
        .iter()
        .find(|v| s(v, "id") == m.drive)
        .map(|v| s(v, "name"))
        .unwrap_or_default();
    [site, drive]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" / ")
}
fn create(a: &mut App, l: &Link) {
    let m = &a.settings.mounts;
    let Some(account) = a.accounts.get(m.account) else {
        return;
    };
    let drive = if m.site_scope {
        &m.drive
    } else {
        s(account, "driveId")
    };
    if drive.is_empty() {
        notify(a, l, "error", label("errNoDrive"));
        return;
    }
    let args = json!({"cloudEnv":account["cloudType"],"homeAccountId":account["homeAccountId"],"driveId":drive,
        "rootPath":m.root.trim(),"mountId":Some(m.path.trim()).filter(|p|!p.is_empty()),"label":mount_label(m,account),
        "driveLetter":Some(&m.letter).filter(|s|s.len()==1)});
    run(a, l, "webdav_create_mount", args, "created");
}
fn path_field(m: &State, l: &Link) -> Html {
    html! {<label class="block">{label("pathName")}
    <input class="field w-full" maxlength="32" placeholder={label("pathNamePlaceholder")} value={m.path.clone()} oninput={input(l,|a,_,v|a.settings.mounts.path=v)}/>
    <small class="block text-muted-foreground">{label("pathNameHint")}</small></label>}
}
fn wizard(a: &App, l: &Link) -> Html {
    let m = &a.settings.mounts;
    let Some(account) = a.accounts.get(m.account) else {
        return Html::default();
    };
    html! {<div class="panel space-y-3 text-sm"><h3 class="text-lg font-semibold">{label("newMount")}</h3>
    <div class="grid gap-3 sm:grid-cols-2">
    <label>{label("account")}<select class="field w-full" onchange={change(l,|a,l,v|{a.settings.mounts.account=v.parse().unwrap_or_default();choose_scope(a,l)})}>
     {for a.accounts.iter().enumerate().map(|(i,acc)|html!{<option value={i.to_string()} selected={i==m.account}>{account_name(acc)}{" • "}{label(if acc["cloudType"]=="china"{"envChina"}else{"envGlobal"})}</option>})}
    </select></label>
    <label>{label("scope")}<select class="field w-full" onchange={change(l,|a,l,v|{a.settings.mounts.site_scope=v=="site";choose_scope(a,l)})}>
        <option value="onedrive" selected={!m.site_scope}>{label("scopeOneDrive")}</option><option value="site" selected={m.site_scope}>{label("scopeSite")}</option></select></label>
    if m.site_scope {
        <label>{label("site")}<select class="field w-full" onchange={change(l,choose_site)}>{for list(&m.sites).iter().map(|v|html!{<option value={s(v,"id").to_owned()} selected={s(v,"id")==m.site}>{s(v,"displayName")}</option>})}</select></label>
        <label>{label("drive")}<select class="field w-full" onchange={change(l,|a,_,v|a.settings.mounts.drive=v)}>{for list(&m.drives).iter().map(|v|html!{<option value={s(v,"id").to_owned()} selected={s(v,"id")==m.drive}>{s(v,"name")}</option>})}</select></label>
    }
    <label>{label("subfolder")}<input class="field w-full" value={m.root.clone()} oninput={input(l,|a,_,v|a.settings.mounts.root=v)}/></label>
    if m.diag["platform"]=="windows" {
        <label>{label("letter")}<select class="field w-full" onchange={change(l,|a,_,v|a.settings.mounts.letter=v)}><option value="">{label("letterAuto")}</option>{for ('A'..='Z').rev().map(|c|html!{<option value={c.to_string()}>{c}</option>})}</select></label>
    }
    {path_field(m,l)}
    </div>
    <p>{label("willCreate")}{" · "}{mount_label(m,account)}</p>
    <button class="primary" disabled={m.busy} onclick={click(l,create)}>{label("create")}</button>
    <button class="btn ml-2" onclick={click(l,|a,_|a.settings.mounts.creating=false)}>{label("cancel")}</button></div>}
}
fn copy_connection(a: &mut App, l: &Link, id: String) {
    let m = &mut a.settings.mounts;
    let hide = m.secret["mountId"] == id;
    m.secret = Value::Null;
    if hide {
        return;
    }
    let revision = a.settings.revision;
    call(
        l,
        "webdav_copy_mount_info",
        json!({"mountId":id}),
        move |a, l, mut info| {
            if a.settings.revision != revision {
                return;
            }
            let content = format!(
                "{}\n{}: {}\n{}: {}",
                s(&info, "url"),
                label("copyUser"),
                s(&info, "username"),
                label("copyPass"),
                s(&info, "password")
            );
            let link = l.clone();
            spawn_local(async move {
                let clipboard =
                    js_sys::Reflect::get(window().navigator().as_ref(), &"clipboard".into())
                        .ok()
                        .filter(|v| !v.is_null() && !v.is_undefined());
                let copied = if let Some(v) = clipboard {
                    let clipboard = v.unchecked_into::<web_sys::Clipboard>();
                    wasm_bindgen_futures::JsFuture::from(clipboard.write_text(&content))
                        .await
                        .is_ok()
                } else {
                    false
                };
                dispatch(&link, move |a, l| {
                    if a.settings.revision != revision {
                        return;
                    }
                    if copied {
                        notify(a, l, "success", label("copied"))
                    } else {
                        // Show credentials only as a fallback when copying is unavailable.
                        info["mountId"] = json!(id);
                        a.settings.mounts.secret = info;
                    }
                })
            })
        },
    )
}
fn mount_row(m: &State, l: &Link, v: &Value) -> Html {
    let id = s(v, "mountId").to_owned();
    let mounted = v["mounted"] == true;
    let act = |cmd, done| {
        let id = id.clone();
        click(l, move |a, l| run(a, l, cmd, json!({"mountId":id}), done))
    };
    let rename = id.clone();
    let save = id.clone();
    let info = id.clone();
    html! {<div class="space-y-2 border-t pt-3">
        <div class="flex flex-wrap items-center gap-2"><strong>{s(v,"label")}</strong>{s(v,"driveLetter")}
        {label(if v["cloudEnv"]=="china"{"envChina"}else{"envGlobal"})}
        <span class={if mounted{"text-emerald-600"}else{"text-muted-foreground"}}>{label(if mounted{"mounted"}else{"notMounted"})}</span></div>
        <code class="select-text break-all">{s(v,"url")}</code>
        if m.renaming==id {
            {path_field(m,l)}<small>{label("renameHint")}</small>
            <button class="primary" disabled={m.busy||m.path.trim().is_empty()} onclick={click(l,move |a,l|run(a,l,"webdav_rename_mount",json!({"mountId":save,"newMountId":a.settings.mounts.path.trim()}),"renamed"))}>{label("renameConfirm")}</button>
            <button class="btn" onclick={click(l,|a,_|a.settings.mounts.renaming.clear())}>{label("cancel")}</button>
        } else {
            <div class="flex flex-wrap gap-2">
            <button class="primary" disabled={m.busy} onclick={if mounted{act("webdav_unmount","unmounted")}else{act("webdav_mount","mountDone")}}>{label(if mounted{"unmount"}else{"mount"})}</button>
            <button class="btn" onclick={click(l,move|a,l|copy_connection(a,l,info.clone()))}>{label("copyInfo")}</button>
            <button class="btn" disabled={m.busy} onclick={click(l,move |a,_|{let m=&mut a.settings.mounts;m.secret=Value::Null;m.creating=false;m.renaming=rename.clone();m.path=rename.clone()})}>{label("rename")}</button>
            <button class="danger" disabled={m.busy} onclick={act("webdav_delete_mount","deleted")}>{label("delete")}</button></div>
            if m.secret["mountId"]==id {<div class="select-text break-all bg-muted p-2">{label("copyUser")}{" "}{s(&m.secret,"username")}<br/>{label("copyPass")}{" "}{s(&m.secret,"password")}</div>}
        }
    </div>}
}
pub(super) fn view(a: &App, l: &Link) -> Html {
    let m = &a.settings.mounts;
    let issues = list(&m.diag["issues"]);
    let mounts = list(&m.status["mounts"]);
    html! {<div class="space-y-4 text-sm">
        <section class="panel space-y-3"><div class="flex items-center justify-between"><h3 class="text-lg font-semibold">{label("title")}</h3>
            <button class="icon-btn" title={label("refresh")} onclick={click(l,|_,l|refresh(l))}>{icon("refresh-cw",16)}</button></div>
            <p class="text-muted-foreground">{label("description")}</p>
            <p>{label("gateway")}{" · "}{if m.status["running"]==true{tr("webdavMount.gatewayRunning",&[("port",&m.status["port"].to_string())])}else{label("gatewayStopped")}}</p>
        </section>
        <section class="panel space-y-3"><h3 class="text-lg font-semibold">{label("mounts")}</h3>
        if mounts.is_empty(){<p class="text-muted-foreground">{label("noMounts")}</p>}
        {for mounts.iter().map(|v|mount_row(m,l,v))}
        </section>
        if m.creating { {wizard(a,l)} }else{
            <button class="primary" disabled={a.accounts.is_empty()||m.busy} onclick={click(l,|a,_|{
                let m=&mut a.settings.mounts;
                *m=State{status:m.status.take(),diag:m.diag.take(),creating:true,..Default::default()}
            })}>{icon("plus",16)}{label("newMount")}</button>
            if a.accounts.is_empty(){<p>{label("needAccount")}</p>}
        }
        if m.diag["platform"]=="windows" {
            <section class="panel space-y-2"><h3 class="text-lg font-semibold">{label("diagnosis")}</h3>
            <p>{if issues.is_empty(){label("diagOk")}else{tr("webdavMount.diagIssues",&[("count",&issues.len().to_string())])}}</p>
            {for issues.iter().map(|v|html!{<p>{label(&format!("issue.{}",text(v)))}</p>})}
            if m.diag["fixable"]==true {
                <button class="btn" disabled={m.busy} onclick={click(l,|a,l|run(a,l,"webdav_apply_fix",json!({}),"fixLaunched"))}>{label("applyFix")}</button>
            }
            <p class="text-xs text-muted-foreground">{label("diagHint")}</p></section>
        }
    </div>}
}
