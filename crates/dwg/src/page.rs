//! Which pages a drawing becomes, and where each sheet sits on its paper.

use acadrust::CadDocument;
use acadrust::entities::EntityType;
use acadrust::objects::ObjectType;
use acadrust::render::DisplaySpace;

/// ISO A3 landscape, the paper model space is fitted on, in millimetres.
pub(crate) const A3: (f64, f64) = (420.0, 297.0);
/// The margin around model space fitted on A3.
pub(crate) const MARGIN_MM: f64 = 10.0;
/// The largest page side PDF allows (ISO 32000-2 Annex C: 14 400 units), in millimetres.
pub(crate) const MAX_SIDE_MM: f64 = 14_400.0 * 25.4 / 72.0;

/// Makes the drawing print as a plot: lineweights are drawn whether or not they are shown on
/// screen (`LWDISPLAY`), and layers that don't plot (their plot setting is off, or the
/// `Defpoints` layer) are left out like layers that are off.
pub(crate) fn prepare(doc: &mut CadDocument, notes: &mut Vec<crate::CadNote>) {
    doc.header.lineweight_display = true;
    let mut hidden = 0usize;
    for layer in doc.layers.iter_mut() {
        let not_plotted = !layer.is_plottable || layer.name.eq_ignore_ascii_case("Defpoints");
        if not_plotted && !layer.flags.off && !layer.flags.frozen {
            layer.flags.off = true;
            hidden += 1;
        }
    }
    if hidden > 0 {
        notes.push(crate::CadNote::NotPlotted(hidden));
    }
}

/// One page to draw.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PagePlan {
    /// The layout tab's name, or `Model`.
    pub name: String,
    pub space: DisplaySpace,
    pub paper: Paper,
}

/// The paper of a page.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Paper {
    /// A layout's paper: its size in millimetres (turned as it is plotted), millimetres per
    /// paper-space unit, and the paper-space point at the paper's lower-left corner when the
    /// layout's limits are the paper (else the sheet is centred).
    Sheet { width_mm: f64, height_mm: f64, mm_per_unit: f64, origin: Option<(f64, f64)> },
    /// Fitted on A3 with a margin, turned to suit the drawing: model space, or a layout whose
    /// paper size is unknown.
    Fit,
}

/// The pages of `doc`: every layout tab that holds something, in tab order; model space alone
/// when no layout does.
pub(crate) fn plans(doc: &CadDocument) -> Vec<PagePlan> {
    let mut layouts: Vec<(i16, String, PagePlan)> = Vec::new();
    for object in doc.objects.values() {
        let ObjectType::Layout(layout) = object else { continue };
        if layout.name.eq_ignore_ascii_case("model") {
            continue;
        }
        let Some(block) = doc.block_records.iter().find(|b| b.handle == layout.block_record).map(|b| b.name.clone()) else {
            continue;
        };
        if !holds_something(doc, &block) {
            continue;
        }
        let plan = PagePlan { name: layout.name.clone(), space: DisplaySpace::Layout(layout.name.clone()), paper: sheet(layout) };
        layouts.push((layout.tab_order, layout.name.clone(), plan));
    }
    layouts.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    let mut plans: Vec<PagePlan> = layouts.into_iter().map(|(_, _, plan)| plan).collect();
    if plans.is_empty() {
        plans.push(PagePlan { name: "Model".into(), space: DisplaySpace::Model, paper: Paper::Fit });
    }
    plans
}

/// Whether the layout block `block` holds anything besides its paper-space viewport (id 1).
fn holds_something(doc: &CadDocument, block: &str) -> bool {
    doc.entities_in_block(block).any(|e| match e {
        EntityType::Viewport(vp) => vp.id != 1 && vp.width.abs() > 1e-9 && vp.height.abs() > 1e-9,
        EntityType::Seqend(_) => false,
        _ => true,
    })
}

/// A layout's paper, from its plot settings.
fn sheet(layout: &acadrust::objects::Layout) -> Paper {
    let (w, h) = (layout.paper_width, layout.paper_height);
    let sane = |v: f64| v.is_finite() && (10.0..=MAX_SIDE_MM).contains(&v);
    if !sane(w) || !sane(h) {
        return Paper::Fit;
    }
    // 1 and 3 turn the paper a quarter turn.
    let (width_mm, height_mm) = if matches!(layout.plot_rotation, 1 | 3) { (h, w) } else { (w, h) };
    // Paper units: 0 inches, 1 millimetres (2, pixels, is not a plotting unit; read as mm).
    let mut mm_per_unit = if layout.plot_paper_units == 0 { 25.4 } else { 1.0 };
    // A layout plots at 1:1 unless it says otherwise.
    let (num, den) = (layout.plot_scale_numerator, layout.plot_scale_denominator);
    if num.is_finite() && den.is_finite() && num > 0.0 && den > 0.0 && (0.01..=100.0).contains(&(num / den)) {
        mm_per_unit *= num / den;
    }
    // A layout's limits are the paper, in paper-space units: their lower-left corner is the
    // paper's. Trusted only when they measure the paper (within 1 %).
    let (min, max) = (layout.min_limits, layout.max_limits);
    let (lw, lh) = ((max.0 - min.0) * mm_per_unit, (max.1 - min.1) * mm_per_unit);
    let close = |a: f64, b: f64| a.is_finite() && (a - b).abs() <= b * 0.01;
    let origin = (close(lw, width_mm) && close(lh, height_mm)).then_some(min);
    Paper::Sheet { width_mm, height_mm, mm_per_unit, origin }
}
