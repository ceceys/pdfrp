//! Numbers: XPath's string conversions (§4.2, §4.4) and XSLT's `format-number` (§12.3) with
//! `xsl:decimal-format`, read as JDK 1.1 `DecimalFormat` patterns.

/// A number as XPath writes it: no exponent, no trailing `.0`, `NaN`, `Infinity`.
pub fn to_string(n: f64) -> String {
    if n.is_nan() {
        "NaN".into()
    } else if n.is_infinite() {
        if n > 0.0 { "Infinity" } else { "-Infinity" }.into()
    } else if n == 0.0 {
        "0".into()
    } else if n.fract() == 0.0 && n.abs() < 1e21 {
        // Rust writes integral floats without an exponent; `{n}` would add no `.0` either, but
        // this keeps the integer form exact.
        format!("{n:.0}")
    } else {
        format!("{n}")
    }
}

/// XPath `number()` of a string: optional whitespace, an optional minus, digits with an
/// optional decimal point. Anything else is NaN.
pub fn parse(s: &str) -> f64 {
    let t = s.trim_matches(|c: char| matches!(c, ' ' | '\t' | '\r' | '\n'));
    let body = t.strip_prefix('-').unwrap_or(t);
    let digits_ok =
        !body.is_empty() && body != "." && body.chars().all(|c| c.is_ascii_digit() || c == '.') && body.chars().filter(|c| *c == '.').count() <= 1;
    if digits_ok { t.parse::<f64>().unwrap_or(f64::NAN) } else { f64::NAN }
}

/// The symbols of an `xsl:decimal-format`.
#[derive(Clone, Debug)]
pub struct DecimalFormat {
    pub decimal: char,
    pub grouping: char,
    pub minus: char,
    pub percent: char,
    pub per_mille: char,
    pub zero: char,
    pub digit: char,
    pub pattern_separator: char,
    pub infinity: String,
    pub nan: String,
}

impl Default for DecimalFormat {
    fn default() -> Self {
        DecimalFormat {
            decimal: '.',
            grouping: ',',
            minus: '-',
            percent: '%',
            per_mille: '\u{2030}',
            zero: '0',
            digit: '#',
            pattern_separator: ';',
            infinity: "Infinity".into(),
            nan: "NaN".into(),
        }
    }
}

/// One sub-pattern: prefix, the number part's shape, suffix.
#[derive(Debug, Default)]
struct Shape {
    prefix: String,
    suffix: String,
    min_int: usize,
    min_frac: usize,
    max_frac: usize,
    grouping: Option<usize>,
    multiplier: f64,
}

fn shape(pattern: &str, f: &DecimalFormat) -> Result<Shape, String> {
    let is_num = |c: char| c == f.digit || c == f.zero || c == f.decimal || c == f.grouping;
    let chars: Vec<char> = pattern.chars().collect();
    let start = chars.iter().position(|c| is_num(*c)).ok_or_else(|| format!("the format pattern {pattern:?} has no digits"))?;
    let end = chars.iter().rposition(|c| is_num(*c)).map_or(start, |e| e + 1);
    let mut s = Shape { multiplier: 1.0, ..Shape::default() };
    s.prefix = chars.get(..start).unwrap_or_default().iter().collect();
    s.suffix = chars.get(end..).unwrap_or_default().iter().collect();
    for c in s.prefix.chars().chain(s.suffix.chars()) {
        if c == f.percent {
            s.multiplier = 100.0;
        } else if c == f.per_mille {
            s.multiplier = 1000.0;
        }
    }
    let body = chars.get(start..end).unwrap_or_default();
    let point = body.iter().position(|c| *c == f.decimal);
    let (int_part, frac_part) = match point {
        Some(p) => (body.get(..p).unwrap_or_default(), body.get(p + 1..).unwrap_or_default()),
        None => (body, &[][..]),
    };
    s.min_int = int_part.iter().filter(|c| **c == f.zero).count();
    if let Some(g) = int_part.iter().rposition(|c| *c == f.grouping) {
        let size = int_part.len() - g - 1;
        if size > 0 {
            s.grouping = Some(size);
        }
    }
    s.min_frac = frac_part.iter().filter(|c| **c == f.zero).count();
    s.max_frac = frac_part.iter().filter(|c| **c == f.zero || **c == f.digit).count();
    Ok(s)
}

