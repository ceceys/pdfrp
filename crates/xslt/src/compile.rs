//! A stylesheet read into instructions (XSLT 1.0). Elements a stylesheet may hold but that would
//! reach outside it are refused here (`xsl:import`, `xsl:include`); script extensions
//! (`msxsl:script` and the like) are never read, so nothing can call them. A stylesheet whose
//! `version` is not 1.0 is read in forwards-compatible mode (§2.5): unknown top-level elements are
//! skipped, unknown instructions fail only if they run and have no `xsl:fallback`.

use std::collections::HashMap;
use std::sync::Arc;

use crate::Error;
use crate::tree::QName;
use crate::xpath::number::DecimalFormat;
use crate::xpath::parser::{Expr, Namespaces, Op, Start, Test, parse, parse_pattern};

pub const XSL: &str = "http://www.w3.org/1999/XSL/Transform";

/// The namespaces in scope at a stylesheet element.
#[derive(Debug, Default)]
pub struct NsMap {
    entries: Vec<(Option<String>, Arc<str>)>,
}

impl NsMap {
    fn of(node: &roxmltree::Node<'_, '_>) -> Arc<NsMap> {
        Arc::new(NsMap { entries: node.namespaces().map(|n| (n.name().map(str::to_string), Arc::from(n.uri()))).collect() })
    }

    pub fn default_uri(&self) -> Option<Arc<str>> {
        self.entries.iter().find(|(p, _)| p.is_none()).map(|(_, u)| u.clone())
    }
}

impl Namespaces for NsMap {
    fn uri(&self, prefix: &str) -> Option<Arc<str>> {
        if prefix == "xml" {
            return Some(Arc::from("http://www.w3.org/XML/1998/namespace"));
        }
        self.entries.iter().find(|(p, _)| p.as_deref() == Some(prefix)).map(|(_, u)| u.clone())
    }
}

/// A key for an expanded name: `{uri}local`.
pub fn name_key(q: &QName) -> String {
    format!("{{{}}}{}", q.ns.as_deref().unwrap_or(""), q.local)
}

#[derive(Clone, Debug)]
pub enum AvtPart {
    Lit(String),
    Expr(Expr),
}

/// An attribute value template (§7.6.2).
#[derive(Clone, Debug)]
pub struct Avt(pub Vec<AvtPart>);

#[derive(Debug)]
pub enum VarValue {
    Select(Expr),
    Body(Vec<Instr>),
    Empty,
}

#[derive(Debug)]
pub struct Binding {
    pub name: String,
    pub value: VarValue,
}

#[derive(Debug)]
pub struct Sort {
    pub select: Expr,
    pub data_type: Option<Avt>,
    pub order: Option<Avt>,
}

#[derive(Debug)]
pub struct NumberSpec {
    pub value: Option<Expr>,
    pub level_any: bool,
    pub count: Option<Expr>,
    pub from: Option<Expr>,
    pub format: Avt,
}

#[derive(Debug)]
pub enum Instr {
    Text(String),
    Literal {
        name: QName,
        attrs: Vec<(QName, Avt)>,
        sets: Vec<String>,
        body: Vec<Instr>,
    },
    ValueOf(Expr),
    ApplyTemplates {
        select: Option<Expr>,
        mode: Option<String>,
        sorts: Vec<Sort>,
        params: Vec<Binding>,
    },
    CallTemplate {
        name: String,
        params: Vec<Binding>,
    },
    ForEach {
        select: Expr,
        sorts: Vec<Sort>,
        body: Vec<Instr>,
    },
    If {
        test: Expr,
        body: Vec<Instr>,
    },
    Choose {
        whens: Vec<(Expr, Vec<Instr>)>,
        otherwise: Vec<Instr>,
    },
    Variable(Binding),
    Element {
        name: Avt,
        ns: Option<Avt>,
        scope: Arc<NsMap>,
        sets: Vec<String>,
        body: Vec<Instr>,
    },
    Attribute {
        name: Avt,
        ns: Option<Avt>,
        scope: Arc<NsMap>,
        body: Vec<Instr>,
    },
    Copy {
        sets: Vec<String>,
        body: Vec<Instr>,
    },
    CopyOf(Expr),
    Comment(Vec<Instr>),
    Pi {
        name: Avt,
        body: Vec<Instr>,
    },
    Number(NumberSpec),
    Message {
        terminate: bool,
        body: Vec<Instr>,
    },
    /// An instruction this processor doesn't run: what to do instead, if the stylesheet says.
    Unsupported {
        name: String,
        fallback: Option<Vec<Instr>>,
    },
}

