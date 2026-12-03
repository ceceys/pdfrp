//! Drawing text in the standard Helvetica.
//!
//! Helvetica is one of the standard 14 fonts every PDF reader has, so nothing is embedded
//! (AGENTS.md §1.2 and §1.4: no system or proprietary font enters a PDF); its widths come from
//! Pdfrp's standard-14 table (`migez_fonts::Std14`, AGENTS.md §1.1). Arial, the face most CAD
//! text styles name, has Helvetica's widths.
//!
//! Turkish needs six letters WinAnsiEncoding lacks. The `Turkish` face puts them where code page
//! 1254 has them, over `Ð Ý Þ ð ý þ`, through `/Differences`; text with those Latin letters (and
//! no Turkish ones) is set in the plain WinAnsi face instead. Both carry a ToUnicode CMap, so the
//! text copies and searches as written.

use acadrust::render::GlyphRun;
use acadrust::types::Vector3;
use migez_cos::{Dict, Document, ObjRef, Object, Stream};
use migez_fonts::{Std14, win_ansi_byte};

/// The codes of WinAnsiEncoding that code page 1254 gives to the Turkish letters, the glyph name
/// `/Differences` puts there, the letter, and the letter whose width it takes: the same letter
/// without its mark (Pdfrp's standard-14 table is by WinAnsi code; no other width is used).
pub(crate) const TURKISH: [(u8, &str, char, char); 6] = [
    (0xD0, "Gbreve", 'Ğ', 'G'),
    (0xDD, "Idotaccent", 'İ', 'I'),
    (0xDE, "Scedilla", 'Ş', 'S'),
    (0xF0, "gbreve", 'ğ', 'g'),
    (0xFD, "dotlessi", 'ı', 'i'),
    (0xFE, "scedilla", 'ş', 's'),
];

/// The Latin-1 letters the Turkish face gives up for the Turkish ones.
const LATIN_AT_TURKISH: [char; 6] = ['Ð', 'Ý', 'Þ', 'ð', 'ý', 'þ'];

/// Helvetica's cap height, in em: CAD text height is the height of a capital letter, so the font
/// size is the text height divided by this.
pub(crate) const CAP_HEIGHT: f64 = 0.718;
/// Helvetica's descender, in em (below the baseline).
pub(crate) const DESCENDER: f64 = 0.207;
/// How much narrower Arial Narrow is than Arial, set as Helvetica made narrower.
const NARROW: f64 = 0.82;

/// The two Helvetica encodings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Face {
    /// WinAnsi with the Turkish letters at their code page 1254 places (`/F1`).
    Turkish,
    /// WinAnsi as it is (`/F2`), for text with `Ð Ý Þ ð ý þ`.
    Latin,
}

impl Face {
    pub(crate) fn resource(self) -> &'static [u8] {
        match self {
            Face::Turkish => b"F1",
            Face::Latin => b"F2",
        }
    }

    /// The face that draws `text`: Turkish unless the text has letters only the Latin face has.
    pub(crate) fn for_text(text: &str) -> Self {
        let latin = text.chars().any(|c| LATIN_AT_TURKISH.contains(&c));
        let turkish = text.chars().any(|c| TURKISH.iter().any(|t| t.2 == c));
        if latin && !turkish { Face::Latin } else { Face::Turkish }
    }

    /// The code for `c`, if this face draws it. Line breaks and tabs are spaces; the diameter
    /// signs are drawn as `Ø`.
    pub(crate) fn code(self, c: char) -> Option<u8> {
        let c = match c {
            '\t' | '\r' | '\n' | '\u{a0}' => ' ',
            '\u{2205}' | '\u{2300}' => 'Ø',
            _ => c,
        };
        if self == Face::Turkish {
            if let Some(t) = TURKISH.iter().find(|t| t.2 == c) {
                return Some(t.0);
            }
            if LATIN_AT_TURKISH.contains(&c) {
                return None;
            }
        }
        win_ansi_byte(c).filter(|b| *b >= 0x20)
    }

    /// The character `code` shows, for the ToUnicode CMap.
    fn char_of(self, code: u8) -> Option<char> {
        if self == Face::Turkish
            && let Some(t) = TURKISH.iter().find(|t| t.0 == code)
        {
            return Some(t.2);
        }
        match code {
            0x20..=0x7e | 0xa0..=0xff => Some(char::from(code)),
            // The high WinAnsi codes, found through Pdfrp's own encoder.
            0x80..=0x9f => WIN_ANSI_HIGH.iter().copied().find(|c| win_ansi_byte(*c) == Some(code)),
            _ => None,
        }
    }

    /// The advance of `code`, in thousandths of an em.
    pub(crate) fn width(self, code: u8) -> f64 {
        if self == Face::Turkish
            && let Some(t) = TURKISH.iter().find(|t| t.0 == code)
        {
            return win_ansi_byte(t.3).map_or(0.0, |b| Std14::Helvetica.width(b));
        }
        Std14::Helvetica.width(code)
    }
}

