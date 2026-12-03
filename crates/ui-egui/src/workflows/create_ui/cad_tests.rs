//! Pdfrp 2.0.0: DWG and DXF drawings in the app: one opens as a new, unsaved PDF whose tab says
//! what it is, the drawing settings follow Preferences, and Combine takes drawings. Made-up
//! drawings (migez-dwg's `samples`).

use migez_dwg::samples;

use crate::MigezApp;

fn english() -> MigezApp {
    let mut app = MigezApp::new();
    app.set_option("language", "en").unwrap();
    app
}

#[test]
fn a_drawing_opens_as_a_new_pdf_whose_tab_says_what_it_is() {
    let mut app = english();
    app.open_bytes("plan.dwg", None, samples::plan()).unwrap();
    assert_eq!(app.views.len(), 1);
    let doc = app.session.get(app.views[0].id).unwrap();
    assert_eq!(doc.name, "plan.pdf");
    assert!(doc.path.is_none(), "a new, unsaved PDF: the drawing stays as it is");
    let said = app.views[0].converted_note.clone().unwrap_or_default();
    assert!(said.starts_with("plan.dwg was converted from a DWG or DXF drawing into a new PDF."), "{said}");
    assert!(said.contains(migez_engine::CAD_NOTE), "{said}");
    // What the conversion assumed: the layer that doesn't plot, model space on A3.
    assert!(said.contains("1 layer(s) that don't plot (set not to plot, or Defpoints) were left out."), "{said}");
    assert!(said.contains("model space was fitted on an A3 page"), "{said}");
    // `--converted-note off` closes the strip as its × does; `on` shows it again.
    app.set_option("converted-note", "off").unwrap();
    assert!(app.views[0].converted_note_dismissed && app.views[0].converted_note.is_some());
    app.set_option("converted-note", "on").unwrap();
    assert!(!app.views[0].converted_note_dismissed);
    // A DXF too.
    app.open_bytes("cephe.dxf", None, samples::dxf()).unwrap();
    assert_eq!(app.session.get(app.views[1].id).unwrap().name, "cephe.pdf");
}

#[test]
fn the_drawing_settings_are_kept_with_the_preferences() {
    let mut app = english();
    let mut settings = app.session.cad_settings();
    settings.monochrome = true;
    settings.turkish_letters = false;
    app.session.set_cad_settings(settings);
    let saved = app.persist();
    let mut again = english();
    again.restore(&saved);
    assert_eq!(again.session.cad_settings(), settings);
}

#[test]
fn combine_takes_drawings_and_says_what_they_become() {
    let mut app = english();
    app.stage_combine(vec![("plan.dwg".into(), samples::plan()), ("cephe.dxf".into(), samples::dxf())]);
    assert_eq!(app.combine_draft.len(), 2);
    assert!(app.combine_draft.iter().all(|f| f.problem.is_none() && f.pages > 0), "both become PDFs");
    for f in &app.combine_draft {
        assert!(f.notes.iter().any(|n| n == migez_engine::CAD_NOTE), "{:?}", f.notes);
    }
}
