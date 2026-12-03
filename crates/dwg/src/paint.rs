//! acadrust's scene as PDF pages: paths, fills, text and layers, written with `migez-cos`.
//!
//! Arcs, circles and ellipses stay analytic (cubic Béziers of at most 90°), a fill is written as
//! the outline of its triangles (so no seams show between them), each layer is an optional
//! content group, and every content stream is compressed.

use std::collections::{BTreeMap, HashMap};
use std::f64::consts::FRAC_PI_2;

use acadrust::CadDocument;
use acadrust::render::{
    CompileOptions, Curve, DisplaySpace, DrawPath, Fill, GlyphRun, Scene, Stroke, compile, draw_order as block_draw_order, layout_block_name,
};
use acadrust::types::{Handle, Vector3};
use migez_cos::{Dict, Document, ObjRef, Object, PdfString, Stream};

use crate::page::{A3, MARGIN_MM, PagePlan, Paper};
use crate::text::{self, Encoded, Face, Placement};
use crate::{CadError, CadNote, CadOptions, CadPage, Colors};

const PT_PER_MM: f64 = 72.0 / 25.4;

/// The most strokes, fills, text runs and pictures one page's scene may hold
/// (`CompileOptions::max_primitives`): nested blocks can multiply a small file into billions.
/// The largest real drawing seen made 210 000.
pub(crate) const MAX_PRIMITIVES: usize = 2_000_000;

/// The most segments one stroked path gets before it is drawn and a new one begun: very long
/// paths slow some readers down.
const MAX_PATH_SEGMENTS: usize = 4000;

/// How far from the page, in points, anything is drawn; lines reaching further are clipped there,
/// so no coordinate grows past what readers take (an object far off the sheet).
const REACH: f64 = 200_000.0;

/// What [`write`] made.
pub(crate) struct Made {
    pub document: Document,
    pub pages: Vec<CadPage>,
    pub layers: usize,
}

/// The pages `plans` of `cad` as a new PDF document, each page's scene holding at most
/// `max_primitives` pieces.
pub(crate) fn write(
    name: &str,
    cad: &CadDocument,
    plans: &[PagePlan],
    options: &CadOptions,
    max_primitives: usize,
    notes: &mut Vec<CadNote>,
) -> Result<Made, CadError> {
    let mut doc = Document::new_empty();
    let tree =
        doc.root().and_then(|r| doc.get(r).as_dict().and_then(|d| d.reference(b"Pages"))).ok_or_else(|| CadError::Damaged(name.to_string()))?;
    let mut writer = Writer {
        cad,
        options,
        turkish_code_page: cad.header.code_page.eq_ignore_ascii_case("ANSI_1254"),
        layers: Layers::default(),
        fonts: [None, None],
        tally: Tally::default(),
        max_primitives,
    };
    let mut kids = Vec::with_capacity(plans.len());
    let mut pages = Vec::with_capacity(plans.len());
    let mut drawn = false;
    for plan in plans {
        let page = writer.page(&mut doc, tree, plan)?;
        drawn |= page.drawn;
        kids.push(Object::Ref(page.reference));
        pages.push(page.info);
    }
    if !drawn {
        return Err(CadError::Empty(name.to_string()));
    }
    let count = i64::try_from(kids.len()).map_err(|_| CadError::TooLarge(name.to_string()))?;
    doc.update_dict(tree, |d| {
        d.set(b"Count".to_vec(), Object::Int(count));
        d.set(b"Kids".to_vec(), Object::Array(kids));
    })
    .map_err(|_| CadError::Damaged(name.to_string()))?;
    let layers = writer.layers.finish(cad);
    if let Some(root) = doc.root() {
        let _ = doc.update_dict(root, |d| {
            if let Some(oc) = layers.properties {
                d.set(b"OCProperties".to_vec(), Object::Dict(oc));
                // More than one layer: the reader opens with its layers panel.
                if layers.count > 1 {
                    d.set(b"PageMode".to_vec(), Object::name("UseOC"));
                }
            }
        });
    }
    let mut info = Dict::new();
    let title = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    info.set(b"Title".to_vec(), PdfString::text(title));
    info.set(b"Producer".to_vec(), PdfString::text("Pdfrp"));
    let info = doc.add(info);
    doc.trailer_mut().set(b"Info".to_vec(), Object::Ref(info));
    writer.tally.notes(&pages, notes);
    Ok(Made { document: doc, pages, layers: layers.count })
}

struct PageMade {
    reference: ObjRef,
    info: CadPage,
    drawn: bool,
}

/// Everything shared by the pages of one document.
struct Writer<'a> {
    cad: &'a CadDocument,
    options: &'a CadOptions,
    /// The drawing's code page is Turkish (`CadOptions::turkish_letters`).
    turkish_code_page: bool,
    layers: Layers,
    /// The two Helvetica faces, added when first used.
    fonts: [Option<ObjRef>; 2],
    tally: Tally,
    /// `CompileOptions::max_primitives` for each page.
    max_primitives: usize,
}

