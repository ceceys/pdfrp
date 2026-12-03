//! Pdfrp 2.0.0: drawings (DWG and DXF) as new PDFs, through `migez-dwg`. The web build
//! doesn't convert them: there [`crate::source_kind`] never says [`SourceKind::Cad`].

use std::sync::Arc;

use crate::{EditError, Session, SourceKind};

/// How drawings are converted: Preferences ▸ Drawings, `migez-cli convert --cad-colors`, and the
/// tools' `cad_colors`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CadSettings {
    /// Everything black, like a plot with the `monochrome.ctb` plot style table, so light colours
    /// such as yellow stay readable; else the drawing's colours (colour 7 black).
    pub monochrome: bool,
    /// In a drawing whose code page is Turkish, read `Ý Þ Ð ý þ ð` as `İ Ş Ğ ı ş ğ`, as some
    /// drawings store them.
    pub turkish_letters: bool,
}

impl Default for CadSettings {
    fn default() -> Self {
        Self { monochrome: false, turkish_letters: true }
    }
}

impl CadSettings {
    /// The colour setting's name: `color` or `monochrome` (`migez-cli convert --cad-colors`).
    pub fn colors_name(self) -> &'static str {
        if self.monochrome { "monochrome" } else { "color" }
    }

    /// The colour setting from its name (`color`, `colour`, `monochrome`, `mono`, `bw`).
    pub fn with_colors_name(self, name: &str) -> Option<Self> {
        let monochrome = match name.to_ascii_lowercase().as_str() {
            "color" | "colour" => false,
            "monochrome" | "mono" | "bw" => true,
            _ => return None,
        };
        Some(Self { monochrome, ..self })
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn options(self) -> migez_dwg::CadOptions {
        migez_dwg::CadOptions {
            colors: if self.monochrome { migez_dwg::Colors::Monochrome } else { migez_dwg::Colors::Color },
            turkish_letters: self.turkish_letters,
        }
    }
}

/// What the tab of a PDF converted from a drawing says, after the conversion sentence: what the
/// PDF is. English; the app says it in the interface language.
pub const CAD_NOTE: &str = "Pdfrp drew this PDF from the drawing as it reads it; it may differ from how AutoCAD plots it. Text is set in Helvetica.";

/// Why the web build refuses a drawing.
pub const CAD_NOT_IN_BROWSER: &str = "DWG and DXF drawings can't be converted in the browser yet";

/// The drawing `bytes`, named `name`, as a new PDF made with `settings`: one page for each layout
/// that holds something, else one for model space. Checked like every new file (it reopens).
/// Reading and drawing take up to a second or two for a large drawing: keep it off the frame
/// thread. A panic in reading the drawing is an error, never a crash.
#[cfg(not(target_arch = "wasm32"))]
pub fn cad_to_pdf(name: &str, bytes: &[u8], settings: CadSettings, now: Option<i64>) -> Result<(Arc<Vec<u8>>, migez_dwg::CadInfo), EditError> {
    let made = crate::guard(|| migez_dwg::cad_to_pdf(name, bytes, &settings.options()))
        .map_err(|_| EditError::Source(format!("{name}: the drawing could not be read; the file may be damaged")))?;
    let (doc, info) = made.map_err(|e| EditError::Source(e.to_string()))?;
    Ok((crate::session::write_new_at(now, &doc)?, info))
}

impl Session {
    /// How drawings are converted (Preferences ▸ Drawings).
    pub fn cad_settings(&self) -> CadSettings {
        self.cad
    }

    pub fn set_cad_settings(&mut self, settings: CadSettings) {
        self.cad = settings;
    }

    /// Pdfrp 2.0.0: a new document from a DWG or DXF drawing ([`cad_to_pdf`]), with this
    /// session's [`CadSettings`].
    #[cfg(not(target_arch = "wasm32"))]
    pub fn create_from_cad(&self, name: &str, bytes: &[u8]) -> Result<(Arc<Vec<u8>>, migez_dwg::CadInfo), EditError> {
        cad_to_pdf(name, bytes, self.cad, self.now())
    }

    /// [`Self::create_from_cad`] for a conversion that wants the PDF alone; in the web build, the
    /// refusal.
    pub(crate) fn cad_pdf(&self, name: &str, bytes: &[u8]) -> Result<Arc<Vec<u8>>, EditError> {
        #[cfg(not(target_arch = "wasm32"))]
        return self.create_from_cad(name, bytes).map(|(pdf, _)| pdf);
        #[cfg(target_arch = "wasm32")]
        return Err(EditError::Source(format!("{name}: {CAD_NOT_IN_BROWSER}")));
    }
}

/// What `bytes` named `name` is ([`migez_create::source_kind`]), and, Pdfrp 2.0.0, a DWG or DXF
/// drawing ([`SourceKind::Cad`], `migez_dwg::is_cad`) outside the web build.
pub fn source_kind(name: &str, bytes: &[u8]) -> Option<SourceKind> {
    let kind = migez_create::source_kind(name, bytes);
    #[cfg(not(target_arch = "wasm32"))]
    if kind.is_none() && migez_dwg::is_cad(name, bytes) {
        return Some(SourceKind::Cad);
    }
    kind
}
