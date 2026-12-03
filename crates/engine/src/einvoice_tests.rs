//! Pdfrp 2.0.0: UBL-TR e-invoices converted to PDF through the installed browser and read back.
//! The documents are made up (migez-create's `samples`); GİB's sample package runs too when
//! `MIGEZ_EFATURA_DIR` points at its `xml` folder (it is not in the repository). Without an
//! installed Edge, Chrome or Chromium these tests say so and pass.
#![cfg(not(target_arch = "wasm32"))]

use std::sync::Arc;

use migez_create::einvoice_qr as qr;
use migez_create::einvoice_samples as samples;

use crate::tests::page_texts;
use crate::{DocId, Session, SourceKind};

fn have_browser() -> bool {
    let found = migez_create::einvoice_browser();
    if found.is_none() {
        eprintln!("skipped: no Edge, Chrome or Chromium is installed");
    }
    found.is_some()
}

/// `bytes` named `name` converted as File ▸ Open converts it, opened: (session, id, page texts, PDF).
fn convert(name: &str, bytes: &[u8]) -> (Session, DocId, Vec<String>, Arc<Vec<u8>>) {
    let mut s = Session::new();
    let (kind, pdf) = s.convert_to_pdf(name, &Arc::new(bytes.to_vec())).unwrap_or_else(|e| panic!("{name}: {e}"));
    assert_eq!(kind, SourceKind::EInvoice, "{name}");
    let id = s.open_new(name.replace(".xml", ".pdf"), pdf.clone()).unwrap();
    let texts = page_texts(&s, id);
    (s, id, texts, pdf)
}

/// The PDF's images, decoded to RGB.
fn images(pdf: &Arc<Vec<u8>>) -> Vec<image::RgbImage> {
    let doc = migez_cos::Document::open(pdf.clone()).unwrap();
    let pages: Vec<usize> = (0..64).collect();
    migez_create::extract_images(&doc, &pages, 1).images.iter().filter_map(|i| image::load_from_memory(&i.data).ok()).map(|i| i.to_rgb8()).collect()
}

/// Whether one of `images` is the QR code for `text`, module for module: sampled at each module's
/// centre, whatever size the browser stored it at.
fn has_qr(images: &[image::RgbImage], text: &str) -> bool {
    let modules = qr::modules(text).unwrap();
    let n = modules.len();
    let span = (n + 2 * qr::BORDER) as f64;
    images.iter().any(|img| {
        if img.width() != img.height() || (img.width() as f64) < span {
            return false;
        }
        let px = img.width() as f64 / span;
        modules.iter().enumerate().all(|(y, row)| {
            row.iter().enumerate().all(|(x, dark)| {
                let cx = ((x + qr::BORDER) as f64 + 0.5) * px;
                let cy = ((y + qr::BORDER) as f64 + 0.5) * px;
                let p = img.get_pixel(cx as u32, cy as u32);
                (p[0] < 128) == *dark
            })
        })
    })
}

/// Whether one of `images` is mostly the colour `rgb`.
fn has_colour(images: &[image::RgbImage], rgb: [u8; 3]) -> bool {
    images.iter().any(|img| {
        let p = img.get_pixel(img.width() / 2, img.height() / 2);
        p.0.iter().zip(rgb).all(|(a, b)| a.abs_diff(b) < 24)
    })
}

#[test]
fn the_browser_runs_no_script_and_fetches_nothing() {
    if !have_browser() {
        return;
    }
    // A local listener stands in for any server: the page names it for an image, a style sheet
    // and a frame, and nothing may connect. The page has no policy of its own: this is the
    // browser's switches alone.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let html = format!(
        "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><link rel=\"stylesheet\" href=\"http://127.0.0.1:{port}/a.css\"></head><body>\
         <p>Merhaba dünya</p><script>document.write('JS-CALISTI');</script><img src=\"http://127.0.0.1:{port}/x.png\">\
         <img src=\"http://pdfrp-deneme.invalid/y.png\"><iframe src=\"http://127.0.0.1:{port}/f\"></iframe></body></html>"
    );
    let pdf = migez_create::print_html(&html).unwrap();
    listener.set_nonblocking(true).unwrap();
    assert!(matches!(listener.accept(), Err(e) if e.kind() == std::io::ErrorKind::WouldBlock), "the browser connected to the listener");
    let mut s = Session::new();
    let id = s.open_new("page.pdf".to_string(), Arc::new(pdf)).unwrap();
    let text = page_texts(&s, id).join("\n");
    assert!(text.contains("Merhaba dünya"), "{text}");
    assert!(!text.contains("JS-CALISTI"), "the script ran: {text}");
}

#[test]
fn a_made_up_invoice_shows_its_facts_logo_signature_and_qr_code() {
    if !have_browser() {
        return;
    }
    let xml = samples::invoice(Some(&samples::test_stylesheet(true)));
    let (_, _, texts, pdf) = convert("fatura.xml", xml.as_bytes());
    let text = texts.join("\n");
    for kept in [samples::NUMBER, "02-12-2026", samples::SUPPLIER_VKN, samples::CUSTOMER_VKN, "3.000,00", "250,50", "3.900,60", "Danışmanlık hizmeti"]
    {
        assert!(text.contains(kept), "{kept} is missing: {text}");
    }
    assert!(!text.contains("JS-CALISTI"), "{text}");
    let imgs = images(&pdf);
    assert!(has_qr(&imgs, &samples::expected_qr()), "no image is the QR code for {}", samples::expected_qr());
    assert!(has_colour(&imgs, samples::LOGO_RGB), "the logo is missing");
    assert!(has_colour(&imgs, samples::SIGNATURE_RGB), "the signature is missing");
}

