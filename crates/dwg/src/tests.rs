use std::time::{Duration, Instant};

use acadrust::entities::hatch::{BoundaryEdge, BoundaryPath, PolylineEdge};
use acadrust::entities::{EntityType, Hatch, HatchPattern, HatchPatternLine, Insert, Line};
use acadrust::tables::linetype::LineTypeElement;
use acadrust::tables::{BlockRecord, LineType};
use acadrust::types::{Vector2, Vector3};
use migez_cos::{Document, Object};

use super::*;

/// A page's decoded content stream.
fn content(doc: &Document, page: usize) -> String {
    let root = doc.root().unwrap();
    let pages = doc.get(root).as_dict().unwrap().reference(b"Pages").unwrap();
    let kids = doc.get(pages).as_dict().unwrap().get(b"Kids").unwrap().as_array().unwrap().clone();
    let page = doc.dict(&kids[page]).unwrap();
    let contents = page.reference(b"Contents").unwrap();
    let object = doc.get(contents);
    let Object::Stream(s) = &*object else { panic!("no content stream") };
    assert_eq!(s.dict.name(b"Filter"), Some(&b"FlateDecode"[..]), "content streams are compressed");
    String::from_utf8_lossy(&s.decoded().unwrap()).into_owned()
}

fn page_dict(doc: &Document, page: usize) -> migez_cos::Dict {
    let root = doc.root().unwrap();
    let pages = doc.get(root).as_dict().unwrap().reference(b"Pages").unwrap();
    let kids = doc.get(pages).as_dict().unwrap().get(b"Kids").unwrap().as_array().unwrap().clone();
    doc.dict(&kids[page]).unwrap()
}

/// The text a page shows, decoded through the faces' encodings: each `Tj` on a line.
fn shown_text(doc: &Document, page: usize) -> Vec<String> {
    let stream = content(doc, page);
    let mut out = Vec::new();
    for line in stream.lines().filter(|l| l.ends_with("Tj ET")) {
        let face = if line.contains("/F2 ") { text::Face::Latin } else { text::Face::Turkish };
        let hex = &line[line.find('<').unwrap() + 1..line.find('>').unwrap()];
        let codes: Vec<u8> = (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap()).collect();
        out.push(codes.iter().map(|&c| char_of(face, c)).collect());
    }
    out
}

fn char_of(face: text::Face, code: u8) -> char {
    (0x20u32..0x3000).filter_map(char::from_u32).find(|&c| face.code(c) == Some(code)).unwrap_or('\u{fffd}')
}

/// The names of the optional content groups the catalogue lists.
fn layer_names(doc: &Document) -> Vec<String> {
    let root = doc.root().unwrap();
    let catalog = doc.get(root).as_dict().unwrap().clone();
    let Some(oc) = catalog.get(b"OCProperties").and_then(Object::as_dict) else { return Vec::new() };
    let order = oc.get(b"D").and_then(Object::as_dict).unwrap().get(b"Order").unwrap().as_array().unwrap().clone();
    order.iter().map(|o| doc.dict(o).unwrap().get(b"Name").unwrap().as_string().unwrap().to_text()).collect()
}

fn options() -> CadOptions {
    CadOptions::default()
}

#[test]
fn drawings_are_recognised_by_name_and_signature() {
    assert!(is_cad("plan.DWG", b"AC1015\0\0\0\0"));
    assert!(is_cad("eski.dwg", b"AC1.50\0\0"));
    assert!(!is_cad("plan.dwg", b"%PDF-1.7"));
    assert!(!is_cad("plan.pdf", b"AC1015\0\0"));
    assert!(is_cad("a.dxf", b"999\ncomment\n  0\nSECTION\n  2\nHEADER\n"));
    assert!(is_cad("b.DXF", b"\xEF\xBB\xBF0\r\nSECTION\r\n"));
    assert!(is_cad("c.dxf", b"AutoCAD Binary DXF\r\n\x1a\0"));
    assert!(!is_cad("d.dxf", b"hello"));
    assert!(!is_cad("e.dwg", b"AC"));
}

#[test]
fn percent_codes_become_their_characters() {
    assert_eq!(text::decode_percent_codes("%%c200 %%p5 30%%d %%%"), "Ø200 ±5 30° %");
    assert_eq!(text::decode_percent_codes("%%uALTI%%u ÇİZİLİ"), "ALTI ÇİZİLİ");
    assert_eq!(text::decode_percent_codes("%%065%%"), "A%%");
    assert_eq!(text::decode_percent_codes("%%x"), "%%x");
    assert_eq!(text::decode_percent_codes("düz"), "düz");
}

