//! Pdfrp 2.0.0: e-invoice XML files in the app: one opens as a new, unsaved PDF whose tab says
//! what it is, and Combine takes them. Made-up documents (migez-create's `samples`); without an
//! installed Edge, Chrome or Chromium the tests say so and pass.

use migez_create::einvoice_samples as samples;

use crate::MigezApp;

fn english() -> MigezApp {
    let mut app = MigezApp::new();
    app.set_option("language", "en").unwrap();
    app
}

fn have_browser() -> bool {
    let found = migez_create::einvoice_browser();
    if found.is_none() {
        eprintln!("skipped: no Edge, Chrome or Chromium is installed");
    }
    found.is_some()
}

#[test]
fn an_e_invoice_opens_as_a_new_pdf_whose_tab_says_what_it_is() {
    if !have_browser() {
        return;
    }
    let mut app = english();
    app.open_bytes("fatura.xml", None, samples::invoice(Some(&samples::test_stylesheet(true))).into_bytes()).unwrap();
    assert_eq!(app.views.len(), 1);
    let doc = app.session.get(app.views[0].id).unwrap();
    assert_eq!(doc.name, "fatura.pdf");
    assert!(doc.path.is_none(), "a new, unsaved PDF: the XML file stays as it is");
    let said = app.views[0].converted_note.clone().unwrap_or_default();
    assert!(said.starts_with("fatura.xml was converted from an e-document XML file into a new PDF."), "{said}");
    assert!(said.ends_with(migez_engine::EINVOICE_NOTE), "its own stylesheet drew it: {said}");
    // A document without a stylesheet is drawn with Pdfrp's layout, and the note says so.
    app.open_bytes("irsaliye.xml", None, samples::despatch().into_bytes()).unwrap();
    let said = app.views[1].converted_note.clone().unwrap_or_default();
    assert!(said.contains(migez_engine::EINVOICE_NOTE) && said.ends_with(migez_engine::EINVOICE_FALLBACK_NOTE), "{said}");
}

/// Create ▸ Multiple files can't take an e-invoice yet: it is left out, and the notice says why and
/// where it converts (File ▸ Open), among other files, alone and when each becomes its own PDF; in
/// Turkish too, with the catalogs. Refused before any browser starts, so none is needed.
#[test]
fn create_multiple_says_why_an_e_invoice_is_left_out() {
    const WHY: &str = "fatura.xml: e-invoice XML files can't be added here yet; open it with File ▸ Open, which converts it to a PDF";
    const WHY_TR: &str = "fatura.xml: e-Belge XML dosyaları buraya henüz eklenemiyor; Dosya menüsündeki Aç ile açın, PDF'ye dönüştürülür";
    let toast = |app: &MigezApp| app.toast.as_ref().map(|(m, _)| m.clone()).unwrap_or_default();
    let invoice = || samples::invoice(None).into_bytes();
    let mut app = english();
    let pdf = app.session.create_from_text("a", "from a pdf").unwrap().to_vec();
    app.stage_create_multiple(vec![Ok(("a.pdf".into(), pdf.clone())), Ok(("fatura.xml".into(), invoice()))]);
    assert_eq!(app.views.len(), 1, "the PDF is combined");
    assert_eq!(toast(&app), format!("Created a PDF from 1 files; left out: {WHY}"));
    // The e-invoice alone: nothing opens, and the notice still says why.
    let mut app = english();
    app.stage_create_multiple(vec![Ok(("fatura.xml".into(), invoice()))]);
    assert!(app.views.is_empty());
    assert_eq!(toast(&app), format!("Left out: {WHY}"));
    // Any other file that can't be made a PDF is named, as before.
    let mut app = english();
    app.stage_create_multiple(vec![Ok(("report.docx".into(), b"PK\x03\x04".to_vec()))]);
    assert_eq!(toast(&app), "None of those files can be made into a PDF; use PDFs, images or .txt files");
    // One PDF per file: the same reason.
    let mut app = english();
    app.stage_create_separate(vec![Ok(("fatura.xml".into(), invoice()))], None);
    assert_eq!(toast(&app), format!("Left out: {WHY}"));
    if !crate::i18n::catalogs_embedded() {
        eprintln!("skipping the Turkish part: built without craft-i18n (set MIGEZ_I18N_DIR)");
        return;
    }
    // The shell sets the interface language each frame; here, directly (per thread).
    let (mut with_pdf, mut alone) = (MigezApp::new(), MigezApp::new());
    let previous = crate::i18n::current();
    crate::i18n::set_current(crate::i18n::Lang::from_code("tr").expect("registered"));
    with_pdf.stage_create_multiple(vec![Ok(("a.pdf".into(), pdf)), Ok(("fatura.xml".into(), invoice()))]);
    alone.stage_create_multiple(vec![Ok(("fatura.xml".into(), invoice()))]);
    crate::i18n::set_current(previous);
    let (combined, alone) = (toast(&with_pdf), toast(&alone));
    assert_eq!(combined, format!("1 dosyadan bir PDF oluşturuldu; hariç tutulanlar: {WHY_TR}"));
    assert_eq!(alone, format!("Dışarıda bırakılanlar: {WHY_TR}"));
}

#[test]
fn combine_takes_e_invoices_and_says_what_they_become() {
    if !have_browser() {
        return;
    }
    let mut app = english();
    app.stage_combine(vec![("fatura.xml".into(), samples::invoice(None).into_bytes()), ("irsaliye.xml".into(), samples::despatch().into_bytes())]);
    assert_eq!(app.combine_draft.len(), 2);
    assert!(app.combine_draft.iter().all(|f| f.problem.is_none() && f.pages > 0), "both become PDFs");
    for f in &app.combine_draft {
        assert!(f.notes.iter().any(|n| n == migez_engine::EINVOICE_NOTE), "{:?}", f.notes);
    }
}
