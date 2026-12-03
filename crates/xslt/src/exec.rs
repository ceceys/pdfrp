//! Running a stylesheet (XSLT 1.0 §5–11): template rules, variables, the result tree. Every
//! instruction and node visited counts against [`Limits::max_steps`], templates may nest
//! [`Limits::max_depth`] deep, and the result may hold [`Limits::max_output`] characters.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use crate::compile::{Avt, AvtPart, Binding, Instr, NsMap, NumberSpec, Sort, Stylesheet, VarValue, XSL};
use crate::tree::{Kind, NodeId, QName, Store};
use crate::xpath::Value;
use crate::xpath::parser::Namespaces;
use crate::{Error, Limits};

/// The XPath context: a node, its position and the size of the list it is in.
#[derive(Clone, Copy, Debug)]
pub struct Ctx {
    pub node: NodeId,
    pub pos: usize,
    pub size: usize,
}

enum Global {
    Busy,
    Done(Value),
}

/// The index of one `xsl:key` over one tree: value → nodes.
type KeyIndex = Rc<HashMap<String, Vec<NodeId>>>;

pub struct Run<'s> {
    pub store: Store,
    pub(crate) sheet: &'s Stylesheet,
    limits: Limits,
    steps: u64,
    depth: usize,
    /// Local variables and parameters, innermost last; `frame` is where the running template's
    /// own start (variables are lexically scoped, so a called template sees none of its caller's).
    vars: Vec<(String, Value)>,
    frame: usize,
    globals: HashMap<String, Global>,
    pub(crate) keys: HashMap<(String, NodeId), KeyIndex>,
    /// The XSLT current node (`current()`).
    pub(crate) current: NodeId,
    /// The result tree being written: the node new output goes under, innermost last.
    out: Vec<NodeId>,
    output_chars: usize,
    /// The stylesheet root's namespace declarations, for names given as strings.
    pub(crate) prefixes: Vec<(String, String)>,
    source_root: NodeId,
}

impl<'s> Run<'s> {
    pub fn new(store: Store, sheet: &'s Stylesheet, limits: Limits, source_root: NodeId, prefixes: Vec<(String, String)>) -> Self {
        Run {
            store,
            sheet,
            limits,
            steps: 0,
            depth: 0,
            vars: Vec::new(),
            frame: 0,
            globals: HashMap::new(),
            keys: HashMap::new(),
            current: source_root,
            out: Vec::new(),
            output_chars: 0,
            prefixes,
            source_root,
        }
    }

    pub(crate) fn tick(&mut self, n: u64) -> Result<(), Error> {
        self.steps = self.steps.saturating_add(n);
        if self.steps > self.limits.max_steps {
            return Err(Error::Limit(format!("the stylesheet ran more than {} steps", self.limits.max_steps)));
        }
        Ok(())
    }

    /// Run the stylesheet: apply templates to the source root. Returns the result tree's root.
    pub fn run(&mut self) -> Result<NodeId, Error> {
        let root = self.store.new_root()?;
        self.out.push(root);
        self.apply(&[self.source_root], None, Vec::new())?;
        self.out.pop();
        Ok(root)
    }

    pub(crate) fn variable(&mut self, key: &str) -> Result<Value, Error> {
        if let Some((_, v)) = self.vars.get(self.frame..).unwrap_or_default().iter().rev().find(|(n, _)| n == key) {
            return Ok(v.clone());
        }
        match self.globals.get(key) {
            Some(Global::Done(v)) => return Ok(v.clone()),
            Some(Global::Busy) => return Err(Error::Runtime(format!("the global variable {key} refers to itself"))),
            None => {}
        }
        let sheet = self.sheet;
        let binding =
            sheet.globals.iter().rev().find(|b| b.name == key).ok_or_else(|| Error::Runtime(format!("unknown variable ${}", short(key))))?;
        self.globals.insert(key.to_string(), Global::Busy);
        // A global sees no locals: run it as if from the top.
        let (saved_vars, saved_frame) = (std::mem::take(&mut self.vars), self.frame);
        self.frame = 0;
        let ctx = Ctx { node: self.source_root, pos: 1, size: 1 };
        let saved_current = std::mem::replace(&mut self.current, self.source_root);
        let value = self.binding_value(&binding.value, ctx);
        self.current = saved_current;
        self.vars = saved_vars;
        self.frame = saved_frame;
        let value = value?;
        self.globals.insert(key.to_string(), Global::Done(value.clone()));
        Ok(value)
    }

