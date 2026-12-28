use crate::*;
const PRESETS: [(&str, &str); 8] = [
    ("openai", "https://api.openai.com/v1"),
    ("azure-openai", "https://<resource-name>.openai.azure.com"),
    ("deepseek", "https://api.deepseek.com/v1"),
    (
        "dashscope",
        "https://dashscope.aliyuncs.com/compatible-mode/v1",
    ),
    ("moonshot", "https://api.moonshot.cn/v1"),
    ("zhipu", "https://open.bigmodel.cn/api/paas/v4"),
    ("ollama", "http://localhost:11434/v1"),
    ("custom", ""),
];

#[derive(Default)]
pub(super) struct State {
    provider: Value,
    remove: Value,
    secret: String,
    suggestions: Vec<String>,
    busy: bool,
    operation: &'static str,
    focused: Option<usize>,
    highlight: usize,
    extracting: bool,
    memories: Vec<Value>,
    edit: String,
    content: String,
    forget: String,
    conversation: String,
}

pub(super) fn refresh(l: &Link) {
    call(l, "get_llm_config", json!({}), |a, _, v| a.llm = v);
    call(l, "memory_list", json!({}), |a, _, v| {
        a.settings.models.memories = list(&v).to_vec()
    })
}
fn model() -> Value {
    json!({"id":format!("model-{}",js_sys::Date::now()),"modelId":"","displayName":""})
}
fn preset(p: &mut Value, id: &str) {
    let azure = id == "azure-openai";
    p["preset"] = json!(id);
    p["kind"] = json!(if azure {
        "azure_openai"
    } else {
        "openai_compatible"
    });
    if let Some((_, url)) = PRESETS
        .iter()
        .find(|(key, url)| *key == id && !url.is_empty())
    {
        p["baseUrl"] = json!(url)
    }
    p["apiVersion"] = json!(azure.then_some("2024-10-21"));
}
fn edit(a: &mut App, v: Value) {
    let x = &mut a.settings.models;
    x.secret.clear();
    x.suggestions.clear();
    x.focused = None;
    x.highlight = 0;
    x.provider = v;
}

fn execute(a: &mut App, l: &Link, cmd: &'static str) {
    let revision = a.settings.revision;
    let x = &mut a.settings.models;
    if x.busy {
        return;
    }
    x.operation = cmd;
    x.busy = true;
    let args = json!({"provider":x.provider,"apiKey":(!x.secret.is_empty()).then_some(&x.secret)});
    request(l, cmd, args, move |a, l, r| {
        if revision != a.settings.revision {
            if cmd == "save_llm_provider" {
                call(l, "get_llm_config", json!({}), |a, _, v| a.llm = v)
            }
            return;
        }
        a.settings.models.operation = "";
        a.settings.models.busy = false;
        match r {
            Err(e) => notify(a, l, "error", e),
            Ok(v) => match cmd {
                "save_llm_provider" => {
                    a.llm = v;
                    edit(a, Value::Null);
                    notify(a, l, "success", t("llm.toast.saved"))
                }
                "list_llm_models" => {
                    a.settings.models.suggestions =
                        list(&v).iter().map(|m| text(m).to_owned()).collect();
                    notify(
                        a,
                        l,
                        "success",
                        tr(
                            "llm.toast.modelsFetched",
                            &[("count", &list(&v).len().to_string())],
                        ),
                    );
                }
                _ => notify(a, l, "success", t("llm.toast.testOk")),
            },
        }
    });
}

