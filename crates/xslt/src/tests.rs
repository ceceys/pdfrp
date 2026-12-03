use super::*;

fn sheet(body: &str) -> String {
    format!(
        r#"<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:u="urn:u" xmlns:msxsl="urn:schemas-microsoft-com:xslt"><xsl:output method="html"/>{body}</xsl:stylesheet>"#
    )
}

fn run_html(xml: &str, body: &str) -> String {
    match transform(xml, &sheet(body), &Limits::default()) {
        Ok(t) => t.serialize(),
        Err(e) => panic!("{e}"),
    }
}

fn run_err(xml: &str, stylesheet: &str) -> Error {
    match transform(xml, stylesheet, &Limits::default()) {
        Ok(t) => panic!("expected an error, got {}", t.serialize()),
        Err(e) => e,
    }
}

const INVOICE: &str = r#"<Invoice xmlns:u="urn:u"><u:ID>ABC2026000000001</u:ID><u:Date>2026-12-02</u:Date>
<u:Line n="1"><u:Name>Kalem A</u:Name><u:Qty>2</u:Qty><u:Price>10.5</u:Price></u:Line>
<u:Line n="2"><u:Name>Kalem B</u:Name><u:Qty>1</u:Qty><u:Price>1250</u:Price></u:Line>
<u:Line n="3"><u:Name>Kalem C</u:Name><u:Qty>3</u:Qty><u:Price>0.25</u:Price></u:Line></Invoice>"#;

#[test]
fn templates_values_and_loops() {
    let out = run_html(
        INVOICE,
        r#"<xsl:template match="/"><html><body><xsl:apply-templates select="Invoice"/></body></html></xsl:template>
           <xsl:template match="Invoice"><h1><xsl:value-of select="u:ID"/></h1><table><xsl:for-each select="u:Line"><tr><td><xsl:value-of select="position()"/></td><td><xsl:value-of select="u:Name"/></td></tr></xsl:for-each></table><p><xsl:value-of select="count(u:Line)"/> / <xsl:value-of select="sum(u:Line/u:Qty)"/></p></xsl:template>"#,
    );
    assert_eq!(
        out,
        "<html><body><h1>ABC2026000000001</h1><table><tr><td>1</td><td>Kalem A</td></tr><tr><td>2</td><td>Kalem B</td></tr><tr><td>3</td><td>Kalem C</td></tr></table><p>3 / 6</p></body></html>"
    );
}

/// Whitespace is XML's (XSLT §3.4, XPath §4.2), not Unicode's: a text node of a no-break space
/// alone (`&#160;`, which stylesheets put between an amount and its currency) is kept in the
/// stylesheet and under `xsl:strip-space`, and `normalize-space` leaves it. An earlier build
/// dropped it: Pdfrp's own layout wrote "110,00TRY".
#[test]
fn a_no_break_space_is_not_whitespace() {
    let out = run_html(
        "<r><a>110,00</a><c>TRY</c><s>&#160;</s><w> \t\n</w><n>  x&#160;&#160;y \n z  </n></r>",
        r#"<xsl:strip-space elements="*"/><xsl:template match="/"><p><xsl:value-of select="r/a"/>&#160;<xsl:value-of select="r/c"/>|<xsl:value-of select="count(r/s/text())"/>|<xsl:value-of select="count(r/w/text())"/>|<xsl:value-of select="normalize-space(r/n)"/></p>
           </xsl:template>"#,
    );
    assert_eq!(out, "<p>110,00\u{a0}TRY|1|0|x\u{a0}\u{a0}y z</p>");
}

#[test]
fn format_number_with_a_european_decimal_format() {
    let out = run_html(
        INVOICE,
        r#"<xsl:decimal-format name="european" decimal-separator="," grouping-separator="." NaN=""/>
           <xsl:template match="/"><xsl:for-each select="//u:Line"><xsl:value-of select="format-number(u:Qty * u:Price, '###.##0,00', 'european')"/>;</xsl:for-each><xsl:value-of select="format-number(u:nothing, '###.##0,00', 'european')"/>|</xsl:template>"#,
    );
    assert_eq!(out, "21,00;1.250,00;0,75;|");
}