    fn binding_value(&mut self, v: &VarValue, ctx: Ctx) -> Result<Value, Error> {
        match v {
            VarValue::Select(e) => self.eval(e, ctx),
            VarValue::Empty => Ok(Value::Str(String::new())),
            VarValue::Body(body) => {
                // A result tree fragment: a new tree, written into and then read as a node-set.
                let root = self.store.new_root()?;
                self.out.push(root);
                let r = self.body(body, ctx);
                self.out.pop();
                r?;
                Ok(Value::Nodes(vec![root]))
            }
        }
    }

    fn out_parent(&self) -> NodeId {
        self.out.last().copied().unwrap_or(0)
    }

    fn write_text(&mut self, text: &str) -> Result<(), Error> {
        self.output_chars = self.output_chars.saturating_add(text.len());
        if self.output_chars > self.limits.max_output {
            return Err(Error::Limit(format!("the result is larger than {} MB", self.limits.max_output / (1024 * 1024))));
        }
        let parent = self.out_parent();
        self.store.add_text(parent, text)
    }

    pub(crate) fn body(&mut self, body: &[Instr], ctx: Ctx) -> Result<(), Error> {
        let mark = self.vars.len();
        let r = body.iter().try_for_each(|i| self.exec(i, ctx));
        self.vars.truncate(mark);
        r
    }

    fn exec(&mut self, i: &Instr, ctx: Ctx) -> Result<(), Error> {
        self.tick(1)?;
        match i {
            Instr::Text(t) => self.write_text(t),
            Instr::ValueOf(e) => {
                let s = self.eval(e, ctx)?.string(&self.store);
                self.write_text(&s)
            }
            Instr::Literal { name, attrs, sets, body } => self.literal(name, attrs, sets, body, ctx),
            Instr::ApplyTemplates { select, mode, sorts, params } => {
                let nodes = match select {
                    Some(e) => self.node_set(e, ctx)?,
                    None => self.store.get(ctx.node).map(|n| n.children.clone()).unwrap_or_default(),
                };
                let nodes = self.sorted(nodes, sorts)?;
                let passed = self.pass(params, ctx)?;
                self.apply(&nodes, mode.as_deref(), passed)
            }
            Instr::CallTemplate { name, params } => {
                let sheet = self.sheet;
                let index = *sheet.named.get(name).ok_or_else(|| Error::Runtime(format!("no template named {}", short(name))))?;
                let passed = self.pass(params, ctx)?;
                self.call(index, passed, ctx)
            }
            Instr::ForEach { select, sorts, body } => {
                let nodes = self.node_set(select, ctx)?;
                let nodes = self.sorted(nodes, sorts)?;
                let size = nodes.len();
                let saved = self.current;
                for (k, n) in nodes.into_iter().enumerate() {
                    self.current = n;
                    let r = self.body(body, Ctx { node: n, pos: k + 1, size });
                    if r.is_err() {
                        self.current = saved;
                        return r;
                    }
                }
                self.current = saved;
                Ok(())
            }
            Instr::If { test, body } => {
                if self.eval(test, ctx)?.boolean() {
                    self.body(body, ctx)?;
                }
                Ok(())
            }
            Instr::Choose { whens, otherwise } => {
                for (test, body) in whens {
                    if self.eval(test, ctx)?.boolean() {
                        return self.body(body, ctx);
                    }
                }
                self.body(otherwise, ctx)
            }
            Instr::Variable(b) => {
                let v = self.binding_value(&b.value, ctx)?;
                self.vars.push((b.name.clone(), v));
                Ok(())
            }
            _ => self.exec_more(i, ctx),
        }
    }

