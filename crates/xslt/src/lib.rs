//! An XSLT 1.0 and XPath 1.0 processor written for stylesheets nobody vouches for: the ones
//! e-invoices (UBL-TR) carry inside them.
//!
//! Safe by construction, not by settings:
//! - Nothing outside the two given texts is read: `document()` is an error, `xsl:import` and
//!   `xsl:include` are refused, DTDs are refused (so no external entities, XXE or entity
//!   expansion), and there is no file, network or clock access anywhere in the crate.
//! - Script extensions (`msxsl:script` and the like) are never read; calling an extension
//!   function is an error. Only `node-set()` of the Microsoft, EXSLT and Xalan namespaces works.
//! - Work is bounded ([`Limits`]): input size, nodes, steps, template depth, result size. The
//!   transformation runs on its own thread with a large stack, and a panic there is an error.
//!
//! Supported: all XSLT 1.0 instructions except `xsl:apply-imports` and `xsl:namespace-alias`
//! (`xsl:number` without `level="multiple"`), all XPath 1.0 functions and axes except the
//! namespace axis, `format-number` with `xsl:decimal-format`, keys, attribute sets, sorting.
//! A stylesheet whose `version` is not 1.0 runs in forwards-compatible mode (§2.5), as XSLT
//! 1.0 processors run the 2.0-labelled stylesheets e-invoices often carry.

#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

mod compile;
mod eval;
mod exec;
mod serialize;
pub mod tree;
mod xpath;

use std::collections::BTreeMap;

pub use serialize::Method;
pub use tree::{Kind, Node, NodeId, QName, Store};

/// Whether `c` is whitespace as XSLT and XPath mean it: XML's `S` (space, tab, carriage return,
/// line feed). Not Unicode's wider sense (`char::is_whitespace`), which takes in the no-break space
/// a stylesheet writes as `&#160;` to keep an amount and its currency apart: a text node of that
/// alone is not stripped, and `normalize-space` leaves it.
pub(crate) fn xml_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\r' | '\n')
}

/// Why a transformation failed.
#[derive(Clone, Debug, PartialEq)]
pub enum Error {
    /// The document to transform isn't well-formed XML (or has a DTD).
    Xml(String),
    /// The stylesheet can't be used: not XSLT, not well-formed, or it asks for something refused.
    Stylesheet(String),
    /// An XPath expression in the stylesheet can't be read: (expression, why).
    Expression(String, String),
    /// The stylesheet failed while it ran.
    Runtime(String),
    /// A limit was reached.
    Limit(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Xml(m) => write!(f, "the XML document can't be read: {m}"),
            Error::Stylesheet(m) => write!(f, "the stylesheet can't be used: {m}"),
            Error::Expression(e, m) => write!(f, "the stylesheet has an expression that can't be read ({m}): {e}"),
            Error::Runtime(m) => write!(f, "the stylesheet failed: {m}"),
            Error::Limit(m) => write!(f, "the transformation was stopped: {m}"),
        }
    }
}

impl std::error::Error for Error {}

/// Bounds on one transformation.
#[derive(Clone, Debug)]
pub struct Limits {
    /// The largest document or stylesheet text, in bytes.
    pub max_input: usize,
    pub max_nodes: usize,
    pub max_steps: u64,
    pub max_depth: usize,
    /// The most characters the result may hold.
    pub max_output: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Limits { max_input: 64 << 20, max_nodes: 4_000_000, max_steps: 200_000_000, max_depth: 2_000, max_output: 128 << 20 }
    }
}

/// The stack of the thread a transformation runs on: deep template recursion is bounded by
/// [`Limits::max_depth`], and this is room for it.
const STACK: usize = 256 << 20;

/// A transformation's result tree.
pub struct Transformed {
    store: Store,
    root: NodeId,
    method: Method,
    doctype_public: Option<String>,
    doctype_system: Option<String>,
    omit_declaration: bool,
}

impl Transformed {
    pub fn root(&self) -> NodeId {
        self.root
    }

    pub fn store(&self) -> &Store {
        &self.store
    }

    /// The store, to change the result before it is written (only through its own methods,
    /// which keep the trees in document order).
    pub fn store_mut(&mut self) -> &mut Store {
        &mut self.store
    }

    pub fn method(&self) -> Method {
        self.method
    }

    /// The result's elements, in document order.
    pub fn elements(&self) -> Vec<NodeId> {
        self.store.descendants(self.root).into_iter().filter(|id| self.store.get(*id).is_some_and(Node::is_element)).collect()
    }

    /// The result written with its output method.
    pub fn serialize(&self) -> String {
        let (p, s) = (self.doctype_public.as_deref(), self.doctype_system.as_deref());
        match self.method {
            Method::Html => serialize::html(&self.store, self.root, p, s),
            Method::Xml => serialize::xml(&self.store, self.root, self.omit_declaration, p, s),
            Method::Text => self.store.string_value(self.root),
        }
    }
}

