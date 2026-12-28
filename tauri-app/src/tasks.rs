use crate::*;
use std::collections::HashSet;

#[derive(Default)]
pub struct State {
    rows: Vec<Value>,
    removed: HashSet<String>,
    filter: &'static str,
    shutdown: bool,
}

fn matches_filter(v: &Value, filter: &str) -> bool {
    match filter {
        "All" | "" => true,
        "Downloading" => matches!(s(v, "status"), "queued" | "downloading" | "uploading"),
        _ => s(v, "status").eq_ignore_ascii_case(filter),
    }
}

impl State {
    fn merge(&mut self, data: Value, upload: bool) {
        let id = s(&data, "taskId");
        if id.is_empty() || self.removed.contains(id) {
            return;
        }
        let index = self.rows.iter().position(|v| v["taskId"] == id);
        let row = match index {
            Some(i) => &mut self.rows[i],
            None => {
                self.rows.push(json!({"upload":upload}));
                self.rows.last_mut().unwrap()
            }
        };
        if row["status"] == "cancelled"
            || row["status"] == "completed" && data["status"] != "completed"
        {
            return;
        }
        if let Value::Object(map) = data {
            for (key, val) in map {
                if !val.is_null() || key == "error" {
                    row[key] = val
                }
            }
        }
        if row["status"] == "completed" {
            row["failedFiles"] = json!([])
        }
    }
}

pub fn refresh(_: &mut App, l: &Link) {
    call(l, "get_download_tasks", json!({}), |a, _, results| {
        for snapshot in list(&results) {
            let mut v = snapshot.clone();
            v["taskId"] = v["id"].take();
            v["transferredBytes"] = v["downloadedBytes"].take();
            v["fileName"] = v["name"].take();
            a.tasks.merge(v, false);
        }
    })
}

pub fn register_upload(a: &mut App, l: &Link, ids: &Value, paths: &Value) {
    for (i, id) in list(ids).iter().enumerate() {
        if let Some(existing) = a.tasks.rows.iter_mut().find(|v| v["taskId"] == *id) {
            existing["upload"] = json!(true);
            if existing["status"] == "completed" {
                files::uploaded(a, l, text(id))
            }
        } else {
            let path = text(&paths[i]);
            let name = path.rsplit(['/', '\\']).next().unwrap_or_default();
            a.tasks.merge(
                json!({"taskId":id,"fileName":name,"localPath":path,"status":"queued"}),
                true,
            )
        }
    }
}
pub fn event(a: &mut App, l: &Link, data: Value) {
    let status = s(&data, "status");
    let id = s(&data, "taskId");
    if a.tasks.removed.contains(id)
        || a.tasks.rows.iter().any(|v| {
            v["taskId"] == id
                && (v["status"] == "cancelled"
                    || v["status"] == status && matches!(status, "completed" | "failed"))
        })
    {
        return;
    }
    let upload = status == "uploading"
        || a.tasks
            .rows
            .iter()
            .any(|v| v["taskId"] == id && v["upload"] == true);
    if upload && status == "completed" {
        alert(
            a,
            format!("{} · {}", t("tasks.uploadCompleted"), s(&data, "fileName")),
        );
        files::uploaded(a, l, id);
    } else if matches!(status, "completed" | "failed") {
        alert(
            a,
            format!(
                "{} · {} {}",
                t(if status == "completed" {
                    "notifications.downloadComplete"
                } else {
                    "notifications.downloadFailed"
                }),
                s(&data, "fileName"),
                s(&data, "error")
            ),
        );
    }
    a.tasks.merge(data, upload);
}

fn remove(a: &mut App, l: &Link, id: &str) {
    if a.tasks
        .rows
        .iter()
        .any(|v| v["taskId"] == id && v["upload"] != true)
    {
        request(l, "remove_download", json!({"taskId":id}), |_, _, _| {});
    }
    a.tasks.removed.insert(id.to_owned());
    a.tasks.rows.retain(|v| v["taskId"] != id);
}

pub fn retry(a: &mut App, l: &Link, id: &str) {
    if a.tasks
        .rows
        .iter()
        .any(|v| v["taskId"] == id && matches!(s(v, "status"), "paused" | "failed"))
    {
        command(a, l, id, "resume_download")
    }
}