    fn exec_more(&mut self, i: &Instr, ctx: Ctx) -> Result<(), Error> {
        match i {
            Instr::Element { name, ns, scope, sets, body } => {
                let written = self.avt(name, ctx)?;
                let uri = ns.as_ref().map(|a| self.avt(a, ctx)).transpose()?;
                let q = resolve_name(&written, uri, scope, true)?;
                let parent = self.out_parent();
                let e = self.store.add_element(parent, q)?;
                self.out.push(e);
                let r = self.attribute_sets(sets, ctx).and_then(|()| self.body(body, ctx));
                self.out.pop();
                r
            }
            Instr::Attribute { name, ns, scope, body } => {
                let written = self.avt(name, ctx)?;
                let uri = ns.as_ref().map(|a| self.avt(a, ctx)).transpose()?;
                let q = resolve_name(&written, uri, scope, false)?;
                if &*q.local == "xmlns" && q.ns.is_none() {
                    return Ok(());
                }
                let value = self.content_string(body, ctx)?;
                let parent = self.out_parent();
                self.store.set_attribute(parent, q, value)
            }
            Instr::Copy { sets, body } => self.copy(sets, body, ctx),
            Instr::CopyOf(e) => match self.eval(e, ctx)? {
                Value::Nodes(nodes) => {
                    let parent = self.out_parent();
                    for n in nodes {
                        self.copy_tree(n, parent)?;
                    }
                    Ok(())
                }
                other => {
                    let s = other.string(&self.store);
                    self.write_text(&s)
                }
            },
            Instr::Comment(body) => {
                let text = self.content_string(body, ctx)?;
                let parent = self.out_parent();
                self.store.add_comment(parent, text)
            }
            Instr::Pi { name, body } => {
                let target = self.avt(name, ctx)?;
                let data = self.content_string(body, ctx)?;
                let parent = self.out_parent();
                self.store.add_pi(parent, target, data)
            }
            Instr::Number(spec) => {
                let text = self.number(spec, ctx)?;
                self.write_text(&text)
            }
            Instr::Message { terminate, body } => {
                if *terminate {
                    let text = self.content_string(body, ctx)?;
                    return Err(Error::Runtime(format!("the stylesheet stopped: {text}")));
                }
                Ok(())
            }
            Instr::Unsupported { name, fallback } => match fallback {
                Some(body) => self.body(body, ctx),
                None => Err(Error::Runtime(format!("{name} is not supported"))),
            },
            _ => Ok(()),
        }
    }

    fn literal(&mut self, name: &QName, attrs: &[(QName, Avt)], sets: &[String], body: &[Instr], ctx: Ctx) -> Result<(), Error> {
        let parent = self.out_parent();
        let e = self.store.add_element(parent, name.clone())?;
        self.out.push(e);
        let r = (|| {
            self.attribute_sets(sets, ctx)?;
            for (q, a) in attrs {
                let v = self.avt(a, ctx)?;
                self.store.set_attribute(e, q.clone(), v)?;
            }
            self.body(body, ctx)
        })();
        self.out.pop();
        r
    }

    fn attribute_sets(&mut self, sets: &[String], ctx: Ctx) -> Result<(), Error> {
        let sheet = self.sheet;
        for s in sets {
            let (inner, body) = sheet.attribute_sets.get(s).ok_or_else(|| Error::Runtime(format!("no attribute set named {}", short(s))))?;
            self.tick(1)?;
            self.depth += 1;
            if self.depth > self.limits.max_depth {
                return Err(Error::Limit("attribute sets use each other too deeply".into()));
            }
            let r = self.attribute_sets(inner, ctx).and_then(|()| self.body(body, ctx));
            self.depth -= 1;
            r?;
        }
        Ok(())
    }

    /// The text `body` writes, as a string (for attributes, comments, processing instructions).
    fn content_string(&mut self, body: &[Instr], ctx: Ctx) -> Result<String, Error> {
        let root = self.store.new_root()?;
        self.out.push(root);
        let r = self.body(body, ctx);
        self.out.pop();
        r?;
        Ok(self.store.string_value(root))
    }

    pub(crate) fn avt(&mut self, a: &Avt, ctx: Ctx) -> Result<String, Error> {
        let mut s = String::new();
        for part in &a.0 {
            match part {
                AvtPart::Lit(l) => s.push_str(l),
                AvtPart::Expr(e) => {
                    let v = self.eval(e, ctx)?;
                    s.push_str(&v.string(&self.store));
                }
            }
        }
        Ok(s)
    }

    fn copy(&mut self, sets: &[String], body: &[Instr], ctx: Ctx) -> Result<(), Error> {
        let Some(node) = self.store.get(ctx.node).cloned() else { return Ok(()) };
        let parent = self.out_parent();
        match node.kind {
            Kind::Root => self.body(body, ctx),
            Kind::Element(q) => {
                let e = self.store.add_element(parent, q)?;
                for (p, u) in node.namespaces {
                    self.store.add_namespace(e, p, u);
                }
                self.out.push(e);
                let r = self.attribute_sets(sets, ctx).and_then(|()| self.body(body, ctx));
                self.out.pop();
                r
            }
            Kind::Attribute(q, v) => self.store.set_attribute(parent, q, v),
            Kind::Text(t) => self.write_text(&t),
            Kind::Comment(c) => self.store.add_comment(parent, c),
            Kind::Pi { target, data } => self.store.add_pi(parent, target, data),
        }
    }

