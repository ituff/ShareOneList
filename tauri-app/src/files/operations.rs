use super::*;

#[derive(Default)]
pub(super) struct Dialog {
    serial: u32,
    kind: &'static str,
    item: Value,
    name: String,
    edit: bool,
    password: String,
    expiration: String,
    link: String,
    properties: Value,
    busy: bool,
}

fn save_bookmarks(a: &mut App, l: &Link) {
    if !window()
        .local_storage()
        .ok()
        .flatten()
        .is_some_and(|store| {
            store
                .set_item(
                    "shareonelist.bookmarks",
                    &json!(a.files.bookmarks).to_string(),
                )
                .is_ok()
        })
    {
        notify(a, l, "error", t("storage.unavailable"))
    }
}
pub(super) fn bookmarks(a: &App, l: &Link) -> Html {
    html! {<section class="space-y-4">
        <h2 class="text-2xl font-bold">{t("nav.bookmarks")}</h2><p class="text-muted-foreground">{t("bookmarks.description")}</p>
        if a.files.bookmarks.is_empty(){<div class="flex flex-col items-center gap-2 rounded-lg border border-dashed p-10 text-center text-sm text-muted-foreground">{icon("bookmark",40)}<p>{t("bookmarks.empty")}</p></div>}
        {for a.files.bookmarks.iter().map(|b|{
            let x=b.clone();let id=s(b,"id").to_owned();
            html!{<div class="panel flex items-center gap-3">
                <span class={if b["isFolder"]==true{"text-yellow-500"}else{"text-blue-500"}}>{icon(if b["isFolder"]==true{"folder"}else{"file-text"},20)}</span>
                <button class="min-w-0 flex-1 text-left" onclick={click(l,move |a,l|{
                    if !a.accounts.iter().any(|v|v["homeAccountId"]==x["homeAccountId"]&&v["cloudType"]==x["cloudEnv"]){notify(a,l,"error",t("errors.loginRequired"));return}
                    let mut item=x.clone();item["id"]=x["itemId"].clone();
                    open(a,l,s(&x,"cloudEnv"),s(&x,"homeAccountId"),s(&x,"driveId"),s(&x,"driveName"),item)
                })}><p class="truncate font-medium">{s(b,"name")}</p><small class="text-muted-foreground">{s(b,"driveName")}{" · "}{t(if b["cloudEnv"]=="china"{"accounts.cloudChina"}else{"accounts.cloudGlobal"})}</small></button>
                <button class="icon-btn" title={t("bookmarks.remove")} onclick={click(l,move|a,l|{
                    a.files.bookmarks.retain(|v|v["id"]!=id);save_bookmarks(a,l)
                })}>{icon("trash-2",17)}</button>
            </div>}
        })}
    </section>}
}