#[test]
fn sorting_choosing_and_attributes() {
    let out = run_html(
        INVOICE,
        r#"<xsl:template match="/"><ul><xsl:for-each select="//u:Line"><xsl:sort select="u:Price" data-type="number" order="descending"/><li class="r{@n}"><xsl:attribute name="title"><xsl:value-of select="u:Name"/></xsl:attribute><xsl:choose><xsl:when test="u:Price &gt; 100">big</xsl:when><xsl:when test="u:Price &gt; 1">mid</xsl:when><xsl:otherwise>small</xsl:otherwise></xsl:choose></li></xsl:for-each></ul></xsl:template>"#,
    );
    assert_eq!(
        out,
        r#"<ul><li class="r2" title="Kalem B">big</li><li class="r1" title="Kalem A">mid</li><li class="r3" title="Kalem C">small</li></ul>"#
    );
}

#[test]
fn named_templates_parameters_and_recursion() {
    let out = run_html(
        "<a/>",
        r#"<xsl:template match="/"><xsl:call-template name="repeat"><xsl:with-param name="n" select="4"/></xsl:call-template></xsl:template>
           <xsl:template name="repeat"><xsl:param name="n"/><xsl:param name="mark" select="'*'"/><xsl:if test="$n &gt; 0"><xsl:value-of select="$mark"/><xsl:call-template name="repeat"><xsl:with-param name="n" select="$n - 1"/></xsl:call-template></xsl:if></xsl:template>"#,
    );
    assert_eq!(out, "****");
}

#[test]
fn modes_priorities_and_built_in_rules() {
    let out = run_html(
        "<r><a>1</a><b>2</b><c>3</c></r>",
        r#"<xsl:template match="/"><xsl:apply-templates/>|<xsl:apply-templates select="r/*" mode="m"/></xsl:template>
           <xsl:template match="*" priority="-1">[<xsl:value-of select="name()"/>]</xsl:template>
           <xsl:template match="r"><xsl:apply-templates/></xsl:template>
           <xsl:template match="b">B</xsl:template>
           <xsl:template match="r/c">C</xsl:template>
           <xsl:template match="*" mode="m">(<xsl:value-of select="."/>)</xsl:template>"#,
    );
    assert_eq!(out, "[a]BC|(1)(2)(3)");
}

#[test]
fn variables_fragments_node_set_and_copy_of() {
    let out = run_html(
        INVOICE,
        r#"<xsl:variable name="g" select="count(//u:Line)"/>
           <xsl:template match="/"><xsl:variable name="frag"><x>1</x><x>2</x></xsl:variable><xsl:value-of select="$g"/>:<xsl:value-of select="sum(msxsl:node-set($frag)/x)"/>:<xsl:copy-of select="$frag"/><xsl:copy-of select="//u:Line[2]/u:Name"/></xsl:template>"#,
    );
    assert_eq!(out, "3:3:<x>1</x><x>2</x><u:Name>Kalem B</u:Name>");
}

#[test]
fn keys_and_string_functions() {
    let out = run_html(
        INVOICE,
        r#"<xsl:key name="byName" match="u:Line" use="u:Name"/>
           <xsl:template match="/"><xsl:value-of select="key('byName', 'Kalem C')/@n"/>;<xsl:value-of select="translate('ĞÜŞÇİÖğüşçıö','ĞÜŞÇİÖğüşçıö','GUSCIOguscio')"/>;<xsl:value-of select="substring('2026-12-02', 9, 2)"/>.<xsl:value-of select="substring-before(substring-after('2026-12-02','-'),'-')"/>;<xsl:value-of select="normalize-space('  a   b ')"/>;<xsl:value-of select="concat(floor(2.7), round(2.5), ceiling(2.1))"/>;<xsl:value-of select="starts-with(//u:ID, 'ABC') and contains(//u:ID, '2026')"/>;<xsl:value-of select="string-length('çağ')"/></xsl:template>"#,
    );
    assert_eq!(out, "3;GUSCIOguscio;02.12;a b;233;true;3");
}