#[test]
fn the_turkish_face_draws_turkish_and_the_latin_face_the_letters_it_gives_up() {
    use text::Face;
    assert_eq!(Face::for_text("ŞİŞLİ"), Face::Turkish);
    assert_eq!(Face::for_text("Þórður"), Face::Latin);
    for (code, _, c, base) in text::TURKISH {
        assert_eq!(Face::Turkish.code(c), Some(code));
        assert_eq!(Face::Latin.code(c), None);
        // Widths are the base letter's, from Pdfrp's standard-14 table.
        assert_eq!(Face::Turkish.width(code), Face::Latin.width(Face::Latin.code(base).unwrap()));
    }
    assert_eq!(Face::Turkish.code('Ý'), None);
    assert_eq!(Face::Latin.code('Ý'), Some(0xDD));
    assert_eq!(Face::Turkish.code('€'), Some(0x80));
    assert_eq!(Face::Turkish.code('\u{2300}'), Some(0xD8), "the diameter sign is drawn as Ø");
    let e = text::encode("Ω1", Face::Turkish);
    assert_eq!((e.codes, e.missing, e.first_missing), (b"?1".to_vec(), 1, Some('Ω')));
}

#[test]
fn latin_letters_at_turkish_places_are_read_as_turkish() {
    let mut n = 0;
    assert_eq!(text::turkish_letters("C AKSI KESÝDÝ", &mut n), "C AKSI KESİDİ");
    assert_eq!(n, 2);
}

#[test]
fn a_fill_is_drawn_as_its_outline_not_as_triangles() {
    let at = paint::test_placement();
    // A square of two triangles, wound either way: one loop of four corners.
    let square = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 0.0), (0.0, 10.0), (10.0, 10.0)].map(|(x, y)| Vector3::new(x, y, 0.0));
    let loops = paint::outline(&square, &at);
    assert_eq!(loops.len(), 1, "{loops:?}");
    assert_eq!(loops[0].len(), 4, "{loops:?}");
    // A frame (a square with a square hole) of eight triangles: the outer loop and the hole.
    let o = [(0.0, 0.0), (30.0, 0.0), (30.0, 30.0), (0.0, 30.0)];
    let i = [(10.0, 10.0), (20.0, 10.0), (20.0, 20.0), (10.0, 20.0)];
    let mut frame = Vec::new();
    for k in 0..4 {
        let (a, b, c, d) = (o[k], o[(k + 1) % 4], i[(k + 1) % 4], i[k]);
        frame.extend([a, b, c, a, c, d]);
    }
    let frame: Vec<Vector3> = frame.into_iter().map(|(x, y)| Vector3::new(x, y, 0.0)).collect();
    let loops = paint::outline(&frame, &at);
    assert_eq!(loops.len(), 2, "{loops:?}");
}

#[test]
fn the_plan_becomes_one_page_with_its_layers_text_and_curves() {
    let (doc, info) = cad_to_pdf("plan.dwg", &samples::plan(), &options()).unwrap();
    assert_eq!(info.format, "DWG AutoCAD 2000 (AC1015)");
    assert_eq!(info.pages.len(), 1);
    let page = &info.pages[0];
    assert_eq!((page.name.as_str(), page.width_mm, page.height_mm, page.fitted), ("Model", 420.0, 297.0, true), "model space on A3");
    // Every visible layer that holds something is a group; the one that is off and the one
    // that doesn't plot are not.
    let mut layers = layer_names(&doc);
    layers.sort();
    let mut expected: Vec<String> = samples::LAYERS.iter().map(|s| s.to_string()).collect();
    expected.sort();
    assert_eq!(layers, expected);
    assert_eq!(info.layers, samples::LAYERS.len());
    let shown = shown_text(&doc, 0);
    for t in samples::TEXTS.iter().chain(samples::MTEXT.iter()) {
        assert!(shown.iter().any(|s| s == t), "{t:?} not in {shown:?}");
    }
    assert!(!shown.iter().any(|s| s == samples::HIDDEN_TEXT || s == samples::UNPLOTTED_TEXT), "{shown:?}");
    let stream = content(&doc, 0);
    // Arcs and circles are Béziers, layers are marked content, lines have their weights.
    assert!(stream.contains(" c\n") && stream.contains("/OC /oc0 BDC") && stream.contains(" w\n"), "{stream}");
    // Helvetica, not embedded, with the Turkish encoding and a ToUnicode CMap.
    let fonts = page_dict(&doc, 0).get(b"Resources").and_then(Object::as_dict).unwrap().get(b"Font").and_then(Object::as_dict).unwrap().clone();
    let f1 = doc.dict(fonts.get(b"F1").unwrap()).unwrap();
    assert_eq!(f1.name(b"BaseFont"), Some(&b"Helvetica"[..]));
    assert!(f1.get(b"FontDescriptor").is_none(), "standard 14: nothing embedded");
    assert!(f1.get(b"ToUnicode").is_some());
    assert!(info.notes.iter().any(|n| n.to_string().contains("layer(s) that don't plot")), "{:?}", info.notes);
}