#[derive(Debug)]
pub struct Template {
    pub params: Vec<Binding>,
    pub body: Vec<Instr>,
}

/// One alternative of a template's match pattern, with its priority and mode.
#[derive(Debug)]
pub struct Rule {
    pub pattern: Expr,
    pub priority: f64,
    pub mode: Option<String>,
    pub template: usize,
}

#[derive(Debug)]
pub struct KeyDef {
    pub name: String,
    pub pattern: Expr,
    pub use_expr: Expr,
}

#[derive(Debug, Default, Clone)]
pub struct Output {
    pub method: Option<String>,
    pub doctype_public: Option<String>,
    pub doctype_system: Option<String>,
    pub omit_declaration: bool,
}

#[derive(Debug, Default)]
pub struct Stylesheet {
    pub templates: Vec<Template>,
    pub rules: Vec<Rule>,
    pub named: HashMap<String, usize>,
    pub globals: Vec<Binding>,
    pub keys: Vec<KeyDef>,
    pub decimal_formats: HashMap<String, DecimalFormat>,
    pub output: Output,
    /// `xsl:strip-space` and `xsl:preserve-space` name tests, in order: (test, strip).
    pub space: Vec<(Test, bool)>,
    pub attribute_sets: HashMap<String, (Vec<String>, Vec<Instr>)>,
}

struct Reader {
    forwards: bool,
}

fn is_xsl(node: &roxmltree::Node<'_, '_>, local: &str) -> bool {
    node.is_element() && node.tag_name().namespace() == Some(XSL) && node.tag_name().name() == local
}

fn attr<'a>(node: &roxmltree::Node<'a, '_>, name: &str) -> Option<&'a str> {
    node.attribute(name)
}

fn required<'a>(node: &roxmltree::Node<'a, '_>, name: &str) -> Result<&'a str, Error> {
    node.attribute(name).ok_or_else(|| Error::Stylesheet(format!("xsl:{} needs a {name} attribute", node.tag_name().name())))
}

fn expr(node: &roxmltree::Node<'_, '_>, src: &str) -> Result<Expr, Error> {
    parse(src, &*NsMap::of(node))
}

/// A QName attribute value (a template, mode or variable name) as a name key.
fn qname_key(node: &roxmltree::Node<'_, '_>, value: &str) -> Result<String, Error> {
    let q = match value.trim().split_once(':') {
        Some((prefix, local)) => {
            let uri = NsMap::of(node).uri(prefix).ok_or_else(|| Error::Stylesheet(format!("unknown namespace prefix {prefix:?} in {value:?}")))?;
            QName { ns: Some(uri), local: Arc::from(local), prefix: Some(Arc::from(prefix)) }
        }
        None => QName::local(value.trim()),
    };
    Ok(name_key(&q))
}

/// Parse an attribute value template: `{expr}` parts, `{{` and `}}` for braces.
pub fn avt(node: &roxmltree::Node<'_, '_>, src: &str) -> Result<Avt, Error> {
    let mut parts = Vec::new();
    let mut lit = String::new();
    let chars: Vec<char> = src.chars().collect();
    let mut i = 0;
    while let Some(&c) = chars.get(i) {
        match c {
            '{' if chars.get(i + 1) == Some(&'{') => {
                lit.push('{');
                i += 2;
            }
            '}' if chars.get(i + 1) == Some(&'}') => {
                lit.push('}');
                i += 2;
            }
            '{' => {
                // The expression runs to the next `}` outside a string literal.
                let mut j = i + 1;
                let mut quote: Option<char> = None;
                while let Some(&d) = chars.get(j) {
                    match quote {
                        Some(q) if d == q => quote = None,
                        Some(_) => {}
                        None if d == '"' || d == '\'' => quote = Some(d),
                        None if d == '}' => break,
                        None => {}
                    }
                    j += 1;
                }
                if chars.get(j) != Some(&'}') {
                    return Err(Error::Stylesheet(format!("an attribute value template is not closed: {src:?}")));
                }
                if !lit.is_empty() {
                    parts.push(AvtPart::Lit(std::mem::take(&mut lit)));
                }
                let inner: String = chars.get(i + 1..j).unwrap_or_default().iter().collect();
                parts.push(AvtPart::Expr(expr(node, &inner)?));
                i = j + 1;
            }
            _ => {
                lit.push(c);
                i += 1;
            }
        }
    }
    if !lit.is_empty() {
        parts.push(AvtPart::Lit(lit));
    }
    Ok(Avt(parts))
}

