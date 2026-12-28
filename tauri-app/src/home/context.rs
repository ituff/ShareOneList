//! Cloud search and the subset of document content shared with the selected model.
use super::*;
use std::collections::HashSet;

pub(super) async fn search_drive(acc: &Value, q: &str) -> Result<Vec<Value>, String> {
    let data = invoke(
        "search_files",
        json!({"driveId":acc["driveId"],"query":q,"scope":"global","cloudEnv":acc["cloudType"]}),
    )
    .await?;
    Ok(list(&data).iter().map(|v|json!({
        "accountName":account_name(acc),"cloudEnv":acc["cloudType"],"homeAccountId":acc["homeAccountId"],
        "driveId":acc["driveId"],"item":v,"path":s(&v["parentReference"],"path")
    })).collect())
}

pub(super) fn record(account: &Value, files: &[Value], query: &str, source: &str) {
    if files.is_empty() {
        return;
    }
    let hits:Vec<_>=files.iter().map(|f|{
        let item=&f["item"];
        json!({"name":item["name"],"itemId":item["id"],"path":path(item),"desc":"","kind":if item["isFolder"]==true{"folder"}else{"file"}})
    }).collect();
    let args = json!({"accountId":account["homeAccountId"],"cloudEnv":account["cloudType"],"driveId":account["driveId"],"question":query,"source":source,"hits":hits});
    spawn_local(async move {
        let _ = invoke("catalog_record_hits", args).await;
    });
}

fn candidates(accounts: Vec<Value>, hits: &[Value]) -> (Vec<Value>, Vec<String>) {
    let mut ranked: Vec<(Value, u64)> = Vec::new();
    let mut locations = Vec::new();
    for hit in hits {
        let Some(acc) = accounts
            .iter()
            .find(|a| a["homeAccountId"] == hit["accountId"] && a["cloudType"] == hit["cloudEnv"])
        else {
            continue;
        };
        let score = hit["visitCount"].as_u64().unwrap_or(0) + 1;
        if let Some((_, weight)) = ranked.iter_mut().find(|(a, _)| {
            a["homeAccountId"] == hit["accountId"]
                && a["driveId"] == hit["driveId"]
                && a["cloudType"] == hit["cloudEnv"]
        }) {
            *weight += score
        } else {
            let mut candidate = acc.clone();
            candidate["driveId"] = hit["driveId"].clone();
            ranked.push((candidate, score))
        }
        if hit["kind"] == "folder" && locations.len() < 5 {
            locations.push(
                [s(hit, "siteName"), s(hit, "path")]
                    .into_iter()
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join("/"),
            );
        }
    }
    if ranked.is_empty() {
        return (accounts, locations);
    }
    ranked.sort_by_key(|v| std::cmp::Reverse(v.1));
    (
        ranked.into_iter().take(4).map(|(acc, _)| acc).collect(),
        locations,
    )
}

