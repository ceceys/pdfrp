//! `cargo run -p migez-dwg --release --example dwg2pdf -- [--mono] [--out-dir DIR] <drawings or folders…>`
//!
//! Converts DWG and DXF drawings with migez-dwg and prints a Markdown table: pages, read-and-draw
//! time, PDF size, layers and notes. Writes the PDFs only with `--out-dir`. A developer's tool for
//! checking a set of drawings locally (the drawings stay where they are; nothing is committed).

use std::path::{Path, PathBuf};
use std::time::Instant;

use migez_dwg::{CadOptions, Colors, cad_to_pdf, is_cad};

fn main() {
    let mut options = CadOptions::default();
    let mut out_dir: Option<PathBuf> = None;
    let mut inputs = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--mono" => options.colors = Colors::Monochrome,
            "--out-dir" => out_dir = args.next().map(PathBuf::from),
            _ => inputs.push(PathBuf::from(arg)),
        }
    }
    let mut files = Vec::new();
    for input in inputs {
        if input.is_dir() {
            let mut found: Vec<PathBuf> = std::fs::read_dir(&input).into_iter().flatten().flatten().map(|e| e.path()).collect();
            found.sort();
            files.extend(found);
        } else {
            files.push(input);
        }
    }
    println!("| File | Result | Pages | Page sizes (mm) | Time (ms) | PDF (bytes) | Layers | Notes |");
    println!("|---|---|---:|---|---:|---:|---:|---|");
    let (mut done, mut tried) = (0, 0);
    for path in files {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let Ok(bytes) = std::fs::read(&path) else { continue };
        if !is_cad(&name, &bytes) {
            continue;
        }
        tried += 1;
        let started = Instant::now();
        let made = cad_to_pdf(&name, &bytes, &options);
        let pdf = made.as_ref().ok().and_then(|(doc, _)| migez_cos::write_full(doc, &migez_cos::SaveOptions::default()).ok());
        let ms = started.elapsed().as_secs_f64() * 1000.0;
        match (made, pdf) {
            (Ok((_, info)), Some(pdf)) => {
                done += 1;
                let sizes: Vec<String> =
                    info.pages.iter().map(|p| format!("{}×{}{}", p.width_mm, p.height_mm, if p.fitted { " fitted" } else { "" })).collect();
                let notes: Vec<String> = info.notes.iter().map(ToString::to_string).collect();
                println!(
                    "| {name} | ok | {} | {} | {ms:.0} | {} | {} | {} |",
                    info.pages.len(),
                    sizes.join(", "),
                    pdf.len(),
                    info.layers,
                    notes.join(" ")
                );
                if let Some(dir) = &out_dir {
                    let _ = std::fs::create_dir_all(dir);
                    let _ = std::fs::write(dir.join(Path::new(&name).with_extension("pdf")), &pdf);
                }
            }
            (Err(e), _) => println!("| {name} | {e} | | | {ms:.0} | | | |"),
            (Ok(_), None) => println!("| {name} | the PDF could not be written | | | {ms:.0} | | | |"),
        }
    }
    println!("\n{done} of {tried} converted.");
}
