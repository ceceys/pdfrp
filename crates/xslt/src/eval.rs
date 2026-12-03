//! XPath evaluation over the node store (§2–4), the XSLT functions (§12), and template pattern
//! matching (§5.2). `document()` is refused: a stylesheet reads nothing but its source.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use crate::Error;
use crate::compile::name_key;
use crate::exec::{Ctx, Run};
use crate::tree::{Kind, NodeId};
use crate::xpath::number::{self, DecimalFormat};
use crate::xpath::parser::{Axis, Expr, Op, Start, Step, Test};
use crate::xpath::{Value, normalize};

/// Namespaces whose `node-set()` turns a result tree fragment into a node-set (Microsoft's,
/// EXSLT's and Xalan's); every other extension function is unknown.
const NODE_SET_NAMESPACES: [&str; 3] = ["urn:schemas-microsoft-com:xslt", "http://exslt.org/common", "http://xml.apache.org/xalan"];

/// XPath 1.0 `round`: half up towards positive infinity; NaN and infinities stay.
fn xround(x: f64) -> f64 {
    if x.is_nan() || x.is_infinite() { x } else { (x + 0.5).floor() }
}

impl Run<'_> {
    pub(crate) fn eval(&mut self, e: &Expr, ctx: Ctx) -> Result<Value, Error> {
        self.tick(1)?;
        match e {
            Expr::Literal(s) => Ok(Value::Str(s.to_string())),
            Expr::Number(n) => Ok(Value::Num(*n)),
            Expr::Var(name) => self.variable(&name_key(name)),
            Expr::Neg(inner) => {
                let v = self.eval(inner, ctx)?;
                Ok(Value::Num(-v.number(&self.store)))
            }
            Expr::Binary(op, a, b) => self.binary(*op, a, b, ctx),
            Expr::Call(name, args) => self.call_function(name, args, ctx),
            Expr::Filter(primary, preds) => {
                let nodes = self.node_set(primary, ctx)?;
                let mut kept = nodes;
                for p in preds {
                    kept = self.filter(kept, p)?;
                }
                Ok(Value::Nodes(kept))
            }
            Expr::Path(start, steps) => {
                let mut nodes = match start {
                    Start::Root => vec![self.store.root_of(ctx.node)],
                    Start::Context => vec![ctx.node],
                    Start::Expr(e) => self.node_set(e, ctx)?,
                };
                for step in steps {
                    nodes = self.step(&nodes, step)?;
                }
                Ok(Value::Nodes(nodes))
            }
        }
    }

    /// `e` evaluated, which must be a node-set.
    pub(crate) fn node_set(&mut self, e: &Expr, ctx: Ctx) -> Result<Vec<NodeId>, Error> {
        match self.eval(e, ctx)? {
            Value::Nodes(n) => Ok(n),
            _ => Err(Error::Runtime("an expression that should select nodes gives a string, number or boolean".into())),
        }
    }

    fn binary(&mut self, op: Op, a: &Expr, b: &Expr, ctx: Ctx) -> Result<Value, Error> {
        match op {
            Op::Or => Ok(Value::Bool(self.eval(a, ctx)?.boolean() || self.eval(b, ctx)?.boolean())),
            Op::And => Ok(Value::Bool(self.eval(a, ctx)?.boolean() && self.eval(b, ctx)?.boolean())),
            Op::Union => {
                let mut x = self.node_set(a, ctx)?;
                x.extend(self.node_set(b, ctx)?);
                normalize(&mut x);
                Ok(Value::Nodes(x))
            }
            Op::Eq | Op::Neq | Op::Lt | Op::Le | Op::Gt | Op::Ge => {
                let (x, y) = (self.eval(a, ctx)?, self.eval(b, ctx)?);
                Ok(Value::Bool(self.compare(op, &x, &y)))
            }
            Op::Add | Op::Sub | Op::Mul | Op::Div | Op::Mod => {
                let x = self.eval(a, ctx)?.number(&self.store);
                let y = self.eval(b, ctx)?.number(&self.store);
                Ok(Value::Num(match op {
                    Op::Add => x + y,
                    Op::Sub => x - y,
                    Op::Mul => x * y,
                    Op::Div => x / y,
                    _ => x % y,
                }))
            }
        }
    }

    /// Comparisons (§3.4): a node-set compares through its nodes' string-values.
    fn compare(&self, op: Op, x: &Value, y: &Value) -> bool {
        match (x, y) {
            (Value::Nodes(a), Value::Nodes(b)) => {
                let ys: Vec<Value> = b.iter().map(|id| Value::Str(self.store.string_value(*id))).collect();
                a.iter().any(|id| {
                    let xv = Value::Str(self.store.string_value(*id));
                    ys.iter().any(|yv| atomic(op, &xv, yv, self))
                })
            }
            (Value::Nodes(a), other) => self.compare_set(op, a, other, false),
            (other, Value::Nodes(b)) => self.compare_set(op, b, other, true),
            _ => atomic(op, x, y, self),
        }
    }

    /// A node-set against a single value; `flipped` when the node-set is on the right.
    fn compare_set(&self, op: Op, nodes: &[NodeId], other: &Value, flipped: bool) -> bool {
        let ordered = |a: &Value, b: &Value| if flipped { atomic(op, b, a, self) } else { atomic(op, a, b, self) };
        if matches!(other, Value::Bool(_)) {
            return ordered(&Value::Bool(!nodes.is_empty()), other);
        }
        nodes.iter().any(|id| {
            let s = self.store.string_value(*id);
            let v = if matches!(other, Value::Num(_)) { Value::Num(number::parse(&s)) } else { Value::Str(s) };
            ordered(&v, other)
        })
    }

    fn filter(&mut self, nodes: Vec<NodeId>, pred: &Expr) -> Result<Vec<NodeId>, Error> {
        let size = nodes.len();
        let mut kept = Vec::with_capacity(size);
        for (i, n) in nodes.into_iter().enumerate() {
            let ctx = Ctx { node: n, pos: i + 1, size };
            let v = self.eval(pred, ctx)?;
            let keep = match v {
                Value::Num(k) => k == (i + 1) as f64,
                other => other.boolean(),
            };
            if keep {
                kept.push(n);
            }
        }
        Ok(kept)
    }

    /// One location step from every node of `from` (§2.1).
    pub(crate) fn step(&mut self, from: &[NodeId], step: &Step) -> Result<Vec<NodeId>, Error> {
        let mut out = Vec::new();
        for &n in from {
            let mut found: Vec<NodeId> = self.axis(n, step.axis)?.into_iter().filter(|c| self.test(*c, &step.test, step.axis)).collect();
            self.tick(found.len() as u64)?;
            for p in &step.predicates {
                found = self.filter(found, p)?;
            }
            out.extend(found);
        }
        normalize(&mut out);
        Ok(out)
    }

    /// The nodes on `axis` from `n`, in the axis' own order (reverse axes backwards).
    fn axis(&self, n: NodeId, axis: Axis) -> Result<Vec<NodeId>, Error> {
        let s = &self.store;
        let Some(node) = s.get(n) else { return Ok(Vec::new()) };
        let is_attr = matches!(node.kind, Kind::Attribute(..));
        Ok(match axis {
            Axis::Child => node.children.clone(),
            Axis::Attribute => node.attributes.clone(),
            Axis::Own => vec![n],
            Axis::Parent => node.parent.into_iter().collect(),
            Axis::Ancestor | Axis::AncestorOrSelf => {
                let mut out = if axis == Axis::AncestorOrSelf { vec![n] } else { Vec::new() };
                let mut at = node.parent;
                while let Some(p) = at {
                    out.push(p);
                    at = s.get(p).and_then(|x| x.parent);
                }
                out
            }
            Axis::Descendant | Axis::DescendantOrSelf => {
                let mut out = if axis == Axis::DescendantOrSelf { vec![n] } else { Vec::new() };
                let mut stack: Vec<NodeId> = node.children.iter().rev().copied().collect();
                while let Some(c) = stack.pop() {
                    out.push(c);
                    if let Some(cn) = s.get(c) {
                        stack.extend(cn.children.iter().rev().copied());
                    }
                }
                out
            }
            Axis::FollowingSibling | Axis::PrecedingSibling => {
                if is_attr {
                    return Ok(Vec::new());
                }
                let siblings = node.parent.and_then(|p| s.get(p)).map(|p| p.children.clone()).unwrap_or_default();
                let at = siblings.iter().position(|x| *x == n).unwrap_or(0);
                if axis == Axis::FollowingSibling {
                    siblings.get(at + 1..).unwrap_or_default().to_vec()
                } else {
                    siblings.get(..at).unwrap_or_default().iter().rev().copied().collect()
                }
            }
            Axis::Following | Axis::Preceding => {
                let root = s.root_of(n);
                let all = s.descendants(root);
                let plain = |id: &NodeId| s.get(*id).is_some_and(|x| !matches!(x.kind, Kind::Attribute(..)));
                if axis == Axis::Following {
                    // After `n` in document order and not inside it.
                    let inside: HashSet<NodeId> = self.axis(n, Axis::Descendant)?.into_iter().collect();
                    all.into_iter().filter(|id| *id > n && plain(id) && !inside.contains(id)).collect()
                } else {
                    let ancestors: HashSet<NodeId> = self.axis(n, Axis::AncestorOrSelf)?.into_iter().collect();
                    all.into_iter().rev().filter(|id| *id < n && plain(id) && !ancestors.contains(id)).collect()
                }
            }
            Axis::Namespace => return Err(Error::Runtime("the namespace axis is not supported".into())),
        })
    }

    fn test(&self, n: NodeId, test: &Test, axis: Axis) -> bool {
        let Some(node) = self.store.get(n) else { return false };
        let principal = |k: &Kind| if axis == Axis::Attribute { matches!(k, Kind::Attribute(..)) } else { matches!(k, Kind::Element(_)) };
        match test {
            Test::Node => true,
            Test::Text => matches!(node.kind, Kind::Text(_)),
            Test::Comment => matches!(node.kind, Kind::Comment(_)),
            Test::Pi(target) => matches!(&node.kind, Kind::Pi { target: t, .. } if target.as_ref().is_none_or(|x| x == t)),
            Test::Any => principal(&node.kind),
            Test::AnyIn(ns) => principal(&node.kind) && node.name().is_some_and(|q| q.ns.as_deref() == Some(&**ns)),
            Test::Name(ns, local) => principal(&node.kind) && node.name().is_some_and(|q| *q.local == **local && q.ns.as_deref() == ns.as_deref()),
        }
    }

    /// Whether `node` matches the pattern `p` (§5.2).
    pub(crate) fn matches(&mut self, p: &Expr, node: NodeId) -> Result<bool, Error> {
        match p {
            Expr::Binary(Op::Union, a, b) => Ok(self.matches(a, node)? || self.matches(b, node)?),
            Expr::Path(start, steps) => self.match_steps(start, steps, node),
            Expr::Call(..) => {
                let ctx = Ctx { node: self.store.root_of(node), pos: 1, size: 1 };
                Ok(self.node_set(p, ctx)?.contains(&node))
            }
            _ => Ok(false),
        }
    }

    fn match_steps(&mut self, start: &Start, steps: &[Step], node: NodeId) -> Result<bool, Error> {
        self.tick(1)?;
        let Some((last, rest)) = steps.split_last() else {
            return Ok(match start {
                Start::Root => self.store.get(node).is_some_and(|n| matches!(n.kind, Kind::Root)),
                Start::Context => true,
                Start::Expr(e) => {
                    let ctx = Ctx { node: self.store.root_of(node), pos: 1, size: 1 };
                    self.node_set(e, ctx)?.contains(&node)
                }
            });
        };
        let Some(parent) = self.store.get(node).and_then(|n| n.parent) else { return Ok(false) };
        let step_ok = if last.predicates.is_empty() {
            let kind_ok = match last.axis {
                Axis::Attribute => self.store.get(node).is_some_and(|n| matches!(n.kind, Kind::Attribute(..))),
                _ => self.store.get(node).is_some_and(|n| !matches!(n.kind, Kind::Attribute(..) | Kind::Root)),
            };
            kind_ok && self.test(node, &last.test, last.axis)
        } else {
            self.step(&[parent], last)?.contains(&node)
        };
        if !step_ok {
            return Ok(false);
        }
        // `//` before this step: any ancestor may match what comes before it.
        if let Some((sep, before)) = rest.split_last()
            && sep.axis == Axis::DescendantOrSelf
            && matches!(sep.test, Test::Node)
            && sep.predicates.is_empty()
        {
            let mut at = Some(parent);
            while let Some(a) = at {
                if self.match_steps(start, before, a)? {
                    return Ok(true);
                }
                at = self.store.get(a).and_then(|n| n.parent);
            }
            return Ok(false);
        }
        if rest.is_empty() && matches!(start, Start::Context) {
            return Ok(true);
        }
        self.match_steps(start, rest, parent)
    }

    fn call_function(&mut self, name: &crate::tree::QName, args: &[Expr], ctx: Ctx) -> Result<Value, Error> {
        if let Some(ns) = name.ns.as_deref() {
            if NODE_SET_NAMESPACES.contains(&ns) && &*name.local == "node-set" {
                let arg = args.first().ok_or_else(|| Error::Runtime("node-set() needs an argument".into()))?;
                return self.eval(arg, ctx);
            }
            return Err(Error::Runtime(format!("the extension function {}() is not available (extensions are never run)", name.written())));
        }
        self.core_function(&name.local, args, ctx)
    }

    fn args(&mut self, args: &[Expr], ctx: Ctx) -> Result<Vec<Value>, Error> {
        args.iter().map(|a| self.eval(a, ctx)).collect()
    }

    fn string_arg(&mut self, args: &[Expr], i: usize, ctx: Ctx) -> Result<String, Error> {
        match args.get(i) {
            Some(a) => Ok(self.eval(a, ctx)?.string(&self.store)),
            None => Ok(self.store.string_value(ctx.node)),
        }
    }

    fn number_arg(&mut self, args: &[Expr], i: usize, ctx: Ctx) -> Result<f64, Error> {
        match args.get(i) {
            Some(a) => Ok(self.eval(a, ctx)?.number(&self.store)),
            None => Ok(number::parse(&self.store.string_value(ctx.node))),
        }
    }

    /// The node an optional node-set argument names: its first node, or the context node.
    fn node_arg(&mut self, args: &[Expr], ctx: Ctx) -> Result<Option<NodeId>, Error> {
        match args.first() {
            Some(a) => Ok(self.node_set(a, ctx)?.first().copied()),
            None => Ok(Some(ctx.node)),
        }
    }

    fn core_function(&mut self, f: &str, args: &[Expr], ctx: Ctx) -> Result<Value, Error> {
        let arity = |min: usize, max: usize| -> Result<(), Error> {
            if args.len() < min || args.len() > max {
                Err(Error::Runtime(format!("{f}() takes {min} to {max} arguments, not {}", args.len())))
            } else {
                Ok(())
            }
        };
        Ok(match f {
            "last" => Value::Num(ctx.size as f64),
            "position" => Value::Num(ctx.pos as f64),
            "count" => {
                arity(1, 1)?;
                let arg = args.first().ok_or_else(|| Error::Runtime("count() needs an argument".into()))?;
                Value::Num(self.node_set(arg, ctx)?.len() as f64)
            }
            "string" => Value::Str(self.string_arg(args, 0, ctx)?),
            "number" => Value::Num(self.number_arg(args, 0, ctx)?),
            "boolean" => {
                arity(1, 1)?;
                Value::Bool(self.args(args, ctx)?.first().is_some_and(Value::boolean))
            }
            "not" => {
                arity(1, 1)?;
                Value::Bool(!self.args(args, ctx)?.first().is_some_and(Value::boolean))
            }
            "true" => Value::Bool(true),
            "false" => Value::Bool(false),
            "concat" => {
                let mut s = String::new();
                for v in self.args(args, ctx)? {
                    s.push_str(&v.string(&self.store));
                }
                Value::Str(s)
            }
            "sum" => {
                arity(1, 1)?;
                let arg = args.first().ok_or_else(|| Error::Runtime("sum() needs an argument".into()))?;
                let nodes = self.node_set(arg, ctx)?;
                Value::Num(nodes.iter().map(|n| number::parse(&self.store.string_value(*n))).sum())
            }
            "floor" => Value::Num(self.number_arg(args, 0, ctx)?.floor()),
            "ceiling" => Value::Num(self.number_arg(args, 0, ctx)?.ceil()),
            "round" => Value::Num(xround(self.number_arg(args, 0, ctx)?)),
            "local-name" | "name" | "namespace-uri" => {
                arity(0, 1)?;
                let node = self.node_arg(args, ctx)?;
                let q = node.and_then(|n| self.store.get(n)).and_then(|n| n.name().cloned());
                Value::Str(match (f, q) {
                    (_, None) => String::new(),
                    ("local-name", Some(q)) => q.local.to_string(),
                    ("name", Some(q)) => q.written(),
                    (_, Some(q)) => q.ns.as_deref().unwrap_or("").to_string(),
                })
            }
            _ => self.string_function(f, args, ctx)?,
        })
    }

    fn string_function(&mut self, f: &str, args: &[Expr], ctx: Ctx) -> Result<Value, Error> {
        Ok(match f {
            "string-length" => Value::Num(self.string_arg(args, 0, ctx)?.chars().count() as f64),
            "normalize-space" => {
                Value::Str(self.string_arg(args, 0, ctx)?.split(crate::xml_space).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" "))
            }
            "contains" | "starts-with" | "substring-before" | "substring-after" => {
                let (a, b) = (self.string_arg(args, 0, ctx)?, self.string_arg(args, 1, ctx)?);
                match f {
                    "contains" => Value::Bool(a.contains(&b)),
                    "starts-with" => Value::Bool(a.starts_with(&b)),
                    "substring-before" => Value::Str(a.split_once(&b).map(|(x, _)| x.to_string()).unwrap_or_default()),
                    _ => Value::Str(a.split_once(&b).map(|(_, y)| y.to_string()).unwrap_or_default()),
                }
            }
            "substring" => {
                let s = self.string_arg(args, 0, ctx)?;
                let start = xround(self.number_arg(args, 1, ctx)?);
                let end = match args.get(2) {
                    Some(_) => start + xround(self.number_arg(args, 2, ctx)?),
                    None => f64::INFINITY,
                };
                Value::Str(s.chars().enumerate().filter(|(i, _)| ((i + 1) as f64) >= start && ((i + 1) as f64) < end).map(|(_, c)| c).collect())
            }
            "translate" => {
                let s = self.string_arg(args, 0, ctx)?;
                let from: Vec<char> = self.string_arg(args, 1, ctx)?.chars().collect();
                let to: Vec<char> = self.string_arg(args, 2, ctx)?.chars().collect();
                Value::Str(
                    s.chars()
                        .filter_map(|c| match from.iter().position(|x| *x == c) {
                            Some(i) => to.get(i).copied(),
                            None => Some(c),
                        })
                        .collect(),
                )
            }
            "lang" => {
                let want = self.string_arg(args, 0, ctx)?.to_ascii_lowercase();
                let lang = self.lang_of(ctx.node).to_ascii_lowercase();
                Value::Bool(lang == want || lang.starts_with(&format!("{want}-")))
            }
            _ => self.xslt_function(f, args, ctx)?,
        })
    }

    fn lang_of(&self, mut n: NodeId) -> String {
        loop {
            let Some(node) = self.store.get(n) else { return String::new() };
            for a in &node.attributes {
                if let Some(Kind::Attribute(q, v)) = self.store.get(*a).map(|x| &x.kind)
                    && q.is(Some("http://www.w3.org/XML/1998/namespace"), "lang")
                {
                    return v.clone();
                }
            }
            match node.parent {
                Some(p) => n = p,
                None => return String::new(),
            }
        }
    }

    fn xslt_function(&mut self, f: &str, args: &[Expr], ctx: Ctx) -> Result<Value, Error> {
        Ok(match f {
            "current" => Value::Nodes(vec![self.current]),
            "generate-id" => Value::Str(self.node_arg(args, ctx)?.map(|n| format!("id{n}")).unwrap_or_default()),
            "key" => {
                let name_value = self.string_arg(args, 0, ctx)?;
                let key = self.key_name(&name_value);
                let wanted: Vec<String> = match args.get(1).map(|a| self.eval(a, ctx)).transpose()? {
                    Some(Value::Nodes(n)) => n.iter().map(|id| self.store.string_value(*id)).collect(),
                    Some(other) => vec![other.string(&self.store)],
                    None => return Err(Error::Runtime("key() needs two arguments".into())),
                };
                let root = self.store.root_of(ctx.node);
                let index = self.key_index(&key, root)?;
                let mut out: Vec<NodeId> = wanted.iter().filter_map(|w| index.get(w)).flatten().copied().collect();
                normalize(&mut out);
                Value::Nodes(out)
            }
            "format-number" => {
                let n = self.number_arg(args, 0, ctx)?;
                let pattern = self.string_arg(args, 1, ctx)?;
                let format_name = match args.get(2) {
                    Some(_) => {
                        let v = self.string_arg(args, 2, ctx)?;
                        self.key_name(&v)
                    }
                    None => String::new(),
                };
                let fmt = match self.sheet.decimal_formats.get(&format_name) {
                    Some(f) => f.clone(),
                    None if format_name.is_empty() => DecimalFormat::default(),
                    None => return Err(Error::Runtime(format!("format-number(): no xsl:decimal-format named {format_name:?}"))),
                };
                Value::Str(number::format(n, &pattern, &fmt).map_err(Error::Runtime)?)
            }
            "document" => {
                return Err(Error::Runtime("document() is not available: a stylesheet reads nothing but the document it transforms".into()));
            }
            "system-property" => Value::Str(
                match self.string_arg(args, 0, ctx)?.rsplit(':').next().unwrap_or("") {
                    "version" => "1.0",
                    "vendor" => "Pdfrp",
                    _ => "",
                }
                .to_string(),
            ),
            "function-available" => {
                let name = self.string_arg(args, 0, ctx)?;
                Value::Bool(function_available(&name))
            }
            "element-available" => {
                let name = self.string_arg(args, 0, ctx)?;
                Value::Bool(name.strip_prefix("xsl:").is_some_and(|n| ELEMENTS.contains(&n)))
            }
            // XPath 2.0's exists() and empty() on a node-set: GİB's general.xslt (labelled 2.0) calls
            // exists() for export invoices.
            "exists" | "empty" => {
                let arg = args.first().ok_or_else(|| Error::Runtime(format!("{f}() needs an argument")))?;
                let any = !self.node_set(arg, ctx)?.is_empty();
                Value::Bool(if f == "exists" { any } else { !any })
            }
            "unparsed-entity-uri" | "id" => {
                // No DTD is read, so there are no unparsed entities and no ID attributes.
                if f == "id" { Value::Nodes(Vec::new()) } else { Value::Str(String::new()) }
            }
            other => return Err(Error::Runtime(format!("unknown function {other}()"))),
        })
    }

    /// A QName given as a string (to `key()` or `format-number()`), as a name key. A prefix is
    /// looked up in the stylesheet's root declarations.
    fn key_name(&self, value: &str) -> String {
        match value.split_once(':') {
            Some((prefix, local)) => {
                let uri = self.prefixes.iter().find(|(p, _)| p == prefix).map(|(_, u)| u.as_str()).unwrap_or("");
                format!("{{{uri}}}{local}")
            }
            None => format!("{{}}{value}"),
        }
    }

    /// The index of key `key` over the tree under `root`: value → nodes. Built once per tree.
    fn key_index(&mut self, key: &str, root: NodeId) -> Result<Rc<HashMap<String, Vec<NodeId>>>, Error> {
        if let Some(index) = self.keys.get(&(key.to_string(), root)) {
            return Ok(Rc::clone(index));
        }
        let sheet = self.sheet;
        let defs: Vec<_> = sheet.keys.iter().filter(|k| k.name == key).collect();
        if defs.is_empty() {
            return Err(Error::Runtime(format!("key(): no xsl:key named {key:?}")));
        }
        let mut index: HashMap<String, Vec<NodeId>> = HashMap::new();
        for node in self.store.descendants(root) {
            for def in &defs {
                if !self.matches(&def.pattern, node)? {
                    continue;
                }
                let ctx = Ctx { node, pos: 1, size: 1 };
                let values = match self.eval(&def.use_expr, ctx)? {
                    Value::Nodes(n) => n.iter().map(|id| self.store.string_value(*id)).collect(),
                    other => vec![other.string(&self.store)],
                };
                for v in values {
                    index.entry(v).or_default().push(node);
                }
            }
        }
        let index = Rc::new(index);
        self.keys.insert((key.to_string(), root), Rc::clone(&index));
        Ok(index)
    }
}

