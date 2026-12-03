//! The e-invoice page, without a browser: made-up documents ([`super::samples`]).

use super::samples::{CUSTOMER_VKN, NUMBER, SUPPLIER_VKN, despatch, expected_qr, invoice, test_stylesheet};
use super::*;

#[test]
fn e_documents_are_known_by_their_name_and_root() {
    assert!(is_einvoice("fatura.xml", invoice(None).as_bytes()));
    assert!(is_einvoice("IRS.XML", despatch().as_bytes()));
    assert_eq!(crate::source_kind("fatura.xml", invoice(None).as_bytes()), Some(crate::SourceKind::EInvoice));
    // Another name, or other XML.
    assert!(!is_einvoice("fatura.txt", invoice(None).as_bytes()));
    assert!(!is_einvoice("plain.xml", b"<?xml version=\"1.0\"?><root/>"));
    assert_eq!(crate::source_kind("plain.xml", b"<root/>"), None);
}

#[test]
fn the_document_s_own_stylesheet_draws_it_cleaned_with_the_qr_code_drawn_here() {
    let (html, info) = einvoice_html(invoice(Some(&test_stylesheet(true))).as_bytes()).unwrap();
    assert!(info.own_stylesheet, "{:?}", info.notes);
    assert_eq!(info.kind, Some(EInvoiceKind::Invoice));
    assert_eq!(info.facts.number.as_deref(), Some(NUMBER));
    assert_eq!(info.qr.as_deref(), Some(expected_qr().as_str()));
    // The doctype first, then the policy, before the page.
    assert!(html.starts_with("<!DOCTYPE html PUBLIC"), "{}", &html[..200]);
    let policy = html.find(CSP).unwrap();
    assert!(policy < html.find("<html").unwrap());
    // Nothing that runs or loads stays.
    for gone in ["<script", "JS-CALISTI", "127.0.0.1", "example.invalid", "win.ini", "onload", "<iframe", "<link", "javascript:"] {
        assert!(!html.contains(gone), "{gone} is still in the page");
    }
    // The facts, the logo, the signature and the QR code (three data: PNGs).
    for kept in [
        NUMBER,
        "02-12-2026",
        SUPPLIER_VKN,
        CUSTOMER_VKN,
        "3.000,00 TL",
        "250,50 TL",
        "3.900,60 TL",
        "Danışmanlık hizmeti",
        "id=\"logo\"",
        "id=\"imza\"",
    ] {
        assert!(html.contains(kept), "{kept} is missing");
    }
    assert_eq!(html.matches("src=\"data:image/png;base64,").count(), 3);
    for note in ["script(s) were not run", "QR code was drawn by Pdfrp", "event handler", "left out"] {
        assert!(info.notes.iter().any(|n| n.contains(note)), "{note}: {:?}", info.notes);
    }
}

#[test]
fn a_document_without_a_stylesheet_is_drawn_with_pdfrp_s_own() {
    let (html, info) = einvoice_html(despatch().as_bytes()).unwrap();
    assert!(!info.own_stylesheet);
    assert_eq!(info.kind, Some(EInvoiceKind::DespatchAdvice));
    for kept in ["e-İrsaliye", "IRS2026000000007", "Kuru kayısı", "12,5", "KGM", "Deneme Yazılım A.Ş.", "9876543217"] {
        assert!(html.contains(kept), "{kept} is missing");
    }
    let (html, info) = einvoice_html(invoice(None).as_bytes()).unwrap();
    assert!(!info.own_stylesheet && info.qr.is_none());
    for kept in ["e-Fatura", NUMBER, "3.900,60", "Ödenecek Tutar", "Hesaplanan KDV (%20)", "Yazılım lisansı"] {
        assert!(html.contains(kept), "{kept} is missing");
    }
    // An amount and its currency stand apart, with a no-break space ("3.900,60 TRY"), as are a
    // quantity and its unit; an earlier build wrote "3.900,60TRY".
    for spaced in ["3.900,60\u{a0}TRY", "650,10\u{a0}TRY", "2\u{a0}C62"] {
        assert!(html.contains(spaced), "{spaced:?} is missing");
    }
    assert!(!html.contains("3.900,60TRY"));
}