pub(super) fn upload(a: &mut App, l: &Link, folder: bool, paths: Value) {
    let Some(tab) = a
        .files
        .tab()
        .filter(|t| !t.recordings && t.preview.is_none())
    else {
        return;
    };
    let mut args = tab.context();
    args["parentId"] = json!(tab.folder());
    let tab_id = tab.id;
    let destination = tab.folder().to_owned();
    let send = move |l: &Link, paths: Value| {
        if paths.is_null() {
            return;
        }
        let paths = if paths.is_array() {
            paths
        } else {
            json!([paths])
        };
        args[if folder { "folderPath" } else { "filePaths" }] = if folder {
            paths[0].clone()
        } else {
            paths.clone()
        };
        call(
            l,
            if folder {
                "upload_folder"
            } else {
                "upload_files"
            },
            args,
            move |a, l, ids| {
                if let Some(tab) = a.files.find(tab_id) {
                    for task_id in list(&ids).iter().filter_map(Value::as_str) {
                        tab.pending_uploads
                            .insert(task_id.to_owned(), destination.clone());
                    }
                }
                tasks::register_upload(a, l, &ids, &paths);
                notify(a, l, "success", t("tasks.uploadStarted"));
            },
        )
    };
    if paths.is_null() {
        call(
            l,
            "plugin:dialog|open",
            json!({"options":{"directory":folder,"multiple":!folder}}),
            move |_, l, v| send(l, v),
        )
    } else {
        send(l, paths)
    }
}
async fn join(dir: &str, name: &str) -> Result<Value, String> {
    if matches!(name, "." | ".." | "") || name.contains(['/', '\\']) {
        return Err(t("errors.illegalFilename"));
    }
    invoke("plugin:path|join", json!({"paths":[dir,name]})).await
}
async fn save_download(
    mut args: Value,
    items: Vec<Value>,
    mut dir: String,
    l: &Link,
) -> Result<(), String> {
    if items.is_empty() {
        return Ok(());
    }
    if dir.is_empty() {
        dir = text(&invoke("plugin:path|resolve_directory", json!({"directory":7})).await?).into()
    }
    let single = items.len() == 1 && items[0]["isFolder"] != true;
    let path = if single {
        let name = join(&dir, s(&items[0], "name")).await?;
        invoke(
            "plugin:dialog|save",
            json!({"options":{"defaultPath":name}}),
        )
        .await?
    } else {
        invoke(
            "plugin:dialog|open",
            json!({"options":{"directory":true,"defaultPath":dir}}),
        )
        .await?
    };
    if text(&path).is_empty() {
        return Ok(());
    }
    let last = if single {
        invoke("plugin:path|dirname", json!({"path":path})).await?
    } else {
        path.clone()
    };
    dispatch(l, move |a, l| {
        a.config["lastDownloadPath"] = last;
        save_config(a, l)
    });
    let mut files = Vec::new();
    for v in items {
        let name = s(&v, "name");
        if v["isFolder"] == true {
            args["itemId"] = v["id"].clone();
            args["batchName"] = json!(name);
            args["localPath"] = join(text(&path), name).await?;
            invoke("download_folder", args.clone()).await?;
        } else {
            let spec = json!({"itemId":v["id"],"fileName":name,"fileSize":v["size"].as_u64().unwrap_or_default()});
            if single {
                args.as_object_mut()
                    .unwrap()
                    .extend(spec.as_object().unwrap().clone());
                args["localPath"] = path.clone();
                invoke("download_file", args.clone()).await?;
            } else {
                files.push(spec)
            }
        }
    }
    if !files.is_empty() {
        args["localDir"] = path;
        args["batchName"] = json!(tr(
            "tasks.batchDownload",
            &[("count", &files.len().to_string())]
        ));
        args["files"] = json!(files);
        invoke("download_files", args).await?;
    }
    dispatch(l, |a, l| {
        notify(a, l, "success", t("tasks.downloadStarted"))
    });
    Ok(())
}
pub(super) fn download(a: &mut App, l: &Link, items: Vec<Value>) {
    let Some(tab) = a.files.tab() else { return };
    let args = tab.context();
    let dir = s(&a.config, "lastDownloadPath").to_owned();
    let link = l.clone();
    spawn_local(async move {
        let r = save_download(args, items, dir, &link).await;
        dispatch(&link, move |a, l| {
            tasks::refresh(a, l);
            if let Err(e) = r {
                notify(a, l, "error", e)
            }
        })
    });
}

