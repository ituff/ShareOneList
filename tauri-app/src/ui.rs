use crate::*;
use pulldown_cmark::{Event as MdEvent, Options, Parser, Tag, TagEnd};
use std::cell::RefCell;

thread_local! {
    static EN: Value = serde_json::from_str(include_str!("i18n/en-US.json")).unwrap();
    static LANG: RefCell<(String,Value)> = RefCell::new((String::new(),Value::Null));
}

pub fn language(pref: &str) {
    let lang = match pref {
        "system" | "" => window().navigator().language().unwrap_or_default(),
        _ => pref.to_owned(),
    };
    let (locale, source) = match lang.split('-').next().unwrap_or("").to_lowercase().as_str() {
        "zh" => ("zh-CN", include_str!("i18n/zh-CN.json")),
        "de" => ("de-DE", include_str!("i18n/de-DE.json")),
        "ja" => ("ja-JP", include_str!("i18n/ja-JP.json")),
        _ => ("en-US", "null"),
    };
    LANG.with(|state| {
        if state.borrow().0 != locale {
            state.replace((locale.to_owned(), serde_json::from_str(source).unwrap()));
            let _ = document()
                .document_element()
                .unwrap()
                .set_attribute("lang", locale);
        }
    });
}

fn lookup(v: &Value, key: &str) -> Option<String> {
    key.split('.')
        .try_fold(v, |v, k| v.get(k))?
        .as_str()
        .map(String::from)
}

pub fn t(key: &str) -> String {
    LANG.with(|state| lookup(&state.borrow().1, key))
        .or_else(|| EN.with(|v| lookup(v, key)))
        .unwrap_or_else(|| key.into())
}

pub fn tr(key: &str, pairs: &[(&str, &str)]) -> String {
    let mut value = t(key);
    for &(k, v) in pairs {
        value = value.replace(&format!("{{{{{k}}}}}"), v)
    }
    value
}

