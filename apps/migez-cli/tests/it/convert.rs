//! Pdfrp: `convert` makes a new PDF of a UDF file, and says first, on standard error, what the
//! PDF is not. The files are the synthetic ones of the engine's tests (made-up text only).

use std::path::PathBuf;
use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_migez-cli");

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../crates/engine/tests/data/udf").join(name)
}

#[test]
fn convert_writes_a_pdf_of_a_udf_file_and_warns_of_its_signature_first() {
    let dir = std::env::temp_dir().join(format!("migez-cli-convert-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for (file, signed) in [("01-dilekce-iki-yana-imzali.udf", true), ("02-dar-kenar-listeler.udf", false)] {
        let out = dir.join(file.replace(".udf", ".pdf"));
        let output = Command::new(BIN).arg("convert").arg(fixture(file)).arg("--out").arg(&out).output().unwrap();
        let err = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{err}");
        assert!(std::fs::read(&out).unwrap().starts_with(b"%PDF-"));
        let first = err.lines().next().unwrap_or_default();
        assert!(first.contains("The appearance may differ from how it looks in the UYAP Document Editor."), "{err}");
        assert_eq!(first.contains("Pdfrp does not verify the signature and does not carry it over to the PDF"), signed, "{err}");
        let text = Command::new(BIN).arg("text").arg(&out).output().unwrap();
        assert!(String::from_utf8_lossy(&text.stdout).contains("ÇĞİÖŞÜçğıöşü"), "{file}: the Turkish letters read back");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// Pdfrp 2.0.0: an e-invoice XML file that can't be converted (a DTD, which is refused) fails with
/// why, and standard error doesn't say what the PDF is: there is none. No browser is needed, the
/// document is refused before one would start.
#[test]
fn convert_says_nothing_of_a_pdf_when_an_e_invoice_fails() {
    let dir = std::env::temp_dir().join(format!("migez-cli-einvoice-fails-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let input = dir.join("bozuk.xml");
    std::fs::write(
        &input,
        "<?xml version=\"1.0\"?>\n<!DOCTYPE Invoice [<!ENTITY x \"y\">]>\n\
         <Invoice xmlns=\"urn:oasis:names:specification:ubl:schema:xsd:Invoice-2\">&x;</Invoice>\n",
    )
    .unwrap();
    let out = dir.join("bozuk.pdf");
    let output = Command::new(BIN).arg("convert").arg(&input).arg("--out").arg(&out).output().unwrap();
    let err = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{err}");
    assert!(err.contains("bozuk.xml"), "the error names the file: {err}");
    assert!(!err.contains("This PDF is a rendering"), "no PDF, no note about one: {err}");
    assert!(!out.exists(), "nothing written");
    std::fs::remove_dir_all(dir).unwrap();
}

/// Pdfrp 2.0.0: an e-invoice XML file converts alone (`convert`, the note first on standard error,
/// once the PDF is written) and in a folder (`batch --steps convert`). Made-up documents; needs an
/// installed Edge, Chrome or Chromium, else says so and passes.
#[test]
fn convert_and_batch_print_e_invoices() {
    use migez_create::einvoice_samples as samples;
    if migez_create::einvoice_browser().is_none() {
        eprintln!("skipped: no Edge, Chrome or Chromium is installed");
        return;
    }
    let dir = std::env::temp_dir().join(format!("migez-cli-einvoice-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let inputs = dir.join("faturalar");
    std::fs::create_dir_all(&inputs).unwrap();
    std::fs::write(inputs.join("fatura.xml"), samples::invoice(Some(&samples::test_stylesheet(true)))).unwrap();
    std::fs::write(inputs.join("irsaliye.xml"), samples::despatch()).unwrap();
    let out = dir.join("fatura.pdf");
    let output = Command::new(BIN).arg("convert").arg(inputs.join("fatura.xml")).arg("--out").arg(&out).output().unwrap();
    let err = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{err}");
    assert!(err.lines().next().unwrap_or_default().contains("This PDF is a rendering Pdfrp made from the XML file"), "{err}");
    assert!(err.contains("script(s) were not run"), "{err}");
    let text = Command::new(BIN).arg("text").arg(&out).output().unwrap();
    let text = String::from_utf8_lossy(&text.stdout);
    assert!(text.contains(samples::NUMBER) && text.contains("3.900,60") && !text.contains("JS-CALISTI"), "{text}");
    // A folder: both documents become PDFs.
    let batch = Command::new(BIN).args(["batch", "faturalar", "--root"]).arg(&dir).args(["--steps", "convert", "--out-dir", "pdf"]).output().unwrap();
    let report = format!("{}{}", String::from_utf8_lossy(&batch.stdout), String::from_utf8_lossy(&batch.stderr));
    assert!(batch.status.success(), "{report}");
    let mut made: Vec<String> = Vec::new();
    let mut stack = vec![dir.join("pdf")];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if std::fs::read(&p).unwrap().starts_with(b"%PDF-") {
                made.push(p.file_name().unwrap().to_string_lossy().into_owned());
            }
        }
    }
    made.sort();
    assert_eq!(made, ["fatura.pdf", "irsaliye.pdf"], "{report}");
    std::fs::remove_dir_all(dir).unwrap();
}

/// Pdfrp 2.0.0: a DWG or DXF drawing converts alone (`convert`, the note first on standard error,
/// then what was assumed or left out, in black only with `--cad-colors monochrome`) and in a folder
/// (`batch --steps convert`). Made-up drawings; the text reads back in Turkish.
#[test]
fn convert_and_batch_drawings() {
    use migez_dwg::samples;
    let dir = std::env::temp_dir().join(format!("migez-cli-cad-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let inputs = dir.join("cizimler");
    std::fs::create_dir_all(&inputs).unwrap();
    std::fs::write(inputs.join("plan.dwg"), samples::plan()).unwrap();
    std::fs::write(inputs.join("cephe.dxf"), samples::dxf()).unwrap();
    let out = dir.join("plan.pdf");
    let output =
        Command::new(BIN).arg("convert").arg(inputs.join("plan.dwg")).arg("--out").arg(&out).args(["--cad-colors", "monochrome"]).output().unwrap();
    let err = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{err}");
    assert!(err.lines().next().unwrap_or_default().contains("Pdfrp drew this PDF from the drawing as it reads it"), "{err}");
    assert!(err.contains("DWG AutoCAD 2000 (AC1015), 5 layer(s)") && err.contains("page Model: 420 x 297 mm, fitted to the paper"), "{err}");
    let text = Command::new(BIN).arg("text").arg(&out).output().unwrap();
    let text = String::from_utf8_lossy(&text.stdout);
    assert!(text.contains(samples::TEXTS[0]) && text.contains(samples::MTEXT[1]), "{text}");
    let bad = Command::new(BIN).arg("convert").arg(inputs.join("plan.dwg")).arg("--out").arg(&out).args(["--cad-colors", "pink"]).output().unwrap();
    assert!(!bad.status.success() && String::from_utf8_lossy(&bad.stderr).contains("expected color or monochrome"));
    // A drawing that can't be read says only why: what the PDF is is said once there is one.
    let damaged = dir.join("bozuk.dwg");
    std::fs::write(&damaged, b"AC1015 this is not a drawing").unwrap();
    let failed = Command::new(BIN).arg("convert").arg(&damaged).arg("--out").arg(dir.join("bozuk.pdf")).output().unwrap();
    let said = String::from_utf8_lossy(&failed.stderr);
    assert!(!failed.status.success() && said.contains("the file may be damaged"), "{said}");
    assert!(!said.contains("Pdfrp drew this PDF") && !dir.join("bozuk.pdf").exists(), "{said}");
    // A folder: both drawings become PDFs.
    let batch = Command::new(BIN).args(["batch", "cizimler", "--root"]).arg(&dir).args(["--steps", "convert", "--out-dir", "pdf"]).output().unwrap();
    let report = format!("{}{}", String::from_utf8_lossy(&batch.stdout), String::from_utf8_lossy(&batch.stderr));
    assert!(batch.status.success(), "{report}");
    for name in ["plan.pdf", "cephe.pdf"] {
        let found =
            walk(&dir.join("pdf")).into_iter().any(|p| p.file_name().is_some_and(|n| n == name) && std::fs::read(&p).unwrap().starts_with(b"%PDF-"));
        assert!(found, "{name}: {report}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

fn walk(dir: &std::path::Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() { stack.push(p) } else { out.push(p) }
        }
    }
    out
}
