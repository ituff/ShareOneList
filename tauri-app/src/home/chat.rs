use super::*;
use futures_util::future::{AbortHandle, Abortable};

#[derive(Default)]
pub(super) struct Chat {
    initialized: bool,
    loading: bool,
    collapsed: bool,
    history: Vec<Value>,
    history_revision: u32,
    filter: String,
    conversation: String,
    messages: Vec<Value>,
    input: String,
    model: String,
    effort: String,
    picker: bool,
    selected: Option<Vec<String>>,
    request: String,
    gathering: Option<AbortHandle>,
    scroll: bool,
}
impl Drop for Chat {
    fn drop(&mut self) {
        if let Some(job) = self.gathering.take() {
            job.abort();
        }
    }
}
impl Chat {
    pub fn busy(&self) -> bool {
        self.loading || !self.request.is_empty()
    }
    fn includes(&self, acc: &Value) -> bool {
        self.selected
            .as_ref()
            .is_none_or(|keys| keys.contains(&account_key(acc)))
    }
    fn toggle_account(&mut self, accounts: &[Value], key: &str, checked: bool) {
        let selected: Vec<_> = accounts
            .iter()
            .filter(|v| {
                if account_key(v) == key {
                    checked
                } else {
                    self.includes(v)
                }
            })
            .map(account_key)
            .collect();
        self.selected = (selected.len() != accounts.len()).then_some(selected);
    }
}
fn stored(key: &str) -> Option<String> {
    window().local_storage().ok()??.get_item(key).ok()?
}
fn store(key: &str, value: &str) {
    if let Ok(Some(storage)) = window().local_storage() {
        let _ = storage.set_item(key, value);
    }
}

pub(super) fn models(a: &App) -> Vec<(String, String, String)> {
    let cfg = &a.llm["config"];
    let default = &cfg["defaultModel"];
    let mut options = Vec::new();
    for p in list(&cfg["providers"])
        .iter()
        .filter(|p| p["hasApiKey"] == true || a.llm["maskedKeys"][s(p, "id")].is_string())
    {
        for m in list(&p["models"]) {
            let name = if s(m, "displayName").is_empty() {
                s(m, "modelId")
            } else {
                s(m, "displayName")
            };
            let choice = (
                s(p, "id").to_owned(),
                s(m, "modelId").to_owned(),
                format!("{} / {}", s(p, "name"), name),
            );
            if p["id"] == default["providerId"] && m["modelId"] == default["modelId"] {
                options.insert(0, choice)
            } else {
                options.push(choice)
            }
        }
    }
    options
}
fn init(c: &mut Chat) {
    if c.initialized {
        return;
    }
    c.initialized = true;
    c.collapsed = stored("chat-list-collapsed").as_deref() == Some("1");
    c.effort = stored("chat.reasoningEffort")
        .filter(|s| matches!(s.as_str(), "low" | "medium"))
        .unwrap_or_else(|| "high".into());
    c.selected = stored("chat.selectedAccountKeys").and_then(|v| serde_json::from_str(&v).ok());
}
fn history(a: &mut App, l: &Link) {
    a.home.chat.history_revision += 1;
    let revision = a.home.chat.history_revision;
    call(l, "chat_list_conversations", json!({}), move |a, _, v| {
        let c = &mut a.home.chat;
        if revision != c.history_revision {
            return;
        }
        c.history = list(&v).to_vec();
        c.history
            .sort_by_key(|v| std::cmp::Reverse(v["updatedAt"].as_i64().unwrap_or(0)));
    })
}
pub(super) fn enter(a: &mut App, l: &Link) {
    if !a.home.chat.initialized {
        init(&mut a.home.chat);
        open(a, l, Value::Null)
    }
    history(a, l)
}
fn open(a: &mut App, l: &Link, id: Value) {
    if a.home.chat.busy() {
        return;
    }
    a.home.chat.loading = true;
    request(
        l,
        "chat_open_conversation",
        json!({"conversationId":id}),
        |a, l, r| {
            let c = &mut a.home.chat;
            if !c.loading {
                return;
            }
            c.loading = false;
            match r {
                Ok(v) => {
                    c.conversation = s(&v, "id").into();
                    c.messages = list(&v["messages"]).to_vec();
                    c.scroll = true;
                    c.input.clear()
                }
                Err(e) => notify(a, l, "error", e),
            }
        },
    );
}
pub(super) fn fresh(a: &mut App, l: &Link, question: String) {
    let c = &mut a.home.chat;
    if c.busy() {
        return;
    }
    init(c);
    c.loading = true;
    request(l, "chat_new_conversation", json!({}), move |a, l, r| {
        let c = &mut a.home.chat;
        if !c.loading {
            return;
        }
        c.loading = false;
        match r {
            Ok(v) => {
                c.conversation = text(&v).into();
                c.messages.clear();
                c.input = question;
                c.model.clear();
                if !c.input.trim().is_empty() {
                    send(a, l)
                }
                history(a, l)
            }
            Err(e) => {
                if !question.is_empty() {
                    c.input = question
                }
                notify(a, l, "error", e)
            }
        }
    })
}
fn persist(l: &Link, c: &Chat, index: usize) {
    if c.conversation.is_empty() {
        return;
    }
    call(
        l,
        "chat_append_message",
        json!({"conversationId":c.conversation,"message":c.messages[index]}),
        |a, l, _| history(a, l),
    )
}
fn message(role: &str, content: &str) -> Value {
    json!({"role":role,"content":content,"reasoning":null,"contextFiles":[],"createdAt":js_sys::Date::now() as i64})
}