fn use_sets(node: &roxmltree::Node<'_, '_>, attr_name: (Option<&str>, &str)) -> Result<Vec<String>, Error> {
    let value = match attr_name.0 {
        Some(ns) => node.attribute((ns, attr_name.1)),
        None => node.attribute(attr_name.1),
    };
    value.map_or(Ok(Vec::new()), |v| v.split_whitespace().map(|n| qname_key(node, n)).collect())
}

/// The default priority of a single pattern alternative (§5.5).
fn default_priority(p: &Expr) -> f64 {
    let Expr::Path(start, steps) = p else { return 0.5 };
    if steps.len() != 1 || !matches!(start, Start::Context) {
        return 0.5;
    }
    let Some(step) = steps.first() else { return 0.5 };
    if !step.predicates.is_empty() {
        return 0.5;
    }
    match &step.test {
        Test::Name(..) | Test::Pi(Some(_)) => 0.0,
        Test::AnyIn(_) => -0.25,
        _ => -0.5,
    }
}

/// The alternatives of a union pattern.
fn alternatives(p: Expr, out: &mut Vec<Expr>) {
    match p {
        Expr::Binary(Op::Union, a, b) => {
            alternatives(*a, out);
            alternatives(*b, out);
        }
        other => out.push(other),
    }
}

impl Reader {
    fn body(&self, node: &roxmltree::Node<'_, '_>) -> Result<Vec<Instr>, Error> {
        let mut out = Vec::new();
        for child in node.children() {
            if let Some(i) = self.instr(&child)? {
                out.push(i);
            }
        }
        Ok(out)
    }

    /// The children of `node` after its leading `xsl:param` elements, and those params.
    fn params_and_body(&self, node: &roxmltree::Node<'_, '_>) -> Result<(Vec<Binding>, Vec<Instr>), Error> {
        let mut params = Vec::new();
        let mut body = Vec::new();
        for child in node.children() {
            if is_xsl(&child, "param") {
                params.push(self.binding(&child)?);
            } else if let Some(i) = self.instr(&child)? {
                body.push(i);
            }
        }
        Ok((params, body))
    }

    fn binding(&self, node: &roxmltree::Node<'_, '_>) -> Result<Binding, Error> {
        let name = qname_key(node, required(node, "name")?)?;
        let value = match attr(node, "select") {
            Some(s) => VarValue::Select(expr(node, s)?),
            None if node.children().any(|c| c.is_element() || c.is_text() && !is_whitespace(&c)) => VarValue::Body(self.body(node)?),
            None => VarValue::Empty,
        };
        Ok(Binding { name, value })
    }

    fn sorts_and_body(&self, node: &roxmltree::Node<'_, '_>) -> Result<(Vec<Sort>, Vec<Instr>), Error> {
        let mut sorts = Vec::new();
        let mut body = Vec::new();
        for child in node.children() {
            if is_xsl(&child, "sort") {
                sorts.push(Sort {
                    select: expr(&child, attr(&child, "select").unwrap_or("."))?,
                    data_type: attr(&child, "data-type").map(|v| avt(&child, v)).transpose()?,
                    order: attr(&child, "order").map(|v| avt(&child, v)).transpose()?,
                });
            } else if let Some(i) = self.instr(&child)? {
                body.push(i);
            }
        }
        Ok((sorts, body))
    }

    fn with_params(&self, node: &roxmltree::Node<'_, '_>) -> Result<Vec<Binding>, Error> {
        node.children().filter(|c| is_xsl(c, "with-param")).map(|c| self.binding(&c)).collect()
    }

