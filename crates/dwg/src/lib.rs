//! migez-dwg — DWG and DXF drawings to PDF (L4). See the README.
//!
//! The drawing is read by acadrust (vendored, MPL-2.0, `vendor/acadrust`), which also resolves
//! layers, colours, linetypes, blocks and viewports into a camera-independent scene. Everything
//! after that is Pdfrp's: the pages, the paths, the layers as optional content and the text, in
//! the standard Helvetica (never embedded), written with `migez-cos`.
//!
//! Nothing outside the drawing is read: no fonts, images, underlays or external references a
//! drawing names (a path in a drawing may name a network share). Reading and drawing run on a
//! thread of their own with a large stack, behind `catch_unwind`, with a decompression budget for
//! DWG files and a primitive budget for the scene, so a hostile file returns an error.

#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

mod page;
mod paint;
mod read;
mod text;

/// Made-up drawings for tests (`test-samples`).
#[cfg(any(test, feature = "test-samples"))]
pub mod samples;
#[cfg(test)]
mod tests;

use std::panic::{AssertUnwindSafe, catch_unwind};

pub use read::{CAD_EXTENSIONS, MAX_CAD, is_cad};

/// How the drawing's colours are printed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Colors {
    /// The drawing's colours; colour 7 (white on a dark drawing screen) is black.
    #[default]
    Color,
    /// Everything black, like a plot with the `monochrome.ctb` plot style table: light colours
    /// such as yellow (colour 2) stay readable on white paper.
    Monochrome,
}

impl Colors {
    /// The option's name in settings, the CLI and the tools.
    pub fn name(self) -> &'static str {
        match self {
            Colors::Color => "color",
            Colors::Monochrome => "monochrome",
        }
    }

    /// [`Colors`] from [`Colors::name`] (`mono` and `bw` too).
    pub fn from_name(name: &str) -> Option<Self> {
        match name.to_ascii_lowercase().as_str() {
            "color" | "colour" => Some(Colors::Color),
            "monochrome" | "mono" | "bw" => Some(Colors::Monochrome),
            _ => None,
        }
    }
}

/// How a drawing is converted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CadOptions {
    pub colors: Colors,
    /// In a drawing whose code page is Turkish (ANSI_1254), read `Ý Þ Ð ý þ ð` as `İ Ş Ğ ı ş ğ`,
    /// as some drawings store them: the Latin-1 letters at the same code-page places (`\U+00DD`
    /// for `İ`). Turkish drawings don't use those Latin letters.
    pub turkish_letters: bool,
}

impl Default for CadOptions {
    fn default() -> Self {
        Self { colors: Colors::Color, turkish_letters: true }
    }
}

/// One page of the PDF.
#[derive(Clone, Debug, PartialEq)]
pub struct CadPage {
    /// The layout tab, or `Model`.
    pub name: String,
    pub width_mm: f64,
    pub height_mm: f64,
    /// Millimetres on paper per drawing unit of the sheet: paper space for a layout (model space
    /// inside its viewports has each viewport's own scale), model space for the model page.
    pub mm_per_unit: f64,
    /// The sheet was scaled to fit the paper, rather than plotted at its own scale.
    pub fitted: bool,
}

/// What converting a drawing found besides the pages.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CadInfo {
    /// `DWG AutoCAD 2000 (AC1015)`, `DXF`.
    pub format: String,
    pub pages: Vec<CadPage>,
    /// Layers in the PDF, each an optional content group.
    pub layers: usize,
    /// What was assumed, repaired or left out ([`CadNote`]'s `Display` says it in English).
    pub notes: Vec<CadNote>,
}

/// Something converting a drawing assumed, repaired or left out. The app says each in the
/// interface language; `Display` is the English, one sentence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CadNote {
    /// The strict read failed; the lenient one kept what it could.
    Recovered,
    /// Layers that don't plot (set not to plot, or `Defpoints`) were left out.
    NotPlotted(usize),
    /// Letters stored as `Ý Þ Ð ý þ ð` were read as `İ Ş Ğ ı ş ğ` (`CadOptions::turkish_letters`).
    TurkishLetters(usize),
    /// Characters Helvetica can't draw were written as `?`; the first of them.
    Undrawable(usize, char),
    /// Objects Pdfrp can't draw yet, by kind (`Hatch 2, ACAD_PROXY_ENTITY 1`).
    NotDrawn(usize, String),
    /// Images and underlays: Pdfrp doesn't open files a drawing refers to.
    Images(usize),
    /// External references (xrefs): Pdfrp doesn't open other drawings.
    Xrefs(usize),
    /// Construction lines (XLINE, RAY).
    ConstructionLines(usize),
    /// Text in shape-file (SHX shape) styles.
    ShapeText(usize),
    /// Block inserts in a cycle, nested too deeply or in too large an array.
    Inserts(usize),
    /// Gradient fills, drawn in one colour.
    Gradients(usize),
    /// A page's scene reached the budget; the rest was left out.
    TooManyPieces,
    /// A layout larger than its paper, scaled down to fit.
    ScaledToFit(String),
    /// No layout to print: model space fitted on A3; drawing units per paper millimetre.
    ModelFitted(String),
}