impl Writer<'_> {
    fn page(&mut self, doc: &mut Document, tree: ObjRef, plan: &PagePlan) -> Result<PageMade, CadError> {
        let compile_options = CompileOptions {
            space: plan.space.clone(),
            // Nothing outside the drawing is read; text comes out as runs set here.
            read_files: false,
            max_primitives: Some(self.max_primitives),
            ..CompileOptions::default()
        };
        let scene = compile(self.cad, &compile_options);
        self.tally.scene(&scene);
        let runs: Vec<Option<Run>> = scene.glyphs.iter().map(|g| self.run(g)).collect();
        let bounds = bounds(&scene, &runs);
        let (width_mm, height_mm, placement, mm_per_unit, fitted) = place_page(plan, bounds);
        if fitted && matches!(plan.paper, Paper::Sheet { .. }) {
            self.tally.shrunk.push(plan.name.clone());
        }
        let mut content = Content::new(self.options.colors == Colors::Monochrome);
        content.out.extend_from_slice(b"1 J 1 j\n");
        let order = draw_order(self.cad, plan, &scene);
        for item in &order {
            match *item {
                Item::Fill(i) => {
                    if let Some(fill) = scene.fills.get(i) {
                        self.fill(&mut content, fill, &placement);
                    }
                }
                Item::Stroke(i) => {
                    if let Some(stroke) = scene.strokes.get(i) {
                        self.stroke(&mut content, stroke, &placement);
                    }
                }
                Item::Text(i) => {
                    if let (Some(glyph), Some(Some(run))) = (scene.glyphs.get(i), runs.get(i)) {
                        self.text(&mut content, glyph, run, &placement);
                    }
                }
            }
        }
        content.end_layer();
        let drawn = content.drawn;
        // Resources: the fonts and layers this page uses.
        let mut resources = Dict::new();
        let mut fonts = Dict::new();
        for face in [Face::Turkish, Face::Latin] {
            if content.faces[face_index(face)] {
                let font = *self.fonts[face_index(face)].get_or_insert_with(|| text::add_font(doc, face));
                fonts.set(face.resource().to_vec(), Object::Ref(font));
            }
        }
        if !fonts.is_empty() {
            resources.set(b"Font".to_vec(), Object::Dict(fonts));
        }
        let mut properties = Dict::new();
        for &index in &content.used_layers {
            if let Some(reference) = self.layers.group(doc, index) {
                properties.set(format!("oc{index}").into_bytes(), Object::Ref(reference));
            }
        }
        if !properties.is_empty() {
            resources.set(b"Properties".to_vec(), Object::Dict(properties));
        }
        let mut page = Dict::new();
        page.set(b"Type".to_vec(), Object::name("Page"));
        page.set(b"Parent".to_vec(), Object::Ref(tree));
        let (w, h) = (width_mm * PT_PER_MM, height_mm * PT_PER_MM);
        page.set(b"MediaBox".to_vec(), Object::Array(vec![0.into(), 0.into(), Object::Real(round2(w)), Object::Real(round2(h))]));
        page.set(b"Resources".to_vec(), Object::Dict(resources));
        let stream = doc.add(Object::Stream(Stream::flate(Dict::new(), &content.out)));
        page.set(b"Contents".to_vec(), Object::Ref(stream));
        let reference = doc.add(page);
        let info = CadPage { name: plan.name.clone(), width_mm, height_mm, mm_per_unit, fitted };
        Ok(PageMade { reference, info, drawn })
    }

    /// A text run's characters, face and place.
    fn run(&mut self, glyph: &GlyphRun) -> Option<Run> {
        let decoded = text::decode_percent_codes(&glyph.text);
        let decoded =
            if self.options.turkish_letters && self.turkish_code_page { text::turkish_letters(&decoded, &mut self.tally.repaired) } else { decoded };
        if decoded.trim().is_empty() {
            return None;
        }
        let face = Face::for_text(&decoded);
        let encoded = text::encode(&decoded, face);
        if encoded.missing > 0 {
            self.tally.missing += encoded.missing;
            if self.tally.first_missing.is_none() {
                self.tally.first_missing = encoded.first_missing;
            }
        }
        let placement = text::place(glyph, &encoded.codes, face);
        Some(Run { face, encoded, placement })
    }

    fn color(&self, rgb: [u8; 3], aci7: bool) -> [u8; 3] {
        // Colour 7 is white on a dark drawing screen and black on paper.
        if aci7 { [0, 0, 0] } else { rgb }
    }

    fn stroke(&mut self, content: &mut Content, stroke: &Stroke, at: &PagePlacement) {
        if stroke.path != DrawPath::Dedicated || (stroke.points.is_empty() && stroke.curves.is_empty()) {
            return;
        }
        let layer = self.layers.index(&stroke.style.layer);
        content.layer(layer);
        let width = if stroke.style.cosmetic { 0.0 } else { stroke.style.lineweight_mm.max(0.0) * PT_PER_MM };
        content.stroke_style(self.color(stroke.style.rgb, stroke.style.aci7), width);
        if stroke.curves.is_empty() {
            let points: Vec<(f64, f64)> = stroke.points.iter().map(|p| at.apply(*p)).collect();
            if stroke.dot || points.len() == 1 {
                if let Some(&p) = points.first() {
                    content.dot(p);
                }
                return;
            }
            for pair in points.windows(2) {
                if let [a, b] = pair {
                    content.line(*a, *b);
                }
            }
            if stroke.closed
                && let (Some(&first), Some(&last)) = (points.first(), points.last())
            {
                content.line(last, first);
            }
            return;
        }
        for curve in &stroke.curves {
            match curve {
                Curve::Line { start, end } => content.line(at.apply(*start), at.apply(*end)),
                Curve::Elliptic { center, u, v, start, sweep } => {
                    for [p0, p1, p2, p3] in elliptic_beziers(*center, *u, *v, *start, *sweep) {
                        content.cubic(at.apply(p0), at.apply(p1), at.apply(p2), at.apply(p3));
                    }
                }
                Curve::Cubic { p0, p1, p2, p3, weights } => {
                    if weights.iter().all(|w| (w - 1.0).abs() < 1e-9) {
                        content.cubic(at.apply(*p0), at.apply(*p1), at.apply(*p2), at.apply(*p3));
                    } else {
                        // A rational cubic has no exact Bézier form: 16 chords.
                        let ps = [*p0, *p1, *p2, *p3];
                        let mut previous = at.apply(*p0);
                        for i in 1..=16 {
                            let next = at.apply(rational(ps, *weights, f64::from(i) / 16.0));
                            content.line(previous, next);
                            previous = next;
                        }
                    }
                }
            }
        }
    }

    fn fill(&mut self, content: &mut Content, fill: &Fill, at: &PagePlacement) {
        if fill.path != DrawPath::Dedicated || fill.triangles.len() < 3 {
            return;
        }
        let rgb = if fill.background {
            // A wipeout: the paper's colour.
            [255, 255, 255]
        } else if let Some(first) = fill.vertex_rgb.first() {
            if fill.vertex_rgb.iter().any(|c| c != first) {
                self.tally.gradients += 1;
            }
            *first
        } else {
            self.color(fill.style.rgb, fill.style.aci7)
        };
        let layer = self.layers.index(&fill.style.layer);
        content.layer(layer);
        content.fill(rgb, fill.background, &fill.triangles, at);
    }

    fn text(&mut self, content: &mut Content, glyph: &GlyphRun, run: &Run, at: &PagePlacement) {
        let layer = self.layers.index(&glyph.layer);
        content.layer(layer);
        content.text(self.color(glyph.rgb, glyph.aci7), run, at);
    }
}