pub(super) fn action(a: &mut App, l: &Link, kind: &'static str, item: Value) {
    a.files.menu = None;
    a.files.serial += 1;
    let serial = a.files.serial;
    let Some(tab) = a.files.tab() else { return };
    let name = s(&item, "name").to_owned();
    match kind {
        "open" => open_item(a, l, item),
        "copyFilename" => copy(l, name),
        "copyDownloadUrl" => copy(
            l,
            item["downloadUrl"]
                .as_str()
                .unwrap_or(s(&item, "webUrl"))
                .to_owned(),
        ),
        "download" => download(a, l, vec![item]),
        "bookmark" => {
            let id = format!("{}:{}:{}", tab.account, tab.drive, s(&item, "id"));
            if !a.files.bookmarks.iter().any(|v| v["id"] == id) {
                let entry = json!({"id":id,"name":name,"driveId":tab.drive,"driveName":tab.title,"itemId":item["id"],"cloudEnv":tab.cloud,"homeAccountId":tab.account,"isFolder":item["isFolder"],"createdAt":js_sys::Date::new_0().to_iso_string().as_string()});
                a.files.bookmarks.push(entry);
                save_bookmarks(a, l);
            }
            notify(a, l, "success", t("success.bookmarked"))
        }
        _ => {
            if kind == "properties" {
                let mut args = tab.context();
                args["itemId"] = item["id"].clone();

                request(l, "get_item_properties", args.clone(), move |a, l, r| {
                    let Some(d) = a.files.dialog.as_mut().filter(|d| d.serial == serial) else {
                        return;
                    };
                    d.properties = match r {
                        Ok(v) => v,
                        Err(e) => {
                            notify(a, l, "error", e);
                            return;
                        }
                    };
                    if d.properties["size"].is_null() || d.item["isFolder"] == true {
                        request(l, "get_item_size", args, move |a, _, r| {
                            if let (Some(d), Ok(size)) =
                                (a.files.dialog.as_mut().filter(|d| d.serial == serial), r)
                            {
                                d.properties["size"] = size
                            }
                        });
                    }
                });
            }
            a.files.dialog = Some(Dialog {
                serial,
                kind,
                item,
                name,
                ..Default::default()
            })
        }
    }
}
fn submit(a: &mut App, l: &Link) {
    let Some(tab) = a.files.tab() else { return };
    let id = tab.id;
    let mut args = tab.context();
    args["parentId"] = json!(tab.folder());
    let Some(d) = a.files.dialog.as_mut().filter(|d| !d.busy) else {
        return;
    };
    let name = d.name.trim();
    let kind = d.kind;
    let serial = d.serial;
    args["itemId"] = d.item["id"].clone();
    let (cmd, key) = match kind {
        "rename" | "createFolder" => {
            if name.is_empty()
                || name.chars().count() > 400
                || name.contains(['*', '?', '"', ':', '<', '>', '|', '/', '\\'])
                || matches!(name, "." | "..")
            {
                let message = t(if name.is_empty() {
                    "errors.cannotBeEmpty"
                } else {
                    "errors.illegalFilename"
                });
                notify(a, l, "error", message);
                return;
            }
            if kind == "rename" {
                args["newName"] = json!(name);
                ("rename_item", "success.renamed")
            } else {
                args["name"] = json!(name);
                ("create_folder", "success.folderCreated")
            }
        }
        "delete" => ("delete_item", "success.fileDeleted"),
        "share" => {
            if !d.link.is_empty() {
                copy(l, d.link.clone());
                return;
            }
            args["options"] = json!({"linkType":if d.edit{"edit"}else{"view"},"expiration":Some(&d.expiration).filter(|s|!s.is_empty()),"password":Some(&d.password).filter(|s|!s.is_empty())});
            ("create_share_link", "success.shareLinkCreated")
        }
        "convert" => ("convert_format", "dialogs.convert.success"),
        _ => return,
    };
    d.busy = true;
    let done = move |a: &mut App, l: &Link, r: Result<Value, String>| {
        let current = a.files.dialog.as_ref().is_some_and(|d| d.serial == serial);
        if let Some(d) = a.files.dialog.as_mut().filter(|d| d.serial == serial) {
            d.busy = false
        }
        match r {
            Ok(value) => {
                if kind == "share" {
                    if let Some(d) = a.files.dialog.as_mut().filter(|d| d.serial == serial) {
                        d.link = text(&value).into()
                    }
                } else {
                    if current {
                        a.files.dialog = None;
                    }
                    if let Some(t) = a.files.find(id) {
                        load(t, l)
                    }
                }
                notify(a, l, "success", t(key))
            }
            Err(e) => notify(a, l, "error", e),
        }
    };
    if kind == "convert" {
        let default = format!("{}.pdf", name.rsplit_once('.').map(|s| s.0).unwrap_or(name));
        request(
            l,
            "plugin:dialog|save",
            json!({"options":{"defaultPath":default,"filters":[{"name":"PDF","extensions":["pdf"]}]}}),
            move |a, l, r| match r {
                Ok(v) if v.is_string() => {
                    args["format"] = json!("pdf");
                    args["savePath"] = v;
                    request(l, cmd, args, done)
                }
                Ok(_) => {
                    if a.files.dialog.as_ref().is_some_and(|d| d.serial == serial) {
                        a.files.dialog = None
                    }
                }
                Err(e) => done(a, l, Err(e)),
            },
        )
    } else {
        request(l, cmd, args, done)
    }
}
fn dialog(d: &Dialog, l: &Link) -> Html {
    let prop = &d.properties;
    let close = click(l, |a, _| a.files.dialog = None);
    html! {<div class="overlay"><div class="modal space-y-4 text-sm">
        <h3 class="text-lg font-semibold">{t(&format!("dialogs.{}.title",d.kind))}</h3>
        if matches!(d.kind,"rename"|"createFolder"){
            <input class="field w-full" autofocus=true placeholder={t(&format!("dialogs.{}.placeholder",d.kind))} value={d.name.clone()}
                onkeydown={handler(l,|a,l,e:KeyboardEvent|if e.key()=="Enter"&&!e.is_composing(){submit(a,l)}else if e.key()=="Escape"{a.files.dialog=None})}
                oninput={input(l,|a,_,v|if let Some(d)=a.files.dialog.as_mut(){d.name=v})}/>
        }else if d.kind=="share" {
            if d.link.is_empty(){
                <label class="block">{t("dialogs.share.linkType")}<select class="field w-full" onchange={change(l,|a,_,v|if let Some(d)=a.files.dialog.as_mut(){d.edit=v=="edit"})}>
                    <option value="view">{t("dialogs.share.view")}</option><option value="edit">{t("dialogs.share.edit")}</option></select></label>
                <label class="block">{t("dialogs.share.expiration")}<input class="field w-full" type="date" value={d.expiration.clone()} oninput={input(l,|a,_,v|if let Some(d)=a.files.dialog.as_mut(){d.expiration=v})}/></label>
                <label class="block">{t("dialogs.share.password")}<input class="field w-full" type="password" value={d.password.clone()} oninput={input(l,|a,_,v|if let Some(d)=a.files.dialog.as_mut(){d.password=v})}/></label>
            }else{<input class="field w-full" readonly=true value={d.link.clone()}/>}
        }else if d.kind=="properties"{
            <dl class="grid select-text grid-cols-[auto_1fr] gap-3 break-all">
            {for [("filename","name"),("size","size"),("modified","lastModifiedDateTime"),("created","createdDateTime"),("webUrl","webUrl")].into_iter().map(|(key,k)|{
                let val=match k{"size"=>prop[k].as_u64().map(size).unwrap_or_else(||"—".into()),"name"=>d.name.clone(),"webUrl"=>s(prop,k).into(),_=>date(s(prop,k))};
                html!{<><dt class="text-muted-foreground">{t(&format!("properties.{key}"))}</dt><dd>{val}</dd></>}
            })}</dl>
        }else{<p>{tr(&format!("dialogs.{}.message",d.kind),&[("name",&d.name)])}</p>}
        <div class="flex justify-end gap-2"><button class="btn" disabled={d.busy} onclick={close}>{t(if d.kind=="properties"{"dialogs.close"}else{"dialogs.cancel"})}</button>
            if d.kind!="properties"{<button class={if d.kind=="delete"{"danger"}else{"primary"}} disabled={d.busy} onclick={click(l,submit)}>{t(if !d.link.is_empty(){"dialogs.share.copyLink"}else{"dialogs.confirm"})}</button>}
        </div>
    </div></div>}
}
pub(super) fn overlays(a: &App, l: &Link) -> Html {
    if let Some(d) = &a.files.dialog {
        return dialog(d, l);
    }
    let Some((x, y, v)) = &a.files.menu else {
        return Html::default();
    };
    let style = format!(
        "left:clamp(4px,{}px,calc(100vw - 220px));top:clamp(4px,{}px,calc(100vh - 400px));",
        x, y
    );
    html! {<div class="fixed z-40 max-h-[90vh] w-52 overflow-y-auto rounded-lg border bg-card p-1 text-sm shadow-lg" {style}>
        {for [("open","folder-open"),("download","download"),("bookmark","bookmark"),("rename","pencil"),("share","share-2"),("convert","file-text"),("copyFilename","copy"),("copyDownloadUrl","link"),("properties","info"),("delete","trash-2")].into_iter().filter(|(key,_)|match *key{
            "convert"=>preview::kind(v)=="doc"&&!s(v,"name").to_lowercase().ends_with(".pdf"),
            "open"=>v["isFolder"]==true||!preview::kind(v).is_empty(),
            "copyDownloadUrl"=>v["isFolder"]!=true&&(v["downloadUrl"].is_string()||v["webUrl"].is_string()),
            _=>true
        }).map(|(key,sym)|{
            let item=v.clone();
            html!{<button class={classes!("flex","w-full","items-center","gap-2","rounded","px-3","py-2","hover:bg-accent",(key=="delete").then_some("text-destructive"))} onclick={click(l,move |a,l|action(a,l,key,item.clone()))}>{icon(sym,16)}{t(&format!("fileOps.{key}"))}</button>}
        })}
    </div>}
}
