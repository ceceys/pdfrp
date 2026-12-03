//! UBL-TR documents (e-Fatura, e-Arşiv Fatura, e-İrsaliye, İrsaliye Yanıtı, Uygulama Yanıtı) to
//! PDF. A document is shown the way its own stylesheet draws it: the XSLT it carries in base64
//! (`ubl`), run by migez-xslt, which reads nothing but the document and the stylesheet. A document
//! without one is drawn with Pdfrp's own stylesheet (`fallback.xslt`). The page the stylesheet
//! makes is cleaned (`html`: no scripts, no event handlers, nothing loaded from outside, a
//! Content Security Policy) and printed to PDF by an installed Chromium-based browser (`browser`),
//! a separate process with JavaScript and the network off. The QR code stylesheets draw with
//! JavaScript is drawn by Pdfrp (`qr`).
//!
//! The PDF is a rendering of the XML file and is not meant to replace it. The XML signature is
//! not checked and not carried into the PDF.

mod html;
pub mod qr;
#[cfg(any(test, feature = "test-samples"))]
pub mod samples;
mod ubl;

#[cfg(not(target_arch = "wasm32"))]
mod browser;

pub use html::CSP;
pub use ubl::Facts as EInvoiceFacts;

use crate::CreateError;

/// File extensions of UBL-TR documents.
pub const EINVOICE_EXTENSIONS: [&str; 1] = ["xml"];

/// The largest XML file converted.
pub const MAX_EINVOICE: usize = 64 << 20;

/// Pdfrp's stylesheet for documents that carry none.
const FALLBACK: &str = include_str!("fallback.xslt");

/// The UBL document kinds UBL-TR uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EInvoiceKind {
    Invoice,
    DespatchAdvice,
    ReceiptAdvice,
    ApplicationResponse,
}

impl EInvoiceKind {
    /// The kind's name, in English.
    pub fn label(self) -> &'static str {
        match self {
            EInvoiceKind::Invoice => "e-invoice",
            EInvoiceKind::DespatchAdvice => "e-despatch advice",
            EInvoiceKind::ReceiptAdvice => "receipt advice",
            EInvoiceKind::ApplicationResponse => "application response",
        }
    }
}

/// What converting a document found besides the pages.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EInvoiceInfo {
    pub kind: Option<EInvoiceKind>,
    pub facts: ubl::Facts,
    /// The document's own stylesheet drew it (else Pdfrp's).
    pub own_stylesheet: bool,
    /// The QR code's text, when the stylesheet drew one.
    pub qr: Option<String>,
    /// What was assumed, left out or taken out, in English, one sentence each.
    pub notes: Vec<String>,
}

/// What the app says of a converted e-document, in English (the catalogs carry the Turkish). The
/// reviewed wording (02.12.2026), word for word: change it only after a new review.
pub const EINVOICE_NOTE: &str = "This PDF is a rendering Pdfrp made from the XML file and is not meant to replace it; keep the XML file. The XML signature is not checked and is not carried over to the PDF.";

/// What the app adds when Pdfrp's own layout drew the document (the same reviewed wording).
pub const EINVOICE_FALLBACK_NOTE: &str =
    "The file has no usable layout template, so the page was drawn with Pdfrp's own layout; it differs from the issuer's layout.";

/// Whether `bytes` named `name` is a UBL-TR document: an `.xml` name and a UBL root.
pub fn is_einvoice(name: &str, bytes: &[u8]) -> bool {
    name.to_ascii_lowercase().ends_with(".xml") && ubl::sniff(bytes).is_some()
}