    /// Copy `n` and everything under it to the result, under `parent`.
    fn copy_tree(&mut self, n: NodeId, parent: NodeId) -> Result<(), Error> {
        let mut stack = vec![(n, parent)];
        while let Some((src, dest)) = stack.pop() {
            self.tick(1)?;
            let Some(node) = self.store.get(src).cloned() else { continue };
            match node.kind {
                Kind::Root => stack.extend(node.children.iter().rev().map(|c| (*c, dest))),
                Kind::Element(q) => {
                    let e = self.store.add_element(dest, q)?;
                    for (p, u) in node.namespaces {
                        self.store.add_namespace(e, p, u);
                    }
                    for a in &node.attributes {
                        if let Some(Kind::Attribute(aq, v)) = self.store.get(*a).map(|x| x.kind.clone()) {
                            self.store.set_attribute(e, aq, v)?;
                        }
                    }
                    stack.extend(node.children.iter().rev().map(|c| (*c, e)));
                }
                Kind::Attribute(q, v) => self.store.set_attribute(dest, q, v)?,
                Kind::Text(t) => {
                    self.output_chars = self.output_chars.saturating_add(t.len());
                    if self.output_chars > self.limits.max_output {
                        return Err(Error::Limit(format!("the result is larger than {} MB", self.limits.max_output / (1024 * 1024))));
                    }
                    self.store.add_text(dest, &t)?;
                }
                Kind::Comment(c) => self.store.add_comment(dest, c)?,
                Kind::Pi { target, data } => self.store.add_pi(dest, target, data)?,
            }
        }
        Ok(())
    }

    /// `xsl:with-param` values, evaluated where the call is.
    fn pass(&mut self, params: &[Binding], ctx: Ctx) -> Result<Vec<(String, Value)>, Error> {
        params.iter().map(|b| Ok((b.name.clone(), self.binding_value(&b.value, ctx)?))).collect()
    }

    /// Apply template rules to `nodes` in `mode` (§5.4), each with its position in the list.
    fn apply(&mut self, nodes: &[NodeId], mode: Option<&str>, passed: Vec<(String, Value)>) -> Result<(), Error> {
        let size = nodes.len();
        for (k, &n) in nodes.iter().enumerate() {
            let ctx = Ctx { node: n, pos: k + 1, size };
            match self.best_rule(n, mode)? {
                Some(t) => self.call(t, passed.clone(), ctx)?,
                None => self.built_in(n, mode, &passed)?,
            }
        }
        Ok(())
    }

    /// The template whose rule matches `n` in `mode` with the highest priority; of equals, the
    /// last in the stylesheet (§5.5).
    fn best_rule(&mut self, n: NodeId, mode: Option<&str>) -> Result<Option<usize>, Error> {
        let sheet = self.sheet;
        let mut best: Option<(f64, usize)> = None;
        for rule in &sheet.rules {
            if rule.mode.as_deref() != mode || best.is_some_and(|(p, _)| rule.priority < p) {
                continue;
            }
            if self.matches(&rule.pattern, n)? {
                best = Some((rule.priority, rule.template));
            }
        }
        Ok(best.map(|(_, t)| t))
    }

    /// The built-in rules (§5.8): elements and the root go on to their children in the same mode,
    /// text and attributes are copied as text, the rest writes nothing.
    fn built_in(&mut self, n: NodeId, mode: Option<&str>, passed: &[(String, Value)]) -> Result<(), Error> {
        let Some(node) = self.store.get(n) else { return Ok(()) };
        match &node.kind {
            Kind::Root | Kind::Element(_) => {
                let children = node.children.clone();
                self.enter()?;
                let r = self.apply(&children, mode, passed.to_vec());
                self.depth -= 1;
                r
            }
            Kind::Text(t) | Kind::Attribute(_, t) => {
                let t = t.clone();
                self.write_text(&t)
            }
            _ => Ok(()),
        }
    }

    fn enter(&mut self) -> Result<(), Error> {
        self.depth += 1;
        if self.depth > self.limits.max_depth {
            return Err(Error::Limit(format!("templates call each other more than {} deep", self.limits.max_depth)));
        }
        Ok(())
    }

