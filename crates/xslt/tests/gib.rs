//! The Revenue Administration's (GİB) UBL-TR package: every sample document transformed with the
//! stylesheet it embeds, or else with the package's own stylesheet for its kind, and a survey of
//! what the stylesheets use. The package is not in this repository (its licence is not known):
//! set `MIGEZ_EFATURA_DIR` to its `xml` folder to run this; without it the test says so and passes.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use base64::Engine;

fn dir() -> Option<PathBuf> {
    let d = PathBuf::from(std::env::var_os("MIGEZ_EFATURA_DIR")?);
    d.is_dir().then_some(d)
}

/// The stylesheet a document embeds (`cac:AdditionalDocumentReference` ▸ `cbc:EmbeddedDocumentBinaryObject`
/// named `*.xslt`), decoded.
fn embedded(xml: &str) -> Option<String> {
    let doc = roxmltree::Document::parse(xml).ok()?;
    let object = doc.descendants().find(|n| {
        n.tag_name().name() == "EmbeddedDocumentBinaryObject" && n.attribute("filename").is_some_and(|f| f.to_ascii_lowercase().ends_with(".xslt"))
    })?;
    let text: String = object.text()?.chars().filter(|c| !c.is_whitespace()).collect();
    let bytes = base64::engine::general_purpose::STANDARD.decode(text).ok()?;
    let s = String::from_utf8(bytes).ok()?;
    Some(s.trim_start_matches('\u{feff}').to_string())
}

fn fallback(dir: &Path, xml: &str) -> Option<String> {
    let doc = roxmltree::Document::parse(xml).ok()?;
    let file = match doc.root_element().tag_name().name() {
        "Invoice" => "general.xslt",
        "DespatchAdvice" => "irsaliye.xslt",
        "ReceiptAdvice" => "irsaliyeyaniti.xslt",
        "ApplicationResponse" => "appResponse.xslt",
        _ => return None,
    };
    std::fs::read_to_string(dir.join(file)).ok().map(|s| s.trim_start_matches('\u{feff}').to_string())
}

#[test]
fn every_gib_sample_transforms_and_the_survey_lists_what_they_use() {
    let Some(dir) = dir() else {
        eprintln!("skipped: set MIGEZ_EFATURA_DIR to the xml folder of GİB's UBL-TR package");
        return;
    };
    let mut entries: Vec<PathBuf> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).collect();
    entries.sort();
    let mut elements: BTreeMap<String, usize> = BTreeMap::new();
    let mut functions: BTreeMap<String, usize> = BTreeMap::new();
    let mut surveyed = std::collections::HashSet::new();
    let mut failures = Vec::new();
    let mut done = 0;
    for path in entries.iter().filter(|p| p.extension().is_some_and(|e| e == "xml")) {
        let xml = std::fs::read_to_string(path).unwrap();
        let xml = xml.trim_start_matches('\u{feff}');
        let (sheet, from) = match embedded(xml) {
            Some(s) => (s, "embedded"),
            None => match fallback(&dir, xml) {
                Some(s) => (s, "package"),
                None => {
                    failures.push(format!("{}: no stylesheet", path.display()));
                    continue;
                }
            },
        };
        if surveyed.insert(sheet.len()) {
            let u = migez_xslt::usage(&sheet).unwrap();
            for (k, v) in u.elements {
                *elements.entry(k).or_default() += v;
            }
            for (k, v) in u.functions {
                *functions.entry(k).or_default() += v;
            }
        }
        let start = std::time::Instant::now();
        match migez_xslt::transform(xml, &sheet, &migez_xslt::Limits::default()) {
            Ok(t) => {
                let html = t.serialize();
                done += 1;
                println!("{:<40} {from:<9} {:>8} B html, {:?}", path.file_name().unwrap().to_string_lossy(), html.len(), start.elapsed());
            }
            Err(e) => failures.push(format!("{} ({from}): {e}", path.display())),
        }
    }
    println!("=== XSLT elements used: {elements:?}");
    println!("=== functions used: {functions:?}");
    assert!(failures.is_empty(), "{} failed:\n{}", failures.len(), failures.join("\n"));
    assert!(done >= 30, "only {done} documents");
}