pub fn s<'a>(v: &'a Value, key: &str) -> &'a str {
    text(&v[key])
}
pub fn list(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
pub fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
pub fn account_name(v: &Value) -> String {
    [
        s(v, "alias"),
        s(v, "displayName"),
        s(v, "userPrincipalName"),
    ]
    .into_iter()
    .map(str::trim)
    .find(|name| !name.is_empty() && *name != "Unknown User")
    .unwrap_or_default()
    .to_owned()
}
pub fn size(bytes: u64) -> String {
    let mut n = bytes as f64;
    let mut idx = 0;
    while n >= 1024.0 && idx < 4 {
        n /= 1024.0;
        idx += 1
    }
    format!(
        "{} {}",
        format!("{n:.2}")
            .trim_end_matches('0')
            .trim_end_matches('.'),
        ["B", "KB", "MB", "GB", "TB"][idx]
    )
}
pub fn date(iso: &str) -> String {
    let d = js_sys::Date::new(&iso.into());
    if d.get_time().is_nan() {
        return iso.to_owned();
    }
    format!(
        "{}/{}/{} {:02}:{:02}",
        d.get_full_year(),
        d.get_month() + 1,
        d.get_date(),
        d.get_hours(),
        d.get_minutes()
    )
}
pub fn icon(name: &str, size: u32) -> Html {
    html! { <svg aria-hidden="true" width={size.to_string()} height={size.to_string()} class="shrink-0" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><use href={format!("icons.svg#{name}")}/></svg> }
}

// Only the renderer may create HTML. Authored HTML is escaped and external
// image loads are suppressed, even when the source is a model response.
fn render_markdown(content: &str) -> String {
    let events = Parser::new_ext(
        content,
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS,
    )
    .filter_map(|e| match e {
        MdEvent::Html(t) | MdEvent::InlineHtml(t) => Some(MdEvent::Text(t)),
        MdEvent::Start(Tag::Image { .. }) | MdEvent::End(TagEnd::Image) => None,
        MdEvent::Start(Tag::Link { dest_url, .. }) => {
            if dest_url.starts_with("https://") || dest_url.starts_with("http://") {
                let mut safe = String::new();
                pulldown_cmark::html::push_html(
                    &mut safe,
                    std::iter::once(MdEvent::Start(Tag::Link {
                        link_type: pulldown_cmark::LinkType::Inline,
                        dest_url,
                        title: "".into(),
                        id: "".into(),
                    })),
                );
                Some(MdEvent::InlineHtml(
                    safe.replacen(
                        "<a ",
                        "<a target=\"_blank\" rel=\"noopener noreferrer\" ",
                        1,
                    )
                    .into(),
                ))
            } else {
                Some(MdEvent::InlineHtml("<a>".into()))
            }
        }
        event => Some(event),
    });
    let mut result = String::new();
    pulldown_cmark::html::push_html(&mut result, events);
    result
}
pub fn markdown(content: &str) -> Html {
    html! {<div class="markdown-preview">{Html::from_html_unchecked(render_markdown(content).into())}</div>}
}
pub fn window() -> web_sys::Window {
    web_sys::window().unwrap()
}
pub fn document() -> web_sys::Document {
    window().document().unwrap()
}

pub fn dispatch(l: &Link, f: impl FnOnce(&mut App, &Link) + 'static) {
    l.send_message(Msg(Box::new(f)))
}
pub fn handler<E: 'static>(l: &Link, f: impl Fn(&mut App, &Link, E) + 'static) -> Callback<E> {
    let link = l.clone();
    let f = std::rc::Rc::new(f);
    Callback::from(move |e| {
        let f = f.clone();
        dispatch(&link, move |a, l| f(a, l, e));
    })
}
pub fn click(l: &Link, f: impl Fn(&mut App, &Link) + 'static) -> Callback<MouseEvent> {
    handler(l, move |a, l, _| f(a, l))
}
fn value(e: &Event) -> String {
    let Some(target) = e.target() else {
        return String::new();
    };
    if let Some(input) = target.dyn_ref::<HtmlInputElement>() {
        if input.type_() == "checkbox" {
            return input.checked().to_string();
        }
        return input.value();
    }
    if let Some(area) = target.dyn_ref::<HtmlTextAreaElement>() {
        return area.value();
    }
    if let Some(select) = target.dyn_ref::<HtmlSelectElement>() {
        return select.value();
    }
    String::new()
}
pub fn input(l: &Link, f: impl Fn(&mut App, &Link, String) + 'static) -> Callback<InputEvent> {
    handler(l, move |a, l, e: InputEvent| f(a, l, value(&e)))
}
pub fn change(l: &Link, f: impl Fn(&mut App, &Link, String) + 'static) -> Callback<Event> {
    handler(l, move |a, l, e: Event| f(a, l, value(&e)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn locales_include_all_labels_and_placeholders() {
        fn compare(expected: &Value, actual: &Value, path: &str) {
            if let Some(fields) = expected.as_object() {
                assert_eq!(
                    actual.as_object().map(|v| v.len()),
                    Some(fields.len()),
                    "{path}"
                );
                for (name, v) in fields {
                    compare(v, &actual[name], &format!("{path}.{name}"));
                }
            } else {
                fn tokens(v: &Value) -> Vec<&str> {
                    let mut names: Vec<_> = text(v)
                        .split("{{")
                        .skip(1)
                        .map(|s| s.split_once("}}").expect("unterminated placeholder").0)
                        .collect();
                    names.sort_unstable();
                    names
                }
                assert!(!text(actual).is_empty(), "{path}");
                assert_eq!(tokens(expected), tokens(actual), "{path}");
            }
        }
        for (lang, source) in [
            ("zh-CN", include_str!("i18n/zh-CN.json")),
            ("de-DE", include_str!("i18n/de-DE.json")),
            ("ja-JP", include_str!("i18n/ja-JP.json")),
        ] {
            EN.with(|en| compare(en, &serde_json::from_str(source).unwrap(), lang));
        }
    }
    #[test]
    fn markdown_content_is_inert() {
        let html=render_markdown("<script>alert(1)</script>\n\n[link](javascript:alert) ![alt](https://example.org/p.png)");
        assert!(
            !html.contains("<script") && !html.contains("javascript:") && !html.contains("<img")
        );
        assert!(render_markdown("**text**").contains("<strong>text</strong>"));
    }
    #[test]
    fn size_and_names() {
        assert_eq!(size(0), "0 B");
        assert_eq!(size(1536), "1.5 KB");
        assert_eq!(account_name(&json!({"displayName":"a","alias":" b "})), "b");
    }
}