/// `format-number(n, pattern)` with the decimal format `f`. Rounds half away from zero.
pub fn format(n: f64, pattern: &str, f: &DecimalFormat) -> Result<String, String> {
    if n.is_nan() {
        return Ok(f.nan.clone());
    }
    let (positive, negative) = match pattern.split_once(f.pattern_separator) {
        Some((p, q)) => (p, Some(q)),
        None => (pattern, None),
    };
    let pos = shape(positive, f)?;
    let neg = match negative {
        Some(q) => shape(q, f)?,
        None => Shape { prefix: format!("{}{}", f.minus, pos.prefix), suffix: pos.suffix.clone(), ..shape(positive, f)? },
    };
    let s = if n < 0.0 { &neg } else { &pos };
    let value = (n.abs() * s.multiplier).min(f64::MAX);
    if value.is_infinite() {
        return Ok(format!("{}{}{}", s.prefix, f.infinity, s.suffix));
    }
    let max_frac = s.max_frac.min(20);
    let scaled = format!("{:.*}", max_frac, round_half_up(value, max_frac));
    let (int_digits, frac_digits) = scaled.split_once('.').unwrap_or((&scaled, ""));
    let mut frac: String = frac_digits.to_string();
    while frac.len() > s.min_frac && frac.ends_with('0') {
        frac.pop();
    }
    let int_digits = int_digits.trim_start_matches('0');
    let mut int_str: String = int_digits.to_string();
    while int_str.len() < s.min_int {
        int_str.insert(0, '0');
    }
    let grouped = group(&int_str, s.grouping, f.grouping);
    let zero_shift = |c: char| c.to_digit(10).and_then(|d| char::from_u32(u32::from(f.zero) + d)).unwrap_or(c);
    let mut out = s.prefix.clone();
    out.extend(grouped.chars().map(|c| if c == f.grouping { c } else { zero_shift(c) }));
    if !frac.is_empty() {
        out.push(f.decimal);
        out.extend(frac.chars().map(zero_shift));
    }
    if int_str.is_empty() && frac.is_empty() {
        out.push(f.zero);
    }
    out.push_str(&s.suffix);
    Ok(out)
}

/// `value` rounded to `places` decimals, half away from zero, through its shortest decimal text
/// (Rust writes it without an exponent) so that 2.675 rounds as written rather than as stored.
fn round_half_up(value: f64, places: usize) -> f64 {
    let text = format!("{value}");
    let Some((int, frac)) = text.split_once('.') else { return value };
    let keep = frac.get(..places).unwrap_or(frac);
    let next = frac.as_bytes().get(places).copied().unwrap_or(b'0');
    let base: f64 = format!("{int}.{keep}").parse().unwrap_or(value);
    if next >= b'5' {
        let step = 10f64.powi(-i32::try_from(places).unwrap_or(0));
        let rounded = base + step;
        // Re-read through text so the sum does not carry float noise.
        format!("{rounded:.*}", places).parse().unwrap_or(rounded)
    } else {
        base
    }
}

fn group(int: &str, size: Option<usize>, sep: char) -> String {
    let Some(size) = size.filter(|s| *s > 0) else { return int.to_string() };
    let chars: Vec<char> = int.chars().collect();
    let mut out = String::new();
    for (i, c) in chars.iter().enumerate() {
        let left = chars.len() - i;
        if i > 0 && left.is_multiple_of(size) {
            out.push(sep);
        }
        out.push(*c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_as_strings() {
        assert_eq!(to_string(1.0), "1");
        assert_eq!(to_string(-0.0), "0");
        assert_eq!(to_string(0.5), "0.5");
        assert_eq!(to_string(1234567.25), "1234567.25");
        assert_eq!(to_string(1e21), "1000000000000000000000");
        assert_eq!(to_string(f64::NAN), "NaN");
        assert_eq!(to_string(f64::NEG_INFINITY), "-Infinity");
    }

    #[test]
    fn strings_as_numbers() {
        assert_eq!(parse(" 12.5 "), 12.5);
        assert_eq!(parse("-3"), -3.0);
        assert_eq!(parse(".5"), 0.5);
        for bad in ["", "1e3", "+1", "1,5", "abc", ".", "1.2.3", "- 1"] {
            assert!(parse(bad).is_nan(), "{bad:?}");
        }
    }

    #[test]
    fn format_number_with_the_turkish_decimal_format() {
        let tr = DecimalFormat { decimal: ',', grouping: '.', nan: String::new(), ..DecimalFormat::default() };
        assert_eq!(format(1234567.891, "###.##0,00", &tr).unwrap(), "1.234.567,89");
        assert_eq!(format(0.5, "###.##0,00", &tr).unwrap(), "0,50");
        assert_eq!(format(2.675, "###.##0,00", &tr).unwrap(), "2,68");
        assert_eq!(format(-12.0, "###.##0,00", &tr).unwrap(), "-12,00");
        assert_eq!(format(f64::NAN, "###.##0,00", &tr).unwrap(), "");
        assert_eq!(format(18.0, "###.##0,##", &tr).unwrap(), "18");
        assert_eq!(format(18.5, "%###.##0,##", &tr).unwrap(), "%1.850");
        let en = DecimalFormat::default();
        assert_eq!(format(1234.5, "#,##0.00", &en).unwrap(), "1,234.50");
        assert_eq!(format(0.0, "#", &en).unwrap(), "0");
        assert_eq!(format(-5.0, "#;(#)", &en).unwrap(), "(5)");
        assert!(format(1.0, "abc", &en).is_err());
    }
}
