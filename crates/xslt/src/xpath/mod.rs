//! XPath 1.0: values and their conversions (§4.2–4.4), the parser, and the number formats.

pub mod lexer;
pub mod number;
pub mod parser;

use crate::tree::{NodeId, Store};

/// An XPath value. A node-set is kept sorted in document order without repeats.
#[derive(Clone, Debug)]
pub enum Value {
    Nodes(Vec<NodeId>),
    Str(String),
    Num(f64),
    Bool(bool),
}

impl Value {
    pub fn string(&self, store: &Store) -> String {
        match self {
            Value::Nodes(n) => n.first().map(|id| store.string_value(*id)).unwrap_or_default(),
            Value::Str(s) => s.clone(),
            Value::Num(n) => number::to_string(*n),
            Value::Bool(b) => if *b { "true" } else { "false" }.to_string(),
        }
    }

    pub fn number(&self, store: &Store) -> f64 {
        match self {
            Value::Num(n) => *n,
            Value::Bool(b) => f64::from(u8::from(*b)),
            _ => number::parse(&self.string(store)),
        }
    }

    pub fn boolean(&self) -> bool {
        match self {
            Value::Nodes(n) => !n.is_empty(),
            Value::Str(s) => !s.is_empty(),
            Value::Num(n) => *n != 0.0 && !n.is_nan(),
            Value::Bool(b) => *b,
        }
    }
}

/// Sort node ids into document order and drop repeats.
pub fn normalize(nodes: &mut Vec<NodeId>) {
    nodes.sort_unstable();
    nodes.dedup();
}