/// Match in the same order as the desktop picker. Some WebKit versions
/// do not provide keyboard filtering for datalist inputs.
fn matches<'a>(ids: &'a [String], query: &str) -> Vec<&'a str> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return ids.iter().take(12).map(String::as_str).collect();
    }
    let mut result = Vec::new();
    for id in ids {
        let lower = id.to_lowercase();
        let score = if lower == q {
            0
        } else if lower.starts_with(&q) {
            1
        } else if lower.contains(&q) {
            2
        } else {
            let mut remaining = lower.chars();
            if !q.chars().all(|ch| remaining.any(|c| c == ch)) {
                continue;
            }
            3
        };
        result.push((score, id.chars().count(), id.as_str()));
    }
    result.sort_unstable();
    result.into_iter().take(12).map(|(_, _, id)| id).collect()
}
fn set_id(x: &mut State, i: usize, name: String, selected: bool) {
    let Some(m) = x.provider["models"].get_mut(i) else {
        return;
    };
    if m["displayName"] == m["modelId"] || selected && s(m, "displayName").is_empty() {
        m["displayName"] = json!(name)
    }
    m["modelId"] = json!(name);
    x.focused = (!selected).then_some(i);
    x.highlight = 0;
}
fn model_field(x: &State, l: &Link, i: usize, m: &Value) -> Html {
    let suggestions = if x.focused == Some(i) {
        matches(&x.suggestions, s(m, "modelId"))
    } else {
        vec![]
    };
    html! {<div class="relative min-w-0 flex-1">
        <input class="field w-full" autocomplete="off" placeholder={t("llm.modelIdPlaceholder")} value={s(m,"modelId").to_owned()}
            onfocus={handler(l,move|a,_,_:FocusEvent|{a.settings.models.focused=Some(i);a.settings.models.highlight=0})}
            onblur={handler(l,|a,_,_:FocusEvent|a.settings.models.focused=None)}
            oninput={input(l,move|a,_,v|set_id(&mut a.settings.models,i,v,false))}
            onkeydown={handler(l,move|a,_,e:KeyboardEvent|{
                let x=&mut a.settings.models;
                if e.is_composing()||x.focused!=Some(i){return}
                let choices=matches(&x.suggestions,s(&x.provider["models"][i],"modelId"));
                let n=choices.len();
                if n==0{return}
                match e.key().as_str(){
                    "ArrowDown"=>x.highlight=(x.highlight+1)%n,
                    "ArrowUp"=>x.highlight=(x.highlight+n-1)%n,
                    "Enter"=>{let id=choices[x.highlight%n].to_owned();set_id(x,i,id,true)},
                    "Escape"=>x.focused=None,
                    _=>return
                }
                e.prevent_default();
                if let Some(el)=document().get_element_by_id(&format!("model-choice-{}",x.highlight)){el.scroll_into_view_with_bool(false)}
            })}/>
        if !suggestions.is_empty(){
            <div class="absolute z-10 mt-1 max-h-44 w-full overflow-y-auto rounded-md border bg-popover p-1 text-popover-foreground shadow-md">
                {for suggestions.into_iter().enumerate().map(|(j,id)|{
                    let name=id.to_owned();
                    html!{<button id={format!("model-choice-{j}")} class={classes!("block","w-full","truncate","rounded","p-2","text-left","text-xs","hover:bg-accent",(x.highlight==j).then_some("bg-accent"))}
                        onmousedown={handler(l,move|a,_,e:MouseEvent|{e.prevent_default();set_id(&mut a.settings.models,i,name.clone(),true)})}>{id}</button>}
                })}
            </div>
        }
    </div>}
}
fn editor(x: &State, l: &Link) -> Html {
    let p = &x.provider;
    let field = |key: &'static str| {
        html! {<label class="block">{t(&format!("llm.{key}"))}
        <input class="field w-full mt-1" value={s(p,key).to_owned()} oninput={input(l,move|a,_,v|{if key=="baseUrl"{a.settings.models.suggestions.clear()}a.settings.models.provider[key]=if key=="apiVersion"&&v.is_empty(){Value::Null}else{json!(v)}})}/></label>}
    };
    let models = list(&p["models"]);
    html! {<div class="overlay"><section class="modal space-y-3 max-w-2xl">
        <h3>{t(if s(p,"id").is_empty(){"llm.addProvider"}else{"llm.editProvider"})}</h3>
        <label class="block">{t("llm.providerName")}<input class="field w-full mt-1" value={s(p,"name").to_owned()} oninput={input(l,|a,_,v|a.settings.models.provider["name"]=json!(v))}/></label>
        <label class="block">{t("llm.preset")}
            <select class="field w-full mt-1" disabled={x.busy} onchange={change(l,|a,_,v|{preset(&mut a.settings.models.provider,&v);a.settings.models.suggestions.clear()})}>
            {for PRESETS.iter().map(|(id,_)|html!{<option value={*id} selected={p["preset"]==*id}>{t(&format!("llm.presets.{id}"))}</option>})}
            </select>
        </label>
        {field("baseUrl")}
        if p["kind"]=="azure_openai"{{field("apiVersion")}}
        <label class="block">{t("llm.apiKey")}
            <input class="field w-full mt-1" type="password" autocomplete="new-password" value={x.secret.clone()} oninput={input(l,|a,_,v|a.settings.models.secret=v)}
              placeholder={t(if p["hasApiKey"]==true{"llm.apiKeyPlaceholderStored"}else{"llm.apiKeyPlaceholder"})}/>
            <span class="text-xs text-muted-foreground">{t("llm.apiKeyHint")}</span>
        </label>
        <div class="flex items-center gap-2">
            <strong class="mr-auto">{t("llm.models")}</strong>
            <button class="btn" disabled={x.busy} onclick={click(l,|a,l|execute(a,l,"list_llm_models"))}>{t(if x.operation=="list_llm_models"{"llm.fetchingModels"}else{"llm.fetchModels"})}</button>
            <button class="btn" onclick={click(l,|a,_|if let Some(ms)=a.settings.models.provider["models"].as_array_mut(){ms.push(model())})}>{t("llm.addModel")}</button>
        </div>
        if !x.suggestions.is_empty(){<p class="text-xs text-muted-foreground">{tr("llm.modelsAvailableHint",&[("count",&x.suggestions.len().to_string())])}</p>}
        {for models.iter().enumerate().map(|(i,m)|html!{<div class="flex gap-2">
            {model_field(x,l,i,m)}
            <input class="field flex-1" placeholder={t("llm.modelNamePlaceholder")} value={s(m,"displayName").to_owned()} oninput={input(l,move|a,_,v|a.settings.models.provider["models"][i]["displayName"]=json!(v))}/>
            <button class="icon-btn" disabled={models.len()<=1} onclick={click(l,move|a,_|{if let Some(ms)=a.settings.models.provider["models"].as_array_mut(){ms.remove(i);}})}>{icon("trash-2",15)}</button>
        </div>})}
        <div class="flex justify-end gap-2">
            <button class="btn mr-auto" disabled={x.busy} onclick={click(l,|a,l|execute(a,l,"test_llm_connection"))}>{t(if x.operation=="test_llm_connection"{"llm.testing"}else{"llm.testConnection"})}</button>
            <button class="btn" disabled={x.busy} onclick={click(l,|a,_|edit(a,Value::Null))}>{t("dialogs.cancel")}</button>
            <button class="primary" disabled={x.busy||s(p,"name").trim().is_empty()||s(p,"baseUrl").trim().is_empty()||models.is_empty()||models.iter().any(|m|s(m,"modelId").trim().is_empty())} onclick={click(l,|a,l|execute(a,l,"save_llm_provider"))}>{t("dialogs.save")}</button>
        </div>
    </section></div>}
}
fn memory_action(l: &Link, cmd: &'static str, payload: Value) {
    call(l, cmd, payload, move |a, l, v| {
        match cmd {
            "memory_save" => {
                a.settings.models.edit.clear();
                a.settings.models.content.clear()
            }
            "memory_search_and_delete" => {
                a.settings.models.forget.clear();
                notify(
                    a,
                    l,
                    "success",
                    tr("memory.forgotCount", &[("count", &v.to_string())]),
                )
            }
            _ => {}
        }
        refresh(l)
    })
}
fn memories(a: &App, l: &Link) -> Html {
    let x = &a.settings.models;
    let cfg = &a.llm["config"]["memory"];
    html! {<section class="panel space-y-3">
        <h3>{t("memory.title")}</h3><p class="text-xs text-muted-foreground">{t("memory.privacyNotice")}</p>
        <div class="flex gap-3 items-center">
            <label><input class="mr-2" type="checkbox" checked={cfg["enabled"]==true} onchange={change(l,|a,l,v|memory_action(l,"memory_set_config",json!({"enabled":v=="true","extractEvery":a.llm["config"]["memory"]["extractEvery"]})))}/>{t("memory.enabled")}</label>
            <span>{t("memory.extractEvery")}</span><select class="field" onchange={change(l,|a,l,v|memory_action(l,"memory_set_config",json!({"enabled":a.llm["config"]["memory"]["enabled"],"extractEvery":v.parse::<u32>().unwrap_or(6)})))}>
                {for [3,6,12].into_iter().map(|n|html!{<option value={n.to_string()} selected={cfg["extractEvery"]==n}>{tr("memory.extractEveryOption",&[("count",&n.to_string())])}</option>})}
            </select>
        </div>
        if x.memories.is_empty(){<p class="text-muted-foreground">{t("memory.empty")}</p>}
        {for x.memories.iter().map(|m|{
            let action=|cmd:&'static str,k:&str,payload:Value|html!{<button class="btn" onclick={click(l,move|_,l|memory_action(l,cmd,payload.clone()))}>{t(k)}</button>};
            let memo=m.clone();
            html!{<div class="rounded-md border p-3 space-y-2">
                <p class="break-words">{s(m,"content").to_owned()}</p>
                <div class="flex items-center gap-2 text-xs text-muted-foreground">
                    if m["pinned"]==true {<span class="rounded bg-muted px-2 py-1 text-primary">{t("memory.pinned")}</span>}
                    if m["enabled"]!=true {<span>{t("memory.disabled")}</span>}
                    if let Some(time)=m["updatedAt"].as_f64(){
                        <span>{js_sys::Date::new(&JsValue::from_f64(time*1000.0)).to_locale_date_string("default",&JsValue::UNDEFINED).as_string().unwrap_or_default()}</span>
                    }
                </div>
                <div class="flex gap-2 flex-wrap items-center">
                    <span class="text-muted-foreground text-xs mr-auto">{tr("memory.useCount",&[("count",&m["useCount"].to_string())])}</span>
                    {action("memory_set_enabled",if m["enabled"]==true{"memory.disable"}else{"memory.enable"},json!({"id":m["id"],"enabled":m["enabled"]!=true}))}
                    {action("memory_set_pinned",if m["pinned"]==true{"memory.unpin"}else{"memory.pin"},json!({"id":m["id"],"pinned":m["pinned"]!=true}))}
                    <button class="btn" onclick={click(l,move |a,_|{a.settings.models.edit=s(&memo,"id").into();a.settings.models.content=s(&memo,"content").into()})}>{t("memory.edit")}</button>
                    {action("memory_delete","memory.delete",json!({"id":m["id"]}))}
                </div>
            </div>}
        })}
        <div class="flex gap-2">
            <input class="field flex-1" placeholder={t("memory.newPlaceholder")} value={x.content.clone()} oninput={input(l,|a,_,v|a.settings.models.content=v)}/>
            <button class="btn" disabled={x.content.trim().is_empty()} onclick={click(l,|a,l|memory_action(l,"memory_save",json!({"id":a.settings.models.edit,"content":a.settings.models.content.trim(),"conversationId":""})))}>{t(if x.edit.is_empty(){"memory.add"}else{"memory.saveEdit"})}</button>
            if !x.edit.is_empty(){<button class="btn" onclick={click(l,|a,_|{a.settings.models.edit.clear();a.settings.models.content.clear()})}>{t("dialogs.cancel")}</button>}
        </div>
        <div class="flex gap-2">
            <input class="field flex-1" placeholder={t("memory.forgetPlaceholder")} value={x.forget.clone()} oninput={input(l,|a,_,v|a.settings.models.forget=v)}/>
            <button class="btn" disabled={x.forget.trim().is_empty()} onclick={click(l,|a,l|memory_action(l,"memory_search_and_delete",json!({"keyword":a.settings.models.forget.trim()})))}>{t("memory.forget")}</button>
        </div>
        <div class="flex gap-2">
            <input class="field flex-1" placeholder={t("memory.extractConversationPlaceholder")} value={x.conversation.clone()} oninput={input(l,|a,_,v|a.settings.models.conversation=v)}/>
            <button class="btn" disabled={x.extracting||x.conversation.trim().is_empty()} onclick={click(l,|a,l|{
                a.settings.models.extracting=true;
                request(l,"memory_extract_now",json!({"conversationId":a.settings.models.conversation.trim()}),|a,l,result|{
                    a.settings.models.extracting=false;
                    match result{
                        Ok(v)=>{notify(a,l,"success",tr("memory.extracted",&[("count",&v.to_string())]));refresh(l)}
                        Err(e)=>notify(a,l,"error",e)
                    }
                })
            })}>{t(if x.extracting{"memory.extracting"}else{"memory.extractNow"})}</button>
        </div>
    </section>}
}
pub(super) fn view(a: &App, l: &Link) -> Html {
    let x = &a.settings.models;
    let config = &a.llm["config"];
    let selected = &config["defaultModel"];
    let providers = list(&config["providers"]);
    html! {<>
        <section class="panel space-y-3">
            <div class="flex justify-between items-center"><h3>{t("llm.title")}</h3>
                <button class="primary" onclick={click(l,|a,_|{
                    let mut p=json!({"id":"","name":"","models":[model()],"hasApiKey":false});
                    preset(&mut p,"openai");edit(a,p);
                })}>{icon("plus",15)}{t("llm.addProvider")}</button>
            </div>
            <p class="text-muted-foreground">{t("llm.description")}</p>
            if providers.is_empty(){<p class="py-4 text-muted-foreground">{t("llm.empty")}</p>}
            {for providers.iter().map(|p|{
                let provider=p.clone();let id=s(p,"id").to_owned();let removal=p.clone();
                html!{<div class="rounded-md border p-3 space-y-2">
                    <div class="flex items-center gap-2">
                        <strong class="mr-auto">{s(p,"name").to_owned()}</strong>
                        <span class="text-xs text-muted-foreground">{t(if p["hasApiKey"]==true{"llm.keyStored"}else{"llm.keyMissing"})}{" "}{text(&a.llm["maskedKeys"][id.as_str()]).to_owned()}</span>
                        <button class="btn" onclick={click(l,move|a,_|edit(a,provider.clone()))}>{t("llm.edit")}</button>
                        <button class="btn" onclick={click(l,move|a,_|a.settings.models.remove=removal.clone())}>{t("llm.delete")}</button>
                    </div>
                    <p class="text-muted-foreground text-xs break-all">{s(p,"baseUrl").to_owned()}</p>
                    <div class="flex flex-wrap gap-2">{for list(&p["models"]).iter().map(|m|{
                        let args=json!({"providerId":p["id"],"modelId":m["modelId"]});
                        let active=selected==&args;
                        html!{<button class={if active{"primary"}else{"btn"}} title={t("llm.setDefaultHint")} onclick={click(l,move|_,l|call(l,"set_default_model",args.clone(),|a,_,v|a.llm=v))}>
                            {if s(m,"displayName").is_empty(){s(m,"modelId")}else{s(m,"displayName")}.to_owned()}
                            if active{{t("llm.defaultBadge")}}
                        </button>}
                    })}</div>
                </div>}
            })}
        </section>
        {memories(a,l)}
        if !x.provider.is_null(){{editor(x,l)}}
        if !x.remove.is_null(){
            <div class="overlay"><section class="modal space-y-4" role="alertdialog" aria-modal="true">
                <h3>{t("llm.delete")}</h3>
                <p>{tr("llm.confirmDelete",&[("name",s(&x.remove,"name"))])}</p>
                <div class="flex justify-end gap-2">
                    <button class="btn" autofocus=true onclick={click(l,|a,_|a.settings.models.remove=Value::Null)}>{t("dialogs.cancel")}</button>
                    <button class="danger" onclick={click(l,|a,l|{
                        let target=a.settings.models.remove.take();
                        if let Some(id)=target["id"].as_str(){
                            call(l,"delete_llm_provider",json!({"providerId":id}),|a,l,v|{a.llm=v;notify(a,l,"success",t("llm.toast.deleted"))})
                        }
                    })}>{t("llm.delete")}</button>
                </div>
            </section></div>
        }
    </>}
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn model_picker_ranks_matches_and_limits_choices() {
        let models = ["one-ab", "alone-blue", "abc", "ab", "other"].map(str::to_owned);
        assert_eq!(
            matches(&models, " Ab "),
            ["ab", "abc", "one-ab", "alone-blue"]
        );
        let many = (0..20).map(|n| format!("model-{n}")).collect::<Vec<_>>();
        assert_eq!(matches(&many, "").len(), 12);
        assert_eq!(matches(&many, "mdl").len(), 12);
    }
    #[test]
    fn custom_retains_endpoint_and_resets_azure_fields() {
        let mut provider = json!({});
        preset(&mut provider, "azure-openai");
        assert_eq!(provider["kind"], "azure_openai");
        let endpoint = provider["baseUrl"].clone();
        preset(&mut provider, "custom");
        assert_eq!(provider["baseUrl"], endpoint);
        assert_eq!(provider["kind"], "openai_compatible");
        assert!(provider["apiVersion"].is_null());
    }
}