#[test]
fn the_sheet_becomes_the_page_at_its_paper_size() {
    let (doc, info) = cad_to_pdf("pafta.dwg", &samples::layout(), &options()).unwrap();
    assert_eq!(info.pages.len(), 1, "the layout alone; model space is not printed besides");
    let page = &info.pages[0];
    assert_eq!((page.width_mm, page.height_mm, page.mm_per_unit, page.fitted), (420.0, 297.0, 1.0, false), "{page:?}");
    let shown = shown_text(&doc, 0);
    assert!(shown.iter().any(|s| s == samples::TITLE), "{shown:?}");
    // The model, through the viewport.
    assert!(shown.iter().any(|s| s == samples::TEXTS[0]), "{shown:?}");
    let media = page_dict(&doc, 0).get(b"MediaBox").unwrap().as_array().unwrap().iter().map(|o| o.as_f64().unwrap()).collect::<Vec<_>>();
    assert!((media[2] - 420.0 * 72.0 / 25.4).abs() < 0.01 && (media[3] - 297.0 * 72.0 / 25.4).abs() < 0.01, "{media:?}");
}

#[test]
fn a_dxf_written_by_hand_is_read_with_its_code_page() {
    let (doc, info) = cad_to_pdf("cephe.dxf", &samples::dxf(), &options()).unwrap();
    assert_eq!(info.format, "DXF");
    assert_eq!(shown_text(&doc, 0), vec![samples::DXF_TEXT.to_string()]);
    let mut layers = layer_names(&doc);
    layers.sort();
    assert_eq!(layers, ["DUVAR", "KAPI_PENCERE"]);
}

#[test]
fn monochrome_draws_everything_black() {
    let mono = CadOptions { colors: Colors::Monochrome, ..CadOptions::default() };
    let (doc, _) = cad_to_pdf("plan.dwg", &samples::plan(), &mono).unwrap();
    let stream = content(&doc, 0);
    assert!(!stream.contains(" RG\n") && !stream.contains(" rg\n"), "no colour operator");
    assert!(stream.contains("0 G\n"));
    let (colour, _) = cad_to_pdf("plan.dwg", &samples::plan(), &options()).unwrap();
    // Yellow (colour 2) in colour.
    assert!(content(&colour, 0).contains("1 1 0 RG"), "yellow kept in colour");
}

#[test]
fn turkish_letters_can_be_left_as_written() {
    let mut doc = samples::plan_document();
    let stored = EntityType::Text(acadrust::entities::Text::with_value("C AKSI KESÝDÝ", Vector3::new(0.0, 250.0, 0.0)).with_height(5.0));
    let _ = doc.add_entity(stored);
    let bytes = acadrust::DwgWriter::write_to_vec(&doc).unwrap();
    let (pdf, info) = cad_to_pdf("harfler.dwg", &bytes, &options()).unwrap();
    assert!(shown_text(&pdf, 0).iter().any(|s| s == "C AKSI KESİDİ"));
    assert!(info.notes.iter().any(|n| n.to_string().starts_with("2 letter(s)")), "{:?}", info.notes);
    let as_written = CadOptions { turkish_letters: false, ..CadOptions::default() };
    let (pdf, _) = cad_to_pdf("harfler.dwg", &bytes, &as_written).unwrap();
    assert!(shown_text(&pdf, 0).iter().any(|s| s == "C AKSI KESÝDÝ"), "set in the Latin face");
}