fn face_index(face: Face) -> usize {
    match face {
        Face::Turkish => 0,
        Face::Latin => 1,
    }
}

/// A text run ready to draw.
pub(crate) struct Run {
    face: Face,
    encoded: Encoded,
    placement: Placement,
}

/// Drawing units to page points: `p · scale + offset`.
pub(crate) struct PagePlacement {
    scale: f64,
    dx: f64,
    dy: f64,
}

impl PagePlacement {
    fn apply(&self, p: Vector3) -> (f64, f64) {
        (p.x * self.scale + self.dx, p.y * self.scale + self.dy)
    }
}

/// One drawing unit to one point, for tests.
#[cfg(test)]
pub(crate) fn test_placement() -> PagePlacement {
    PagePlacement { scale: 1.0, dx: 0.0, dy: 0.0 }
}

/// The page size in millimetres, where the sheet sits on it, millimetres per drawing unit, and
/// whether the sheet was scaled to fit.
fn place_page(plan: &PagePlan, bounds: Option<(Vector3, Vector3)>) -> (f64, f64, PagePlacement, f64, bool) {
    let (min, max) = bounds.unwrap_or((Vector3::new(0.0, 0.0, 0.0), Vector3::new(1.0, 1.0, 0.0)));
    let (bw, bh) = ((max.x - min.x).max(1e-9), (max.y - min.y).max(1e-9));
    let (cx, cy) = ((min.x + max.x) * 0.5, (min.y + max.y) * 0.5);
    let centred =
        |w: f64, h: f64, mm: f64| PagePlacement { scale: mm * PT_PER_MM, dx: (w * 0.5 - cx * mm) * PT_PER_MM, dy: (h * 0.5 - cy * mm) * PT_PER_MM };
    let fit = |w: f64, h: f64, margin: f64| {
        let mm = ((w - 2.0 * margin) / bw).min((h - 2.0 * margin) / bh);
        if mm.is_finite() && mm > 0.0 { mm } else { 1.0 }
    };
    match plan.paper {
        Paper::Sheet { width_mm, height_mm, mm_per_unit, origin: Some((ox, oy)) } => {
            let at = PagePlacement { scale: mm_per_unit * PT_PER_MM, dx: -ox * mm_per_unit * PT_PER_MM, dy: -oy * mm_per_unit * PT_PER_MM };
            (width_mm, height_mm, at, mm_per_unit, false)
        }
        Paper::Sheet { width_mm, height_mm, mm_per_unit, origin: None } => {
            if bw * mm_per_unit <= width_mm + 1e-6 && bh * mm_per_unit <= height_mm + 1e-6 {
                (width_mm, height_mm, centred(width_mm, height_mm, mm_per_unit), mm_per_unit, false)
            } else {
                let mm = fit(width_mm, height_mm, MARGIN_MM * 0.5);
                (width_mm, height_mm, centred(width_mm, height_mm, mm), mm, true)
            }
        }
        Paper::Fit => {
            let (w, h) = if bw >= bh { A3 } else { (A3.1, A3.0) };
            let mm = fit(w, h, MARGIN_MM);
            (w, h, centred(w, h, mm), mm, true)
        }
    }
}

