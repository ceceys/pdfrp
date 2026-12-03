//! Writing the result tree (XSLT 1.0 §16): the `html`, `xml` and `text` output methods.

use std::sync::Arc;

use crate::tree::{Kind, NodeId, QName, Store};

const XHTML: &str = "http://www.w3.org/1999/xhtml";

/// HTML elements that have no end tag.
const VOID: [&str; 17] =
    ["area", "base", "basefont", "br", "col", "embed", "frame", "hr", "img", "input", "isindex", "keygen", "link", "meta", "param", "source", "wbr"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Html,
    Xml,
    Text,
}

/// The output method: the stylesheet's, or HTML when the result's first element is `html` in no
/// namespace with no text before it, else XML (§16).
pub fn method(store: &Store, root: NodeId, declared: Option<&str>) -> Method {
    match declared.map(|m| m.rsplit(':').next().unwrap_or(m)) {
        Some("html") => return Method::Html,
        Some("text") => return Method::Text,
        Some("xml") => return Method::Xml,
        _ => {}
    }
    let Some(r) = store.get(root) else { return Method::Xml };
    for c in &r.children {
        match store.get(*c).map(|n| &n.kind) {
            Some(Kind::Element(q)) => return if q.ns.is_none() && q.local.eq_ignore_ascii_case("html") { Method::Html } else { Method::Xml },
            Some(Kind::Text(t)) if !t.chars().all(crate::xml_space) => return Method::Xml,
            _ => {}
        }
    }
    Method::Xml
}

fn escape_text(s: &str, out: &mut String) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(c),
        }
    }
}

fn escape_attr(s: &str, out: &mut String, html: bool) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            '<' if !html => out.push_str("&lt;"),
            '\n' if !html => out.push_str("&#10;"),
            '\t' if !html => out.push_str("&#9;"),
            '\r' => out.push_str("&#13;"),
            _ => out.push(c),
        }
    }
}

/// An element's name for HTML: XHTML and no-namespace elements by their local name.
fn html_name(q: &QName) -> String {
    match q.ns.as_deref() {
        None | Some(XHTML) => q.local.to_string(),
        Some(_) => q.written(),
    }
}

/// The result as HTML, with the doctype the stylesheet declared.
pub fn html(store: &Store, root: NodeId, doctype_public: Option<&str>, doctype_system: Option<&str>) -> String {
    let mut out = String::new();
    if doctype_public.is_some() || doctype_system.is_some() {
        out.push_str("<!DOCTYPE html");
        if let Some(p) = doctype_public {
            out.push_str(&format!(" PUBLIC \"{p}\""));
            if let Some(s) = doctype_system {
                out.push_str(&format!(" \"{s}\""));
            }
        } else if let Some(s) = doctype_system {
            out.push_str(&format!(" SYSTEM \"{s}\""));
        }
        out.push_str(">\n");
    }
    // (node, closing): depth first without recursion.
    let mut stack: Vec<(NodeId, bool)> = store.get(root).map(|r| r.children.iter().rev().map(|c| (*c, false)).collect()).unwrap_or_default();
    let mut raw_depth = 0usize;
    while let Some((id, closing)) = stack.pop() {
        let Some(n) = store.get(id) else { continue };
        match &n.kind {
            Kind::Element(q) => {
                let name = html_name(q);
                let raw = matches!(name.to_ascii_lowercase().as_str(), "script" | "style");
                if closing {
                    out.push_str(&format!("</{name}>"));
                    if raw {
                        raw_depth = raw_depth.saturating_sub(1);
                    }
                    continue;
                }
                out.push('<');
                out.push_str(&name);
                for a in &n.attributes {
                    if let Some(Kind::Attribute(aq, v)) = store.get(*a).map(|x| &x.kind) {
                        out.push(' ');
                        out.push_str(&aq.written());
                        out.push_str("=\"");
                        escape_attr(v, &mut out, true);
                        out.push('"');
                    }
                }
                out.push('>');
                if VOID.contains(&name.to_ascii_lowercase().as_str()) && n.children.is_empty() {
                    continue;
                }
                if raw {
                    raw_depth += 1;
                }
                stack.push((id, true));
                stack.extend(n.children.iter().rev().map(|c| (*c, false)));
            }
            Kind::Text(t) => {
                if raw_depth > 0 {
                    out.push_str(t);
                } else {
                    escape_text(t, &mut out);
                }
            }
            Kind::Comment(c) => out.push_str(&format!("<!--{c}-->")),
            Kind::Pi { target, data } => out.push_str(&format!("<?{target} {data}>")),
            Kind::Root | Kind::Attribute(..) => {}
        }
    }
    out
}

