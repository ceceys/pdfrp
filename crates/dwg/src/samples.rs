//! Made-up drawings for tests (here and in the engine, the CLI, the tools and the app): built in
//! code, written with acadrust's DWG writer or as DXF text. No drawing file is committed.
//!
//! [`plan`] has everything a plan sheet uses: Turkish layer names, a dash-dot linetype,
//! lineweights, a block of colour-by-block parts on layer 0 inserted twelve times (turned and
//! scaled), an arc, a circle, an ellipse, a polyline with arcs, a SOLID, a solid HATCH with a
//! hole, single-line text aligned left, centred, right and turned, `%%` codes, a two-line MTEXT,
//! a layer that is off, a layer that doesn't plot and a yellow (colour 2) layer.

use std::f64::consts::PI;

use acadrust::entities::hatch::{BoundaryEdge, BoundaryPath, PolylineEdge};
use acadrust::entities::text::{TextHorizontalAlignment, TextVerticalAlignment};
use acadrust::entities::{Arc, Circle, Ellipse, EntityType, Hatch, Insert, Line, LwPolyline, MText, Solid, Text, Viewport};
use acadrust::objects::ObjectType;
use acadrust::tables::linetype::LineTypeElement;
use acadrust::tables::{BlockRecord, Layer, LineType, TextStyle};
use acadrust::types::{Color, DxfVersion, LineWeight, Vector2, Vector3};
use acadrust::{CadDocument, DwgWriter};

/// The single-line texts of [`plan`], as a PDF made from it must read them.
pub const TEXTS: [&str; 6] = ["İSTANBUL ŞİŞLİ ĞÜÖÇ", "ıiğüşöç IİıI", "ORTALI METİN", "SAĞA YASLI", "DÖNDÜRÜLMÜŞ 30°", "Ø200 ±5 ÇELİK"];
/// The two lines of [`plan`]'s MTEXT.
pub const MTEXT: [&str; 2] = ["ÇOK SATIRLI MTEXT", "ikinci satır: ığüşöç"];
/// Text on the layer that is off, and on the layer that doesn't plot: neither may reach a PDF.
pub const HIDDEN_TEXT: &str = "GÖRÜNMEMELİ";
pub const UNPLOTTED_TEXT: &str = "BASILMAMALI";
/// The title on [`layout`]'s sheet.
pub const TITLE: &str = "PAFTA BAŞLIĞI: DÜZEN SAYFASI ÖLÇEK 1:1,1";
/// The layers a PDF of [`plan`] has: the visible ones that hold something.
pub const LAYERS: [&str; 5] = ["AKS", "ÇELİK_KOLON", "ÖLÇÜ_YAZI", "GEOMETRİ", "SARI"];

fn v(x: f64, y: f64) -> Vector3 {
    Vector3::new(x, y, 0.0)
}

fn layer(doc: &mut CadDocument, name: &str, color: u8, linetype: &str, weight: i16) -> Layer {
    let mut l = Layer::new(name);
    l.handle = doc.allocate_handle();
    l.color = Color::Index(color);
    l.line_type = linetype.to_string();
    l.line_weight = LineWeight::Value(weight);
    l
}

fn add(doc: &mut CadDocument, mut e: EntityType, on: &str) {
    e.common_mut().layer = on.to_string();
    let _ = doc.add_entity(e);
}

fn text(value: &str, at: Vector3, height: f64) -> Text {
    let mut t = Text::with_value(value, at).with_height(height);
    t.style = "ARIAL".into();
    t
}