/// The extents of what the scene draws: strokes, fills and text boxes (stand-ins for entities
/// that can't be drawn yet, and construction lines, are not drawn and don't count).
fn bounds(scene: &Scene, runs: &[Option<Run>]) -> Option<(Vector3, Vector3)> {
    let mut min = Vector3::new(f64::INFINITY, f64::INFINITY, 0.0);
    let mut max = Vector3::new(f64::NEG_INFINITY, f64::NEG_INFINITY, 0.0);
    let mut any = false;
    let mut add = |p: Vector3| {
        if p.x.is_finite() && p.y.is_finite() {
            min.x = min.x.min(p.x);
            min.y = min.y.min(p.y);
            max.x = max.x.max(p.x);
            max.y = max.y.max(p.y);
            any = true;
        }
    };
    for stroke in scene.strokes.iter().filter(|s| s.path == DrawPath::Dedicated) {
        stroke.points.iter().for_each(|p| add(*p));
    }
    for fill in scene.fills.iter().filter(|f| f.path == DrawPath::Dedicated) {
        fill.triangles.iter().for_each(|p| add(*p));
    }
    for run in runs.iter().flatten() {
        let p = &run.placement;
        // Helvetica's ascender and descender, with a little room.
        for (u, v) in [(0.0, -0.21), (p.width_em, -0.21), (p.width_em, 0.75), (0.0, 0.75)] {
            add(p.origin + p.x * u + p.y * v);
        }
    }
    any.then_some((min, max))
}

#[derive(Clone, Copy, Debug)]
enum Item {
    Fill(usize),
    Stroke(usize),
    Text(usize),
}

/// The scene's primitives in draw order: by the entity they come from, in the block's draw order
/// (`SORTENTS`, `DRAWORDER`; acadrust's `render::draw_order`); model space seen through a
/// layout's viewports at the place of its first viewport. Within one entity, fills, then strokes,
/// then text.
fn draw_order(cad: &CadDocument, plan: &PagePlan, scene: &Scene) -> Vec<Item> {
    let block = match &plan.space {
        DisplaySpace::Model => "*Model_Space".to_string(),
        DisplaySpace::Layout(name) => layout_block_name(cad, name).unwrap_or_default(),
    };
    let mut keys: HashMap<u64, (u32, u32)> = HashMap::new();
    let mut first_viewport = None;
    for (i, handle) in block_draw_order(cad, &block).into_iter().enumerate() {
        let i = u32::try_from(i).unwrap_or(u32::MAX);
        if first_viewport.is_none() && matches!(cad.get_entity(handle), Some(acadrust::entities::EntityType::Viewport(vp)) if vp.id != 1) {
            first_viewport = Some(i);
        }
        keys.insert(handle.value(), (i, 0));
    }
    if !block.eq_ignore_ascii_case("*Model_Space") {
        let at = first_viewport.unwrap_or(0);
        for (j, handle) in block_draw_order(cad, "*Model_Space").into_iter().enumerate() {
            let j = u32::try_from(j).unwrap_or(u32::MAX - 1).saturating_add(1);
            keys.entry(handle.value()).or_insert((at, j));
        }
    }
    let key = |handle: Handle| keys.get(&handle.value()).copied().unwrap_or((u32::MAX, 0));
    let mut items: Vec<((u32, u32), u8, Item)> = Vec::with_capacity(scene.fills.len() + scene.strokes.len() + scene.glyphs.len());
    items.extend(scene.fills.iter().enumerate().map(|(i, f)| (key(f.source.selection_handle()), 0, Item::Fill(i))));
    items.extend(scene.strokes.iter().enumerate().map(|(i, s)| (key(s.source.selection_handle()), 1, Item::Stroke(i))));
    items.extend(scene.glyphs.iter().enumerate().map(|(i, g)| (key(g.source.selection_handle()), 2, Item::Text(i))));
    // Stable: within one entity and kind, the order the scene has them in.
    items.sort_by_key(|(key, kind, _)| (*key, *kind));
    items.into_iter().map(|(_, _, item)| item).collect()
}