/// The characters WinAnsiEncoding has at 0x80–0x9F.
const WIN_ANSI_HIGH: [char; 27] =
    ['€', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', 'Ž', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', 'ž', 'Ÿ'];

/// `face` as a font dictionary in `doc`: Helvetica, not embedded, with its encoding, widths and
/// ToUnicode CMap.
pub(crate) fn add_font(doc: &mut Document, face: Face) -> ObjRef {
    let mut font = Dict::new();
    font.set(b"Type".to_vec(), Object::name("Font"));
    font.set(b"Subtype".to_vec(), Object::name("Type1"));
    font.set(b"BaseFont".to_vec(), Object::name("Helvetica"));
    match face {
        Face::Turkish => {
            let mut encoding = Dict::new();
            encoding.set(b"Type".to_vec(), Object::name("Encoding"));
            encoding.set(b"BaseEncoding".to_vec(), Object::name("WinAnsiEncoding"));
            let mut differences = Vec::with_capacity(TURKISH.len() * 2);
            for (code, glyph, _, _) in TURKISH {
                differences.push(Object::Int(i64::from(code)));
                differences.push(Object::name(glyph));
            }
            encoding.set(b"Differences".to_vec(), Object::Array(differences));
            font.set(b"Encoding".to_vec(), Object::Dict(encoding));
        }
        Face::Latin => font.set(b"Encoding".to_vec(), Object::name("WinAnsiEncoding")),
    }
    font.set(b"FirstChar".to_vec(), Object::Int(32));
    font.set(b"LastChar".to_vec(), Object::Int(255));
    let widths = (32u8..=255).map(|code| Object::Int(face.width(code).round() as i64)).collect();
    font.set(b"Widths".to_vec(), Object::Array(widths));
    let cmap = doc.add(Object::Stream(Stream::flate(Dict::new(), &to_unicode(face))));
    font.set(b"ToUnicode".to_vec(), Object::Ref(cmap));
    doc.add(font)
}

/// The ToUnicode CMap of `face`: every code from 0x20 to 0xFF it draws.
fn to_unicode(face: Face) -> Vec<u8> {
    let pairs: Vec<(u8, char)> = (0x20u8..=0xff).filter_map(|code| face.char_of(code).map(|c| (code, c))).collect();
    let mut out = String::from(
        "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n/CMapName /Pdfrp-Helvetica-UCS def\n/CMapType 2 def\n1 begincodespacerange\n<00> <FF>\nendcodespacerange\n",
    );
    // At most 100 entries a block (PDF 32000 §9.10.3).
    for block in pairs.chunks(100) {
        out.push_str(&format!("{} beginbfchar\n", block.len()));
        for (code, c) in block {
            let mut units = [0u16; 2];
            let hex: String = c.encode_utf16(&mut units).iter().map(|u| format!("{u:04X}")).collect();
            out.push_str(&format!("<{code:02X}> <{hex}>\n"));
        }
        out.push_str("endbfchar\n");
    }
    out.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");
    out.into_bytes()
}

/// What turning a run's text into codes found.
#[derive(Default)]
pub(crate) struct Encoded {
    pub codes: Vec<u8>,
    /// Characters neither face draws, written as `?`.
    pub missing: usize,
    pub first_missing: Option<char>,
}

/// `text` in `face`'s codes; characters it can't draw become `?`.
pub(crate) fn encode(text: &str, face: Face) -> Encoded {
    let mut out = Encoded { codes: Vec::with_capacity(text.len()), ..Encoded::default() };
    for c in text.chars() {
        if c.is_control() && !matches!(c, '\t' | '\r' | '\n') {
            continue;
        }
        match face.code(c) {
            Some(code) => out.codes.push(code),
            None => {
                out.missing += 1;
                out.first_missing.get_or_insert(c);
                out.codes.push(b'?');
            }
        }
    }
    out
}