/// The plan drawing (model space only), AutoCAD 2000 with the Turkish code page.
pub fn plan_document() -> CadDocument {
    let mut doc = CadDocument::with_version(DxfVersion::AC1015);
    doc.header.code_page = "ANSI_1254".to_string();
    let mut dash_dot = LineType::new("KESIK_NOKTA");
    dash_dot.handle = doc.allocate_handle();
    dash_dot.description = "____ . ____ .".to_string();
    dash_dot.add_element(LineTypeElement::dash(12.0));
    dash_dot.add_element(LineTypeElement::space(3.0));
    dash_dot.add_element(LineTypeElement::dot());
    dash_dot.add_element(LineTypeElement::space(3.0));
    dash_dot.pattern_length = 18.0;
    let _ = doc.line_types.add(dash_dot);
    let mut style = TextStyle::new("ARIAL");
    style.handle = doc.allocate_handle();
    style.font_file = "arial.ttf".to_string();
    let _ = doc.text_styles.add(style);

    for (name, color, linetype, weight) in [
        ("AKS", 1, "KESIK_NOKTA", 18),
        ("ÇELİK_KOLON", 5, "Continuous", 50),
        ("ÖLÇÜ_YAZI", 3, "Continuous", 25),
        ("GEOMETRİ", 6, "Continuous", 35),
        ("SARI", 2, "Continuous", 25),
    ] {
        let l = layer(&mut doc, name, color, linetype, weight);
        let _ = doc.layers.add(l);
    }
    let mut off = layer(&mut doc, "GİZLİ_KATMAN", 4, "Continuous", 25);
    off.flags.off = true;
    let _ = doc.layers.add(off);
    let mut unplotted = layer(&mut doc, "BASILMAZ", 4, "Continuous", 25);
    unplotted.is_plottable = false;
    let _ = doc.layers.add(unplotted);

    // Grid lines, dash-dot from their layer.
    for i in 0..4 {
        let x = f64::from(i) * 100.0;
        add(&mut doc, EntityType::Line(Line::from_points(v(x, -20.0), v(x, 220.0))), "AKS");
    }
    for j in 0..3 {
        let y = f64::from(j) * 100.0;
        add(&mut doc, EntityType::Line(Line::from_points(v(-20.0, y), v(320.0, y))), "AKS");
    }

    // A block of parts on layer 0, coloured by block, inserted twelve times.
    let mut record = BlockRecord::new("KOLON");
    record.handle = doc.allocate_handle();
    let owner = record.handle;
    record.block_entity_handle = doc.allocate_handle();
    record.block_end_handle = doc.allocate_handle();
    let _ = doc.block_records.add(record);
    let mut square =
        LwPolyline::from_points(vec![Vector2::new(-8.0, -8.0), Vector2::new(8.0, -8.0), Vector2::new(8.0, 8.0), Vector2::new(-8.0, 8.0)]);
    square.is_closed = true;
    let parts = vec![
        EntityType::LwPolyline(square),
        EntityType::Circle(Circle::from_coords(0.0, 0.0, 0.0, 5.0)),
        EntityType::Line(Line::from_points(v(-8.0, -8.0), v(8.0, 8.0))),
        EntityType::Line(Line::from_points(v(-8.0, 8.0), v(8.0, -8.0))),
    ];
    for mut part in parts {
        part.common_mut().owner_handle = owner;
        part.common_mut().layer = "0".to_string();
        part.common_mut().color = Color::ByBlock;
        let _ = doc.add_entity(part);
    }
    let mut n = 0.0;
    for i in 0..4 {
        for j in 0..3 {
            let scale = if (i + j) % 2 == 0 { 1.0 } else { 1.5 };
            let mut insert =
                Insert::new("KOLON", v(f64::from(i) * 100.0, f64::from(j) * 100.0)).with_uniform_scale(scale).with_rotation(n * PI / 12.0);
            insert.common.color = Color::ByLayer;
            add(&mut doc, EntityType::Insert(insert), "ÇELİK_KOLON");
            n += 1.0;
        }
    }

    // Curves, a SOLID and a solid hatch with a hole.
    add(&mut doc, EntityType::Arc(Arc::from_coords(50.0, 150.0, 0.0, 30.0, 0.0, PI * 0.75)), "GEOMETRİ");
    add(&mut doc, EntityType::Circle(Circle::from_coords(150.0, 150.0, 0.0, 25.0)), "GEOMETRİ");
    let mut ellipse = Ellipse::new();
    ellipse.center = v(250.0, 150.0);
    ellipse.major_axis = Vector3::new(35.0, 10.0, 0.0);
    ellipse.minor_axis_ratio = 0.45;
    ellipse.start_parameter = 0.0;
    ellipse.end_parameter = 2.0 * PI;
    add(&mut doc, EntityType::Ellipse(ellipse), "GEOMETRİ");
    let mut bulged =
        LwPolyline::from_points(vec![Vector2::new(20.0, 40.0), Vector2::new(80.0, 40.0), Vector2::new(80.0, 70.0), Vector2::new(20.0, 70.0)]);
    if let Some(vertex) = bulged.vertices.get_mut(1) {
        vertex.bulge = 0.6;
    }
    if let Some(vertex) = bulged.vertices.get_mut(3) {
        vertex.bulge = -0.4;
    }
    bulged.is_closed = true;
    add(&mut doc, EntityType::LwPolyline(bulged), "GEOMETRİ");
    add(&mut doc, EntityType::Solid(Solid::new(v(220.0, 30.0), v(280.0, 30.0), v(220.0, 70.0), v(280.0, 70.0))), "GEOMETRİ");
    let mut hatch = Hatch::solid();
    for ring in [
        vec![Vector2::new(330.0, 0.0), Vector2::new(380.0, 0.0), Vector2::new(380.0, 50.0), Vector2::new(330.0, 50.0)],
        vec![Vector2::new(345.0, 15.0), Vector2::new(365.0, 15.0), Vector2::new(365.0, 35.0), Vector2::new(345.0, 35.0)],
    ] {
        let mut path = BoundaryPath::new();
        path.edges.push(BoundaryEdge::Polyline(PolylineEdge::new(ring, true)));
        hatch.add_path(path);
    }
    add(&mut doc, EntityType::Hatch(Box::new(hatch)), "GEOMETRİ");
    add(&mut doc, EntityType::Circle(Circle::from_coords(150.0, 60.0, 0.0, 12.0)), "SARI");

    // Text, on and off the plot.
    add(&mut doc, EntityType::Text(text(TEXTS[0], v(110.0, 60.0), 7.0)), "ÖLÇÜ_YAZI");
    add(&mut doc, EntityType::Text(text(TEXTS[1], v(110.0, 45.0), 7.0)), "ÖLÇÜ_YAZI");
    let mut centred = text(TEXTS[2], v(150.0, 115.0), 6.0);
    centred.horizontal_alignment = TextHorizontalAlignment::Center;
    centred.alignment_point = Some(v(150.0, 115.0));
    add(&mut doc, EntityType::Text(centred), "ÖLÇÜ_YAZI");
    let mut right = text(TEXTS[3], v(300.0, 115.0), 6.0);
    right.horizontal_alignment = TextHorizontalAlignment::Right;
    right.vertical_alignment = TextVerticalAlignment::Middle;
    right.alignment_point = Some(v(300.0, 115.0));
    add(&mut doc, EntityType::Text(right), "ÖLÇÜ_YAZI");
    let turned = text(TEXTS[4], v(10.0, 190.0), 6.0).with_rotation(PI / 6.0);
    add(&mut doc, EntityType::Text(turned), "ÖLÇÜ_YAZI");
    // `%%c` and `%%p`: the diameter and plus-minus signs.
    add(&mut doc, EntityType::Text(text("%%c200 %%p5 ÇELİK", v(110.0, 15.0), 6.0)), "ÖLÇÜ_YAZI");
    let mut mtext = MText::with_value(format!("{}\\P{}", MTEXT[0], MTEXT[1]), v(200.0, 210.0)).with_height(5.0).with_width(150.0);
    mtext.style = "ARIAL".into();
    add(&mut doc, EntityType::MText(Box::new(mtext)), "ÖLÇÜ_YAZI");
    add(&mut doc, EntityType::Text(text(HIDDEN_TEXT, v(0.0, 0.0), 5.0)), "GİZLİ_KATMAN");
    add(&mut doc, EntityType::Line(Line::from_points(v(0.0, 0.0), v(300.0, 200.0))), "GİZLİ_KATMAN");
    add(&mut doc, EntityType::Text(text(UNPLOTTED_TEXT, v(0.0, 10.0), 5.0)), "BASILMAZ");
    doc
}