#[test]
fn numbers_and_comparisons() {
    let out = run_html(
        INVOICE,
        r#"<xsl:template match="/"><xsl:for-each select="//u:Line"><xsl:number/>.</xsl:for-each><xsl:number value="4" format="i"/>;<xsl:value-of select="//u:Line/u:Qty = 3"/>;<xsl:value-of select="//u:Line/u:Qty != 2"/>;<xsl:value-of select="1 div 0"/>;<xsl:value-of select="10 mod 3"/>;<xsl:value-of select="-0.5 + 1"/></xsl:template>"#,
    );
    assert_eq!(out, "1.2.3.iv;true;true;Infinity;1;0.5");
}

#[test]
fn exists_and_empty_from_xpath_2() {
    let out = run_html(
        INVOICE,
        r#"<xsl:template match="/"><xsl:value-of select="exists(//u:Line[u:Name='Kalem B'])"/>;<xsl:value-of select="exists(//u:Nope)"/>;<xsl:value-of select="empty(//u:Nope)"/></xsl:template>"#,
    );
    assert_eq!(out, "true;false;true");
}

#[test]
fn html_output_escapes_text_and_keeps_void_elements() {
    let out = run_html(
        "<a>x &lt; y &amp; z</a>",
        r#"<xsl:template match="/"><html><head><style>td &gt; b {}</style></head><body><p title="a&quot;b"><xsl:value-of select="a"/></p><br/><img src="data:image/png;base64,AA=="/></body></html></xsl:template>"#,
    );
    assert_eq!(
        out,
        r#"<html><head><style>td > b {}</style></head><body><p title="a&quot;b">x &lt; y &amp; z</p><br><img src="data:image/png;base64,AA=="></body></html>"#
    );
}

#[test]
fn a_version_2_stylesheet_runs_forwards_compatibly() {
    // GİB's stylesheets say version="2.0" and declare a character map; a 1.0 processor skips it.
    let s = r#"<xsl:stylesheet version="2.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"><xsl:character-map name="m"><xsl:output-character character="&#128;" string=""/></xsl:character-map><xsl:output method="html" doctype-public="-//W3C//DTD HTML 4.01 Transitional//EN"/><xsl:template match="/"><html><xsl:value-of select="a"/></html></xsl:template></xsl:stylesheet>"#;
    let t = transform("<a>ok</a>", s, &Limits::default()).unwrap();
    assert_eq!(t.serialize(), "<!DOCTYPE html PUBLIC \"-//W3C//DTD HTML 4.01 Transitional//EN\">\n<html>ok</html>");
    // In a 1.0 stylesheet the same declaration is an error.
    let s1 = s.replace("version=\"2.0\"", "version=\"1.0\"");
    assert!(matches!(run_err("<a/>", &s1), Error::Stylesheet(_)));
}