/// The DXF `%%` codes in single-line text: `%%c` (diameter, drawn `Ø`), `%%d` (°), `%%p` (±),
/// `%%%` (%), `%%nnn` (the character with that code); the underline, overline and strike
/// toggles (`%%u`, `%%o`, `%%k`) are dropped. Anything else stays as written.
pub(crate) fn decode_percent_codes(text: &str) -> String {
    if !text.contains("%%") {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while let Some(&c) = chars.get(i) {
        if c == '%' && chars.get(i + 1) == Some(&'%') {
            let code = chars.get(i + 2).copied();
            match code.map(|c| c.to_ascii_lowercase()) {
                Some('c') => out.push('Ø'),
                Some('d') => out.push('°'),
                Some('p') => out.push('±'),
                Some('%') => out.push('%'),
                Some('u' | 'o' | 'k') => {}
                Some(d) if d.is_ascii_digit() => {
                    let digits: String = chars.iter().skip(i + 2).take(3).take_while(|c| c.is_ascii_digit()).collect();
                    if digits.len() == 3
                        && let Some(c) = digits.parse::<u32>().ok().and_then(char::from_u32)
                    {
                        out.push(c);
                        i += 5;
                        continue;
                    }
                    out.push_str("%%");
                    i += 2;
                    continue;
                }
                _ => {
                    out.push_str("%%");
                    i += 2;
                    continue;
                }
            }
            i += 3;
            continue;
        }
        out.push(c);
        i += 1;
    }
    out
}

/// Turkish letters as some drawings store them (see `CadOptions::turkish_letters`): `Ý Þ Ð ý þ ð`
/// as `İ Ş Ğ ı ş ğ`. Adds the letters changed to `repaired`.
pub(crate) fn turkish_letters(text: &str, repaired: &mut usize) -> String {
    text.chars()
        .map(|c| {
            let turkish = match c {
                'Ý' => 'İ',
                'Þ' => 'Ş',
                'Ð' => 'Ğ',
                'ý' => 'ı',
                'þ' => 'ş',
                'ð' => 'ğ',
                _ => return c,
            };
            *repaired += 1;
            turkish
        })
        .collect()
}

/// Where a run of text sits, in drawing units: its baseline start and the text space's x and y
/// axes, each one em long (a font size of 1 with this matrix draws the run).
pub(crate) struct Placement {
    pub origin: Vector3,
    pub x: Vector3,
    pub y: Vector3,
    /// The advance of the whole run in text space (along `x`).
    pub width_em: f64,
}

/// Where `run`, whose text is `codes` in `face`, is drawn.
///
/// The run's height is the cap height (AutoCAD measures a TrueType style's height so; the
/// em-based alternative drew framed part marks at half the frame). Alignment follows the
/// TEXT entity: horizontal 0 left, 1 centre, 2 right, 4 middle, and the two-point 3 (aligned) and
/// 5 (fit), whose anchor is the second point and are set right-aligned to it.
pub(crate) fn place(run: &GlyphRun, codes: &[u8], face: Face) -> Placement {
    let em = run.height.abs() / CAP_HEIGHT;
    let narrow = run.font_path.file_stem().and_then(|s| s.to_str()).is_some_and(|s| {
        let s = s.to_ascii_lowercase();
        s == "arialn" || s.contains("narrow")
    });
    let factor = if run.width_factor.is_finite() && run.width_factor.abs() > 1e-6 { run.width_factor.abs() } else { 1.0 };
    let wf = factor * if narrow { NARROW } else { 1.0 };
    let width_em = codes.iter().map(|&c| face.width(c)).sum::<f64>() / 1000.0;
    let width = width_em * em * wf;
    let shift_x = match run.horizontal {
        1 | 4 => -width * 0.5,
        2 | 3 | 5 => -width,
        _ => 0.0,
    };
    let height = run.height.abs();
    let shift_y = if run.horizontal == 4 {
        -height * 0.5
    } else {
        match run.vertical {
            1 => DESCENDER * em,
            2 => -height * 0.5,
            3 => -height,
            _ => 0.0,
        }
    };
    let bx = if run.backward { -1.0 } else { 1.0 };
    let by = if run.upside_down { -1.0 } else { 1.0 };
    let shear = if run.oblique.is_finite() { run.oblique.tan().clamp(-10.0, 10.0) } else { 0.0 };
    let (ax, ay) = (run.axis_x, run.axis_y);
    Placement {
        origin: run.anchor + ax * (shift_x * bx) + ay * (shift_y * by),
        x: ax * (em * wf * bx),
        y: ay * (em * by) + ax * (em * shear * bx),
        width_em,
    }
}