    /// Run template `index` at `ctx` with the parameters `passed`.
    fn call(&mut self, index: usize, passed: Vec<(String, Value)>, ctx: Ctx) -> Result<(), Error> {
        self.enter()?;
        let sheet = self.sheet;
        let Some(t) = sheet.templates.get(index) else { return Ok(()) };
        let (base, saved_frame, saved_current) = (self.vars.len(), self.frame, self.current);
        self.frame = base;
        self.current = ctx.node;
        let r = (|| {
            for p in &t.params {
                let v = match passed.iter().find(|(n, _)| *n == p.name) {
                    Some((_, v)) => v.clone(),
                    None => self.binding_value(&p.value, ctx)?,
                };
                self.vars.push((p.name.clone(), v));
            }
            self.body(&t.body, ctx)
        })();
        self.vars.truncate(base);
        self.frame = saved_frame;
        self.current = saved_current;
        self.depth -= 1;
        r
    }

    /// `nodes` in the order the `xsl:sort` keys give (stable), or as they are without keys.
    fn sorted(&mut self, nodes: Vec<NodeId>, sorts: &[Sort]) -> Result<Vec<NodeId>, Error> {
        if sorts.is_empty() {
            return Ok(nodes);
        }
        let size = nodes.len();
        let mut keyed: Vec<(Vec<SortKey>, NodeId)> = Vec::with_capacity(size);
        for (k, &n) in nodes.iter().enumerate() {
            let ctx = Ctx { node: n, pos: k + 1, size };
            let saved = std::mem::replace(&mut self.current, n);
            let mut keys = Vec::new();
            for s in sorts {
                let numeric = s.data_type.as_ref().map(|a| self.avt(a, ctx)).transpose()?.is_some_and(|t| t == "number");
                let descending = s.order.as_ref().map(|a| self.avt(a, ctx)).transpose()?.is_some_and(|o| o == "descending");
                let v = self.eval(&s.select, ctx)?;
                keys.push(if numeric { SortKey::Num(v.number(&self.store), descending) } else { SortKey::Str(v.string(&self.store), descending) });
            }
            self.current = saved;
            keyed.push((keys, n));
        }
        keyed.sort_by(|(a, _), (b, _)| a.iter().zip(b).map(|(x, y)| x.cmp(y)).find(|o| o.is_ne()).unwrap_or(std::cmp::Ordering::Equal));
        Ok(keyed.into_iter().map(|(_, n)| n).collect())
    }

    /// `xsl:number` (§7.7): the value given, or the node's position among the nodes `count`
    /// matches (single or any level).
    fn number(&mut self, spec: &NumberSpec, ctx: Ctx) -> Result<String, Error> {
        let format = self.avt(&spec.format, ctx)?;
        let n = match &spec.value {
            Some(e) => {
                let v = self.eval(e, ctx)?.number(&self.store);
                if v.is_nan() || v < 0.5 {
                    return Ok(crate::xpath::number::to_string(v));
                }
                (v + 0.5).floor().min(1e15) as u64
            }
            None => self.count_position(spec, ctx.node)?,
        };
        Ok(format_count(n, &format))
    }

    fn count_matches(&mut self, spec: &NumberSpec, node: NodeId, of: NodeId) -> Result<bool, Error> {
        match &spec.count {
            Some(p) => self.matches(p, node),
            None => {
                let (a, b) = (self.store.get(node).map(|n| &n.kind), self.store.get(of).map(|n| &n.kind));
                Ok(match (a, b) {
                    (Some(Kind::Element(x)), Some(Kind::Element(y))) | (Some(Kind::Attribute(x, _)), Some(Kind::Attribute(y, _))) => x.same(y),
                    (Some(x), Some(y)) => std::mem::discriminant(x) == std::mem::discriminant(y),
                    _ => false,
                })
            }
        }
    }

    fn count_position(&mut self, spec: &NumberSpec, node: NodeId) -> Result<u64, Error> {
        if spec.level_any {
            let root = self.store.root_of(node);
            let mut count = 0u64;
            for n in self.store.descendants(root) {
                if n > node {
                    break;
                }
                if let Some(from) = &spec.from
                    && self.matches(from, n)?
                {
                    count = 0;
                }
                if self.count_matches(spec, n, node)? {
                    count += 1;
                }
            }
            return Ok(count);
        }
        // Single level: the nearest ancestor-or-self that `count` matches, then its position
        // among its preceding siblings that match too.
        let mut at = Some(node);
        while let Some(a) = at {
            if let Some(from) = &spec.from
                && self.matches(from, a)?
            {
                return Ok(0);
            }
            if self.count_matches(spec, a, node)? {
                let siblings =
                    self.store.get(a).and_then(|x| x.parent).and_then(|p| self.store.get(p)).map(|p| p.children.clone()).unwrap_or_default();
                let mut k = 0u64;
                for s in siblings {
                    if self.count_matches(spec, s, node)? {
                        k += 1;
                    }
                    if s == a {
                        break;
                    }
                }
                return Ok(k);
            }
            at = self.store.get(a).and_then(|x| x.parent);
        }
        Ok(0)
    }
}