fn local_command(a: &mut App, l: &Link, query: &str) -> bool {
    let (cmd, arg) = if let Some(v) = query.strip_prefix("#remember ") {
        ("memory_save", v.trim())
    } else if let Some(v) = query.strip_prefix("#forget ") {
        ("memory_search_and_delete", v.trim())
    } else {
        return false;
    };
    let c = &mut a.home.chat;
    // A delayed notice must never be interleaved with a streaming assistant turn.
    c.loading = true;
    let id = c.conversation.clone();
    let args = if cmd == "memory_save" {
        json!({"id":"","content":arg,"conversationId":id})
    } else {
        json!({"keyword":arg})
    };
    let arg = arg.to_owned();
    request(l, cmd, args, move |a, l, result| {
        if a.home.chat.conversation != id {
            return;
        }
        a.home.chat.loading = false;
        let v = match result {
            Ok(v) => v,
            Err(e) => {
                notify(a, l, "error", e);
                return;
            }
        };
        let content = if cmd == "memory_save" {
            tr("home.memorySaved", &[("content", &arg)])
        } else if v.as_u64().unwrap_or(0) > 0 {
            tr("home.memoryForgotten", &[("count", &v.to_string())])
        } else {
            tr("home.memoryForgetNone", &[("keyword", &arg)])
        };
        a.home.chat.messages.push(message("notice", &content));
        a.home.chat.scroll = true
    });
    true
}
fn prompt_messages(messages: &[Value]) -> Vec<Value> {
    messages
        .iter()
        .filter(|v| {
            matches!(s(v, "role"), "assistant" | "user")
                && v["error"].is_null()
                && !s(v, "content").is_empty()
        })
        .map(|v| json!({"role":v["role"],"content":v["content"]}))
        .collect()
}
fn send(a: &mut App, l: &Link) {
    let query = a.home.chat.input.trim().to_owned();
    if a.home.chat.busy() || query.is_empty() {
        return;
    }
    if local_command(a, l, &query) {
        a.home.chat.input.clear();
        return;
    }
    let options = models(a);
    let Some((provider, model, _)) = options
        .iter()
        .find(|(p, m, _)| format!("{p}:{m}") == a.home.chat.model)
        .or_else(|| options.first())
    else {
        return;
    };
    let c = &mut a.home.chat;
    let accounts = a
        .accounts
        .iter()
        .filter(|v| c.includes(v))
        .cloned()
        .collect();
    let rid = format!("chat-{}-{}", js_sys::Date::now(), js_sys::Math::random());
    c.request = rid.clone();
    c.input.clear();
    c.scroll = true;
    c.picker = false;
    c.messages.push(message("user", &query));
    let index = c.messages.len() - 1;
    let messages = prompt_messages(&c.messages);
    let mut args = json!({"providerId":provider,"modelId":model,"messages":messages,"requestId":rid,"reasoningEffort":c.effort});
    let (abort, registration) = AbortHandle::new_pair();
    c.gathering = Some(abort);
    let link = l.clone();
    spawn_local(async move {
        let Ok((files, locations)) =
            Abortable::new(context::gather(accounts, &query), registration).await
        else {
            return;
        };
        dispatch(&link, move |a, l| {
            let c = &mut a.home.chat;
            if c.request != rid {
                return;
            }
            c.gathering = None;
            args["contextFiles"] = json!(files.iter().map(context::for_model).collect::<Vec<_>>());
            args["locationHints"] = json!(locations);
            c.messages[index]["contextFiles"] = Value::Array(files);
            let conversation = c.conversation.clone();
            let turn = c.messages[index].clone();
            let mut reply = message("assistant", "");
            reply["requestId"] = json!(rid);
            c.messages.push(reply);
            // Commit the question before the model can stream a reply. SQLite
            // orders turns by insertion id rather than the client timestamp.
            if conversation.is_empty() {
                start_model(l, rid, args)
            } else {
                request(
                    l,
                    "chat_append_message",
                    json!({"conversationId":conversation,"message":turn}),
                    move |a, l, result| {
                        match result {
                            Ok(_) => history(a, l),
                            Err(e) => notify(a, l, "error", e),
                        }
                        if a.home.chat.request == rid {
                            start_model(l, rid, args)
                        }
                    },
                )
            }
        })
    })
}
fn start_model(l: &Link, rid: String, args: Value) {
    request(l, "llm_chat", args, move |a, l, r| match r {
        Ok(start) => {
            if let Some(v) = a
                .home
                .chat
                .messages
                .iter_mut()
                .find(|v| v["requestId"] == rid)
            {
                v["usedMemories"] = start["usedMemories"].clone();
            }
            // Cancellation during keyring access may have arrived
            // before the backend registered this request.
            if a.home.chat.request != rid {
                request(l, "llm_chat_cancel", json!({"requestId":rid}), |_, _, _| {});
            }
        }
        Err(e) => event(a, l, json!({"requestId":rid,"kind":"error","message":e})),
    });
}
fn cancel(a: &mut App, l: &Link) {
    let c = &mut a.home.chat;
    if c.request.is_empty() {
        return;
    }
    let rid = std::mem::take(&mut c.request);
    if let Some(job) = c.gathering.take() {
        job.abort();
        // This question hasn't been written or sent. Restore it for editing.
        if let Some(question) = c.messages.pop() {
            if c.input.is_empty() {
                c.input = s(&question, "content").to_owned()
            }
        }
        return;
    }
    request(l, "llm_chat_cancel", json!({"requestId":rid}), |_, _, _| {});
    if let Some(last) = c.messages.last() {
        if last["role"] == "assistant"
            && (!s(last, "content").is_empty() || !s(last, "reasoning").is_empty())
        {
            persist(l, c, c.messages.len() - 1)
        } else {
            c.messages.pop();
        }
    }
}
pub(super) fn event(a: &mut App, l: &Link, v: Value) {
    let c = &mut a.home.chat;
    if c.request.is_empty() || v["requestId"] != c.request {
        return;
    }
    let Some(reply) = c
        .messages
        .last_mut()
        .filter(|m| m["requestId"] == c.request)
    else {
        return;
    };
    c.scroll = true;
    let kind = s(&v, "kind");
    match kind {
        "delta" | "reasoning" => {
            let key = if kind == "delta" {
                "content"
            } else {
                "reasoning"
            };
            if kind == "reasoning" && reply["started"].is_null() {
                reply["started"] = json!(js_sys::Date::now())
            }
            if kind == "delta" {
                finish_reasoning(reply)
            }
            reply[key] = json!(format!("{}{}", s(reply, key), s(&v, "delta")));
        }
        "done" => {
            c.request.clear();
            finish_reasoning(reply);
            if !s(reply, "content").is_empty() || !s(reply, "reasoning").is_empty() {
                persist(l, c, c.messages.len() - 1)
            } else {
                c.messages.pop();
            }
        }
        "error" => {
            c.request.clear();
            reply["error"] = json!(v["message"]
                .as_str()
                .map(String::from)
                .unwrap_or_else(|| t("home.chatError")))
        }
        _ => {}
    }
}
fn finish_reasoning(reply: &mut Value) {
    if reply["duration"].is_null() {
        if let Some(t) = reply["started"].as_f64() {
            reply["duration"] = json!(((js_sys::Date::now() - t) / 1000.0).round() as u64);
        }
    }
}
fn duration(seconds: u64) -> String {
    if seconds >= 60 {
        tr(
            "home.durationMinutes",
            &[
                ("m", &(seconds / 60).to_string()),
                ("s", &(seconds % 60).to_string()),
            ],
        )
    } else {
        tr("home.durationSeconds", &[("n", &seconds.to_string())])
    }
}
pub(crate) fn rendered(a: &mut App) {
    if a.section == "askai" && a.home.chat.scroll {
        if let Some(area) = document().get_element_by_id("messages") {
            area.set_scroll_top(area.scroll_height())
        }
        a.home.chat.scroll = false;
    }
}
fn history_view(c: &Chat, l: &Link) -> Html {
    let filter = c.filter.to_lowercase();
    let chats: Vec<_> = c
        .history
        .iter()
        .filter(|v| s(v, "title").to_lowercase().contains(&filter))
        .collect();
    html! {<aside class={classes!("flex","shrink-0","flex-col","gap-2","border-r","pr-2",if c.collapsed{"w-11"}else{"w-52"})}>
        <div class="flex items-center justify-between">
            if !c.collapsed{<strong class="text-sm">{t("home.historyTitle")}</strong>}
            <button class="icon-btn" title={t("home.historyTitle")} onclick={click(l,|a,_|{
                let c=&mut a.home.chat;c.collapsed=!c.collapsed;store("chat-list-collapsed",if c.collapsed{"1"}else{"0"})
            })}>{icon(if c.collapsed{"panel-left-open"}else{"panel-left-close"},16)}</button>
        </div>
        <button class="btn" title={t("home.newChat")} disabled={c.busy()} onclick={click(l,|a,l|fresh(a,l,String::new()))}>{icon("plus",16)}if !c.collapsed{{t("home.newChat")}}</button>
        if !c.collapsed{
            <input class="field w-full" type="search" placeholder={t("home.chatSearch")} value={c.filter.clone()} oninput={input(l,|a,_,v|a.home.chat.filter=v)}/>
            <p class="mt-2 text-xs text-muted-foreground">{t("home.recentChats")}</p>
            <div class="min-h-0 flex-1 space-y-1 overflow-auto">
                if chats.is_empty(){<p class="text-sm text-muted-foreground">{t(if filter.is_empty(){"home.historyEmpty"}else{"home.noChatMatches"})}</p>}
                {for chats.into_iter().map(|v|{
                    let id=v["id"].clone();let del=id.clone();
                    html!{<div class={classes!("flex","items-center","rounded-md","hover:bg-accent",(id==c.conversation).then_some("bg-muted"))}>
                        <button class="min-w-0 flex-1 truncate p-2 text-left text-sm" disabled={c.busy()} onclick={click(l,move|a,l|open(a,l,id.clone()))}>{if s(v,"title").is_empty(){t("home.newChat")}else{s(v,"title").into()}}</button>
                        <button class="icon-btn" disabled={c.busy()} title={t("fileOps.delete")} onclick={click(l,move|a,l|delete(a,l,del.clone()))}>{icon("trash-2",14)}</button>
                    </div>}
                })}
            </div>
        }
    </aside>}
}
fn delete(a: &mut App, l: &Link, id: Value) {
    let c = &mut a.home.chat;
    if c.busy() {
        return;
    }
    c.loading = true;
    request(
        l,
        "chat_delete_conversation",
        json!({"conversationId":id}),
        move |a, l, r| {
            let c = &mut a.home.chat;
            c.loading = false;
            if let Err(e) = r {
                notify(a, l, "error", e);
                return;
            }
            if c.conversation == id {
                c.conversation.clear();
                c.messages.clear();
                open(a, l, Value::Null)
            }
            history(a, l)
        },
    )
}
fn question_for(messages: &[Value], index: usize) -> Option<&Value> {
    if messages.get(index)?["role"] != "assistant" {
        return None;
    }
    messages[..index].iter().rev().find(|m| m["role"] == "user")
}
fn bubble(l: &Link, c: &Chat, index: usize) -> Html {
    let v = &c.messages[index];
    let user = v["role"] == "user";
    // Sources are persisted on the question and shown beneath the corresponding answer.
    let question = question_for(&c.messages, index);
    let sources = question
        .map(|q| list(&q["contextFiles"]))
        .unwrap_or_default();
    let memories = list(&v["usedMemories"]);
    let streaming = !c.request.is_empty() && v["requestId"] == c.request;
    let empty = s(v, "content").is_empty() && s(v, "reasoning").is_empty();
    if streaming && empty {
        return Html::default();
    }
    html! {<article class={classes!("flex","flex-col","gap-1","select-text","text-sm",if user{"items-end"}else{"items-start"})}>
        <div class={classes!("max-w-[80%]","min-w-0","break-words","overflow-hidden","rounded-xl","px-3","py-2",if user{"bg-primary text-primary-foreground"}else{"bg-muted/60 text-foreground"})}>
        if !s(v,"reasoning").is_empty(){
            <details class="mb-2 border-l-2 pl-3 text-muted-foreground"><summary class="cursor-pointer">{t("home.reasoningTitle")}{" "}
            if let Some(seconds)=v["duration"].as_u64(){{duration(seconds)}}
            if streaming&&s(v,"content").is_empty(){<span class="animate-pulse">{"…"}</span>}
            </summary><p class="whitespace-pre-wrap text-xs">{s(v,"reasoning")}</p></details>
        }
        if v["role"]=="assistant"{{markdown(s(v,"content"))}}else{<p class="whitespace-pre-wrap">{s(v,"content")}</p>}
        if streaming&&!s(v,"content").is_empty(){<span class="animate-pulse">{"▍"}</span>}
        if v["error"].is_string(){
            <p class="text-destructive">{t("home.chatErrorPrefix")}{s(v,"error")}
                <button class="ml-2 underline" disabled={c.busy()} onclick={click(l,move|a,_|{
                    let c=&mut a.home.chat;
                    if let Some(q)=question_for(&c.messages,index){
                        c.input=s(q,"content").into();
                        if let Some(input)=document().get_element_by_id("chat-input").and_then(|el|el.dyn_into::<HtmlTextAreaElement>().ok()){let _=input.focus();}
                    }
                })}>{t("home.retry")}</button>
            </p>
        }
        </div>
        if !memories.is_empty(){
            <details class="max-w-[80%] break-words text-xs text-muted-foreground"><summary class="cursor-pointer">{tr("home.memoryUsed",&[("count",&memories.len().to_string())])}</summary>
                {for memories.iter().map(|v|html!{<p>{text(v)}</p>})}
                <button class="text-primary" onclick={click(l,|a,l|settings::open(a,l,"memory"))}>{t("home.memoryEdit")}</button>
            </details>
        }
        if !sources.is_empty(){
            <div class="mt-2 flex flex-wrap items-center gap-1 text-xs"><span>{t("home.contextFiles")}</span>
            {for sources.iter().map(|source|{
                let entry=source.clone();
                html!{<button class={classes!("flex","max-w-56","items-center","gap-1","rounded-full","border","px-2","py-1",if source["excerpt"].is_string(){"border-primary/40 bg-primary/10 text-primary"}else{"text-muted-foreground hover:bg-accent"})} title={if source["excerpt"].is_string(){t("home.contextFileWithExcerpt")}else{s(source,"path").into()}}
                    onclick={click(l,move |a,l|open_result(a,l,&entry))}>{icon(if source["excerpt"].is_string(){"file-text"}else{"file"},13)}<span class="truncate">{s(&source["item"],"name")}</span></button>}
            })}</div>
        }
    </article>}
}
fn picker(a: &App, l: &Link) -> Html {
    let c = &a.home.chat;
    let selected: Vec<_> = a.accounts.iter().filter(|v| c.includes(v)).collect();
    let label = if selected.len() == a.accounts.len() {
        t("home.allAccounts")
    } else if selected.len() == 1 {
        account_name(selected[0])
    } else {
        tr(
            "home.accountsCount",
            &[("count", &selected.len().to_string())],
        )
    };
    html! {<div class="relative">
        <button class="btn" disabled={c.busy()} onclick={click(l,|a,_|a.home.chat.picker=!a.home.chat.picker)}>{icon("cloud",15)}
            <span class="max-w-40 truncate">{label}</span>
        </button>
        if c.picker{
            <div class="absolute bottom-full left-0 z-20 mb-1 max-h-60 w-60 space-y-2 overflow-y-auto rounded-lg border bg-card p-3 text-sm shadow-lg">
                <label class="flex gap-2"><input type="checkbox" checked={selected.len()==a.accounts.len()} onchange={change(l,|a,_,v|{
                    a.home.chat.selected=if v=="true"{None}else{Some(vec![])};
                    store("chat.selectedAccountKeys",&json!(a.home.chat.selected).to_string())
                })}/>{t("home.selectAllAccounts")}</label>
                {for a.accounts.iter().map(|acc|{
                    let key=account_key(acc);
                    html!{<label class="flex gap-2"><input type="checkbox" checked={c.includes(acc)} onchange={change(l,move|a,_,v|{
                        a.home.chat.toggle_account(&a.accounts,&key,v=="true");
                        store("chat.selectedAccountKeys",&json!(a.home.chat.selected).to_string())
                    })}/>{account_name(acc)}</label>}
                })}
            </div>
        }
    </div>}
}
pub(super) fn view(a: &App, l: &Link) -> Html {
    let c = &a.home.chat;
    let options = models(a);
    html! {<div class="flex h-full gap-4">
        {history_view(c,l)}
        <section class="mx-auto flex min-w-0 max-w-4xl flex-1 flex-col gap-3">
            <div id="messages" class="min-h-0 flex-1 space-y-4 overflow-y-auto px-3">
                if c.messages.is_empty(){<div class="flex h-full flex-col items-center justify-center text-center">
                    <p class="text-muted-foreground">{t("home.chatEmpty")}</p>
                    if options.is_empty()&&!a.llm.is_null(){{guide(l)}}
                </div>}
                {for (0..c.messages.len()).map(|i|bubble(l,c,i))}
                if !c.request.is_empty()&&c.messages.last().is_some_and(|v|v["role"]=="user"||(s(v,"content").is_empty()&&s(v,"reasoning").is_empty())){<p class="animate-pulse text-xs text-muted-foreground">{t("home.thinking")}</p>}
            </div>
            <div class="rounded-xl border bg-card p-3 shadow-sm">
                <textarea id="chat-input" class="max-h-32 w-full resize-y bg-transparent px-2 py-1.5 text-sm outline-none" rows="2" disabled={c.loading} placeholder={t("home.chatPlaceholder")} value={c.input.clone()}
                    onfocus={handler(l,|a,_,_:FocusEvent|a.home.chat.picker=false)}
                    oninput={input(l,|a,_,v|a.home.chat.input=v)}
                    onkeydown={handler(l,|a,l,e:KeyboardEvent|if e.key()=="Enter"&&!e.shift_key()&&!e.is_composing(){e.prevent_default();send(a,l)})}/>
                <div class="flex flex-wrap items-center gap-2">
                    {picker(a,l)}
                    <select class="field max-w-56 truncate" disabled={c.busy()} title={t("home.selectModel")} onchange={change(l,|a,_,v|a.home.chat.model=v)}>
                        if options.is_empty(){<option>{t("home.selectModel")}</option>}
                        {for options.iter().map(|(p,m,label)|{
                            let id=format!("{p}:{m}");
                            let default=&a.llm["config"]["defaultModel"];
                            let is_default=default["providerId"]==*p && default["modelId"]==*m;
                            html!{<option selected={c.model==id || (c.model.is_empty()&&is_default)} value={id.clone()}>{label}if is_default{{t("home.defaultModelSuffix")}}</option>}
                        })}
                    </select>
                    <select class="field" disabled={c.busy()} onchange={change(l,|a,_,v|{store("chat.reasoningEffort",&v);a.home.chat.effort=v})}>
                        {for ["Low","Medium","High"].into_iter().map(|key|html!{<option value={key.to_lowercase()} selected={c.effort==key.to_lowercase()}>{t(&format!("home.effort{key}"))}</option>})}
                    </select>
                    if c.request.is_empty(){
                        <button class="primary ml-auto" disabled={c.busy()||c.input.trim().is_empty()||options.is_empty()} onclick={click(l,send)}>{icon("send",16)}{t("home.send")}</button>
                    }else{<button class="btn ml-auto" onclick={click(l,cancel)}>{icon("square",14)}{t("home.stop")}</button>}
                </div>
            </div>
            <p class="text-center text-xs text-muted-foreground">{t("home.privacyNotice")}</p>
        </section>
    </div>}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn account_picker_can_explicitly_disable_all_cloud_reads() {
        let accounts = vec![
            json!({"homeAccountId":"me","cloudType":"china"}),
            json!({"homeAccountId":"me","cloudType":"global"}),
        ];
        let mut c = Chat::default();
        c.toggle_account(&accounts, "me:global", false);
        assert!(c.includes(&accounts[0]));
        assert!(!c.includes(&accounts[1]));
        c.toggle_account(&accounts, "me:china", false);
        assert!(accounts.iter().all(|a| !c.includes(a)));
        assert!(c.selected.as_ref().is_some_and(Vec::is_empty));
        c.toggle_account(&accounts, "me:global", true);
        c.toggle_account(&accounts, "me:china", true);
        assert!(c.selected.is_none());
    }

    #[test]
    fn chat_context_uses_only_role_and_content() {
        let messages = json!([
            {"role":"system","content":"system"},
            {"role":"user","content":"hello","contextFiles":[{"excerpt":"old file"}]},
            {"role":"notice","content":"memory"},
            {"role":"assistant","content":"response","reasoning":"private","usedMemories":["previous"]},
            {"role":"assistant","content":"failed partial response","error":"cancelled"}
        ]);
        assert_eq!(
            prompt_messages(list(&messages)),
            vec![
                json!({"role":"user","content":"hello"}),
                json!({"role":"assistant","content":"response"})
            ]
        );
        let question = question_for(list(&messages), 3).unwrap();
        assert_eq!(question["contextFiles"][0]["excerpt"], "old file");
        assert!(question_for(list(&messages), 1).is_none());
    }

    #[test]
    fn model_choices_prefer_the_configured_default_and_require_credentials() {
        let mut app = App::default();
        app.llm = json!({"config":{
            "providers":[
                {"id":"no-key","name":"not configured","hasApiKey":false,"models":[{"modelId":"off"}]},
                {"id":"p","name":"server","hasApiKey":true,"models":[{"modelId":"first"},{"modelId":"chat:large"}]}
            ],
            "defaultModel":{"providerId":"p","modelId":"chat:large"}
        }});
        let options = models(&app);
        assert_eq!(options.len(), 2);
        assert_eq!(options[0].1, "chat:large");
        assert_eq!(options[0].2, "server / chat:large");
        app.llm["config"]["providers"][1]["hasApiKey"] = json!(false);
        app.llm["maskedKeys"] = json!({"p":"****"});
        assert_eq!(models(&app), options);
    }
}