/// The page the document's stylesheet (or Pdfrp's) makes of `bytes`, cleaned, ready to print.
pub fn einvoice_html(bytes: &[u8]) -> Result<(String, EInvoiceInfo), CreateError> {
    if bytes.len() > MAX_EINVOICE {
        return Err(CreateError::Invalid(format!("the XML file is larger than {} MB", MAX_EINVOICE >> 20)));
    }
    let text = ubl::text(bytes)?;
    let options = roxmltree::ParsingOptions { allow_dtd: false, nodes_limit: 4_000_000, entity_resolver: None };
    let doc =
        roxmltree::Document::parse_with_options(&text, options).map_err(|e| CreateError::Invalid(format!("the XML file can't be read: {e}")))?;
    let root = doc.root_element();
    let kind = ubl::KINDS
        .iter()
        .find(|(_, local, ns)| root.tag_name().name() == *local && root.tag_name().namespace() == Some(*ns))
        .map(|(k, ..)| *k)
        .ok_or_else(|| CreateError::Invalid("this XML file is not a UBL-TR e-invoice, e-despatch advice or response".into()))?;
    let mut info = EInvoiceInfo { kind: Some(kind), facts: ubl::facts(&doc), ..EInvoiceInfo::default() };
    let stylesheet = match ubl::embedded_stylesheet(&doc) {
        ubl::Embedded::Found(s) => {
            info.own_stylesheet = true;
            s
        }
        ubl::Embedded::Missing => {
            info.notes.push("the file carries no stylesheet, so Pdfrp's own layout was used".into());
            FALLBACK.to_string()
        }
        ubl::Embedded::Unreadable(why) => {
            info.notes.push(format!("{why}, so Pdfrp's own layout was used"));
            FALLBACK.to_string()
        }
    };
    let limits = migez_xslt::Limits { max_input: MAX_EINVOICE, ..migez_xslt::Limits::default() };
    let transformed = match migez_xslt::transform(&text, &stylesheet, &limits) {
        Ok(t) => t,
        // A stylesheet of its own that fails: say why, and show the document with Pdfrp's.
        Err(e) if info.own_stylesheet => {
            info.own_stylesheet = false;
            info.notes.push(format!("its own stylesheet could not be used ({e}), so Pdfrp's own layout was used"));
            migez_xslt::transform(&text, FALLBACK, &limits).map_err(|e| CreateError::Invalid(e.to_string()))?
        }
        Err(e) => return Err(CreateError::Invalid(e.to_string())),
    };
    let prepared = html::prepare(transformed);
    info.qr = prepared.qr;
    info.notes.extend(prepared.notes);
    if info.facts.signed {
        info.notes.push("the document's XML signature was not checked and is not in the PDF".into());
    }
    Ok((prepared.html, info))
}

/// The PDF of the UBL-TR document `bytes` named `name`, printed by an installed Edge, Chrome or
/// Chromium.
#[cfg(not(target_arch = "wasm32"))]
pub fn einvoice_to_pdf(name: &str, bytes: &[u8]) -> Result<(Vec<u8>, EInvoiceInfo), CreateError> {
    let failed = |e: CreateError| CreateError::Invalid(format!("{name}: {e}"));
    let (html, info) = einvoice_html(bytes).map_err(failed)?;
    let program = browser::browser().ok_or_else(|| CreateError::Invalid(format!("{name}: {NO_BROWSER}")))?;
    let pdf = browser::print(&program, &html, browser::TIMEOUT).map_err(failed)?;
    Ok((pdf, info))
}

/// The PDF of the UBL-TR document `bytes` named `name`: on the web there is no browser to print with.
#[cfg(target_arch = "wasm32")]
pub fn einvoice_to_pdf(name: &str, _bytes: &[u8]) -> Result<(Vec<u8>, EInvoiceInfo), CreateError> {
    Err(CreateError::Invalid(format!("{name}: e-invoices open only in the desktop app")))
}

/// What is said when no browser is installed, in English (the catalogs carry the Turkish).
pub const NO_BROWSER: &str =
    "showing e-invoices as PDF needs Microsoft Edge, Google Chrome or Chromium, and none of them is installed on this computer";

/// Print a page to PDF with the installed browser (for the tests of the browser's switches).
#[cfg(not(target_arch = "wasm32"))]
pub fn print_html(html: &str) -> Result<Vec<u8>, CreateError> {
    let program = browser::browser().ok_or_else(|| CreateError::Invalid(NO_BROWSER.into()))?;
    browser::print(&program, html, browser::TIMEOUT)
}

/// Where the browser that prints e-invoices is installed, if one is.
#[cfg(not(target_arch = "wasm32"))]
pub fn einvoice_browser() -> Option<std::path::PathBuf> {
    browser::browser()
}

#[cfg(test)]
mod tests;