impl std::fmt::Display for CadNote {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CadNote::Recovered => write!(f, "Part of the file could not be read; it may be damaged. What could be read was drawn."),
            CadNote::NotPlotted(n) => write!(f, "{n} layer(s) that don't plot (set not to plot, or Defpoints) were left out."),
            CadNote::TurkishLetters(n) => {
                write!(f, "{n} letter(s) the drawing stores as Ý Þ Ð ý þ ð were read as the Turkish İ Ş Ğ ı ş ğ: its code page is Turkish.")
            }
            CadNote::Undrawable(n, c) => {
                write!(
                    f,
                    "{n} character(s) Helvetica can't draw were written as \"?\", the first \"{}\" (U+{:04X}).",
                    c.escape_debug(),
                    u32::from(*c)
                )
            }
            CadNote::NotDrawn(n, kinds) => write!(f, "{n} object(s) Pdfrp can't draw yet were left out: {kinds}."),
            CadNote::Images(n) => write!(f, "{n} image(s) and underlay(s) were left out: Pdfrp doesn't open files a drawing refers to."),
            CadNote::Xrefs(n) => write!(f, "{n} external reference(s) (xrefs) were left out: Pdfrp doesn't open other drawings."),
            CadNote::ConstructionLines(n) => write!(f, "{n} construction line(s) (XLINE, RAY) were left out."),
            CadNote::ShapeText(n) => write!(f, "{n} text(s) in shape-file (SHX shape) styles were left out."),
            CadNote::Inserts(n) => write!(f, "{n} block insert(s) in a cycle, nested too deeply or in too large an array were left out."),
            CadNote::Gradients(n) => write!(f, "{n} gradient fill(s) were drawn in one colour."),
            CadNote::TooManyPieces => write!(f, "The drawing makes more pieces on a page than Pdfrp draws; the rest was left out."),
            CadNote::ScaledToFit(layout) => write!(f, "Layout {layout} is larger than its paper and was scaled down to fit."),
            CadNote::ModelFitted(units) => {
                write!(f, "The drawing has no layout to print, so model space was fitted on an A3 page: 1 mm on paper is {units} drawing unit(s).")
            }
        }
    }
}

/// Why a drawing couldn't be converted. Every message starts with the file's name.
#[derive(Debug, thiserror::Error, Clone, PartialEq, Eq)]
pub enum CadError {
    #[error("{0}: this is not a DWG or DXF drawing")]
    NotCad(String),
    #[error("{0}: the drawing could not be read; the file may be damaged")]
    Damaged(String),
    #[error("{0}: this DWG version ({1}) can't be read")]
    Unsupported(String, String),
    #[error("{0}: the drawing is empty; there is nothing in it to draw")]
    Empty(String),
    #[error("{0}: the drawing is too large to convert")]
    TooLarge(String),
}

/// The stack the conversion runs on. acadrust walks nested blocks and object graphs recursively;
/// a stack overflow can't be caught, so the walk gets far more stack than any drawing needs.
const STACK: usize = 256 << 20;

/// `bytes`, the drawing named `name` (`.dwg` or `.dxf`), as a new PDF document: one page for each
/// layout that holds something, else one page for model space. Never panics: a panic in reading
/// or drawing is returned as [`CadError::Damaged`].
pub fn cad_to_pdf(name: &str, bytes: &[u8], options: &CadOptions) -> Result<(migez_cos::Document, CadInfo), CadError> {
    if bytes.len() > MAX_CAD {
        return Err(CadError::TooLarge(name.to_string()));
    }
    guarded(name, || {
        let read = read::read(name, bytes)?;
        let mut notes = Vec::new();
        if read.recovered {
            notes.push(CadNote::Recovered);
        }
        match from_document(name, read.doc, read.format, notes, options, paint::MAX_PRIMITIVES) {
            // Nothing could be read from a damaged file: it is damaged, not empty.
            Err(CadError::Empty(_)) if read.recovered => Err(CadError::Damaged(name.to_string())),
            made => made,
        }
    })
}

type Converted = Result<(migez_cos::Document, CadInfo), CadError>;

/// `work` on a thread with [`STACK`] of stack, a panic in it returned as [`CadError::Damaged`]
/// (acadrust panicked on a file it can't read).
pub(crate) fn guarded(name: &str, work: impl FnOnce() -> Converted + Send) -> Converted {
    let damaged = || CadError::Damaged(name.to_string());
    // `work` runs on the thread, or, if no thread can be made, here.
    let work = std::sync::Mutex::new(Some(work));
    let run = || match work.lock().ok().and_then(|mut w| w.take()) {
        Some(work) => catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|_| Err(damaged())),
        None => Err(damaged()),
    };
    std::thread::scope(|scope| match std::thread::Builder::new().name("migez-dwg".into()).stack_size(STACK).spawn_scoped(scope, run) {
        Ok(handle) => handle.join().unwrap_or_else(|_| Err(damaged())),
        // No thread (out of resources): here, still behind `catch_unwind`.
        Err(_) => run(),
    })
}

/// The PDF of a drawing already read: its pages planned and drawn, a page's scene holding at
/// most `max_primitives` pieces.
pub(crate) fn from_document(
    name: &str,
    mut doc: acadrust::CadDocument,
    format: String,
    mut notes: Vec<CadNote>,
    options: &CadOptions,
    max_primitives: usize,
) -> Converted {
    page::prepare(&mut doc, &mut notes);
    let plans = page::plans(&doc);
    let made = paint::write(name, &doc, &plans, options, max_primitives, &mut notes)?;
    let info = CadInfo { format, pages: made.pages, layers: made.layers, notes };
    Ok((made.document, info))
}