/// The result as XML, declaring the namespaces its names use where they are first needed.
pub fn xml(store: &Store, root: NodeId, omit_declaration: bool, doctype_public: Option<&str>, doctype_system: Option<&str>) -> String {
    let mut out = String::new();
    if !omit_declaration {
        out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    }
    // (node, closing, the namespace bindings in scope before it).
    type Scope = Vec<(Option<Arc<str>>, Arc<str>)>;
    let mut stack: Vec<(NodeId, bool, Scope)> =
        store.get(root).map(|r| r.children.iter().rev().map(|c| (*c, false, Vec::new())).collect()).unwrap_or_default();
    let mut doctype_done = false;
    while let Some((id, closing, scope)) = stack.pop() {
        let Some(n) = store.get(id) else { continue };
        match &n.kind {
            Kind::Element(q) => {
                if closing {
                    out.push_str(&format!("</{}>", q.written()));
                    continue;
                }
                if !doctype_done && (doctype_public.is_some() || doctype_system.is_some()) {
                    out.push_str(&format!("<!DOCTYPE {}", q.written()));
                    match (doctype_public, doctype_system) {
                        (Some(p), Some(s)) => out.push_str(&format!(" PUBLIC \"{p}\" \"{s}\"")),
                        (None, Some(s)) => out.push_str(&format!(" SYSTEM \"{s}\"")),
                        _ => {}
                    }
                    out.push_str(">\n");
                }
                doctype_done = true;
                let mut inner = scope.clone();
                let mut decls = String::new();
                let mut declare = |prefix: Option<Arc<str>>, uri: Option<Arc<str>>, decls: &mut String| {
                    let uri: Arc<str> = uri.unwrap_or_else(|| Arc::from(""));
                    let bound = inner.iter().rev().find(|(p, _)| *p == prefix).map(|(_, u)| u.clone());
                    let unbound_default = prefix.is_none() && uri.is_empty() && bound.is_none();
                    if bound.as_deref() != Some(&*uri) && !unbound_default {
                        match &prefix {
                            Some(p) => decls.push_str(&format!(" xmlns:{p}=\"")),
                            None => decls.push_str(" xmlns=\""),
                        }
                        escape_attr(&uri, decls, false);
                        decls.push('"');
                        inner.push((prefix, uri));
                    }
                };
                declare(q.prefix.clone(), q.ns.clone(), &mut decls);
                for (p, u) in &n.namespaces {
                    declare(p.clone(), Some(u.clone()), &mut decls);
                }
                let mut attrs = String::new();
                for a in &n.attributes {
                    if let Some(Kind::Attribute(aq, v)) = store.get(*a).map(|x| &x.kind) {
                        if aq.ns.is_some() {
                            declare(aq.prefix.clone().or_else(|| Some(Arc::from("ns0"))), aq.ns.clone(), &mut decls);
                        }
                        attrs.push(' ');
                        attrs.push_str(&aq.written());
                        attrs.push_str("=\"");
                        escape_attr(v, &mut attrs, false);
                        attrs.push('"');
                    }
                }
                out.push_str(&format!("<{}{decls}{attrs}", q.written()));
                if n.children.is_empty() {
                    out.push_str("/>");
                    continue;
                }
                out.push('>');
                stack.push((id, true, Vec::new()));
                stack.extend(n.children.iter().rev().map(|c| (*c, false, inner.clone())));
            }
            Kind::Text(t) => escape_text(t, &mut out),
            Kind::Comment(c) => out.push_str(&format!("<!--{c}-->")),
            Kind::Pi { target, data } => out.push_str(&format!("<?{target} {data}?>")),
            Kind::Root | Kind::Attribute(..) => {}
        }
    }
    out
}
