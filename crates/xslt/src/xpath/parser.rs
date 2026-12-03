//! XPath 1.0 expressions (§3): the grammar from `OrExpr` down to location steps. Names are
//! resolved to namespace URIs here, with the namespace declarations in scope where the expression
//! is written.

use std::sync::Arc;

use super::lexer::{Tok, tokenize};
use crate::Error;
use crate::tree::QName;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Or,
    And,
    Eq,
    Neq,
    Lt,
    Le,
    Gt,
    Ge,
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Union,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    Child,
    Descendant,
    Parent,
    Ancestor,
    FollowingSibling,
    PrecedingSibling,
    Following,
    Preceding,
    Attribute,
    Namespace,
    /// `self::` (named so, as clippy wants no variant ending in the enum's name).
    Own,
    DescendantOrSelf,
    AncestorOrSelf,
}

impl Axis {
    fn from_name(name: &str) -> Option<Axis> {
        Some(match name {
            "child" => Axis::Child,
            "descendant" => Axis::Descendant,
            "parent" => Axis::Parent,
            "ancestor" => Axis::Ancestor,
            "following-sibling" => Axis::FollowingSibling,
            "preceding-sibling" => Axis::PrecedingSibling,
            "following" => Axis::Following,
            "preceding" => Axis::Preceding,
            "attribute" => Axis::Attribute,
            "namespace" => Axis::Namespace,
            "self" => Axis::Own,
            "descendant-or-self" => Axis::DescendantOrSelf,
            "ancestor-or-self" => Axis::AncestorOrSelf,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug)]
pub enum Test {
    /// A name: namespace URI (`None` for no namespace) and local name.
    Name(Option<Arc<str>>, Arc<str>),
    /// `*`.
    Any,
    /// `prefix:*`.
    AnyIn(Arc<str>),
    Node,
    Text,
    Comment,
    Pi(Option<String>),
}

#[derive(Clone, Debug)]
pub struct Step {
    pub axis: Axis,
    pub test: Test,
    pub predicates: Vec<Expr>,
}

#[derive(Clone, Debug)]
pub enum Start {
    /// `/…`: the root of the context node's tree.
    Root,
    /// A relative path: the context node.
    Context,
    /// A filter expression's result.
    Expr(Box<Expr>),
}

#[derive(Clone, Debug)]
pub enum Expr {
    Binary(Op, Box<Expr>, Box<Expr>),
    Neg(Box<Expr>),
    Literal(Arc<str>),
    Number(f64),
    Var(QName),
    Call(QName, Vec<Expr>),
    /// A primary expression with predicates.
    Filter(Box<Expr>, Vec<Expr>),
    Path(Start, Vec<Step>),
}

/// How a prefix in an expression maps to a namespace URI, where it is written.
pub trait Namespaces {
    fn uri(&self, prefix: &str) -> Option<Arc<str>>;
}

/// The deepest nesting of parentheses, predicates and calls an expression may have.
const MAX_DEPTH: usize = 200;

pub fn parse(src: &str, ns: &dyn Namespaces) -> Result<Expr, Error> {
    let toks = tokenize(src)?;
    let mut p = Parser { toks, at: 0, ns, src, depth: 0 };
    let e = p.or_expr()?;
    if p.at < p.toks.len() {
        return Err(p.err("unexpected text after the expression"));
    }
    Ok(e)
}

/// A pattern (XSLT §5.2) is parsed as an expression and checked to be a union of location paths.
pub fn parse_pattern(src: &str, ns: &dyn Namespaces) -> Result<Expr, Error> {
    let e = parse(src, ns)?;
    if !is_pattern(&e) {
        return Err(Error::Expression(src.into(), "not a pattern: only paths with child and attribute steps, id() or key() are allowed".into()));
    }
    Ok(e)
}

fn is_pattern(e: &Expr) -> bool {
    match e {
        Expr::Binary(Op::Union, a, b) => is_pattern(a) && is_pattern(b),
        Expr::Path(start, steps) => {
            let start_ok = match start {
                Start::Root | Start::Context => true,
                Start::Expr(e) => matches!(&**e, Expr::Call(n, _) if n.ns.is_none() && matches!(&*n.local, "id" | "key")),
            };
            start_ok && steps.iter().all(|s| matches!(s.axis, Axis::Child | Axis::Attribute | Axis::DescendantOrSelf))
        }
        Expr::Call(n, _) => n.ns.is_none() && matches!(&*n.local, "id" | "key"),
        _ => false,
    }
}

struct Parser<'a> {
    toks: Vec<Tok>,
    at: usize,
    ns: &'a dyn Namespaces,
    src: &'a str,
    depth: usize,
}

impl Parser<'_> {
    fn err(&self, why: &str) -> Error {
        Error::Expression(self.src.chars().take(200).collect(), why.into())
    }

    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.at)
    }

    fn eat(&mut self, t: &Tok) -> bool {
        if self.peek() == Some(t) {
            self.at += 1;
            true
        } else {
            false
        }
    }

    fn expect(&mut self, t: &Tok, what: &str) -> Result<(), Error> {
        if self.eat(t) { Ok(()) } else { Err(self.err(&format!("{what} expected"))) }
    }

    fn deeper(&mut self) -> Result<(), Error> {
        self.depth += 1;
        if self.depth > MAX_DEPTH { Err(self.err("the expression is nested too deeply")) } else { Ok(()) }
    }

    fn binary(&mut self, ops: &[(Tok, Op)], next: fn(&mut Self) -> Result<Expr, Error>) -> Result<Expr, Error> {
        let mut left = next(self)?;
        'outer: loop {
            for (t, op) in ops {
                if self.eat(t) {
                    let right = next(self)?;
                    left = Expr::Binary(*op, Box::new(left), Box::new(right));
                    continue 'outer;
                }
            }
            return Ok(left);
        }
    }

    fn or_expr(&mut self) -> Result<Expr, Error> {
        self.deeper()?;
        let e = self.binary(&[(Tok::Or, Op::Or)], Self::and_expr);
        self.depth -= 1;
        e
    }

    fn and_expr(&mut self) -> Result<Expr, Error> {
        self.binary(&[(Tok::And, Op::And)], Self::equality)
    }

    fn equality(&mut self) -> Result<Expr, Error> {
        self.binary(&[(Tok::Eq, Op::Eq), (Tok::Neq, Op::Neq)], Self::relational)
    }

    fn relational(&mut self) -> Result<Expr, Error> {
        self.binary(&[(Tok::Le, Op::Le), (Tok::Ge, Op::Ge), (Tok::Lt, Op::Lt), (Tok::Gt, Op::Gt)], Self::additive)
    }

    fn additive(&mut self) -> Result<Expr, Error> {
        self.binary(&[(Tok::Plus, Op::Add), (Tok::Minus, Op::Sub)], Self::multiplicative)
    }

    fn multiplicative(&mut self) -> Result<Expr, Error> {
        self.binary(&[(Tok::Mul, Op::Mul), (Tok::Div, Op::Div), (Tok::Mod, Op::Mod)], Self::unary)
    }

    fn unary(&mut self) -> Result<Expr, Error> {
        if self.eat(&Tok::Minus) {
            self.deeper()?;
            let e = self.unary()?;
            self.depth -= 1;
            return Ok(Expr::Neg(Box::new(e)));
        }
        self.binary(&[(Tok::Pipe, Op::Union)], Self::path_expr)
    }

    fn path_expr(&mut self) -> Result<Expr, Error> {
        let primary = matches!(self.peek(), Some(Tok::Var(_) | Tok::LParen | Tok::Literal(_) | Tok::Number(_)))
            || matches!(self.peek(), Some(Tok::Function(n)) if !matches!(n.as_str(), "node" | "text" | "comment" | "processing-instruction"));
        if !primary {
            return self.location_path();
        }
        let mut e = self.primary()?;
        let mut preds = Vec::new();
        while self.peek() == Some(&Tok::LBracket) {
            preds.push(self.predicate()?);
        }
        if !preds.is_empty() {
            e = Expr::Filter(Box::new(e), preds);
        }
        let mut steps = Vec::new();
        loop {
            if self.eat(&Tok::Slash) {
                steps.push(self.step()?);
            } else if self.eat(&Tok::DoubleSlash) {
                steps.push(descendant_or_self());
                steps.push(self.step()?);
            } else {
                break;
            }
        }
        Ok(if steps.is_empty() { e } else { Expr::Path(Start::Expr(Box::new(e)), steps) })
    }

    fn location_path(&mut self) -> Result<Expr, Error> {
        let mut steps = Vec::new();
        let start = if self.eat(&Tok::Slash) {
            // `/` alone selects the root.
            if !self.starts_step() {
                return Ok(Expr::Path(Start::Root, steps));
            }
            Start::Root
        } else if self.eat(&Tok::DoubleSlash) {
            steps.push(descendant_or_self());
            Start::Root
        } else {
            Start::Context
        };
        steps.push(self.step()?);
        loop {
            if self.eat(&Tok::Slash) {
                steps.push(self.step()?);
            } else if self.eat(&Tok::DoubleSlash) {
                steps.push(descendant_or_self());
                steps.push(self.step()?);
            } else {
                break;
            }
        }
        Ok(Expr::Path(start, steps))
    }

    fn starts_step(&self) -> bool {
        matches!(self.peek(), Some(Tok::Dot | Tok::DoubleDot | Tok::At | Tok::Star | Tok::Name(_) | Tok::Axis(_) | Tok::Function(_)))
    }

    fn step(&mut self) -> Result<Step, Error> {
        if self.eat(&Tok::Dot) {
            return Ok(Step { axis: Axis::Own, test: Test::Node, predicates: Vec::new() });
        }
        if self.eat(&Tok::DoubleDot) {
            return Ok(Step { axis: Axis::Parent, test: Test::Node, predicates: Vec::new() });
        }
        let axis = if self.eat(&Tok::At) {
            Axis::Attribute
        } else if let Some(Tok::Axis(name)) = self.peek().cloned() {
            self.at += 1;
            self.expect(&Tok::DoubleColon, "::")?;
            Axis::from_name(&name).ok_or_else(|| self.err(&format!("unknown axis {name:?}")))?
        } else {
            Axis::Child
        };
        let test = self.node_test()?;
        let mut predicates = Vec::new();
        while self.peek() == Some(&Tok::LBracket) {
            predicates.push(self.predicate()?);
        }
        Ok(Step { axis, test, predicates })
    }

    fn node_test(&mut self) -> Result<Test, Error> {
        let tok = self.peek().cloned();
        self.at += 1;
        match tok {
            Some(Tok::Star) => Ok(Test::Any),
            Some(Tok::Name(name)) => {
                if let Some(prefix) = name.strip_suffix(":*") {
                    let uri = self.ns.uri(prefix).ok_or_else(|| self.err(&format!("unknown namespace prefix {prefix:?}")))?;
                    return Ok(Test::AnyIn(uri));
                }
                let q = self.qname(&name, false)?;
                Ok(Test::Name(q.ns, q.local))
            }
            Some(Tok::Function(kind)) => {
                self.expect(&Tok::LParen, "(")?;
                let test = match kind.as_str() {
                    "node" => Test::Node,
                    "text" => Test::Text,
                    "comment" => Test::Comment,
                    "processing-instruction" => {
                        let target = match self.peek().cloned() {
                            Some(Tok::Literal(l)) => {
                                self.at += 1;
                                Some(l)
                            }
                            _ => None,
                        };
                        Test::Pi(target)
                    }
                    _ => return Err(self.err(&format!("{kind}() is not a node test"))),
                };
                self.expect(&Tok::RParen, ")")?;
                Ok(test)
            }
            _ => Err(self.err("a step expected")),
        }
    }

    fn predicate(&mut self) -> Result<Expr, Error> {
        self.expect(&Tok::LBracket, "[")?;
        let e = self.or_expr()?;
        self.expect(&Tok::RBracket, "]")?;
        Ok(e)
    }

    fn primary(&mut self) -> Result<Expr, Error> {
        let tok = self.peek().cloned();
        self.at += 1;
        match tok {
            Some(Tok::Var(name)) => Ok(Expr::Var(self.qname(&name, false)?)),
            Some(Tok::Literal(s)) => Ok(Expr::Literal(Arc::from(s))),
            Some(Tok::Number(n)) => Ok(Expr::Number(n)),
            Some(Tok::LParen) => {
                let e = self.or_expr()?;
                self.expect(&Tok::RParen, ")")?;
                Ok(e)
            }
            Some(Tok::Function(name)) => {
                let name = self.qname(&name, false)?;
                self.expect(&Tok::LParen, "(")?;
                let mut args = Vec::new();
                if !self.eat(&Tok::RParen) {
                    loop {
                        args.push(self.or_expr()?);
                        if self.eat(&Tok::RParen) {
                            break;
                        }
                        self.expect(&Tok::Comma, ", or )")?;
                    }
                }
                Ok(Expr::Call(name, args))
            }
            _ => Err(self.err("an expression expected")),
        }
    }

    /// `name` resolved: a prefix through the namespace declarations; no prefix, no namespace
    /// (XPath 1.0 does not apply a default namespace to names).
    fn qname(&self, name: &str, _default: bool) -> Result<QName, Error> {
        match name.split_once(':') {
            Some((prefix, local)) => {
                let uri = self.ns.uri(prefix).ok_or_else(|| self.err(&format!("unknown namespace prefix {prefix:?}")))?;
                Ok(QName { ns: Some(uri), local: Arc::from(local), prefix: Some(Arc::from(prefix)) })
            }
            None => Ok(QName::local(name)),
        }
    }
}

fn descendant_or_self() -> Step {
    Step { axis: Axis::DescendantOrSelf, test: Test::Node, predicates: Vec::new() }
}
