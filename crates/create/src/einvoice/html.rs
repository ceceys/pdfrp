//! The page the stylesheet made, made safe to hand to a browser: no scripts, no event handlers,
//! nothing loaded from anywhere (only `data:` images stay), and a Content Security Policy that
//! says the same to the browser. The QR code the stylesheet would have drawn with JavaScript is
//! drawn here (`qr`), where the stylesheet keeps its text (`id="qrvalue"`, the convention of the
//! sample stylesheets).

use migez_xslt::{Kind, Method, NodeId, Transformed};

use super::qr;

/// What the page is allowed: nothing but its own styles and `data:` images.
pub const CSP: &str = "default-src 'none'; img-src data:; style-src 'unsafe-inline'";

/// Elements removed with everything in them: scripts, frames, plugins, and what could load or
/// redirect (`link`, `base`, `meta`; the page gets its own `meta`).
const DROPPED: [&str; 12] = ["script", "iframe", "frame", "frameset", "object", "embed", "applet", "link", "base", "meta", "portal", "noframes"];

/// Attributes that name something to load or follow.
const URL_ATTRIBUTES: [&str; 15] = [
    "src",
    "href",
    "srcset",
    "background",
    "poster",
    "data",
    "action",
    "formaction",
    "lowsrc",
    "dynsrc",
    "longdesc",
    "cite",
    "codebase",
    "archive",
    "ping",
];

/// The page, ready to print, and what was done to it.
#[derive(Debug, Default)]
pub struct Prepared {
    pub html: String,
    /// The QR code's text, when the stylesheet had one.
    pub qr: Option<String>,
    /// What was taken out or added, in English, one sentence each.
    pub notes: Vec<String>,
}

fn attr_value(t: &Transformed, element: NodeId, local: &str) -> Option<String> {
    let store = t.store();
    store.get(element)?.attributes.iter().find_map(|a| match store.get(*a).map(|n| &n.kind) {
        Some(Kind::Attribute(q, v)) if q.ns.is_none() && q.local.eq_ignore_ascii_case(local) => Some(v.clone()),
        _ => None,
    })
}

fn local_name(t: &Transformed, id: NodeId) -> String {
    t.store().get(id).and_then(|n| n.name()).map(|q| q.local.to_ascii_lowercase()).unwrap_or_default()
}

/// Whether a URL may stay: a `data:` URL or a link within the page.
fn harmless_url(value: &str) -> bool {
    let v: String = value.chars().filter(|c| !c.is_whitespace() && !c.is_control()).collect::<String>().to_ascii_lowercase();
    v.starts_with("data:") || v.starts_with('#') || v.is_empty()
}

#[derive(Default)]
struct Removed {
    elements: usize,
    scripts: usize,
    handlers: usize,
    urls: usize,
}

/// Take out what may run or load, element by element.
fn sanitize(t: &mut Transformed, removed: &mut Removed) {
    for id in t.elements() {
        let name = local_name(t, id);
        if DROPPED.contains(&name.as_str()) {
            if name == "script" {
                removed.scripts += 1;
            } else if name != "meta" {
                removed.elements += 1;
            }
            t.store_mut().detach(id);
            continue;
        }
        let attrs: Vec<(NodeId, String, String)> = t
            .store()
            .get(id)
            .map(|n| {
                n.attributes
                    .iter()
                    .filter_map(|a| match t.store().get(*a).map(|x| &x.kind) {
                        Some(Kind::Attribute(q, v)) => Some((*a, q.local.to_ascii_lowercase(), v.clone())),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default();
        for (a, local, value) in attrs {
            if local.starts_with("on") {
                removed.handlers += 1;
                t.store_mut().detach(a);
            } else if (URL_ATTRIBUTES.contains(&local.as_str()) && !harmless_url(&value))
                || value.trim_start().to_ascii_lowercase().starts_with("javascript:")
            {
                removed.urls += 1;
                t.store_mut().detach(a);
            }
        }
    }
}

/// Draw the QR code: its text is the content of the element `id="qrvalue"`; the image goes into
/// the element `id="qrcode"`, or after the text's element when there is none.
fn draw_qr(t: &mut Transformed, notes: &mut Vec<String>) -> Option<String> {
    let elements = t.elements();
    let value = elements.iter().copied().find(|e| attr_value(t, *e, "id").as_deref() == Some("qrvalue"))?;
    let text = t.store().string_value(value).trim().to_string();
    if text.is_empty() {
        return None;
    }
    let uri = match qr::data_uri(&text) {
        Ok(u) => u,
        Err(e) => {
            notes.push(format!("the QR code could not be drawn: {e}"));
            return None;
        }
    };
    let target = elements.iter().copied().find(|e| attr_value(t, *e, "id").as_deref() == Some("qrcode"));
    let parent = target.or_else(|| t.store().get(value).and_then(|n| n.parent))?;
    let store = t.store_mut();
    let img = store.add_element(parent, migez_xslt::QName::local("img")).ok()?;
    for (name, v) in [("src", uri.as_str()), ("width", "150"), ("height", "150"), ("alt", "QR"), ("style", "image-rendering: pixelated")] {
        store.set_attribute(img, migez_xslt::QName::local(name), v.to_string()).ok()?;
    }
    Some(text)
}

/// What every page starts with: UTF-8, the policy, and A4 paper unless the page says otherwise.
fn head() -> String {
    format!(
        "<meta charset=\"utf-8\"><meta http-equiv=\"Content-Security-Policy\" content=\"{CSP}\"><style>@page {{ size: A4; margin: 8mm; }}</style>"
    )
}

/// `html` with [`head`] right after its doctype (or at its start): before anything else, so the
/// policy covers everything and a doctype still sets the rendering mode.
fn with_head(html: &str) -> String {
    let trimmed = html.trim_start();
    let at = if trimmed.get(..9).is_some_and(|d| d.eq_ignore_ascii_case("<!doctype")) {
        let offset = html.len() - trimmed.len();
        trimmed.find('>').map_or(0, |i| offset + i + 1)
    } else {
        0
    };
    let (before, after) = html.split_at(at.min(html.len()));
    format!("{before}{}{after}", head())
}

/// Make the transformation's result a page to print.
pub fn prepare(mut t: Transformed) -> Prepared {
    let mut notes = Vec::new();
    let qr = draw_qr(&mut t, &mut notes);
    let mut removed = Removed::default();
    sanitize(&mut t, &mut removed);
    if removed.scripts > 0 {
        notes.push(format!("the stylesheet's {} script(s) were not run", removed.scripts));
    }
    if qr.is_some() {
        notes.push("the QR code was drawn by Pdfrp from the text the stylesheet gives for it".into());
    }
    if removed.handlers > 0 {
        notes.push(format!("{} event handler(s) were removed", removed.handlers));
    }
    if removed.urls > 0 {
        notes.push(format!("{} reference(s) to files or web addresses were left out; nothing is loaded from outside the XML file", removed.urls));
    }
    if removed.elements > 0 {
        notes.push(format!("{} frame(s), plug-in(s) or link(s) were removed", removed.elements));
    }
    let body = match t.method() {
        Method::Text => {
            let mut s = String::from("<pre>");
            for c in t.serialize().chars() {
                match c {
                    '&' => s.push_str("&amp;"),
                    '<' => s.push_str("&lt;"),
                    _ => s.push(c),
                }
            }
            s.push_str("</pre>");
            s
        }
        Method::Html | Method::Xml => t.serialize(),
    };
    Prepared { html: with_head(&body), qr, notes }
}