fn reader(v: &Value) -> Option<&'static str> {
    if v["isFolder"] == true {
        return None;
    }
    let bytes = v["size"].as_u64().unwrap_or(0);
    let name = s(v, "name").to_lowercase();
    let ext = name.rsplit_once('.').map(|s| s.1).unwrap_or_default();
    if matches!(ext, "docx" | "pptx" | "xlsx" | "pdf") {
        return (bytes <= 5_000_000).then_some("extract_file_text");
    }
    (bytes <= 200_000
        && matches!(
            ext,
            "" | "txt"
                | "md"
                | "markdown"
                | "csv"
                | "json"
                | "xml"
                | "log"
                | "yml"
                | "yaml"
                | "html"
                | "htm"
                | "ini"
                | "cfg"
                | "conf"
                | "properties"
                | "sql"
                | "py"
                | "js"
                | "ts"
                | "tsx"
                | "jsx"
                | "java"
                | "c"
                | "cpp"
                | "h"
                | "cs"
                | "go"
                | "rs"
                | "sh"
                | "bat"
                | "ps1"
        ))
    .then_some("get_text_content")
}
pub(super) fn for_model(f: &Value) -> Value {
    json!({"name":f["item"]["name"],"path":f["path"],"webUrl":s(&f["item"],"webUrl"),"accountName":f["accountName"],"excerpt":f["excerpt"]})
}
pub(super) async fn gather(accounts: Vec<Value>, query: &str) -> (Vec<Value>, Vec<String>) {
    if accounts.is_empty() {
        return Default::default();
    }
    let keywords: Vec<_> = query
        .split(|c: char| c.is_whitespace() || ",，。;；、?？!！".contains(c))
        .filter(|x| !x.is_empty())
        .collect();
    let scope: Vec<_> = accounts
        .iter()
        .map(|v| json!({"accountId":v["homeAccountId"],"cloudEnv":v["cloudType"]}))
        .collect();
    let hits = invoke(
        "catalog_query",
        json!({"keywords":keywords,"accounts":scope,"limit":20}),
    )
    .await
    .unwrap_or_default();
    let (drives, hints) = candidates(accounts, list(&hits));
    let mut terms: Vec<_> = keywords.into_iter().take(4).collect();
    if terms.is_empty() {
        terms.push(query)
    }
    let groups = join_all(
        drives
            .iter()
            .map(|acc| join_all(terms.iter().map(move |q| search_drive(acc, q)))),
    )
    .await;
    let mut files = Vec::new();
    for (drive, group) in drives.iter().zip(groups) {
        let mut seen = HashSet::new();
        let start = files.len();
        for f in group.into_iter().flatten().flatten() {
            if files.len() == 8 {
                break;
            }
            if seen.insert(s(&f["item"], "id").to_owned()) {
                files.push(f)
            }
        }
        record(drive, &files[start..], query, "grounding");
    }
    for (file, cmd) in files
        .iter_mut()
        .filter_map(|f| reader(&f["item"]).map(|c| (f, c)))
        .take(3)
    {
        let args = json!({"cloudEnv":file["cloudEnv"],"driveId":file["driveId"],"homeAccountId":file["homeAccountId"],
            "fileName":file["item"]["name"],"itemId":file["item"]["id"]});
        if let Ok(content) = invoke(cmd, args).await {
            file["excerpt"] = json!(text(&content).chars().take(4000).collect::<String>());
            let args = json!({"cloudEnv":file["cloudEnv"],"driveId":file["driveId"],"accountId":file["homeAccountId"],
                "name":file["item"]["name"],"itemId":file["item"]["id"],"path":path(&file["item"]),"desc":query.chars().take(60).collect::<String>()});
            spawn_local(async move {
                let _ = invoke("catalog_record_ai_read", args).await;
            });
        }
    }
    (files, hints)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scope_and_relevance() {
        let accounts = vec![json!({"homeAccountId":"me","cloudType":"china","driveId":"default"})];
        let hits = json!([
            {"accountId":"me","cloudEnv":"global","driveId":"other","kind":"folder","path":"secret"},
            {"accountId":"me","cloudEnv":"china","driveId":"a","kind":"folder","path":"docs","siteName":"work"},
            {"accountId":"me","cloudEnv":"china","driveId":"b","visitCount":2}
        ]);
        let (drives, paths) = candidates(accounts, list(&hits));
        assert_eq!(paths, ["work/docs"]);
        assert_eq!(drives.len(), 2);
        assert_eq!(drives[0]["driveId"], "b");
        assert!(candidates(Vec::new(), list(&hits)).0.is_empty());
    }
    #[test]
    fn excerpt_limits() {
        assert_eq!(
            reader(&json!({"name":"book.PDF","size":5000000})),
            Some("extract_file_text")
        );
        for v in [
            json!({"name":"book.pdf","size":5000001}),
            json!({"name":"log.txt","size":200001}),
            json!({"name":"movie.mp4"}),
            json!({"name":"a","isFolder":true}),
        ] {
            assert_eq!(reader(&v), None)
        }
        let f = json!({"item":{"name":"log.txt","downloadUrl":"private","parentReference":{"path":"/drive/root:/a"}}});
        assert_eq!(path(&f["item"]), "a/log.txt");
        assert!(!for_model(&f).to_string().contains("private"));
    }
}
