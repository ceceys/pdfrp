//! Pdfrp 2.0.0: DWG and DXF drawings converted to PDF and read back with Pdfrp's own text
//! extraction. The drawings are made up in code (migez-dwg's `samples`).
#![cfg(not(target_arch = "wasm32"))]

use std::sync::Arc;

use migez_dwg::samples;

use crate::tests::page_texts;
use crate::{CadSettings, EditError, Session, SourceKind};

/// `bytes` named `name` converted as File ▸ Open converts it, opened: its page texts.
fn converted_text(s: &mut Session, name: &str, bytes: &[u8]) -> Vec<String> {
    let (kind, pdf) = s.convert_to_pdf(name, &Arc::new(bytes.to_vec())).unwrap_or_else(|e| panic!("{name}: {e}"));
    assert_eq!(kind, SourceKind::Cad, "{name}");
    let id = s.open_new(format!("{name}.pdf"), pdf).unwrap();
    page_texts(s, id)
}

#[test]
fn drawings_are_told_apart_by_name_and_signature() {
    assert_eq!(crate::source_kind("plan.dwg", &samples::plan()), Some(SourceKind::Cad));
    assert_eq!(crate::source_kind("cephe.DXF", &samples::dxf()), Some(SourceKind::Cad));
    assert_eq!(crate::source_kind("plan.dat", &samples::plan()), None, "the name says what it is");
    assert_eq!(crate::source_kind("notes.dwg", b"hello"), None, "and so do the bytes");
    assert_eq!(crate::CAD_EXTENSIONS, migez_dwg::CAD_EXTENSIONS);
    assert!(crate::CAD_EXTENSIONS.iter().all(|e| crate::CONVERTIBLE.contains(e)));
}

#[test]
fn a_drawing_becomes_a_pdf_whose_turkish_text_extracts_as_written() {
    let mut s = Session::new();
    let texts = converted_text(&mut s, "plan.dwg", &samples::plan()).join("\n");
    for t in samples::TEXTS.iter().chain(samples::MTEXT.iter()) {
        assert!(texts.contains(t), "{t:?} not in {texts}");
    }
    assert!(!texts.contains(samples::HIDDEN_TEXT) && !texts.contains(samples::UNPLOTTED_TEXT), "{texts}");
    let texts = converted_text(&mut s, "cephe.dxf", &samples::dxf()).join("\n");
    assert!(texts.contains(samples::DXF_TEXT), "{texts}");
    let texts = converted_text(&mut s, "pafta.dwg", &samples::layout()).join("\n");
    assert!(texts.contains(samples::TITLE) && texts.contains(samples::TEXTS[0]), "{texts}");
}

#[test]
fn the_session_converts_with_its_drawing_settings() {
    let mut s = Session::new();
    assert_eq!(s.cad_settings(), CadSettings { monochrome: false, turkish_letters: true });
    let (colour, info) = s.create_from_cad("plan.dwg", &samples::plan()).unwrap();
    assert_eq!(info.pages.len(), 1);
    assert_eq!(info.layers, samples::LAYERS.len());
    s.set_cad_settings(CadSettings { monochrome: true, ..s.cad_settings() });
    let (mono, _) = s.create_from_cad("plan.dwg", &samples::plan()).unwrap();
    assert_ne!(colour, mono);
    // The open worker's context carries them.
    let (from_context, _) = s.open_context().cad_to_pdf("plan.dwg", &samples::plan()).unwrap();
    assert_eq!(from_context.len(), mono.len());
    assert_eq!(CadSettings::default().with_colors_name("mono"), Some(CadSettings { monochrome: true, turkish_letters: true }));
    assert_eq!(CadSettings::default().with_colors_name("pink"), None);
}

#[test]
fn drawings_that_cant_be_converted_say_why() {
    let s = Session::new();
    let say = |name: &str, bytes: &[u8]| match s.convert_to_pdf(name, &Arc::new(bytes.to_vec())) {
        Err(EditError::Source(m)) => m,
        other => panic!("{name}: {other:?}"),
    };
    assert_eq!(say("bozuk.dwg", b"AC1015 this is not a drawing"), "bozuk.dwg: the drawing could not be read; the file may be damaged");
    let empty = samples::empty();
    assert_eq!(say("bos.dwg", &empty), "bos.dwg: the drawing is empty; there is nothing in it to draw");
    // On the frame thread (Insert Pages, Create ▸ Multiple files) a drawing is refused.
    let inline = s.convert_to_pdf_inline("plan.dwg", &Arc::new(samples::plan())).unwrap_err().to_string();
    assert!(inline.contains("DWG and DXF drawings can't be added here yet"), "{inline}");
}