fn parse_options<'a>(limits: &Limits) -> roxmltree::ParsingOptions<'a> {
    roxmltree::ParsingOptions { allow_dtd: false, nodes_limit: u32::try_from(limits.max_nodes).unwrap_or(u32::MAX), entity_resolver: None }
}

/// Transform `xml` with `stylesheet`.
pub fn transform(xml: &str, stylesheet: &str, limits: &Limits) -> Result<Transformed, Error> {
    for (what, text) in [("document", xml), ("stylesheet", stylesheet)] {
        if text.len() > limits.max_input {
            return Err(Error::Limit(format!("the {what} is larger than {} MB", limits.max_input >> 20)));
        }
    }
    let (xml, stylesheet, limits) = (xml.to_string(), stylesheet.to_string(), limits.clone());
    let worker = std::thread::Builder::new().name("xslt".into()).stack_size(STACK).spawn(move || run(&xml, &stylesheet, &limits));
    match worker {
        Ok(handle) => handle.join().unwrap_or_else(|_| Err(Error::Runtime("the transformation stopped unexpectedly".into()))),
        Err(e) => Err(Error::Runtime(format!("couldn't start the transformation: {e}"))),
    }
}

fn run(xml: &str, stylesheet: &str, limits: &Limits) -> Result<Transformed, Error> {
    let sheet_doc = roxmltree::Document::parse_with_options(stylesheet, parse_options(limits)).map_err(|e| Error::Stylesheet(e.to_string()))?;
    let sheet = compile::read(&sheet_doc)?;
    let prefixes: Vec<(String, String)> =
        sheet_doc.root_element().namespaces().filter_map(|n| n.name().map(|p| (p.to_string(), n.uri().to_string()))).collect();
    let source = roxmltree::Document::parse_with_options(xml, parse_options(limits)).map_err(|e| Error::Xml(e.to_string()))?;
    let mut store = Store::new(limits);
    let space = sheet.space.clone();
    let strip = move |q: &QName| strips(&space, q);
    let source_root = store.load(&source, &strip)?;
    let mut runner = exec::Run::new(store, &sheet, limits.clone(), source_root, prefixes);
    let root = runner.run()?;
    let store = runner.store;
    let method = serialize::method(&store, root, sheet.output.method.as_deref());
    Ok(Transformed {
        store,
        root,
        method,
        doctype_public: sheet.output.doctype_public.clone(),
        doctype_system: sheet.output.doctype_system.clone(),
        omit_declaration: sheet.output.omit_declaration,
    })
}

/// Whether `xsl:strip-space` applies to the element `q`: the last matching declaration of the
/// most specific kind wins (names before `prefix:*` before `*`).
fn strips(space: &[(xpath::parser::Test, bool)], q: &QName) -> bool {
    use xpath::parser::Test;
    let rank = |t: &Test| match t {
        Test::Name(ns, local) if **local == *q.local && ns.as_deref() == q.ns.as_deref() => Some(3),
        Test::AnyIn(ns) if q.ns.as_deref() == Some(&**ns) => Some(2),
        Test::Any => Some(1),
        _ => None,
    };
    space.iter().filter_map(|(t, strip)| rank(t).map(|r| (r, *strip))).max_by_key(|(r, _)| *r).is_some_and(|(_, s)| s)
}

/// What a stylesheet uses: XSLT elements (`xsl:template`, …) and the functions its expressions
/// call, each with how many times. A survey, for knowing which stylesheets this processor runs.
#[derive(Debug, Default, PartialEq)]
pub struct Usage {
    pub version: String,
    pub elements: BTreeMap<String, usize>,
    pub functions: BTreeMap<String, usize>,
}

/// Survey `stylesheet` without running it.
pub fn usage(stylesheet: &str) -> Result<Usage, Error> {
    let doc = roxmltree::Document::parse_with_options(stylesheet, parse_options(&Limits::default())).map_err(|e| Error::Stylesheet(e.to_string()))?;
    let mut u = Usage { version: doc.root_element().attribute("version").unwrap_or_default().to_string(), ..Usage::default() };
    for node in doc.descendants().filter(roxmltree::Node::is_element) {
        if node.tag_name().namespace() == Some(compile::XSL) {
            *u.elements.entry(format!("xsl:{}", node.tag_name().name())).or_default() += 1;
        }
        for a in node.attributes() {
            let xsl = node.tag_name().namespace() == Some(compile::XSL);
            let expression = xsl && matches!(a.name(), "select" | "test" | "match" | "use" | "count" | "from" | "value");
            let sources: Vec<&str> = if expression {
                vec![a.value()]
            } else {
                // Attribute value templates: the `{…}` parts.
                a.value().split('{').skip(1).filter_map(|p| p.split_once('}').map(|(e, _)| e)).collect()
            };
            for src in sources {
                for tok in xpath::lexer::tokenize(src).unwrap_or_default() {
                    if let xpath::lexer::Tok::Function(f) = tok
                        && !matches!(f.as_str(), "node" | "text" | "comment" | "processing-instruction")
                    {
                        *u.functions.entry(f).or_default() += 1;
                    }
                }
            }
        }
    }
    Ok(u)
}

#[cfg(test)]
mod tests;