/// [`plan_document`] with a sheet: Layout1 is A3 landscape with a frame, a title and a viewport
/// showing the model at 1:1.1.
pub fn layout_document() -> CadDocument {
    let mut doc = plan_document();
    let paper = doc.block_records.get("*Paper_Space").map(|b| b.handle);
    for object in doc.objects.values_mut() {
        if let ObjectType::Layout(l) = object
            && Some(l.block_record) == paper
        {
            l.paper_width = 420.0;
            l.paper_height = 297.0;
            l.plot_rotation = 0;
            l.plot_paper_units = 1;
        }
    }
    let mut sheet = Viewport::with_size(v(210.0, 148.5), 420.0, 297.0);
    sheet.id = 1;
    let _ = doc.add_paper_space_entity(EntityType::Viewport(Box::new(sheet)));
    let mut window = Viewport::with_size(v(215.0, 160.0), 380.0, 250.0).with_view_target(v(150.0, 100.0)).with_scale(1.0 / 1.1);
    window.id = 2;
    let _ = doc.add_paper_space_entity(EntityType::Viewport(Box::new(window)));
    let mut frame =
        LwPolyline::from_points(vec![Vector2::new(10.0, 10.0), Vector2::new(410.0, 10.0), Vector2::new(410.0, 287.0), Vector2::new(10.0, 287.0)]);
    frame.is_closed = true;
    frame.common.layer = "GEOMETRİ".into();
    let _ = doc.add_paper_space_entity(EntityType::LwPolyline(frame));
    let mut title = text(TITLE, v(20.0, 18.0), 5.0);
    title.common.layer = "ÖLÇÜ_YAZI".into();
    let _ = doc.add_paper_space_entity(EntityType::Text(title));
    doc
}