    fn instr(&self, node: &roxmltree::Node<'_, '_>) -> Result<Option<Instr>, Error> {
        match node.node_type() {
            roxmltree::NodeType::Text => {
                let text = node.text().unwrap_or_default();
                let keep = !is_whitespace(node) || preserve(node);
                Ok(keep.then(|| Instr::Text(text.to_string())))
            }
            roxmltree::NodeType::Element if node.tag_name().namespace() == Some(XSL) => self.xsl_instr(node).map(Some),
            roxmltree::NodeType::Element => self.literal(node).map(Some),
            _ => Ok(None),
        }
    }

    fn literal(&self, node: &roxmltree::Node<'_, '_>) -> Result<Instr, Error> {
        let mut attrs = Vec::new();
        for a in node.attributes() {
            if a.namespace() == Some(XSL) {
                continue;
            }
            let prefix = a.namespace().and_then(|uri| node.lookup_prefix(uri));
            attrs.push((QName::new(a.namespace(), a.name(), prefix), avt(node, a.value())?));
        }
        Ok(Instr::Literal {
            name: crate::tree::element_name(node),
            attrs,
            sets: use_sets(node, (Some(XSL), "use-attribute-sets"))?,
            body: self.body(node)?,
        })
    }

    fn xsl_instr(&self, node: &roxmltree::Node<'_, '_>) -> Result<Instr, Error> {
        let local = node.tag_name().name();
        Ok(match local {
            "text" => Instr::Text(node.text().unwrap_or_default().to_string()),
            "value-of" => Instr::ValueOf(expr(node, required(node, "select")?)?),
            "apply-templates" => {
                let (sorts, _) = self.sorts_and_body(node)?;
                Instr::ApplyTemplates {
                    select: attr(node, "select").map(|s| expr(node, s)).transpose()?,
                    mode: attr(node, "mode").map(|m| qname_key(node, m)).transpose()?,
                    sorts,
                    params: self.with_params(node)?,
                }
            }
            "call-template" => Instr::CallTemplate { name: qname_key(node, required(node, "name")?)?, params: self.with_params(node)? },
            "for-each" => {
                let (sorts, body) = self.sorts_and_body(node)?;
                Instr::ForEach { select: expr(node, required(node, "select")?)?, sorts, body }
            }
            "if" => Instr::If { test: expr(node, required(node, "test")?)?, body: self.body(node)? },
            "choose" => self.choose(node)?,
            "variable" | "param" => Instr::Variable(self.binding(node)?),
            "element" => Instr::Element {
                name: avt(node, required(node, "name")?)?,
                ns: attr(node, "namespace").map(|v| avt(node, v)).transpose()?,
                scope: NsMap::of(node),
                sets: use_sets(node, (None, "use-attribute-sets"))?,
                body: self.body(node)?,
            },
            "attribute" => Instr::Attribute {
                name: avt(node, required(node, "name")?)?,
                ns: attr(node, "namespace").map(|v| avt(node, v)).transpose()?,
                scope: NsMap::of(node),
                body: self.body(node)?,
            },
            "copy" => Instr::Copy { sets: use_sets(node, (None, "use-attribute-sets"))?, body: self.body(node)? },
            "copy-of" => Instr::CopyOf(expr(node, required(node, "select")?)?),
            "comment" => Instr::Comment(self.body(node)?),
            "processing-instruction" => Instr::Pi { name: avt(node, required(node, "name")?)?, body: self.body(node)? },
            "number" => Instr::Number(NumberSpec {
                value: attr(node, "value").map(|v| expr(node, v)).transpose()?,
                level_any: attr(node, "level") == Some("any"),
                count: attr(node, "count").map(|v| parse_pattern(v, &*NsMap::of(node))).transpose()?,
                from: attr(node, "from").map(|v| parse_pattern(v, &*NsMap::of(node))).transpose()?,
                format: avt(node, attr(node, "format").unwrap_or("1"))?,
            }),
            "message" => Instr::Message { terminate: attr(node, "terminate") == Some("yes"), body: self.body(node)? },
            // Only meaningful inside an instruction this processor doesn't know.
            "fallback" => Instr::Text(String::new()),
            "apply-imports" => return Err(Error::Stylesheet("xsl:apply-imports needs imported stylesheets, which are not read".into())),
            other => {
                let fallback: Vec<_> = node.children().filter(|c| is_xsl(c, "fallback")).collect();
                let fallback = if fallback.is_empty() {
                    None
                } else {
                    let mut out = Vec::new();
                    for f in fallback {
                        out.extend(self.body(&f)?);
                    }
                    Some(out)
                };
                if !self.forwards && fallback.is_none() {
                    return Err(Error::Stylesheet(format!("xsl:{other} is not supported")));
                }
                Instr::Unsupported { name: format!("xsl:{other}"), fallback }
            }
        })
    }

