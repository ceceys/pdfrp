//! Recognising a DWG or DXF file and reading it into acadrust's document, within limits.

use std::io::Cursor;

use acadrust::{CadDocument, DwgReadOptions, DwgReader, DxfError, DxfReader, DxfReaderConfiguration};

use crate::CadError;

/// File extensions of the drawings Pdfrp converts.
pub const CAD_EXTENSIONS: [&str; 2] = ["dwg", "dxf"];

/// The largest drawing file converted. The biggest drawings seen (a 44 MB DXF of 200 000
/// entities, read in about 2 seconds) are far below it.
pub const MAX_CAD: usize = 256 << 20;

/// The most a DWG read may decompress, all sections together: past it the read fails instead of
/// exhausting memory (`DwgReadOptions::max_decompressed_bytes`).
const MAX_DECOMPRESSED: usize = 1 << 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Dwg,
    Dxf,
}

/// Whether `bytes` named `name` is a drawing Pdfrp converts: a `.dwg` file that starts with a
/// DWG version (`AC1015`), or a `.dxf` file that is binary DXF or starts its text with a section.
pub fn is_cad(name: &str, bytes: &[u8]) -> bool {
    kind_of(name, bytes).is_some()
}

pub(crate) fn kind_of(name: &str, bytes: &[u8]) -> Option<Kind> {
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".dwg") && dwg_signature(bytes).is_some() {
        Some(Kind::Dwg)
    } else if lower.ends_with(".dxf") && is_dxf(bytes) {
        Some(Kind::Dxf)
    } else {
        None
    }
}

/// The version a DWG file starts with: `AC` and four digits or dots (`AC1015`, `AC2.10`).
pub(crate) fn dwg_signature(bytes: &[u8]) -> Option<&str> {
    let head = bytes.get(..6)?;
    let rest = head.get(2..)?;
    (head.starts_with(b"AC") && rest.iter().all(|b| b.is_ascii_digit() || *b == b'.')).then(|| std::str::from_utf8(head).ok()).flatten()
}

/// Binary DXF, or text DXF: a group code 0 line followed by `SECTION` near the start (after
/// comments, a byte order mark or blank lines).
fn is_dxf(bytes: &[u8]) -> bool {
    if bytes.starts_with(b"AutoCAD Binary DXF") {
        return true;
    }
    let head = bytes.get(..bytes.len().min(8192)).unwrap_or_default();
    let head = head.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(head);
    let text = String::from_utf8_lossy(head);
    let mut lines = text.lines().map(str::trim);
    let mut previous = None;
    for line in lines.by_ref() {
        if previous == Some("0") && line.eq_ignore_ascii_case("SECTION") {
            return true;
        }
        previous = Some(line);
    }
    false
}

/// The AutoCAD release a DWG version names, for messages: `AutoCAD 2000 (AC1015)`.
pub(crate) fn release(version: &str) -> String {
    let name = match version {
        "AC1.2" | "AC1.40" | "AC1.50" | "AC2.10" | "AC1001" | "AC1002" | "AC1003" | "AC1004" | "AC1006" => "AutoCAD R10 or earlier",
        "AC1009" => "AutoCAD R11/R12",
        "AC1012" => "AutoCAD R13",
        "AC1014" => "AutoCAD R14",
        "AC1015" => "AutoCAD 2000",
        "AC1018" => "AutoCAD 2004",
        "AC1021" => "AutoCAD 2007",
        "AC1024" => "AutoCAD 2010",
        "AC1027" => "AutoCAD 2013",
        "AC1032" => "AutoCAD 2018",
        _ => return version.to_string(),
    };
    format!("{name} ({version})")
}

/// A drawing as read, and how.
pub(crate) struct Read {
    pub doc: CadDocument,
    /// `DWG AutoCAD 2000 (AC1015)`, `DXF`.
    pub format: String,
    /// The strict read failed; the lenient one read what it could.
    pub recovered: bool,
}

/// `bytes` read as the drawing `name`: strictly first, then, if that fails, leniently
/// (acadrust's failsafe mode, which keeps what it can of a damaged file).
pub(crate) fn read(name: &str, bytes: &[u8]) -> Result<Read, CadError> {
    match kind_of(name, bytes) {
        None => Err(CadError::NotCad(name.to_string())),
        Some(Kind::Dwg) => read_dwg(name, bytes),
        Some(Kind::Dxf) => read_dxf(name, bytes),
    }
}

fn read_dwg(name: &str, bytes: &[u8]) -> Result<Read, CadError> {
    let version = dwg_signature(bytes).unwrap_or_default().to_string();
    let attempt = |failsafe: bool| {
        let options = DwgReadOptions {
            failsafe,
            max_decompressed_bytes: Some(MAX_DECOMPRESSED),
            // Read only: the bytes a DWG save would copy are not kept, and a solid's reference
            // point is derived only if something asks for it.
            skip_roundtrip_data: true,
            defer_solid_reference_point: true,
            ..DwgReadOptions::default()
        };
        DwgReader::from_stream_with_options(Cursor::new(bytes), options).read()
    };
    let format = format!("DWG {}", release(&version));
    match attempt(false) {
        Ok(doc) => Ok(Read { doc, format, recovered: false }),
        Err(DxfError::UnsupportedVersion(_)) => Err(CadError::Unsupported(name.to_string(), release(&version))),
        Err(_) => match attempt(true) {
            Ok(doc) => Ok(Read { doc, format, recovered: true }),
            Err(DxfError::UnsupportedVersion(_)) => Err(CadError::Unsupported(name.to_string(), release(&version))),
            Err(_) => Err(CadError::Damaged(name.to_string())),
        },
    }
}

fn read_dxf(name: &str, bytes: &[u8]) -> Result<Read, CadError> {
    let attempt = |failsafe: bool| {
        // `DxfReader` boxes its stream, so it needs owned bytes.
        DxfReader::from_reader(Cursor::new(bytes.to_vec()))
            .map(|reader| reader.with_configuration(DxfReaderConfiguration { failsafe, ..DxfReaderConfiguration::default() }))
            .and_then(DxfReader::read)
    };
    let format = "DXF".to_string();
    match attempt(false) {
        Ok(doc) => Ok(Read { doc, format, recovered: false }),
        Err(_) => match attempt(true) {
            Ok(doc) => Ok(Read { doc, format, recovered: true }),
            Err(_) => Err(CadError::Damaged(name.to_string())),
        },
    }
}