#[test]
fn nothing_to_draw_is_said_so() {
    let doc = acadrust::CadDocument::with_version(acadrust::types::DxfVersion::AC1015);
    let bytes = acadrust::DwgWriter::write_to_vec(&doc).unwrap();
    assert_eq!(cad_to_pdf("bos.dwg", &bytes, &options()).unwrap_err(), CadError::Empty("bos.dwg".into()));
    assert_eq!(cad_to_pdf("x.dwg", b"AC1015 not a drawing at all", &options()).unwrap_err(), CadError::Damaged("x.dwg".into()));
    assert_eq!(cad_to_pdf("x.dwg", b"%PDF-1.7", &options()).unwrap_err(), CadError::NotCad("x.dwg".into()));
    let future = b"AC1099\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0";
    assert!(matches!(cad_to_pdf("yeni.dwg", future, &options()).unwrap_err(), CadError::Unsupported(..) | CadError::Damaged(..)));
}

/// Damaged files: cut short, bytes changed, ranges zeroed. Each returns a PDF or an error, and
/// quickly; none takes the process down.
#[test]
fn damaged_drawings_return_an_error_never_a_crash() {
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    let mut random = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let mut converted = 0;
    let mut refused = 0;
    for (name, original) in [("plan.dwg", samples::plan()), ("cephe.dxf", samples::dxf())] {
        for i in 0..60 {
            let mut bytes = original.clone();
            let n = bytes.len() as u64;
            match i % 3 {
                0 => bytes.truncate((random() % n) as usize),
                1 => {
                    for _ in 0..1 + random() % 16 {
                        let at = (random() % n) as usize;
                        bytes[at] = random() as u8;
                    }
                }
                _ => {
                    let at = (random() % n) as usize;
                    let len = (1 + random() % 256) as usize;
                    let end = (at + len).min(bytes.len());
                    bytes[at..end].fill(0);
                }
            }
            let started = Instant::now();
            match cad_to_pdf(name, &bytes, &options()) {
                Ok(_) => converted += 1,
                Err(_) => refused += 1,
            }
            assert!(started.elapsed() < Duration::from_secs(20), "{name} variant {i} took {:?}", started.elapsed());
        }
    }
    assert_eq!(converted + refused, 120);
}

fn dense_doc() -> acadrust::CadDocument {
    let mut doc = acadrust::CadDocument::with_version(acadrust::types::DxfVersion::AC1015);
    let mut tiny = LineType::new("COK_SIK");
    tiny.handle = doc.allocate_handle();
    tiny.add_element(LineTypeElement::dash(1e-4));
    tiny.add_element(LineTypeElement::space(1e-4));
    tiny.pattern_length = 2e-4;
    let _ = doc.line_types.add(tiny);
    doc
}

/// A pattern far too dense to fit (a 2·10⁻⁴ period over a line a million units long: five
/// billion dashes) is drawn as a continuous line, at once. (Before acadrust's `MAX_REPEATS` it
/// allocated without end.)
#[test]
fn a_linetype_too_dense_to_fit_draws_a_continuous_line() {
    let mut doc = dense_doc();
    let mut line = EntityType::Line(Line::from_points(Vector3::new(0.0, 0.0, 0.0), Vector3::new(1e6, 0.0, 0.0)));
    line.common_mut().linetype = "COK_SIK".into();
    let _ = doc.add_entity(line);
    let started = Instant::now();
    let (pdf, _) = guarded("sik.dwg", || from_document("sik.dwg", doc, "DWG".into(), Vec::new(), &options(), paint::MAX_PRIMITIVES)).unwrap();
    assert!(started.elapsed() < Duration::from_secs(10));
    assert_eq!(content(&pdf, 0).matches(" l\n").count(), 1);
}

