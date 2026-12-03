//! Reading a UBL-TR document: what kind it is, the facts the app shows, and the stylesheet it
//! carries (`cac:AdditionalDocumentReference` ▸ `cac:Attachment` ▸
//! `cbc:EmbeddedDocumentBinaryObject`, base64).

use base64::Engine;

use super::EInvoiceKind;
use crate::CreateError;

pub(super) const CBC: &str = "urn:oasis:names:specification:ubl:schema:xsd:CommonBasicComponents-2";
pub(super) const CAC: &str = "urn:oasis:names:specification:ubl:schema:xsd:CommonAggregateComponents-2";
const DSIG: &str = "http://www.w3.org/2000/09/xmldsig#";

/// The largest stylesheet read out of a document, decoded.
const MAX_STYLESHEET: usize = 16 << 20;

/// The UBL document kinds UBL-TR uses, by root element, with their namespaces.
pub(super) const KINDS: [(EInvoiceKind, &str, &str); 4] = [
    (EInvoiceKind::Invoice, "Invoice", "urn:oasis:names:specification:ubl:schema:xsd:Invoice-2"),
    (EInvoiceKind::DespatchAdvice, "DespatchAdvice", "urn:oasis:names:specification:ubl:schema:xsd:DespatchAdvice-2"),
    (EInvoiceKind::ReceiptAdvice, "ReceiptAdvice", "urn:oasis:names:specification:ubl:schema:xsd:ReceiptAdvice-2"),
    (EInvoiceKind::ApplicationResponse, "ApplicationResponse", "urn:oasis:names:specification:ubl:schema:xsd:ApplicationResponse-2"),
];

/// The kind the start of `bytes` names: one of the UBL namespaces in the first 16 KiB, as the
/// root element's.
pub(super) fn sniff(bytes: &[u8]) -> Option<EInvoiceKind> {
    let head = bytes.get(..bytes.len().min(16 << 10)).unwrap_or_default();
    let head = String::from_utf8_lossy(head);
    KINDS.iter().find(|(_, root, ns)| head.contains(ns) && head.contains(root)).map(|(k, ..)| *k)
}

/// The document as text: UTF-8 with or without a byte order mark, or UTF-16 with one.
pub(super) fn text(bytes: &[u8]) -> Result<String, CreateError> {
    if let Some(rest) = bytes.strip_prefix(b"\xEF\xBB\xBF") {
        return String::from_utf8(rest.to_vec()).map_err(|_| CreateError::Invalid("the XML file is not valid UTF-8".into()));
    }
    if bytes.starts_with(b"\xFF\xFE") || bytes.starts_with(b"\xFE\xFF") {
        let (text, _, bad) = encoding_rs::Encoding::for_bom(bytes).map_or(encoding_rs::UTF_16LE, |(e, _)| e).decode(bytes);
        if bad {
            return Err(CreateError::Invalid("the XML file is not valid UTF-16".into()));
        }
        return Ok(text.trim_start_matches('\u{feff}').to_string());
    }
    String::from_utf8(bytes.to_vec()).map_err(|_| CreateError::Invalid("the XML file is not valid UTF-8".into()))
}

/// What the app shows of a document, read from its root's children.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Facts {
    pub number: Option<String>,
    pub date: Option<String>,
    pub profile: Option<String>,
    pub uuid: Option<String>,
    /// The document carries an XML signature (`ds:Signature`, in `ext:UBLExtensions`).
    pub signed: bool,
}

fn child_text(node: roxmltree::Node<'_, '_>, ns: &str, local: &str) -> Option<String> {
    node.children()
        .find(|c| c.is_element() && c.tag_name().namespace() == Some(ns) && c.tag_name().name() == local)
        .and_then(|c| c.text())
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
}

pub(super) fn facts(doc: &roxmltree::Document<'_>) -> Facts {
    let root = doc.root_element();
    Facts {
        number: child_text(root, CBC, "ID"),
        date: child_text(root, CBC, "IssueDate"),
        profile: child_text(root, CBC, "ProfileID"),
        uuid: child_text(root, CBC, "UUID"),
        signed: doc.descendants().any(|n| n.is_element() && n.tag_name().namespace() == Some(DSIG) && n.tag_name().name() == "Signature"),
    }
}

/// What looking for an embedded stylesheet found.
pub(super) enum Embedded {
    Found(String),
    /// None was there (or its object was empty).
    Missing,
    /// One was there but couldn't be read: why.
    Unreadable(String),
}

/// The stylesheet the document carries: the first attachment named `*.xslt` or `*.xsl`, or whose
/// document type is `XSLT`, with content.
pub(super) fn embedded_stylesheet(doc: &roxmltree::Document<'_>) -> Embedded {
    let root = doc.root_element();
    let objects = root
        .children()
        .filter(|c| c.is_element() && c.tag_name().namespace() == Some(CAC) && c.tag_name().name() == "AdditionalDocumentReference")
        .filter_map(|r| {
            let named_xslt = child_text(r, CBC, "DocumentType").is_some_and(|t| t.eq_ignore_ascii_case("XSLT"));
            let attachment = r.children().find(|c| c.is_element() && c.tag_name().name() == "Attachment")?;
            let object = attachment.children().find(|c| c.is_element() && c.tag_name().name() == "EmbeddedDocumentBinaryObject")?;
            let file = object.attribute("filename").unwrap_or_default().to_ascii_lowercase();
            (named_xslt || file.ends_with(".xslt") || file.ends_with(".xsl")).then_some(object)
        });
    for object in objects {
        let encoded: String = object.text().unwrap_or_default().chars().filter(|c| !c.is_whitespace()).collect();
        if encoded.is_empty() {
            continue;
        }
        if encoded.len() / 4 * 3 > MAX_STYLESHEET {
            return Embedded::Unreadable(format!("its stylesheet is larger than {} MB", MAX_STYLESHEET >> 20));
        }
        let decoded = base64::engine::general_purpose::STANDARD
            .decode(&encoded)
            .or_else(|_| base64::engine::general_purpose::STANDARD_NO_PAD.decode(encoded.trim_end_matches('=')));
        let Ok(bytes) = decoded else { return Embedded::Unreadable("its stylesheet is not valid base64".into()) };
        return match text(&bytes) {
            Ok(s) => Embedded::Found(s),
            Err(_) => Embedded::Unreadable("its stylesheet is not UTF-8 or UTF-16 text".into()),
        };
    }
    Embedded::Missing
}