#[test]
fn nothing_outside_the_two_texts_is_read() {
    // document() is an error, whatever it names.
    for target in ["'file:///C:/Windows/win.ini'", "'http://127.0.0.1/x.xml'", "''"] {
        let e = run_err("<a/>", &sheet(&format!(r#"<xsl:template match="/"><xsl:copy-of select="document({target})"/></xsl:template>"#)));
        assert!(matches!(&e, Error::Runtime(m) if m.contains("document()")), "{target}: {e}");
    }
    // xsl:import and xsl:include are refused before anything runs.
    for decl in [r#"<xsl:import href="other.xsl"/>"#, r#"<xsl:include href="http://127.0.0.1/a.xsl"/>"#] {
        assert!(matches!(run_err("<a/>", &sheet(decl)), Error::Stylesheet(_)), "{decl}");
    }
    // A DTD (external entities, entity expansion) in the document or the stylesheet is refused.
    let xxe = r#"<?xml version="1.0"?><!DOCTYPE a [<!ENTITY x SYSTEM "file:///C:/Windows/win.ini">]><a>&x;</a>"#;
    assert!(matches!(run_err(xxe, &sheet(r#"<xsl:template match="/"><xsl:value-of select="a"/></xsl:template>"#)), Error::Xml(_)));
    let laughs = r#"<?xml version="1.0"?><!DOCTYPE a [<!ENTITY l "lol"><!ENTITY l2 "&l;&l;&l;&l;">]><a>&l2;</a>"#;
    assert!(matches!(run_err(laughs, &sheet("")), Error::Xml(_)));
    let dtd_sheet = format!("<!DOCTYPE xsl:stylesheet [<!ENTITY e SYSTEM \"x\">]>{}", sheet(""));
    assert!(matches!(run_err("<a/>", &dtd_sheet), Error::Stylesheet(_)));
}

#[test]
fn script_extensions_are_never_run() {
    let s = r#"<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:msxsl="urn:schemas-microsoft-com:xslt" xmlns:js="urn:js">
        <msxsl:script language="JScript" implements-prefix="js">function f() { return new ActiveXObject("WScript.Shell").Run("calc"); }</msxsl:script>
        <xsl:output method="html"/>
        <xsl:template match="/"><p><xsl:value-of select="js:f()"/></p></xsl:template></xsl:stylesheet>"#;
    let e = run_err("<a/>", s);
    assert!(matches!(&e, Error::Runtime(m) if m.contains("js:f()") && m.contains("never run")), "{e}");
    // The script element itself writes nothing and is skipped where nothing calls it.
    let quiet = s.replace(r#"<xsl:value-of select="js:f()"/>"#, "ok");
    assert_eq!(transform("<a/>", &quiet, &Limits::default()).unwrap().serialize(), "<p>ok</p>");
}

#[test]
fn runaway_stylesheets_are_stopped() {
    let forever = sheet(
        r#"<xsl:template match="/"><xsl:call-template name="f"/></xsl:template><xsl:template name="f"><xsl:call-template name="f"/></xsl:template>"#,
    );
    assert!(matches!(run_err("<a/>", &forever), Error::Limit(_)));
    let wide = sheet(
        r#"<xsl:template match="/"><xsl:call-template name="w"><xsl:with-param name="n" select="0"/></xsl:call-template></xsl:template>
           <xsl:template name="w"><xsl:param name="n"/><xsl:if test="$n &lt; 10"><xsl:call-template name="w"><xsl:with-param name="n" select="$n + 1"/></xsl:call-template><xsl:call-template name="w"><xsl:with-param name="n" select="$n + 1"/></xsl:call-template></xsl:if></xsl:template>"#,
    );
    let small = Limits { max_steps: 1_000, ..Limits::default() };
    assert!(matches!(transform("<a/>", &wide, &small), Err(Error::Limit(_))));
    let big_output =
        sheet(r#"<xsl:template match="/"><xsl:for-each select="//node()"><xsl:value-of select="'0123456789'"/></xsl:for-each></xsl:template>"#);
    let tiny = Limits { max_output: 15, ..Limits::default() };
    assert!(matches!(transform("<a><b/><c/></a>", &big_output, &tiny), Err(Error::Limit(_))));
    let input = Limits { max_input: 10, ..Limits::default() };
    assert!(matches!(transform("<a>0123456789</a>", &sheet(""), &input), Err(Error::Limit(_))));
}

#[test]
fn bad_expressions_are_errors_not_crashes() {
    for expr in ["(", "a[", "1 +", "'open", "$", "foo:bar(1)", "//@*[", "a/b/", "unknown-axis::x", "))", "5 div"] {
        let s = sheet(&format!(r#"<xsl:template match="/"><xsl:value-of select="{expr}"/></xsl:template>"#));
        assert!(transform("<a/>", &s, &Limits::default()).is_err(), "{expr}");
    }
    let deep = format!("{}1{}", "(".repeat(5000), ")".repeat(5000));
    assert!(
        transform("<a/>", &sheet(&format!(r#"<xsl:template match="/"><xsl:value-of select="{deep}"/></xsl:template>"#)), &Limits::default()).is_err()
    );
}

#[test]
fn the_survey_counts_elements_and_functions() {
    let u = usage(&sheet(r#"<xsl:template match="/"><xsl:value-of select="format-number(sum(a), '0')"/><p title="{count(b)}"/></xsl:template>"#))
        .unwrap();
    assert_eq!(u.version, "1.0");
    assert_eq!(u.elements.get("xsl:value-of"), Some(&1));
    assert_eq!(u.elements.get("xsl:template"), Some(&1));
    assert_eq!(u.functions.keys().map(String::as_str).collect::<Vec<_>>(), ["count", "format-number", "sum"]);
}