fn command(a: &mut App, l: &Link, id: &str, cmd: &'static str) {
    let Some(row) = a.tasks.rows.iter_mut().find(|v| v["taskId"] == id) else {
        return;
    };
    let id = id.to_owned();
    if cmd == "remove" {
        remove(a, l, &id);
        return;
    }
    let mut args = json!({"taskId":id,"cloudEnv":row["cloudEnv"]});
    if cmd == "open_containing_folder" {
        args = json!({"path":row["localPath"]});
    }
    if cmd == "redownload_files" {
        let names: Vec<_> = problems(row).map(|v| s(v, "fileName")).collect();
        if names.is_empty() {
            return;
        }
        args["fileNames"] = json!(names);
        args["newBatchName"] = json!(tr(
            "tasks.redownloadBatchName",
            &[("name", s(row, "fileName"))]
        ));
    }
    row["busy"] = json!(true);
    request(l, cmd, args, move |a, l, res| {
        let Some(v) = a.tasks.rows.iter_mut().find(|v| v["taskId"] == id) else {
            return;
        };
        v["busy"] = json!(false);
        match res {
            Err(err) => notify(a, l, "error", err),
            Ok(data) => match cmd {
                "cancel_download" | "cancel_upload" => {
                    v["status"] = json!("cancelled");
                    v["speedBps"] = json!(0)
                }
                "pause_download" => v["status"] = json!("paused"),
                "resume_download" => {
                    v["status"] = json!("downloading");
                    v["error"] = Value::Null
                }
                "verify_batch_files" => v["verification"] = data,
                "redownload_files" => {
                    v["verification"] = Value::Null;
                    refresh(a, l)
                }
                _ => {}
            },
        }
    })
}
fn problems(v: &Value) -> impl Iterator<Item = &Value> {
    list(&v["verification"]).iter().filter(|f| {
        matches!(
            s(f, "status"),
            "missing" | "size-mismatch" | "hash-mismatch"
        )
    })
}

fn row(v: &Value, l: &Link) -> Html {
    let id = s(v, "taskId").to_owned();
    let status = s(v, "status");
    let upload = v["upload"] == true;
    let total = v["totalBytes"].as_u64().unwrap_or(0);
    let done = v["transferredBytes"].as_u64().unwrap_or(0);
    let percent = (100.0 * done as f64 / total.max(1) as f64)
        .round()
        .min(100.) as u64;
    let sec = v["elapsedSecs"].as_f64().unwrap_or_default() as u64;
    let elapsed = if sec >= 3600 {
        format!("{:02}:{:02}:{:02}", sec / 3600, sec / 60 % 60, sec % 60)
    } else {
        format!("{:02}:{:02}", sec / 60, sec % 60)
    };
    let button = |cmd: &'static str, glyph: &str, key: &str| {
        let id = id.clone();
        html! {<button class="icon-btn" disabled={v["busy"]==true} title={t(key)} onclick={click(l,move |a,l|command(a,l,&id,cmd))}>{icon(glyph,16)}</button>}
    };
    let checks = list(&v["verification"]);
    let bad = problems(v).count();
    let ok = checks.iter().filter(|r| r["status"] == "verified").count();
    let (key, color, progress_color) = match status {
        "completed" => ("Completed", "bg-green-100 text-green-700", "bg-green-600"),
        "failed" => ("Failed", "bg-red-100 text-red-700", "bg-red-600"),
        "uploading" => ("Uploading", "bg-blue-100 text-blue-700", "bg-blue-600"),
        "downloading" => ("Downloading", "bg-blue-100 text-blue-700", "bg-blue-600"),
        "paused" => ("Paused", "bg-yellow-100 text-yellow-700", "bg-yellow-600"),
        "cancelled" => (
            "Cancelled",
            "bg-muted text-muted-foreground",
            "bg-muted-foreground",
        ),
        _ => ("Queued", "bg-yellow-100 text-yellow-700", "bg-yellow-600"),
    };
    html! {<article key={id.clone()} class="panel space-y-2">
        <div class="flex items-center gap-2">
            <strong class="flex-1 truncate" title={s(v,"fileName").to_owned()}>{s(v,"fileName").to_owned()}</strong>
            <span class={format!("px-2 py-0.5 rounded text-xs {color}")}>{t(&format!("tasks.status{key}"))}</span>
            if !upload&&status=="downloading" { {button("pause_download","pause","tasks.pause")} }
            if !upload&&matches!(status,"paused"|"failed") { {button("resume_download","play","tasks.resume")} }
            if matches!(status,"queued"|"downloading"|"uploading"|"paused"|"failed") {
                {button(if upload{"cancel_upload"}else{"cancel_download"},"x","tasks.cancel")}
            }
            if !upload&&!s(v,"localPath").is_empty(){{button("open_containing_folder","folder-open","tasks.openFolder")}}
            if !upload&&matches!(status,"completed"|"paused"|"failed"){{button("verify_batch_files","shield-check","tasks.verifyFiles")}}
            if matches!(status,"cancelled"|"completed"|"failed"){{button("remove","trash-2","tasks.remove")}}
        </div>
        <div class="h-1.5 rounded bg-muted overflow-hidden"><div class={format!("h-full {progress_color} transition-all")} style={format!("width:{percent}%")}></div></div>
        <div class="flex justify-between text-xs text-muted-foreground">
            <span>{format!("{} / {} · {percent}%",size(done),size(total))}</span>
            <span>{format!("{}/s · {elapsed}",size(v["speedBps"].as_u64().unwrap_or_default()))}</span>
        </div>
        if !s(v,"error").is_empty(){<p class="text-destructive">{s(v,"error").to_owned()}</p>}
        if !list(&v["failedFiles"]).is_empty(){
            <details><summary>{t("tasks.someFilesFailed")}</summary>
                {for list(&v["failedFiles"]).iter().map(|f|html!{<p>{format!("{} {}",s(f,"fileName"),s(f,"error"))}</p>})}
            </details>
        }
        if !checks.is_empty(){
            <details open={bad>0}><summary>{tr("tasks.verifySummary",&[("ok",&ok.to_string()),("bad",&(checks.len()-ok).to_string())])}</summary>
                {for checks.iter().map(|f|{
                    let k=match s(f,"status"){"missing"=>"Missing","size-mismatch"=>"SizeMismatch","hash-mismatch"=>"HashMismatch","verified"=>"Verified","not-downloaded"=>"NotDownloaded",_=>"HashUnavailable"};
                    html!{<p class="text-xs py-1">{format!("{} · {} {}",s(f,"fileName"),t(&format!("tasks.verify{k}")),s(f,"detail"))}</p>}
                })}
            </details>
            if bad>0{<button class="btn" disabled={v["busy"]==true} onclick={click(l,move|a,l|command(a,l,&id,"redownload_files"))}>{tr("tasks.redownloadFiles",&[("count",&bad.to_string())])}</button>}
        }
    </article>}
}