/// The layers met so far, each an optional content group (`/OCG`).
#[derive(Default)]
struct Layers {
    names: Vec<String>,
    index: HashMap<String, usize>,
    references: Vec<Option<ObjRef>>,
}

/// The catalogue's `/OCProperties`, and how many layers it lists.
struct LayersMade {
    properties: Option<Dict>,
    count: usize,
}

impl Layers {
    fn index(&mut self, name: &str) -> usize {
        let name = if name.is_empty() { "0" } else { name };
        if let Some(&i) = self.index.get(name) {
            return i;
        }
        let i = self.names.len();
        self.names.push(name.to_string());
        self.index.insert(name.to_string(), i);
        self.references.push(None);
        i
    }

    /// The optional content group of layer `index`, added to `doc` the first time a page uses it.
    fn group(&mut self, doc: &mut Document, index: usize) -> Option<ObjRef> {
        let name = self.names.get(index)?;
        let slot = self.references.get_mut(index)?;
        Some(*slot.get_or_insert_with(|| {
            let mut group = Dict::new();
            group.set(b"Type".to_vec(), Object::name("OCG"));
            group.set(b"Name".to_vec(), PdfString::text(name));
            doc.add(group)
        }))
    }

    /// The `/OCProperties` listing the groups pages use, in the drawing's layer order.
    fn finish(&mut self, cad: &CadDocument) -> LayersMade {
        let refs: Vec<(String, ObjRef)> = self.names.iter().zip(&self.references).filter_map(|(name, r)| r.map(|r| (name.clone(), r))).collect();
        if refs.is_empty() {
            return LayersMade { properties: None, count: 0 };
        }
        // The drawing's layer table order; layers it doesn't list last.
        let table: HashMap<String, usize> = cad.layers.iter().enumerate().map(|(i, l)| (l.name.to_ascii_lowercase(), i)).collect();
        let mut ordered = refs.clone();
        ordered.sort_by_key(|(name, _)| table.get(&name.to_ascii_lowercase()).copied().unwrap_or(usize::MAX));
        let mut properties = Dict::new();
        properties.set(b"OCGs".to_vec(), Object::Array(refs.iter().map(|(_, r)| Object::Ref(*r)).collect()));
        let mut default = Dict::new();
        default.set(b"Name".to_vec(), PdfString::text("Layers"));
        default.set(b"Order".to_vec(), Object::Array(ordered.iter().map(|(_, r)| Object::Ref(*r)).collect()));
        properties.set(b"D".to_vec(), Object::Dict(default));
        LayersMade { properties: Some(properties), count: refs.len() }
    }
}

/// What converting met that the notes report.
#[derive(Default)]
struct Tally {
    missing: usize,
    first_missing: Option<char>,
    repaired: usize,
    gradients: usize,
    left_out: BTreeMap<String, usize>,
    images: usize,
    xrefs: usize,
    construction: usize,
    shape_text: usize,
    inserts: usize,
    budget: bool,
    shrunk: Vec<String>,
}

impl Tally {
    fn scene(&mut self, scene: &Scene) {
        for f in &scene.fallbacks {
            *self.left_out.entry(f.kind.clone()).or_insert(0) += 1;
        }
        self.construction += scene.strokes.iter().filter(|s| s.path == DrawPath::Infinite).count();
        self.images += scene.pictures.len();
        for s in &scene.skipped {
            let reason = s.reason.as_str();
            if s.kind == "Scene" {
                self.budget = true;
            } else if matches!(s.kind.as_str(), "RasterImage" | "Underlay") && reason.contains(" was not found") {
                self.images += 1;
            } else if reason == "unresolved xref" {
                self.xrefs += 1;
            } else if reason.starts_with("font for style") {
                self.shape_text += 1;
            } else if matches!(reason, "block cycle" | "blocks are nested too deeply" | "insert array is too large") {
                self.inserts += 1;
            }
        }
    }

    fn notes(&self, pages: &[CadPage], notes: &mut Vec<CadNote>) {
        if self.repaired > 0 {
            notes.push(CadNote::TurkishLetters(self.repaired));
        }
        if let Some(c) = self.first_missing {
            notes.push(CadNote::Undrawable(self.missing, c));
        }
        if !self.left_out.is_empty() {
            let total: usize = self.left_out.values().sum();
            let kinds: Vec<String> = self.left_out.iter().map(|(k, n)| format!("{k} {n}")).collect();
            notes.push(CadNote::NotDrawn(total, kinds.join(", ")));
        }
        let counted = [
            (self.images, CadNote::Images as fn(usize) -> CadNote),
            (self.xrefs, CadNote::Xrefs),
            (self.construction, CadNote::ConstructionLines),
            (self.shape_text, CadNote::ShapeText),
            (self.inserts, CadNote::Inserts),
            (self.gradients, CadNote::Gradients),
        ];
        notes.extend(counted.into_iter().filter(|(n, _)| *n > 0).map(|(n, note)| note(n)));
        if self.budget {
            notes.push(CadNote::TooManyPieces);
        }
        notes.extend(self.shrunk.iter().map(|name| CadNote::ScaledToFit(name.clone())));
        for page in pages.iter().filter(|p| p.fitted && p.name == "Model" && p.mm_per_unit > 0.0) {
            notes.push(CadNote::ModelFitted(format!("{}", round2(1.0 / page.mm_per_unit))));
        }
    }
}