#[test]
fn a_document_without_a_stylesheet_prints_with_pdfrp_s_layout() {
    if !have_browser() {
        return;
    }
    let (_, _, texts, _) = convert("irsaliye.xml", samples::despatch().as_bytes());
    let text = texts.join("\n");
    for kept in ["e-İrsaliye", "IRS2026000000007", "Kuru kayısı", "12,5"] {
        assert!(text.contains(kept), "{kept} is missing: {text}");
    }
}

fn child<'a, 'i>(n: roxmltree::Node<'a, 'i>, local: &str) -> Option<roxmltree::Node<'a, 'i>> {
    n.children().find(|c| c.tag_name().name() == local)
}

/// The facts a page of GİB's document should show: its number, its supplier's tax number, and
/// for invoices the payable amount and each line's amount as `###.##0,00`.
fn expected_facts(xml: &str) -> (Vec<String>, Option<String>) {
    let doc = roxmltree::Document::parse(xml.trim_start_matches('\u{feff}')).unwrap();
    let root = doc.root_element();
    let mut out = Vec::new();
    if let Some(id) = child(root, "ID").and_then(|n| n.text()) {
        out.push(id.trim().to_string());
    }
    let date = child(root, "IssueDate").and_then(|n| n.text()).map(|d| d.trim().to_string());
    let supplier = ["AccountingSupplierParty", "DespatchSupplierParty"].iter().find_map(|p| child(root, p));
    if let Some(vkn) = supplier.and_then(|s| {
        s.descendants().find(|n| n.tag_name().name() == "ID" && matches!(n.attribute("schemeID"), Some("VKN" | "TCKN"))).and_then(|n| n.text())
    }) {
        out.push(vkn.trim().to_string());
    }
    let money = |v: &str| -> Option<String> {
        let x: f64 = v.trim().parse().ok()?;
        let s = format!("{x:.2}");
        let (int, frac) = s.split_once('.')?;
        let digits: Vec<char> = int.chars().collect();
        let mut grouped = String::new();
        for (i, c) in digits.iter().enumerate() {
            if i > 0 && (digits.len() - i).is_multiple_of(3) {
                grouped.push('.');
            }
            grouped.push(*c);
        }
        Some(format!("{grouped},{frac}"))
    };
    if root.tag_name().name() == "Invoice" {
        if let Some(p) = child(root, "LegalMonetaryTotal").and_then(|t| child(t, "PayableAmount")).and_then(|n| n.text()).and_then(money) {
            out.push(p);
        }
        for line in root.children().filter(|c| c.tag_name().name() == "InvoiceLine") {
            if let Some(a) = child(line, "LineExtensionAmount").and_then(|n| n.text()).and_then(money) {
                out.push(a);
            }
        }
    }
    (out, date)
}

#[test]
fn every_gib_sample_document_prints_with_its_facts_and_qr_code() {
    let Some(dir) = std::env::var_os("MIGEZ_EFATURA_DIR").map(std::path::PathBuf::from).filter(|d| d.is_dir()) else {
        eprintln!("skipped: set MIGEZ_EFATURA_DIR to the xml folder of GİB's UBL-TR package");
        return;
    };
    if !have_browser() {
        return;
    }
    let mut files: Vec<_> =
        std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "xml")).collect();
    files.sort();
    let mut problems = Vec::new();
    let (mut qr_codes, mut own) = (0, 0);
    for path in &files {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let bytes = std::fs::read(path).unwrap();
        let (html, info) = migez_create::einvoice_html(&bytes).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(!html.contains("<script"), "{name}");
        let started = std::time::Instant::now();
        let (_, _, texts, pdf) = convert(&name, &bytes);
        let text = texts.join("\n");
        let (facts, date) = expected_facts(&String::from_utf8_lossy(&bytes));
        for f in &facts {
            if !text.contains(f.as_str()) {
                problems.push(format!("{name}: {f:?} is missing"));
            }
        }
        if let Some(d) = date {
            let (y, rest) = d.split_once('-').unwrap_or((&d, ""));
            let (m, day) = rest.split_once('-').unwrap_or(("", ""));
            if ![d.clone(), format!("{day}-{m}-{y}"), format!("{day}.{m}.{y}"), format!("{day}/{m}/{y}")].iter().any(|f| text.contains(f.as_str())) {
                problems.push(format!("{name}: the date {d} is missing"));
            }
        }
        own += usize::from(info.own_stylesheet);
        if let Some(q) = &info.qr {
            qr_codes += 1;
            if !has_qr(&images(&pdf), q) {
                problems.push(format!("{name}: no image is its QR code"));
            }
        }
        println!("{name:<40} {} page(s), own stylesheet {}, QR {}, {:?}", texts.len(), info.own_stylesheet, info.qr.is_some(), started.elapsed());
    }
    assert!(problems.is_empty(), "{} problem(s):\n{}", problems.len(), problems.join("\n"));
    // Every document drawn with its own stylesheet has a QR code (GİB's samples' stylesheets all
    // draw one); Pdfrp's layout draws none.
    assert!(files.len() >= 30 && own >= 10 && qr_codes == own, "{} files, {own} with their own stylesheet, {qr_codes} QR codes", files.len());
}