/// Pdfrp's own layout writes the slash only between a district and a city: the supplier's
/// "Kadıköy / İstanbul", the customer's (no district) "Ankara", never "/ Ankara".
#[test]
fn pdfrp_s_own_layout_writes_no_slash_without_a_district() {
    let (html, _) = einvoice_html(invoice(None).as_bytes()).unwrap();
    assert!(html.contains("<div>Kadıköy / İstanbul</div>"), "the supplier's district and city");
    assert!(html.contains("<div>Ankara</div>"), "the customer's city alone");
    assert!(!html.contains("/ Ankara") && !html.contains("İstanbul </div>"), "no slash before a city, no space after it");
    // A postal code follows the city; alone it stands alone.
    let with_zone = invoice(None).replace("<cbc:CityName>Ankara</cbc:CityName>", "<cbc:CityName>Ankara</cbc:CityName><cbc:PostalZone>06100</cbc:PostalZone>");
    let (html, _) = einvoice_html(with_zone.as_bytes()).unwrap();
    assert!(html.contains("<div>Ankara 06100</div>"), "the city and its postal code");
}

#[test]
fn hostile_documents_and_stylesheets() {
    // External entities: the document's DTD is refused.
    let xxe = invoice(None).replacen("<Invoice ", "<!DOCTYPE Invoice [<!ENTITY x SYSTEM \"file:///C:/Windows/win.ini\">]><Invoice ", 1);
    assert!(einvoice_html(xxe.as_bytes()).is_err());
    // A stylesheet that reads another file, includes another stylesheet or calls a script: the
    // document is drawn with Pdfrp's layout, and the note says why.
    for (bad, why) in
        [(r#"<xsl:value-of select="document('file:///C:/Windows/win.ini')"/>"#, "document()"), (r#"<xsl:value-of select="js:run()"/>"#, "js:run()")]
    {
        let sheet = test_stylesheet(false).replace("<h1>e-FATURA</h1>", bad).replace("xmlns:n1=", "xmlns:js=\"urn:js\" xmlns:n1=");
        let (html, info) = einvoice_html(invoice(Some(&sheet)).as_bytes()).unwrap();
        assert!(!info.own_stylesheet);
        assert!(info.notes.iter().any(|n| n.contains(why)), "{why}: {:?}", info.notes);
        assert!(html.contains(NUMBER));
    }
    let include = test_stylesheet(false).replace("<xsl:output ", "<xsl:include href=\"file:///C:/x.xsl\"/><xsl:output ");
    let (_, info) = einvoice_html(invoice(Some(&include)).as_bytes()).unwrap();
    assert!(!info.own_stylesheet && info.notes.iter().any(|n| n.contains("xsl:include")), "{:?}", info.notes);
    // Not base64, or not a UBL document, or too large.
    let garbage = invoice(Some("x")).replace("eA==", "@@@@");
    let (_, info) = einvoice_html(garbage.as_bytes()).unwrap();
    assert!(info.notes.iter().any(|n| n.contains("base64")), "{:?}", info.notes);
    assert!(einvoice_html(b"<?xml version=\"1.0\"?><root/>").is_err());
    let huge = vec![b' '; MAX_EINVOICE + 1];
    assert!(matches!(einvoice_html(&huge), Err(CreateError::Invalid(m)) if m.contains("larger than")));
}

#[test]
fn the_qr_code_png_holds_exactly_the_modules_for_its_text() {
    let text = expected_qr();
    let (bytes, side) = qr::png(&text).unwrap();
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    let mut reader = decoder.read_info().unwrap();
    let mut pixels = vec![0u8; reader.output_buffer_size().unwrap()];
    reader.next_frame(&mut pixels).unwrap();
    let modules = qr::modules(&text).unwrap();
    let n = modules.len();
    assert_eq!(side, (n + 2 * qr::BORDER) * qr::MODULE);
    for (y, row) in modules.iter().enumerate() {
        for (x, dark) in row.iter().enumerate() {
            let px = pixels[((y + qr::BORDER) * qr::MODULE + qr::MODULE / 2) * side + (x + qr::BORDER) * qr::MODULE + qr::MODULE / 2];
            assert_eq!(px < 128, *dark, "module {x},{y}");
        }
    }
    // The quiet zone is white.
    assert!(pixels[..side * qr::BORDER * qr::MODULE].iter().all(|p| *p == 255));
}