/// A content stream being written, and the graphics state it has set.
struct Content {
    out: Vec<u8>,
    monochrome: bool,
    layer: Option<usize>,
    used_layers: Vec<usize>,
    stroke: Option<([u8; 3], i64)>,
    fill: Option<[u8; 3]>,
    /// A stroked path is open; its segment count and current point.
    open: bool,
    segments: usize,
    at: Option<(i64, i64)>,
    /// Which faces the text uses (Turkish, Latin).
    faces: [bool; 2],
    /// Anything was drawn.
    drawn: bool,
}

impl Content {
    fn new(monochrome: bool) -> Self {
        Self {
            out: Vec::new(),
            monochrome,
            layer: None,
            used_layers: Vec::new(),
            stroke: None,
            fill: None,
            open: false,
            segments: 0,
            at: None,
            faces: [false; 2],
            drawn: false,
        }
    }

    /// Strokes the open path.
    fn flush(&mut self) {
        if self.open {
            self.out.extend_from_slice(b"S\n");
            self.open = false;
            self.segments = 0;
            self.at = None;
        }
    }

    fn layer(&mut self, index: usize) {
        if self.layer == Some(index) {
            return;
        }
        self.end_layer();
        if !self.used_layers.contains(&index) {
            self.used_layers.push(index);
        }
        self.out.extend_from_slice(format!("/OC /oc{index} BDC\n").as_bytes());
        self.layer = Some(index);
    }

    fn end_layer(&mut self) {
        self.flush();
        if self.layer.take().is_some() {
            self.out.extend_from_slice(b"EMC\n");
        }
    }

    fn color_operands(&mut self, rgb: [u8; 3], paper: bool) {
        if self.monochrome {
            self.out.extend_from_slice(if paper { b"1" } else { b"0" });
        } else {
            for (i, c) in rgb.iter().enumerate() {
                if i > 0 {
                    self.out.push(b' ');
                }
                number(&mut self.out, f64::from(*c) / 255.0, 1000.0);
            }
        }
    }

    fn stroke_style(&mut self, rgb: [u8; 3], width_pt: f64) {
        let width = quantize(width_pt);
        let rgb = if self.monochrome { [0, 0, 0] } else { rgb };
        if self.stroke == Some((rgb, width)) {
            return;
        }
        self.flush();
        let (old_rgb, old_width) = self.stroke.map_or((None, None), |(c, w)| (Some(c), Some(w)));
        if old_rgb != Some(rgb) {
            self.color_operands(rgb, false);
            self.out.extend_from_slice(if self.monochrome { b" G\n" } else { b" RG\n" });
        }
        if old_width != Some(width) {
            write_quantized(&mut self.out, width);
            self.out.extend_from_slice(b" w\n");
        }
        self.stroke = Some((rgb, width));
    }

    fn fill_color(&mut self, rgb: [u8; 3], paper: bool) {
        let rgb = if self.monochrome { if paper { [255, 255, 255] } else { [0, 0, 0] } } else { rgb };
        if self.fill == Some(rgb) {
            return;
        }
        self.color_operands(rgb, paper);
        self.out.extend_from_slice(if self.monochrome { b" g\n" } else { b" rg\n" });
        self.fill = Some(rgb);
    }

    fn point(&mut self, p: (i64, i64)) {
        write_quantized(&mut self.out, p.0);
        self.out.push(b' ');
        write_quantized(&mut self.out, p.1);
    }

    fn move_to(&mut self, p: (i64, i64)) {
        if self.segments >= MAX_PATH_SEGMENTS {
            self.flush();
        }
        self.point(p);
        self.out.extend_from_slice(b" m\n");
        self.open = true;
        self.at = Some(p);
    }

    /// Moves to `p` unless the path is already there.
    fn continue_at(&mut self, p: (i64, i64)) {
        if self.at != Some(p) || self.segments >= MAX_PATH_SEGMENTS {
            self.move_to(p);
        }
    }

    fn line(&mut self, a: (f64, f64), b: (f64, f64)) {
        let Some((a, b)) = clip(a, b) else { return };
        let (a, b) = ((quantize(a.0), quantize(a.1)), (quantize(b.0), quantize(b.1)));
        self.continue_at(a);
        self.point(b);
        self.out.extend_from_slice(b" l\n");
        self.at = Some(b);
        self.segments += 1;
        self.drawn = true;
    }

