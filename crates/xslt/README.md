# migez-xslt

Layer L0 (standalone). An XSLT 1.0 and XPath 1.0 processor for stylesheets nobody vouches for:
the ones Turkish e-invoices (UBL-TR) carry inside them. Written for Pdfrp 2.0.0 over `roxmltree`;
no other dependency.

```rust
let t = migez_xslt::transform(xml, stylesheet, &migez_xslt::Limits::default())?;
let html = t.serialize();
```

## Safe by construction

- Nothing outside the two texts is read. `document()` is an error, `xsl:import` and `xsl:include`
  are refused when the stylesheet is read, and DTDs are refused in both texts (`roxmltree` with
  `allow_dtd: false`), so there are no external entities, no XXE and no entity expansion. The
  crate has no file, network or clock access.
- Script extensions (`msxsl:script` and the like) are top-level elements in another namespace:
  they are never read. Calling an extension function is an error; only `node-set()` of the
  Microsoft, EXSLT and Xalan namespaces works.
- Work is bounded by `Limits`: input size, nodes, steps (every instruction and node visited),
  template depth and result size. A transformation runs on its own thread with a 256 MB stack; a
  panic there comes back as an error.

## What it runs

Every XSLT 1.0 instruction except `xsl:apply-imports` and `xsl:namespace-alias` (`xsl:number`
without `level="multiple"`), every XPath 1.0 function and axis except the namespace axis,
`format-number` with `xsl:decimal-format` (JDK patterns, rounding half away from zero), keys,
attribute sets, modes, priorities, sorting, result tree fragments, and XPath 2.0's `exists()` and
`empty()`. A stylesheet whose `version` is not 1.0 runs forwards-compatibly (§2.5): XSLT 2.0
declarations such as `xsl:character-map` are skipped, as browsers' XSLT 1.0 processors skip them
in the 2.0-labelled stylesheets e-invoices carry. An instruction it doesn't know fails only if it
runs, naming it, unless it has an `xsl:fallback`.

The result is a tree (`Transformed`) the caller may change before `serialize` writes it with the
stylesheet's output method (`html`, `xml`, `text`).

`usage` surveys a stylesheet without running it: which XSLT elements and functions it uses.
`tests/gib.rs` runs every sample of GİB's UBL-TR package (not in this repository; set
`MIGEZ_EFATURA_DIR` to its `xml` folder) and prints that survey.