/// The XSLT 1.0 instructions this processor runs (for `element-available`).
const ELEMENTS: [&str; 22] = [
    "apply-templates",
    "attribute",
    "call-template",
    "choose",
    "comment",
    "copy",
    "copy-of",
    "element",
    "fallback",
    "for-each",
    "if",
    "message",
    "number",
    "otherwise",
    "param",
    "processing-instruction",
    "sort",
    "text",
    "value-of",
    "variable",
    "when",
    "with-param",
];

fn function_available(name: &str) -> bool {
    const CORE: [&str; 38] = [
        "exists",
        "empty",
        "last",
        "position",
        "count",
        "string",
        "number",
        "boolean",
        "not",
        "true",
        "false",
        "concat",
        "sum",
        "floor",
        "ceiling",
        "round",
        "local-name",
        "name",
        "namespace-uri",
        "string-length",
        "normalize-space",
        "contains",
        "starts-with",
        "substring-before",
        "substring-after",
        "substring",
        "translate",
        "lang",
        "current",
        "generate-id",
        "key",
        "format-number",
        "system-property",
        "function-available",
        "element-available",
        "unparsed-entity-uri",
        "id",
        "node-set",
    ];
    // Unprefixed: a core or XSLT function. Prefixed: only the extensions' node-set().
    match name.split_once(':') {
        None => CORE.contains(&name) && name != "node-set",
        Some((_, local)) => local == "node-set",
    }
}

/// A comparison of two values none of which is a node-set (§3.4).
fn atomic(op: Op, x: &Value, y: &Value, run: &Run<'_>) -> bool {
    let s = &run.store;
    match op {
        Op::Eq | Op::Neq => {
            let equal = if matches!(x, Value::Bool(_)) || matches!(y, Value::Bool(_)) {
                x.boolean() == y.boolean()
            } else if matches!(x, Value::Num(_)) || matches!(y, Value::Num(_)) {
                x.number(s) == y.number(s)
            } else {
                x.string(s) == y.string(s)
            };
            if op == Op::Eq { equal } else { !equal }
        }
        _ => {
            let (a, b) = (x.number(s), y.number(s));
            match op {
                Op::Lt => a < b,
                Op::Le => a <= b,
                Op::Gt => a > b,
                _ => a >= b,
            }
        }
    }
}