    fn cubic(&mut self, p0: (f64, f64), p1: (f64, f64), p2: (f64, f64), p3: (f64, f64)) {
        if ![p0, p1, p2, p3].iter().all(|p| within(*p)) {
            // Out of reach: 16 chords, clipped.
            let mut previous = p0;
            for i in 1..=16 {
                let next = bezier(p0, p1, p2, p3, f64::from(i) / 16.0);
                self.line(previous, next);
                previous = next;
            }
            return;
        }
        let q = |p: (f64, f64)| (quantize(p.0), quantize(p.1));
        self.continue_at(q(p0));
        for p in [p1, p2, p3] {
            self.point(q(p));
            self.out.push(b' ');
        }
        self.out.extend_from_slice(b"c\n");
        self.at = Some(q(p3));
        self.segments += 1;
        self.drawn = true;
    }

    /// A linetype dot: a zero-length line, which round caps draw as a dot of the line's width.
    fn dot(&mut self, p: (f64, f64)) {
        if !within(p) {
            return;
        }
        let p = (quantize(p.0), quantize(p.1));
        self.move_to(p);
        self.point(p);
        self.out.extend_from_slice(b" l\n");
        self.segments += 1;
        self.drawn = true;
    }

    /// Fills the triangles as one path: their outline, filled by the non-zero winding rule.
    fn fill(&mut self, rgb: [u8; 3], paper: bool, triangles: &[Vector3], at: &PagePlacement) {
        let loops = outline(triangles, at);
        if loops.is_empty() {
            return;
        }
        self.flush();
        self.fill_color(rgb, paper);
        for ring in &loops {
            let mut points = ring.iter();
            if let Some(&first) = points.next() {
                self.point(first);
                self.out.extend_from_slice(b" m\n");
            }
            for &p in points {
                self.point(p);
                self.out.extend_from_slice(b" l\n");
            }
            self.out.extend_from_slice(b"h\n");
        }
        self.out.extend_from_slice(b"f\n");
        self.drawn = true;
    }

    fn text(&mut self, rgb: [u8; 3], run: &Run, at: &PagePlacement) {
        let p = &run.placement;
        let (ex, ey) = at.apply(p.origin);
        if !within((ex, ey)) || run.encoded.codes.is_empty() {
            return;
        }
        let m = [p.x.x * at.scale, p.x.y * at.scale, p.y.x * at.scale, p.y.y * at.scale];
        if m.iter().any(|v| !v.is_finite() || v.abs() > REACH) || (m[0] * m[3] - m[1] * m[2]).abs() < 1e-12 {
            return;
        }
        self.flush();
        self.fill_color(rgb, false);
        self.out.extend_from_slice(b"BT /");
        self.out.extend_from_slice(run.face.resource());
        self.out.extend_from_slice(b" 1 Tf ");
        for v in m {
            number(&mut self.out, v, 10_000.0);
            self.out.push(b' ');
        }
        write_quantized(&mut self.out, quantize(ex));
        self.out.push(b' ');
        write_quantized(&mut self.out, quantize(ey));
        self.out.extend_from_slice(b" Tm <");
        for code in &run.encoded.codes {
            self.out.extend_from_slice(format!("{code:02X}").as_bytes());
        }
        self.out.extend_from_slice(b"> Tj ET\n");
        self.faces[face_index(run.face)] = true;
        self.drawn = true;
    }
}

/// The outline of a fill's triangles on the page: each triangle turned counter-clockwise, the
/// edges two triangles share in opposite directions cancelled, and the rest chained into closed
/// loops. Filled by the non-zero rule these cover exactly the triangles' union (each point is
/// wound once for every triangle over it), without the seams separate triangles show.
pub(crate) fn outline(triangles: &[Vector3], at: &PagePlacement) -> Vec<Vec<(i64, i64)>> {
    type P = (i64, i64);
    let mut edges: HashMap<(P, P), u32> = HashMap::new();
    for t in triangles.as_chunks::<3>().0 {
        let [a, b, c] = t.map(|v| at.apply(v));
        if !(within(a) && within(b) && within(c)) {
            continue;
        }
        let [a, mut b, mut c] = [a, b, c].map(|p| (quantize(p.0), quantize(p.1)));
        let area = (b.0 - a.0) as i128 * (c.1 - a.1) as i128 - (b.1 - a.1) as i128 * (c.0 - a.0) as i128;
        if area == 0 {
            continue;
        }
        if area < 0 {
            std::mem::swap(&mut b, &mut c);
        }
        for (u, v) in [(a, b), (b, c), (c, a)] {
            match edges.get_mut(&(v, u)) {
                Some(n) if *n > 0 => *n -= 1,
                _ => *edges.entry((u, v)).or_insert(0) += 1,
            }
        }
    }
    let mut next: HashMap<P, Vec<P>> = HashMap::new();
    let mut ordered_starts: Vec<P> = Vec::new();
    for (&(u, v), &n) in &edges {
        for _ in 0..n {
            next.entry(u).or_default().push(v);
        }
    }
    ordered_starts.extend(next.keys().copied());
    // Deterministic output: start from the lowest points.
    ordered_starts.sort_unstable();
    let mut loops = Vec::new();
    for start in ordered_starts {
        while next.get(&start).is_some_and(|v| !v.is_empty()) {
            let mut ring = vec![start];
            let mut at = start;
            // Every vertex has as many edges out as in, so the walk comes back to `start`.
            while let Some(v) = next.get_mut(&at).and_then(Vec::pop) {
                if v == start {
                    break;
                }
                ring.push(v);
                at = v;
            }
            if ring.len() >= 3 {
                loops.push(ring);
            }
        }
    }
    loops
}