/// A hatch pattern far too dense (lines 10⁻⁴ apart across a 1000-unit square: 10⁷ lines) is left
/// out with a note, at once. (Before acadrust's `MAX_HATCH_LINES` it was exploded line by line.)
#[test]
fn a_hatch_pattern_too_dense_is_left_out() {
    let mut doc = dense_doc();
    let mut pattern = HatchPattern::new("SIK");
    pattern.lines.push(HatchPatternLine {
        angle: 0.0,
        base_point: Vector2::new(0.0, 0.0),
        offset: Vector2::new(0.0, 1e-4),
        dash_lengths: Vec::new(),
    });
    let mut hatch = Hatch::with_pattern(pattern);
    let mut path = BoundaryPath::new();
    let square = vec![Vector2::new(0.0, 0.0), Vector2::new(1000.0, 0.0), Vector2::new(1000.0, 1000.0), Vector2::new(0.0, 1000.0)];
    path.edges.push(BoundaryEdge::Polyline(PolylineEdge::new(square, true)));
    hatch.add_path(path);
    let _ = doc.add_entity(EntityType::Hatch(Box::new(hatch)));
    let _ = doc.add_entity(EntityType::Line(Line::from_points(Vector3::new(0.0, 0.0, 0.0), Vector3::new(10.0, 10.0, 0.0))));
    let started = Instant::now();
    let (_, info) = guarded("tarama.dwg", || from_document("tarama.dwg", doc, "DWG".into(), Vec::new(), &options(), paint::MAX_PRIMITIVES)).unwrap();
    assert!(started.elapsed() < Duration::from_secs(10));
    assert!(info.notes.iter().any(|n| matches!(n, CadNote::NotDrawn(_, kinds) if kinds.contains("Hatch"))), "{:?}", info.notes);
}

/// Blocks of ten inserts of the next, eight deep: 10⁸ lines from a tiny file. The page stops at
/// its budget and says so. (Before acadrust's `max_primitives` it ran without end.)
#[test]
fn nested_blocks_stop_at_the_budget() {
    let mut doc = acadrust::CadDocument::with_version(acadrust::types::DxfVersion::AC1015);
    for level in 0..8 {
        let mut record = BlockRecord::new(format!("B{level}"));
        record.handle = doc.allocate_handle();
        let owner = record.handle;
        record.block_entity_handle = doc.allocate_handle();
        record.block_end_handle = doc.allocate_handle();
        let _ = doc.block_records.add(record);
        for k in 0..10 {
            let mut e = if level == 7 {
                EntityType::Line(Line::from_points(Vector3::new(0.0, 0.0, 0.0), Vector3::new(1.0, f64::from(k), 0.0)))
            } else {
                EntityType::Insert(Insert::new(format!("B{}", level + 1), Vector3::new(f64::from(k), 0.0, 0.0)))
            };
            e.common_mut().owner_handle = owner;
            let _ = doc.add_entity(e);
        }
    }
    let _ = doc.add_entity(EntityType::Insert(Insert::new("B0", Vector3::new(0.0, 0.0, 0.0))));
    let started = Instant::now();
    let (_, info) = guarded("ic_ice.dwg", || from_document("ic_ice.dwg", doc, "DWG".into(), Vec::new(), &options(), 50_000)).unwrap();
    assert!(started.elapsed() < Duration::from_secs(30), "{:?}", started.elapsed());
    assert!(info.notes.iter().any(|n| n.to_string().contains("more pieces on a page than Pdfrp draws")), "{:?}", info.notes);
}

/// A chain of 100 000 blocks each inserting the next: deeper than any stack. Drawing stops at
/// 64 levels and says so. (Before acadrust's `MAX_NESTING` the walk overflowed the stack, which
/// can't be caught.)
#[test]
fn blocks_nested_too_deeply_are_left_out() {
    let mut doc = acadrust::CadDocument::with_version(acadrust::types::DxfVersion::AC1015);
    let depth = 100_000;
    for level in 0..depth {
        let mut record = BlockRecord::new(format!("D{level}"));
        record.handle = doc.allocate_handle();
        let owner = record.handle;
        record.block_entity_handle = doc.allocate_handle();
        record.block_end_handle = doc.allocate_handle();
        let _ = doc.block_records.add(record);
        let mut e = if level + 1 == depth {
            EntityType::Line(Line::from_points(Vector3::new(0.0, 0.0, 0.0), Vector3::new(1.0, 1.0, 0.0)))
        } else {
            EntityType::Insert(Insert::new(format!("D{}", level + 1), Vector3::new(0.0, 0.0, 0.0)))
        };
        e.common_mut().owner_handle = owner;
        let _ = doc.add_entity(e);
    }
    let _ = doc.add_entity(EntityType::Insert(Insert::new("D0", Vector3::new(0.0, 0.0, 0.0))));
    let _ = doc.add_entity(EntityType::Line(Line::from_points(Vector3::new(0.0, 0.0, 0.0), Vector3::new(5.0, 5.0, 0.0))));
    let (_, info) = guarded("derin.dwg", || from_document("derin.dwg", doc, "DWG".into(), Vec::new(), &options(), paint::MAX_PRIMITIVES)).unwrap();
    assert!(info.notes.iter().any(|n| n.to_string().contains("nested too deeply")), "{:?}", info.notes);
}
