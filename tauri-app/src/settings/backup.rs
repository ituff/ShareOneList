use crate::*;

#[derive(Default)]
pub(super) struct State {
    protected: bool,
    editing_password: bool,
    saving_password: bool,
    folder_request: u32,
    error: String,
    password: String,
    confirm: String,
    import: Value,
    selected: Vec<Value>,
    unlock: String,
    choosing: bool,
    account: usize,
    path: Vec<Value>,
    folders: Vec<Value>,
    name: String,
    loading: bool,
    busy: bool,
}
const ITEMS: [&str; 7] = [
    "tokens",
    "llm_config",
    "llm_keys",
    "chat_history",
    "catalog",
    "webdav_mounts",
    "download_tasks",
];
pub(super) fn refresh(l: &Link) {
    call(l, "get_backup_password_state", json!({}), |a, _, v| {
        a.settings.backup.protected = v["isSet"] == true
    })
}
fn export_name() -> String {
    let now = js_sys::Date::new_0();
    format!(
        "ShareOneList-backup-{}{:02}{:02}-{:02}{:02}.json",
        now.get_full_year(),
        now.get_month() + 1,
        now.get_date(),
        now.get_hours(),
        now.get_minutes()
    )
}
fn set_target(a: &mut App, l: &Link, target: Value) {
    a.settings.backup.busy = true;
    request(
        l,
        "set_auto_backup_target",
        json!({"target":target}),
        move |a, l, result| {
            a.settings.backup.busy = false;
            match result {
                Ok(_) => {
                    a.settings.backup.choosing = false;
                    a.config["autoBackupTarget"] = target.clone();
                    notify(
                        a,
                        l,
                        "success",
                        t(if target.is_null() {
                            "backup.autoCleared"
                        } else {
                            "backup.autoSetDone"
                        }),
                    )
                }
                Err(e) => notify(a, l, "error", e),
            }
        },
    )
}
fn folder(a: &mut App, l: &Link) {
    let revision = a.settings.revision;
    let b = &mut a.settings.backup;
    b.folder_request = b.folder_request.wrapping_add(1);
    let req = b.folder_request;
    b.error.clear();
    b.name.clear();
    let Some(acc) = a.accounts.get(b.account) else {
        return;
    };
    let id = b.path.last().map(|v| s(v, "id")).unwrap_or("root");
    let args = json!({"cloudEnv":acc["cloudType"],"driveId":acc["driveId"],"itemId":id});
    b.loading = true;
    b.folders.clear();
    request(l, "list_files", args, move |a, _, res| {
        if revision != a.settings.revision || a.settings.backup.folder_request != req {
            return;
        }
        a.settings.backup.loading = false;
        match res {
            Ok(v) => {
                a.settings.backup.folders = list(&v)
                    .iter()
                    .filter(|f| f["isFolder"] == true)
                    .cloned()
                    .collect();
                a.settings
                    .backup
                    .folders
                    .sort_by_cached_key(|v| s(v, "name").to_lowercase())
            }
            Err(e) => a.settings.backup.error = e,
        }
    });
}
fn folder_path(b: &State) -> String {
    format!(
        "/{}",
        b.path
            .iter()
            .map(|v| s(v, "name"))
            .collect::<Vec<_>>()
            .join("/")
    )
}
fn create_folder(a: &mut App, l: &Link) {
    let revision = a.settings.revision;
    let b = &mut a.settings.backup;
    let Some(acc) = a.accounts.get(b.account) else {
        return;
    };
    if b.busy || b.loading || b.name.trim().is_empty() {
        return;
    }
    let args = json!({"cloudEnv":acc["cloudType"],"driveId":acc["driveId"],"parentId":b.path.last().map(|v|s(v,"id")).unwrap_or("root"),"name":b.name.trim()});
    b.busy = true;
    request(l, "create_folder", args, move |a, l, result| {
        if revision != a.settings.revision {
            return;
        }
        a.settings.backup.busy = false;
        match result {
            Ok(v) => {
                a.settings.backup.path.push(v);
                folder(a, l)
            }
            Err(e) => notify(a, l, "error", e),
        }
    })
}
fn picker(a: &App, l: &Link) -> Html {
    let b = &a.settings.backup;
    html! {<div class="overlay"><section class="modal space-y-3">
        <h3>{t("backup.picker.title")}</h3>
        if !a.accounts.iter().any(|v|!s(v,"driveId").is_empty()){<p>{t("backup.picker.noAccounts")}</p>}else{
            <label>{t("backup.picker.account")}
                <select class="field w-full" disabled={b.busy||b.loading} onchange={change(l,|a,l,v|{
                    let b=&mut a.settings.backup;b.account=v.parse().unwrap_or_default();b.path.clear();folder(a,l)
                })}>
                    {for a.accounts.iter().enumerate().filter(|(_,acc)|!s(acc,"driveId").is_empty()).map(|(i,acc)|html!{<option value={i.to_string()} selected={i==b.account}>{account_name(acc)}{" · "}{t(if acc["cloudType"]=="china"{"accounts.cloudChina"}else{"accounts.cloudGlobal"})}</option>})}
                </select>
            </label>
            <div class="flex gap-2 items-center">
                <button class="btn" disabled={b.path.is_empty()||b.busy||b.loading} onclick={click(l,|a,l|{a.settings.backup.path.pop();folder(a,l)})}>{icon("arrow-left",16)}</button>
                <nav class="flex min-w-0 items-center overflow-auto whitespace-nowrap text-sm" aria-label={t("backup.picker.currentPath")}>
                {for std::iter::once(t("files.rootFolder")).chain(b.path.iter().map(|f|s(f,"name").to_owned())).enumerate().map(|(i,name)|html!{
                    <><button class="rounded px-2 py-1 hover:bg-muted" disabled={b.busy||b.loading} onclick={click(l,move|a,l|{
                        a.settings.backup.path.truncate(i);folder(a,l)
                    })}>{name}</button>{icon("chevron-right",14)}</>
                })}
                </nav>
            </div>
            <div class="border rounded-md p-2 max-h-52 overflow-y-auto">
                if b.loading{<p>{t("backup.picker.loading")}</p>}else if !b.error.is_empty(){<p class="text-destructive">{&b.error}</p><button class="btn" onclick={click(l,folder)}>{t("errors.retryAction")}</button>}else if b.folders.is_empty(){<p class="text-muted-foreground">{t("backup.picker.empty")}</p>}
                {for b.folders.iter().map(|v|{
                    let f=v.clone();html!{<button class="flex gap-2 items-center w-full py-1 hover:bg-accent" disabled={b.busy} onclick={click(l,move|a,l|{a.settings.backup.path.push(f.clone());folder(a,l)})}>{icon("folder",16)}{s(v,"name").to_owned()}</button>}
                })}
            </div>
            <div class="flex gap-2">
                <input class="field flex-1" maxlength="400" disabled={b.busy||b.loading} value={b.name.clone()} placeholder={t("backup.picker.newFolderPlaceholder")} oninput={input(l,|a,_,v|a.settings.backup.name=v)}
                    onkeydown={handler(l,|a,l,e:KeyboardEvent|if e.key()=="Enter"&&!e.is_composing(){create_folder(a,l)})}/>
                <button class="btn" disabled={b.name.trim().is_empty()||b.loading||b.busy} onclick={click(l,create_folder)}>{t("backup.picker.newFolder")}</button>
            </div>
        }
        <div class="flex gap-2 justify-end">
            <button class="btn" disabled={b.busy} onclick={click(l,|a,_|a.settings.backup.choosing=false)}>{t("dialogs.cancel")}</button>
            <button class="primary" disabled={b.busy||b.loading||!b.error.is_empty()||!a.accounts.get(b.account).is_some_and(|v|!s(v,"driveId").is_empty())} onclick={click(l,|a,l|{
                let b=&a.settings.backup;
                if let Some(acc)=a.accounts.get(b.account){
                    let target=json!({"homeAccountId":acc["homeAccountId"],"cloudEnv":acc["cloudType"],"driveId":acc["driveId"],"folderId":b.path.last().map(|v|s(v,"id")).unwrap_or("root"),"folderPath":folder_path(b)});
                    set_target(a,l,target);
                }
            })}>{t("backup.picker.useFolder")}</button>
        </div>
    </section></div>}
}
fn toggle(items: &mut Vec<Value>, key: &str) {
    if items.iter().any(|v| v == key) {
        items.retain(|v| v != key)
    } else {
        items.push(json!(key))
    }
}
fn import_dialog(b: &State, l: &Link) -> Html {
    html! {<div class="overlay"><section class="modal space-y-3">
        <h3>{t("backup.import")}</h3><p class="break-all">{t("backup.importFile")}{" · "}{s(&b.import,"path").to_owned()}</p>
        <p>{t("backup.importConfirm")}</p>
        if b.import["encrypted"]==true{
            <input type="password" class="field w-full" placeholder={t("backup.enc.importPrompt")} value={b.unlock.clone()} oninput={input(l,|a,_,v|a.settings.backup.unlock=v)}/>
        }
        if !list(&b.import["items"]).is_empty(){<p>{t("backup.importChooseItems")}</p>}
        {for list(&b.import["items"]).iter().map(|item|{
            let name=text(item).to_string();
            let label=t(&format!("backup.items.{name}.name"));
            html!{<label class="block"><input class="mr-2" type="checkbox" checked={b.selected.contains(item)} onchange={change(l,move|a,_,_|toggle(&mut a.settings.backup.selected,&name))}/>{label}</label>}
        })}
        <div class="flex justify-end gap-2">
            <button class="btn" disabled={b.busy} onclick={click(l,|a,_|{a.settings.backup.import=Value::Null;a.settings.backup.unlock.clear()})}>{t("dialogs.cancel")}</button>
            <button class="primary" disabled={b.busy || (b.import["encrypted"]==true && b.unlock.is_empty())} onclick={click(l,|a,l|{
                let b=&mut a.settings.backup;b.busy=true;
                let args=json!({"path":b.import["path"],"password":(b.import["encrypted"]==true).then_some(&b.unlock),"items":(b.selected.len()!=list(&b.import["items"]).len()).then_some(&b.selected)});
                request(l,"import_config",args,|a,l,r|{
                    a.settings.backup.busy=false;
                    match r{
                        Ok(v)=>{
                            // The restored account list may belong to a different set of users.
                            a.accounts.clear();a.files=Default::default();a.home=Default::default();a.tools=Default::default();
                            a.settings.backup=State::default();reload(a,l);refresh(l);notify(a,l,"success",tr("backup.importDone",&[("count",&v["accountsCount"].to_string())]))}
                        Err(e)=>notify(a,l,"error",e)
                    }
                })
            })}>{t("backup.importConfirmButton")}</button>
        </div>
    </section></div>}
}
pub(super) fn view(a: &App, l: &Link) -> Html {
    let b = &a.settings.backup;
    let target = &a.config["autoBackupTarget"];
    let items = list(&a.config["autoBackupItems"]);
    html! {<>
        <section class="panel space-y-3">
            <h3>{t("backup.title")}</h3><p>{t("backup.noTokens")}</p>
            <div class="flex gap-2">
                <button class="btn" onclick={click(l,|_,l|call(l,"plugin:dialog|save",json!({"options":{"defaultPath":export_name()}}),|_,l,path|{
                    if path.is_string(){call(l,"export_config",json!({"path":path}),|a,l,_|notify(a,l,"success",t("backup.exportDone")))}
                }))}>{icon("download",16)}{t("backup.export")}</button>
                <button class="btn" onclick={click(l,|_,l|call(l,"plugin:dialog|open",json!({"options":{"multiple":false,"filters":[{"name":"JSON","extensions":["json"]}]}}),|_,l,path|{
                    if path.is_string(){call(l,"inspect_backup",json!({"path":path}),move|a,_,mut v|{
                        let b=&mut a.settings.backup;
                        b.selected=list(&v["items"]).to_vec();v["path"]=path;b.import=v;b.unlock.clear();
                    })}
                }))}>{icon("upload",16)}{t("backup.import")}</button>
            </div>
        </section>
        <section class="panel space-y-3">
            <h3>{t("backup.itemsTitle")}</h3><p class="text-muted-foreground">{t("backup.itemsHint")}</p>
            {for ITEMS.into_iter().map(|key|html!{
                <label class="block"><input type="checkbox" class="mr-2" checked={items.iter().any(|v|v==key)} onchange={change(l,move|a,l,_|{
                    let mut items=list(&a.config["autoBackupItems"]).to_vec();toggle(&mut items,key);a.config["autoBackupItems"]=json!(items);save_config(a,l);
                })}/>{t(&format!("backup.items.{key}.name"))}
                <span class="block text-muted-foreground text-xs ml-6">{t(&format!("backup.items.{key}.desc"))}</span></label>
            })}
        </section>
        <section class="panel space-y-3">
            <h3>{t("backup.enc.title")}{" · "}{t(if b.protected{"backup.enc.isSet"}else{"backup.enc.notSet"})}</h3>
            <p class="text-muted-foreground">{t("backup.enc.hint")}</p>
            if !b.protected&&items.iter().any(|v|matches!(text(v),"tokens"|"chat_history"|"llm_keys"|"webdav_mounts")){<p class="text-amber-600">{t("backup.enc.needed")}</p>}
            if !b.protected||b.editing_password{
            <div class="flex flex-wrap gap-2">
                <input class="field" type="password" value={b.password.clone()} placeholder={t("backup.enc.newPassword")} oninput={input(l,|a,_,v|a.settings.backup.password=v)}/>
                <input class="field" type="password" value={b.confirm.clone()} placeholder={t("backup.enc.confirmPassword")} oninput={input(l,|a,_,v|a.settings.backup.confirm=v)}/>
                <button class="btn" disabled={b.saving_password} onclick={click(l,|a,l|{
                    let revision=a.settings.revision;
                    let b=&mut a.settings.backup;
                    if b.password.chars().count()<6{return notify(a,l,"error",t("backup.enc.tooShort"))}
                    if b.password!=b.confirm{return notify(a,l,"error",t("backup.enc.mismatch"))}
                    b.saving_password=true;
                    request(l,"set_backup_password",json!({"password":b.password}),move|a,l,r|{
                        if revision!=a.settings.revision{return}
                        let b=&mut a.settings.backup;
                        b.saving_password=false;
                        if let Err(e)=r{return notify(a,l,"error",e)}
                        b.editing_password=false;b.password.clear();b.confirm.clear();b.protected=true;notify(a,l,"success",t("backup.enc.saved"));
                    });
                })}>{t("backup.enc.setPassword")}</button>
                if b.protected{
                    <button class="btn" disabled={b.saving_password} onclick={click(l,|a,_|{
                        let b=&mut a.settings.backup;b.editing_password=false;b.password.clear();b.confirm.clear();
                    })}>{t("dialogs.cancel")}</button>
                }
            </div>
            }else{<button class="btn" onclick={click(l,|a,_|a.settings.backup.editing_password=true)}>{t("backup.enc.change")}</button>}
        </section>
        <section class="panel space-y-3">
            <h3>{t("backup.autoTitle")}</h3><p class="text-muted-foreground">{t("backup.autoHint")}</p>
            <p>{if target.is_null(){t("backup.autoOff")}else{format!("{} · {}",a.accounts.iter().find(|v|v["homeAccountId"]==target["homeAccountId"]&&v["cloudType"]==target["cloudEnv"]).map(account_name).unwrap_or_else(||t("backup.autoAccountMissing")),s(target,"folderPath"))}}</p>
            <button class="btn" onclick={click(l,|a,l|{
                let b=&mut a.settings.backup;b.choosing=true;b.path.clear();
                let target=&a.config["autoBackupTarget"];
                b.account=a.accounts.iter().position(|acc|acc["homeAccountId"]==target["homeAccountId"]&&acc["cloudType"]==target["cloudEnv"]&&!s(acc,"driveId").is_empty())
                    .or_else(||a.accounts.iter().position(|acc|!s(acc,"driveId").is_empty())).unwrap_or_default();folder(a,l)
            })}>{t("backup.autoChoose")}</button>
            if !target.is_null(){<button class="btn ml-2" disabled={b.busy} onclick={click(l,|a,l|set_target(a,l,Value::Null))}>{t("backup.autoClear")}</button>}
        </section>
        if b.choosing{{picker(a,l)}}
        if !b.import.is_null(){{import_dialog(b,l)}}
    </>}
}