/// The cubic Béziers of an elliptic arc `center + u cos t + v sin t`, `t` from `start` over
/// `sweep`, at most 90° each.
fn elliptic_beziers(center: Vector3, u: Vector3, v: Vector3, start: f64, sweep: f64) -> Vec<[Vector3; 4]> {
    if !start.is_finite() || !sweep.is_finite() {
        return Vec::new();
    }
    let n = ((sweep.abs() / FRAC_PI_2).ceil() as usize).clamp(1, 64);
    let d = sweep / n as f64;
    let k = 4.0 / 3.0 * (d / 4.0).tan();
    let point = |t: f64| center + u * t.cos() + v * t.sin();
    let tangent = |t: f64| u * (-t.sin()) + v * t.cos();
    (0..n)
        .map(|i| {
            let t0 = start + d * i as f64;
            let t1 = t0 + d;
            let (p0, p3) = (point(t0), point(t1));
            [p0, p0 + tangent(t0) * k, p3 - tangent(t1) * k, p3]
        })
        .collect()
}

/// A point of a rational cubic Bézier.
fn rational(p: [Vector3; 4], w: [f64; 4], t: f64) -> Vector3 {
    let s = 1.0 - t;
    let b = [s * s * s, 3.0 * s * s * t, 3.0 * s * t * t, t * t * t];
    let mut sum = Vector3::new(0.0, 0.0, 0.0);
    let mut weight = 0.0;
    for ((point, wi), bi) in p.iter().zip(w).zip(b) {
        sum = sum + *point * (wi * bi);
        weight += wi * bi;
    }
    if weight.abs() < 1e-12 { p[0] } else { sum * (1.0 / weight) }
}

fn bezier(p0: (f64, f64), p1: (f64, f64), p2: (f64, f64), p3: (f64, f64), t: f64) -> (f64, f64) {
    let s = 1.0 - t;
    let (a, b, c, d) = (s * s * s, 3.0 * s * s * t, 3.0 * s * t * t, t * t * t);
    (a * p0.0 + b * p1.0 + c * p2.0 + d * p3.0, a * p0.1 + b * p1.1 + c * p2.1 + d * p3.1)
}

fn within(p: (f64, f64)) -> bool {
    p.0.is_finite() && p.1.is_finite() && p.0.abs() <= REACH && p.1.abs() <= REACH
}

/// The part of the segment `a`–`b` within [`REACH`] (Liang–Barsky).
fn clip(a: (f64, f64), b: (f64, f64)) -> Option<((f64, f64), (f64, f64))> {
    if !(a.0.is_finite() && a.1.is_finite() && b.0.is_finite() && b.1.is_finite()) {
        return None;
    }
    if within(a) && within(b) {
        return Some((a, b));
    }
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    for (p, q) in [(-dx, a.0 + REACH), (dx, REACH - a.0), (-dy, a.1 + REACH), (dy, REACH - a.1)] {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
        } else {
            let r = q / p;
            if p < 0.0 {
                t0 = t0.max(r);
            } else {
                t1 = t1.min(r);
            }
        }
    }
    (t0 <= t1).then_some(((a.0 + t0 * dx, a.1 + t0 * dy), (a.0 + t1 * dx, a.1 + t1 * dy)))
}

/// A coordinate in hundredths of a point.
fn quantize(v: f64) -> i64 {
    let v = (v * 100.0).round();
    if v.is_finite() { v.clamp(-1e12, 1e12) as i64 } else { 0 }
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// `q` hundredths as a PDF number, without trailing zeros.
fn write_quantized(out: &mut Vec<u8>, q: i64) {
    let negative = q < 0;
    let q = q.unsigned_abs();
    let (whole, hundredths) = (q / 100, q % 100);
    if negative && q != 0 {
        out.push(b'-');
    }
    out.extend_from_slice(whole.to_string().as_bytes());
    if hundredths != 0 {
        out.push(b'.');
        if hundredths % 10 == 0 {
            out.push(b'0' + (hundredths / 10) as u8);
        } else {
            out.extend_from_slice(format!("{hundredths:02}").as_bytes());
        }
    }
}

/// `v` as a PDF number, rounded to `1/precision`.
fn number(out: &mut Vec<u8>, v: f64, precision: f64) {
    let r = (v * precision).round() / precision;
    let r = if r.is_finite() && r != 0.0 { r } else { 0.0 };
    let s = format!("{r}");
    out.extend_from_slice(s.as_bytes());
}