    fn choose(&self, node: &roxmltree::Node<'_, '_>) -> Result<Instr, Error> {
        let mut whens = Vec::new();
        let mut otherwise = Vec::new();
        for child in node.children().filter(roxmltree::Node::is_element) {
            if is_xsl(&child, "when") {
                whens.push((expr(&child, required(&child, "test")?)?, self.body(&child)?));
            } else if is_xsl(&child, "otherwise") {
                otherwise = self.body(&child)?;
            }
        }
        Ok(Instr::Choose { whens, otherwise })
    }
}

fn is_whitespace(node: &roxmltree::Node<'_, '_>) -> bool {
    node.is_text() && node.text().is_some_and(|t| t.chars().all(crate::xml_space))
}

/// Whether whitespace text at `node` is kept: inside `xsl:text`, or under `xml:space="preserve"`.
fn preserve(node: &roxmltree::Node<'_, '_>) -> bool {
    node.parent().is_some_and(|p| is_xsl(&p, "text"))
        || node
            .ancestors()
            .filter(roxmltree::Node::is_element)
            .find_map(|a| a.attribute(("http://www.w3.org/XML/1998/namespace", "space")))
            .is_some_and(|v| v == "preserve")
}

/// Read a stylesheet document.
pub fn read(doc: &roxmltree::Document<'_>) -> Result<Stylesheet, Error> {
    let root = doc.root_element();
    let mut sheet = Stylesheet::default();
    // The simplified syntax (§2.3): a literal result element with xsl:version is the template for `/`.
    if !(is_xsl(&root, "stylesheet") || is_xsl(&root, "transform")) {
        let version = root.attribute((XSL, "version")).ok_or_else(|| Error::Stylesheet("this is not an XSLT stylesheet".into()))?;
        let reader = Reader { forwards: version.trim() != "1.0" };
        let body = vec![reader.literal(&root)?];
        sheet.templates.push(Template { params: Vec::new(), body });
        sheet.rules.push(Rule { pattern: Expr::Path(Start::Root, Vec::new()), priority: 0.5, mode: None, template: 0 });
        return Ok(sheet);
    }
    let version = root.attribute("version").unwrap_or("1.0").trim();
    let reader = Reader { forwards: version != "1.0" };
    for child in root.children().filter(roxmltree::Node::is_element) {
        if child.tag_name().namespace() != Some(XSL) {
            // Top-level elements in other namespaces (data tables, msxsl:script and other
            // extensions) are never run.
            continue;
        }
        top_level(&reader, &child, &mut sheet)?;
    }
    Ok(sheet)
}

fn top_level(reader: &Reader, child: &roxmltree::Node<'_, '_>, sheet: &mut Stylesheet) -> Result<(), Error> {
    match child.tag_name().name() {
        "template" => template(reader, child, sheet)?,
        "variable" | "param" => sheet.globals.push(reader.binding(child)?),
        "key" => sheet.keys.push(KeyDef {
            name: qname_key(child, required(child, "name")?)?,
            pattern: parse_pattern(required(child, "match")?, &*NsMap::of(child))?,
            use_expr: expr(child, required(child, "use")?)?,
        }),
        "decimal-format" => {
            let name = attr(child, "name").map(|n| qname_key(child, n)).transpose()?.unwrap_or_default();
            sheet.decimal_formats.insert(name, decimal_format(child));
        }
        "output" => output(child, &mut sheet.output),
        "strip-space" | "preserve-space" => {
            let strip = child.tag_name().name() == "strip-space";
            for t in required(child, "elements")?.split_whitespace() {
                sheet.space.push((space_test(child, t)?, strip));
            }
        }
        "attribute-set" => {
            let name = qname_key(child, required(child, "name")?)?;
            let sets = use_sets(child, (None, "use-attribute-sets"))?;
            sheet.attribute_sets.insert(name, (sets, reader.body(child)?));
        }
        "import" | "include" => {
            return Err(Error::Stylesheet(format!(
                "xsl:{} would read another stylesheet ({}); only the stylesheet itself is used",
                child.tag_name().name(),
                attr(child, "href").unwrap_or("")
            )));
        }
        "namespace-alias" => return Err(Error::Stylesheet("xsl:namespace-alias is not supported".into())),
        // XSLT 2.0 and later declarations (character-map, import-schema, function, …) in a
        // forwards-compatible stylesheet are skipped (§2.5).
        other if reader.forwards => {
            let _ = other;
        }
        other => return Err(Error::Stylesheet(format!("xsl:{other} is not an XSLT 1.0 declaration"))),
    }
    Ok(())
}