/// [`plan_document`] as an AutoCAD 2000 DWG file.
pub fn plan() -> Vec<u8> {
    DwgWriter::write_to_vec(&plan_document()).unwrap_or_default()
}

/// [`layout_document`] as an AutoCAD 2000 DWG file.
pub fn layout() -> Vec<u8> {
    DwgWriter::write_to_vec(&layout_document()).unwrap_or_default()
}

/// A drawing with nothing in it, as an AutoCAD 2000 DWG file.
pub fn empty() -> Vec<u8> {
    DwgWriter::write_to_vec(&CadDocument::with_version(DxfVersion::AC1015)).unwrap_or_default()
}

/// A small AutoCAD R12 DXF written by hand (not by acadrust), Turkish code page: two layers, a
/// line, a circle, an arc and a text whose Turkish letters are code page 1254 bytes.
pub fn dxf() -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    let mut pair = |code: &str, value: &[u8]| {
        out.extend_from_slice(code.as_bytes());
        out.extend_from_slice(b"\r\n");
        out.extend_from_slice(value);
        out.extend_from_slice(b"\r\n");
    };
    for (code, value) in
        [("0", "SECTION"), ("2", "HEADER"), ("9", "$ACADVER"), ("1", "AC1009"), ("9", "$DWGCODEPAGE"), ("3", "ANSI_1254"), ("0", "ENDSEC")]
    {
        pair(code, value.as_bytes());
    }
    pair("0", b"SECTION");
    pair("2", b"TABLES");
    pair("0", b"TABLE");
    pair("2", b"LAYER");
    pair("70", b"2");
    // "DUVAR" and "KAPI_PENCERE" (cp1254 has no other need here).
    for (name, color) in [("DUVAR", "1"), ("KAPI_PENCERE", "5")] {
        for (code, value) in [("0", "LAYER"), ("2", name), ("70", "0"), ("62", color), ("6", "CONTINUOUS")] {
            pair(code, value.as_bytes());
        }
    }
    pair("0", b"ENDTAB");
    pair("0", b"ENDSEC");
    pair("0", b"SECTION");
    pair("2", b"ENTITIES");
    for (code, value) in [("0", "LINE"), ("8", "DUVAR"), ("10", "0.0"), ("20", "0.0"), ("30", "0.0"), ("11", "500.0"), ("21", "0.0"), ("31", "0.0")] {
        pair(code, value.as_bytes());
    }
    for (code, value) in
        [("0", "LINE"), ("8", "DUVAR"), ("10", "500.0"), ("20", "0.0"), ("30", "0.0"), ("11", "500.0"), ("21", "300.0"), ("31", "0.0")]
    {
        pair(code, value.as_bytes());
    }
    for (code, value) in [("0", "CIRCLE"), ("8", "KAPI_PENCERE"), ("10", "250.0"), ("20", "150.0"), ("30", "0.0"), ("40", "80.0")] {
        pair(code, value.as_bytes());
    }
    for (code, value) in
        [("0", "ARC"), ("8", "KAPI_PENCERE"), ("10", "100.0"), ("20", "100.0"), ("30", "0.0"), ("40", "50.0"), ("50", "0.0"), ("51", "90.0")]
    {
        pair(code, value.as_bytes());
    }
    for (code, value) in [("0", "TEXT"), ("8", "DUVAR"), ("10", "20.0"), ("20", "250.0"), ("30", "0.0"), ("40", "20.0")] {
        pair(code, value.as_bytes());
    }
    // "İÇ CEPHE ŞİŞLİ ığ" in code page 1254.
    pair("1", b"\xDD\xC7 CEPHE \xDE\xDD\xDEL\xDD \xFD\xF0");
    pair("0", b"ENDSEC");
    pair("0", b"EOF");
    out
}

/// The text of [`dxf`], as read.
pub const DXF_TEXT: &str = "İÇ CEPHE ŞİŞLİ ığ";