#[derive(PartialEq, PartialOrd)]
enum SortKey {
    Num(f64, bool),
    Str(String, bool),
}

impl SortKey {
    fn cmp(&self, other: &SortKey) -> std::cmp::Ordering {
        use std::cmp::Ordering;
        let (o, descending) = match (self, other) {
            // NaN sorts first (§10).
            (SortKey::Num(a, d), SortKey::Num(b, _)) => (
                match (a.is_nan(), b.is_nan()) {
                    (true, true) => Ordering::Equal,
                    (true, false) => Ordering::Less,
                    (false, true) => Ordering::Greater,
                    _ => a.partial_cmp(b).unwrap_or(Ordering::Equal),
                },
                *d,
            ),
            (SortKey::Str(a, d), SortKey::Str(b, _)) => (a.cmp(b), *d),
            _ => (Ordering::Equal, false),
        };
        if descending { o.reverse() } else { o }
    }
}

/// A count written in the `xsl:number` format token: `1`, `01`, `a`, `A`, `i`, `I`.
fn format_count(n: u64, format: &str) -> String {
    let token: String = format.chars().filter(|c| c.is_alphanumeric()).collect();
    let prefix: String = format.chars().take_while(|c| !c.is_alphanumeric()).collect();
    let suffix: String = format.chars().rev().take_while(|c| !c.is_alphanumeric()).collect::<Vec<_>>().into_iter().rev().collect();
    let body = match token.as_str() {
        "a" | "A" if n > 0 => {
            let mut s = String::new();
            let mut k = n;
            while k > 0 {
                k -= 1;
                s.insert(0, char::from(b'a' + (k % 26) as u8));
                k /= 26;
            }
            if token == "A" { s.to_uppercase() } else { s }
        }
        "i" | "I" if (1..4000).contains(&n) => {
            let r = roman(n);
            if token == "i" { r.to_lowercase() } else { r }
        }
        t if t.chars().all(|c| c.is_ascii_digit()) && !t.is_empty() => format!("{n:0width$}", width = t.len()),
        _ => n.to_string(),
    };
    format!("{prefix}{body}{suffix}")
}

fn roman(mut n: u64) -> String {
    const R: [(u64, &str); 13] = [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    let mut s = String::new();
    for (v, r) in R {
        while n >= v {
            s.push_str(r);
            n -= v;
        }
    }
    s
}

/// A name for `xsl:element` or `xsl:attribute`: `prefix:local` resolved in `scope` unless
/// `namespace` gives the URI; an unprefixed element takes the default namespace in scope, an
/// unprefixed attribute none.
fn resolve_name(written: &str, namespace: Option<String>, scope: &NsMap, element: bool) -> Result<QName, Error> {
    let written = written.trim();
    let valid = |s: &str| {
        !s.is_empty()
            && s.chars().next().is_some_and(|c| c.is_alphabetic() || c == '_')
            && s.chars().all(|c| c.is_alphanumeric() || "_-.".contains(c))
    };
    let (prefix, local) = match written.split_once(':') {
        Some((p, l)) => (Some(p), l),
        None => (None, written),
    };
    if !valid(local) || prefix.is_some_and(|p| !valid(p)) {
        return Err(Error::Runtime(format!("{written:?} is not a valid element or attribute name")));
    }
    let uri: Option<Arc<str>> = match (namespace, prefix) {
        (Some(ns), _) => (!ns.is_empty()).then(|| Arc::from(ns.as_str())),
        (None, Some(p)) => Some(scope.uri(p).map(|u| Arc::from(&*u)).ok_or_else(|| Error::Runtime(format!("unknown namespace prefix {p:?}")))?),
        (None, None) if element => scope.default_uri().map(|u| Arc::from(&*u)),
        (None, None) => None,
    };
    Ok(QName { ns: uri.filter(|u| &**u != XSL), local: Arc::from(local), prefix: prefix.map(Arc::from) })
}

/// `{uri}local` as `local` (for messages).
fn short(key: &str) -> &str {
    key.rsplit('}').next().unwrap_or(key)
}
