//! XPath 1.0 tokens (§3.7), with its rules for telling a multiplication `*` from a name test and
//! an operator name (`and`, `div`) from an element name.

use crate::Error;

#[derive(Clone, Debug, PartialEq)]
pub enum Tok {
    Slash,
    DoubleSlash,
    LParen,
    RParen,
    LBracket,
    RBracket,
    Dot,
    DoubleDot,
    At,
    Comma,
    DoubleColon,
    Pipe,
    Plus,
    Minus,
    Eq,
    Neq,
    Lt,
    Le,
    Gt,
    Ge,
    /// `*` as a name test.
    Star,
    /// `*`, `and`, `or`, `mod`, `div` as operators.
    Mul,
    And,
    Or,
    Mod,
    Div,
    Literal(String),
    Number(f64),
    /// `$name`.
    Var(String),
    /// A name test: `name`, `prefix:name` or `prefix:*`.
    Name(String),
    /// A name followed by `(`: a function or a node type.
    Function(String),
    /// A name followed by `::`.
    Axis(String),
}

/// The most tokens one expression may have.
const MAX_TOKENS: usize = 20_000;

fn name_start(c: char) -> bool {
    c.is_alphabetic() || c == '_'
}

fn name_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '\u{b7}')
}

/// Whether a `*` or a name after `prev` is an operator (§3.7: there is a preceding token and it is
/// not `@`, `::`, `(`, `[`, `,` or an operator).
fn operator_context(prev: Option<&Tok>) -> bool {
    match prev {
        None => false,
        Some(t) => !matches!(
            t,
            Tok::At
                | Tok::DoubleColon
                | Tok::LParen
                | Tok::LBracket
                | Tok::Comma
                | Tok::Slash
                | Tok::DoubleSlash
                | Tok::Pipe
                | Tok::Plus
                | Tok::Minus
                | Tok::Eq
                | Tok::Neq
                | Tok::Lt
                | Tok::Le
                | Tok::Gt
                | Tok::Ge
                | Tok::Mul
                | Tok::And
                | Tok::Or
                | Tok::Mod
                | Tok::Div
                | Tok::Axis(_)
        ),
    }
}

pub fn tokenize(src: &str) -> Result<Vec<Tok>, Error> {
    let chars: Vec<char> = src.chars().collect();
    let mut out: Vec<Tok> = Vec::new();
    let mut i = 0;
    let at = |k: usize| chars.get(k).copied();
    while let Some(c) = at(i) {
        if out.len() > MAX_TOKENS {
            return Err(Error::Expression(src.chars().take(80).collect(), "the expression is too long".into()));
        }
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        let two = |a: char, b: char| c == a && at(i + 1) == Some(b);
        let tok = if two('/', '/') {
            i += 2;
            Tok::DoubleSlash
        } else if two(':', ':') {
            i += 2;
            Tok::DoubleColon
        } else if two('!', '=') {
            i += 2;
            Tok::Neq
        } else if two('<', '=') {
            i += 2;
            Tok::Le
        } else if two('>', '=') {
            i += 2;
            Tok::Ge
        } else if two('.', '.') {
            i += 2;
            Tok::DoubleDot
        } else if c == '.' && at(i + 1).is_some_and(|d| d.is_ascii_digit()) || c.is_ascii_digit() {
            let start = i;
            while at(i).is_some_and(|d| d.is_ascii_digit()) {
                i += 1;
            }
            if at(i) == Some('.') {
                i += 1;
                while at(i).is_some_and(|d| d.is_ascii_digit()) {
                    i += 1;
                }
            }
            let text: String = chars.get(start..i).unwrap_or_default().iter().collect();
            Tok::Number(text.parse::<f64>().unwrap_or(f64::NAN))
        } else if c == '"' || c == '\'' {
            let start = i + 1;
            let end =
                (start..chars.len()).find(|k| at(*k) == Some(c)).ok_or_else(|| Error::Expression(src.into(), "a string is not closed".into()))?;
            i = end + 1;
            Tok::Literal(chars.get(start..end).unwrap_or_default().iter().collect())
        } else if c == '$' {
            i += 1;
            let name = read_qname(&chars, &mut i, false);
            if name.is_empty() {
                return Err(Error::Expression(src.into(), "a variable has no name".into()));
            }
            Tok::Var(name)
        } else if c == '*' {
            i += 1;
            if operator_context(out.last()) { Tok::Mul } else { Tok::Star }
        } else if name_start(c) {
            let name = read_qname(&chars, &mut i, true);
            if operator_context(out.last()) && !name.contains(':') {
                match name.as_str() {
                    "and" => Tok::And,
                    "or" => Tok::Or,
                    "mod" => Tok::Mod,
                    "div" => Tok::Div,
                    _ => return Err(Error::Expression(src.into(), format!("{name:?} where an operator was expected"))),
                }
            } else {
                let mut k = i;
                while at(k).is_some_and(char::is_whitespace) {
                    k += 1;
                }
                if at(k) == Some('(') && !name.ends_with(":*") {
                    Tok::Function(name)
                } else if at(k) == Some(':') && at(k + 1) == Some(':') {
                    Tok::Axis(name)
                } else {
                    Tok::Name(name)
                }
            }
        } else {
            i += 1;
            match c {
                '/' => Tok::Slash,
                '(' => Tok::LParen,
                ')' => Tok::RParen,
                '[' => Tok::LBracket,
                ']' => Tok::RBracket,
                '.' => Tok::Dot,
                '@' => Tok::At,
                ',' => Tok::Comma,
                '|' => Tok::Pipe,
                '+' => Tok::Plus,
                '-' => Tok::Minus,
                '=' => Tok::Eq,
                '<' => Tok::Lt,
                '>' => Tok::Gt,
                _ => return Err(Error::Expression(src.into(), format!("unexpected character {c:?}"))),
            }
        };
        out.push(tok);
    }
    Ok(out)
}

/// An NCName, or `prefix:local`, or (with `star`) `prefix:*`, from `*i`.
fn read_qname(chars: &[char], i: &mut usize, star: bool) -> String {
    let mut name = String::new();
    if !chars.get(*i).copied().is_some_and(name_start) {
        return name;
    }
    while let Some(c) = chars.get(*i).copied().filter(|c| name_char(*c)) {
        name.push(c);
        *i += 1;
    }
    // A prefix: one colon (not `::`) followed by a name or `*`.
    if chars.get(*i) == Some(&':') && chars.get(*i + 1) != Some(&':') {
        match chars.get(*i + 1).copied() {
            Some('*') if star => {
                name.push_str(":*");
                *i += 2;
            }
            Some(c) if name_start(c) => {
                name.push(':');
                *i += 1;
                while let Some(c) = chars.get(*i).copied().filter(|c| name_char(*c)) {
                    name.push(c);
                    *i += 1;
                }
            }
            _ => {}
        }
    }
    name
}