pub fn view(a: &App, l: &Link) -> Html {
    let filter = a.tasks.filter;
    html! {<div class="space-y-5">
        <h2 class="text-2xl font-bold">{t("tasks.title")}</h2>
        <nav class="flex flex-wrap gap-2">{for ["All","Downloading","Completed","Paused","Cancelled","Failed"].into_iter().map(|f|html!{
            <button class={if filter==f||(filter.is_empty()&&f=="All"){"primary"}else{"btn"}} onclick={click(l,move|a,_|a.tasks.filter=f)}>{t(&format!("tasks.filter{f}"))}</button>
        })}</nav>
        {for [false,true].into_iter().map(|upload|{
            let group:Vec<_>=a.tasks.rows.iter().filter(|v|v["upload"]==upload).collect();
            let visible:Vec<_>=group.iter().filter(|v|matches_filter(v,filter)).collect();
            html!{<section class="space-y-3">
                <div class="flex flex-wrap items-center gap-2">
                    <h3 class="text-lg font-semibold mr-auto">{format!("{} ({})",t(if upload{"tasks.uploads"}else{"tasks.downloads"}),visible.len())}</h3>
                    if !upload{
                        {for [("paused","resume_download","tasks.resumeAll"),("downloading","pause_download","tasks.pauseAll")].into_iter().map(|(status,cmd,key)|{
                            let ids:Vec<_>=group.iter().filter(|v|v["status"]==status).map(|v|s(v,"taskId").to_owned()).collect();
                            html!{<button class="btn" disabled={ids.is_empty()} onclick={click(l,move |a,l|for id in &ids {command(a,l,id,cmd)})}>{t(key)}</button>}
                        })}
                        <label class="text-sm flex items-center gap-1"><input type="checkbox" checked={a.tasks.shutdown} onchange={change(l,|a,_,v|a.tasks.shutdown=v=="true")}/>{t("tasks.shutdownAfterDownload")}</label>
                    }
                    <button class="btn" disabled={!group.iter().any(|v|v["status"]=="completed")} onclick={click(l,move |a,l|{
                        let ids:Vec<_>=a.tasks.rows.iter().filter(|v|v["upload"]==upload && v["status"]=="completed").map(|v|s(v,"taskId").to_owned()).collect();
                        for id in ids {remove(a,l,&id)}
                    })}>{t("tasks.clearCompleted")}</button>
                </div>
                if visible.is_empty(){<p class="text-center py-8 text-muted-foreground text-sm">{t(if group.is_empty(){"tasks.noTasks"}else{"tasks.noMatching"})}</p>}
                {for visible.into_iter().map(|v|row(v,l))}
            </section>}
        })}
    </div>}
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn completion_survives_delayed_progress_and_keeps_metadata() {
        let mut state = State::default();
        state.merge(
            json!({"taskId":"d","status":"downloading","cloudEnv":"china","localPath":"demo"}),
            false,
        );
        state.merge(
            json!({"taskId":"d","status":"completed","localPath":null}),
            false,
        );
        state.merge(
            json!({"taskId":"d","status":"downloading","transferredBytes":3}),
            false,
        );
        assert_eq!(state.rows.len(), 1);
        assert_eq!(state.rows[0]["status"], "completed");
        assert_eq!(state.rows[0]["localPath"], "demo");
        assert_eq!(state.rows[0]["cloudEnv"], "china");
    }
    #[test]
    fn late_progress_does_not_revive_cancelled_tasks() {
        let mut state = State::default();
        state.merge(json!({"taskId":"A","status":"cancelled"}), false);
        state.merge(json!({"taskId":"A","status":"completed"}), false);
        assert!(matches_filter(&state.rows[0], "Cancelled"));
        assert!(!matches_filter(&state.rows[0], "Completed"));
    }
}
