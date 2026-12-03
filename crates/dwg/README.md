# migez-dwg

Layer L4. Drawings (DWG and DXF) to PDF, for Pdfrp 2.0.0. The drawing is read by acadrust
0.6.9, vendored with Pdfrp's changes (`vendor/acadrust`, MPL-2.0, the third exception of AGENTS.md
§1.2); everything after the scene is Pdfrp's, written with `migez-cos`.

```rust
let (doc, info) = migez_dwg::cad_to_pdf("plan.dwg", &bytes, &migez_dwg::CadOptions::default())?;
```

## What a PDF of a drawing is

- **Pages.** Each layout tab that holds something is a page, in tab order, at its paper size
  (turned as it is plotted), with its viewports. The sheet sits where the layout's limits put it
  when they measure the paper; else it is centred at 1:1, or scaled to fit when it is larger than
  the paper (and a note says so). A drawing without such a layout prints model space fitted on A3,
  turned to suit it, with a 10 mm margin.
- **Paths.** Lines and polylines as paths; arcs, circles and ellipses as cubic Béziers of at most
  90° (never chords); splines as cubic Béziers (rational ones as 16 chords); linetypes as acadrust
  fits them; lineweights in millimetres on paper (`LWDISPLAY` doesn't matter: plots draw them).
- **Fills.** A fill (SOLID, solid hatch, wide polyline, wipeout) is the outline of its triangles,
  filled by the non-zero rule: the edges two triangles share cancel, so no seams show.
- **Layers.** Each layer is an optional content group, listed in the drawing's layer order. Layers
  that are off or frozen and layers that don't plot (set not to plot, or `Defpoints`) are left
  out.
- **Draw order.** By the entity, in the block's sort table order (`SORTENTS`, `DRAWORDER`, as
  acadrust's `render::draw_order` gives it; Pdfrp keeps no copy of that logic);
  model space seen through a layout's viewports at the place of its first viewport.
- **Colours.** The drawing's colours, colour 7 black ([`Colors::Color`]), or everything black
  ([`Colors::Monochrome`], like the `monochrome.ctb` plot style table).
- **Text.** In the standard Helvetica, never embedded (AGENTS.md §1.2, §1.4): its widths come
  from Pdfrp's standard-14 table. The Turkish letters take the six places code page 1254 gives
  them, through `/Differences`, and a ToUnicode CMap makes the text search and copy as written.
  A run's height is the cap height. `%%c`, `%%d`, `%%p` and the other `%%` codes are read. In a
  drawing whose code page is Turkish, `Ý Þ Ð ý þ ð` are read as `İ Ş Ğ ı ş ğ`, as some
  drawings store them ([`CadOptions::turkish_letters`]). Characters Helvetica lacks are written as `?`
  and named in a note.
- Every content stream is compressed.

[`CadInfo`] carries the pages, the layer count and [`CadNote`]s: what was assumed, repaired or left
out, which the app says in the interface language.

## Safe by construction

- Nothing outside the drawing is read: acadrust's `CompileOptions::read_files` is off (no image or
  underlay file a drawing names, a network share included), no font directory is given, and
  external references stay unresolved. acadrust's single-stroke font is not built (no
  `stroke-font` feature): text whose font isn't available comes out as runs set here in Helvetica.
- Reading and drawing run on a thread of their own with a 256 MB stack, behind `catch_unwind`:
  a panic is [`CadError::Damaged`] ("the file may be damaged": it may also be a fault of the reader). A DWG read may decompress at most 1 GB; files over 256 MB are
  refused. A damaged file is read strictly, then leniently (acadrust's failsafe mode).
- acadrust's scene has limits Pdfrp added: 2 000 000 pieces a page, inserts 64 deep, a linetype
  repeating at most 50 000 times a polyline, a hatch at most 1 000 000 lines a family and
  1 000 000 pieces. Coordinates are clipped 200 000 points from the page.
- The tests make their drawings in code (`samples`, `test-samples` feature): acadrust's writer for
  DWG, plain text for DXF. They include damaged files and files built to exhaust memory or time.

## Not yet

Images, proxy objects and OLE; SHX shape fonts (their text is set in Helvetica); fit and aligned
text is set right-aligned to its second point; the plot offset and margins; plot style tables
beyond black only; transparency; the scale for the measuring tool (the page scale is known, not
written into the PDF's measure dictionary); the web build.