fn template(reader: &Reader, node: &roxmltree::Node<'_, '_>, sheet: &mut Stylesheet) -> Result<(), Error> {
    let name = attr(node, "name").map(|n| qname_key(node, n)).transpose()?;
    let mode = attr(node, "mode").map(|m| qname_key(node, m)).transpose()?;
    let priority = attr(node, "priority")
        .map(|p| p.trim().parse::<f64>())
        .transpose()
        .map_err(|_| Error::Stylesheet("a template's priority is not a number".into()))?;
    let (params, body) = reader.params_and_body(node)?;
    let index = sheet.templates.len();
    if let Some(m) = attr(node, "match") {
        let mut alts = Vec::new();
        alternatives(parse_pattern(m, &*NsMap::of(node))?, &mut alts);
        for pattern in alts {
            let priority = priority.unwrap_or_else(|| default_priority(&pattern));
            sheet.rules.push(Rule { pattern, priority, mode: mode.clone(), template: index });
        }
    }
    if let Some(n) = &name {
        // The last template with a name wins (a stylesheet should not have two).
        sheet.named.insert(n.clone(), index);
    }
    sheet.templates.push(Template { params, body });
    Ok(())
}

fn space_test(node: &roxmltree::Node<'_, '_>, t: &str) -> Result<Test, Error> {
    if t == "*" {
        return Ok(Test::Any);
    }
    if let Some(prefix) = t.strip_suffix(":*") {
        let uri = NsMap::of(node).uri(prefix).ok_or_else(|| Error::Stylesheet(format!("unknown namespace prefix {prefix:?}")))?;
        return Ok(Test::AnyIn(uri));
    }
    let key = qname_key(node, t)?;
    let (ns, local) = key.trim_start_matches('{').split_once('}').unwrap_or(("", &key));
    Ok(Test::Name((!ns.is_empty()).then(|| Arc::from(ns)), Arc::from(local)))
}

fn decimal_format(node: &roxmltree::Node<'_, '_>) -> DecimalFormat {
    let mut f = DecimalFormat::default();
    let one = |name: &str, d: char| attr(node, name).and_then(|v| v.chars().next()).unwrap_or(d);
    f.decimal = one("decimal-separator", f.decimal);
    f.grouping = one("grouping-separator", f.grouping);
    f.minus = one("minus-sign", f.minus);
    f.percent = one("percent", f.percent);
    f.per_mille = one("per-mille", f.per_mille);
    f.zero = one("zero-digit", f.zero);
    f.digit = one("digit", f.digit);
    f.pattern_separator = one("pattern-separator", f.pattern_separator);
    if let Some(v) = attr(node, "infinity") {
        f.infinity = v.to_string();
    }
    if let Some(v) = attr(node, "NaN") {
        f.nan = v.to_string();
    }
    f
}

fn output(node: &roxmltree::Node<'_, '_>, out: &mut Output) {
    if let Some(m) = attr(node, "method") {
        out.method = Some(m.trim().to_string());
    }
    if let Some(v) = attr(node, "doctype-public") {
        out.doctype_public = Some(v.to_string());
    }
    if let Some(v) = attr(node, "doctype-system") {
        out.doctype_system = Some(v.to_string());
    }
    if let Some(v) = attr(node, "omit-xml-declaration") {
        out.omit_declaration = v.trim() == "yes";
    }
}
