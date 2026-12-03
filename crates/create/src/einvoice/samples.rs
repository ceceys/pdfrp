//! Made-up UBL-TR documents for the tests here and in the engine (feature `test-samples`): no real
//! company or person; the tax numbers are invented, with check digits worked out for the tests.
//! The stylesheet is written for the tests, shaped like the ones e-invoices carry: logo and
//! signature as `data:` images, the QR code's text in `#qrvalue` with a script to draw it into
//! `#qrcode`, and (hostile) what a stylesheet must not get to do.

use base64::Engine;

pub const NUMBER: &str = "PDF2026000000001";
pub const SUPPLIER_VKN: &str = "9876543217";
pub const CUSTOMER_VKN: &str = "0246813572";

/// A PNG of `w`×`h` pixels of one colour (empty if it can't be made).
pub fn solid_png(w: u32, h: u32, rgb: [u8; 3]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut e = png::Encoder::new(&mut out, w, h);
    e.set_color(png::ColorType::Rgb);
    e.set_depth(png::BitDepth::Eight);
    let pixels: Vec<u8> = (0..w * h).flat_map(|_| rgb).collect();
    let written = e.write_header().and_then(|mut writer| writer.write_image_data(&pixels).and_then(|()| writer.finish()));
    if written.is_err() {
        return Vec::new();
    }
    out
}

fn data_png(w: u32, h: u32, rgb: [u8; 3]) -> String {
    format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(solid_png(w, h, rgb)))
}

/// The colours of the test stylesheet's logo and signature.
pub const LOGO_RGB: [u8; 3] = [200, 30, 30];
pub const SIGNATURE_RGB: [u8; 3] = [30, 30, 200];

/// The test stylesheet: the invoice's facts, its lines with format-number, a logo and a signature
/// image, the QR code's text and its script, and (with `hostile`) a script that writes text, an
/// image from a web address, an event handler, an external style sheet, a frame and a
/// `javascript:` link.
pub fn test_stylesheet(hostile: bool) -> String {
    let logo = data_png(40, 20, LOGO_RGB);
    let signature = data_png(60, 20, SIGNATURE_RGB);
    let extra = if hostile {
        r#"<script>document.body.innerHTML += 'JS-CALISTI';</script><img src="http://127.0.0.1:9/dis-gorsel.png"/><link rel="stylesheet" href="https://example.invalid/a.css"/><iframe src="file:///C:/Windows/win.ini"></iframe><a href="javascript:alert(1)">bağlantı</a>"#
    } else {
        ""
    };
    let body_attrs = if hostile { r#" onload="document.title='x'""# } else { "" };
    format!(
        r##"<xsl:stylesheet version="2.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:n1="urn:oasis:names:specification:ubl:schema:xsd:Invoice-2" xmlns:cac="urn:oasis:names:specification:ubl:schema:xsd:CommonAggregateComponents-2" xmlns:cbc="urn:oasis:names:specification:ubl:schema:xsd:CommonBasicComponents-2">
<xsl:output method="html" doctype-public="-//W3C//DTD HTML 4.01 Transitional//EN" doctype-system="http://www.w3.org/TR/html4/loose.dtd"/>
<xsl:decimal-format name="european" decimal-separator="," grouping-separator="." NaN=""/>
<xsl:template match="/"><html><head><title>e-Fatura</title><style>body {{ font-family: Arial; }} td {{ border: 1px solid #000; }}</style></head>
<body{body_attrs}><img id="logo" src="{logo}" width="80" height="40"/>{extra}
<h1>e-FATURA</h1>
<p>Fatura No: <xsl:value-of select="n1:Invoice/cbc:ID"/></p>
<p>Fatura Tarihi: <xsl:value-of select="concat(substring(n1:Invoice/cbc:IssueDate,9,2),'-',substring(n1:Invoice/cbc:IssueDate,6,2),'-',substring(n1:Invoice/cbc:IssueDate,1,4))"/></p>
<p>VKN: <xsl:value-of select="n1:Invoice/cac:AccountingSupplierParty/cac:Party/cac:PartyIdentification/cbc:ID[@schemeID='VKN']"/></p>
<p>Alıcı VKN: <xsl:value-of select="n1:Invoice/cac:AccountingCustomerParty/cac:Party/cac:PartyIdentification/cbc:ID[@schemeID='VKN']"/></p>
<table><xsl:for-each select="n1:Invoice/cac:InvoiceLine"><tr><td><xsl:value-of select="cac:Item/cbc:Name"/></td><td><xsl:value-of select="format-number(cbc:LineExtensionAmount, '###.##0,00', 'european')"/> TL</td></tr></xsl:for-each></table>
<p>Ödenecek Tutar: <xsl:value-of select="format-number(n1:Invoice/cac:LegalMonetaryTotal/cbc:PayableAmount, '###.##0,00', 'european')"/> TL</p>
<div id="qrcode"/><div id="qrvalue" style="display:none"> {{"no":"<xsl:value-of select="n1:Invoice/cbc:ID"/>", "tarih":"<xsl:value-of select="n1:Invoice/cbc:IssueDate"/>", "vkn":"<xsl:value-of select="n1:Invoice/cac:AccountingSupplierParty/cac:Party/cac:PartyIdentification/cbc:ID"/>", "odenecek":"<xsl:value-of select="n1:Invoice/cac:LegalMonetaryTotal/cbc:PayableAmount"/>"}} </div>
<script type="text/javascript">var q = new QRCode(document.getElementById("qrcode")); q.makeCode(document.getElementById("qrvalue").innerHTML);</script>
<img id="imza" src="{signature}" width="120" height="40"/>
</body></html></xsl:template></xsl:stylesheet>"##
    )
}

/// The QR code text the test stylesheet writes for [`invoice`].
pub fn expected_qr() -> String {
    format!(r#"{{"no":"{NUMBER}", "tarih":"2026-12-02", "vkn":"{SUPPLIER_VKN}", "odenecek":"3900.60"}}"#)
}

/// A made-up e-invoice, with `stylesheet` embedded (base64) if given.
pub fn invoice(stylesheet: Option<&str>) -> String {
    let attachment = stylesheet
        .map(|s| {
            format!(
                r#"<cac:AdditionalDocumentReference><cbc:ID>{NUMBER}</cbc:ID><cbc:IssueDate>2026-12-02</cbc:IssueDate><cbc:DocumentType>XSLT</cbc:DocumentType><cac:Attachment><cbc:EmbeddedDocumentBinaryObject characterSetCode="UTF-8" encodingCode="Base64" filename="{NUMBER}.xslt" mimeCode="application/xml">{}</cbc:EmbeddedDocumentBinaryObject></cac:Attachment></cac:AdditionalDocumentReference>"#,
                base64::engine::general_purpose::STANDARD.encode(s)
            )
        })
        .unwrap_or_default();
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<Invoice xmlns="urn:oasis:names:specification:ubl:schema:xsd:Invoice-2" xmlns:cac="urn:oasis:names:specification:ubl:schema:xsd:CommonAggregateComponents-2" xmlns:cbc="urn:oasis:names:specification:ubl:schema:xsd:CommonBasicComponents-2">
<cbc:UBLVersionID>2.1</cbc:UBLVersionID><cbc:CustomizationID>TR1.2</cbc:CustomizationID><cbc:ProfileID>TICARIFATURA</cbc:ProfileID>
<cbc:ID>{NUMBER}</cbc:ID><cbc:CopyIndicator>false</cbc:CopyIndicator><cbc:UUID>3F2B6C1E-0000-4000-8000-000000000001</cbc:UUID>
<cbc:IssueDate>2026-12-02</cbc:IssueDate><cbc:InvoiceTypeCode>SATIS</cbc:InvoiceTypeCode><cbc:Note>Deneme amaçlı uydurma bir faturadır.</cbc:Note>
<cbc:DocumentCurrencyCode>TRY</cbc:DocumentCurrencyCode><cbc:LineCountNumeric>2</cbc:LineCountNumeric>{attachment}
<cac:AccountingSupplierParty><cac:Party><cac:PartyIdentification><cbc:ID schemeID="VKN">{SUPPLIER_VKN}</cbc:ID></cac:PartyIdentification><cac:PartyName><cbc:Name>Deneme Yazılım A.Ş.</cbc:Name></cac:PartyName><cac:PostalAddress><cbc:StreetName>Örnek Cad.</cbc:StreetName><cbc:BuildingNumber>1</cbc:BuildingNumber><cbc:CitySubdivisionName>Kadıköy</cbc:CitySubdivisionName><cbc:CityName>İstanbul</cbc:CityName></cac:PostalAddress><cac:PartyTaxScheme><cac:TaxScheme><cbc:Name>Kadıköy</cbc:Name></cac:TaxScheme></cac:PartyTaxScheme></cac:Party></cac:AccountingSupplierParty>
<cac:AccountingCustomerParty><cac:Party><cac:PartyIdentification><cbc:ID schemeID="VKN">{CUSTOMER_VKN}</cbc:ID></cac:PartyIdentification><cac:PartyName><cbc:Name>Örnek Ticaret Ltd. Şti.</cbc:Name></cac:PartyName><cac:PostalAddress><cbc:StreetName>Deneme Sok.</cbc:StreetName><cbc:BuildingNumber>2</cbc:BuildingNumber><cbc:CityName>Ankara</cbc:CityName></cac:PostalAddress></cac:Party></cac:AccountingCustomerParty>
<cac:TaxTotal><cbc:TaxAmount currencyID="TRY">650.10</cbc:TaxAmount><cac:TaxSubtotal><cbc:TaxableAmount currencyID="TRY">3250.50</cbc:TaxableAmount><cbc:TaxAmount currencyID="TRY">650.10</cbc:TaxAmount><cbc:Percent>20</cbc:Percent><cac:TaxCategory><cac:TaxScheme><cbc:Name>KDV</cbc:Name><cbc:TaxTypeCode>0015</cbc:TaxTypeCode></cac:TaxScheme></cac:TaxCategory></cac:TaxSubtotal></cac:TaxTotal>
<cac:LegalMonetaryTotal><cbc:LineExtensionAmount currencyID="TRY">3250.50</cbc:LineExtensionAmount><cbc:TaxExclusiveAmount currencyID="TRY">3250.50</cbc:TaxExclusiveAmount><cbc:TaxInclusiveAmount currencyID="TRY">3900.60</cbc:TaxInclusiveAmount><cbc:PayableAmount currencyID="TRY">3900.60</cbc:PayableAmount></cac:LegalMonetaryTotal>
<cac:InvoiceLine><cbc:ID>1</cbc:ID><cbc:InvoicedQuantity unitCode="C62">2</cbc:InvoicedQuantity><cbc:LineExtensionAmount currencyID="TRY">3000.00</cbc:LineExtensionAmount><cac:TaxTotal><cbc:TaxAmount currencyID="TRY">600.00</cbc:TaxAmount><cac:TaxSubtotal><cbc:TaxAmount currencyID="TRY">600.00</cbc:TaxAmount><cbc:Percent>20</cbc:Percent><cac:TaxCategory><cac:TaxScheme><cbc:Name>KDV</cbc:Name><cbc:TaxTypeCode>0015</cbc:TaxTypeCode></cac:TaxScheme></cac:TaxCategory></cac:TaxSubtotal></cac:TaxTotal><cac:Item><cbc:Name>Danışmanlık hizmeti</cbc:Name></cac:Item><cac:Price><cbc:PriceAmount currencyID="TRY">1500.00</cbc:PriceAmount></cac:Price></cac:InvoiceLine>
<cac:InvoiceLine><cbc:ID>2</cbc:ID><cbc:InvoicedQuantity unitCode="C62">1</cbc:InvoicedQuantity><cbc:LineExtensionAmount currencyID="TRY">250.50</cbc:LineExtensionAmount><cac:TaxTotal><cbc:TaxAmount currencyID="TRY">50.10</cbc:TaxAmount><cac:TaxSubtotal><cbc:TaxAmount currencyID="TRY">50.10</cbc:TaxAmount><cbc:Percent>20</cbc:Percent><cac:TaxCategory><cac:TaxScheme><cbc:Name>KDV</cbc:Name><cbc:TaxTypeCode>0015</cbc:TaxTypeCode></cac:TaxScheme></cac:TaxCategory></cac:TaxSubtotal></cac:TaxTotal><cac:Item><cbc:Name>Yazılım lisansı</cbc:Name></cac:Item><cac:Price><cbc:PriceAmount currencyID="TRY">250.50</cbc:PriceAmount></cac:Price></cac:InvoiceLine>
</Invoice>"#
    )
}

/// A made-up e-despatch advice, without a stylesheet.
pub fn despatch() -> String {
    r#"<?xml version="1.0" encoding="UTF-8"?>
<DespatchAdvice xmlns="urn:oasis:names:specification:ubl:schema:xsd:DespatchAdvice-2" xmlns:cac="urn:oasis:names:specification:ubl:schema:xsd:CommonAggregateComponents-2" xmlns:cbc="urn:oasis:names:specification:ubl:schema:xsd:CommonBasicComponents-2">
<cbc:ProfileID>TEMELIRSALIYE</cbc:ProfileID><cbc:ID>IRS2026000000007</cbc:ID><cbc:IssueDate>2026-12-01</cbc:IssueDate><cbc:DespatchAdviceTypeCode>SEVK</cbc:DespatchAdviceTypeCode>
<cac:DespatchSupplierParty><cac:Party><cac:PartyIdentification><cbc:ID schemeID="VKN">9876543217</cbc:ID></cac:PartyIdentification><cac:PartyName><cbc:Name>Deneme Yazılım A.Ş.</cbc:Name></cac:PartyName></cac:Party></cac:DespatchSupplierParty>
<cac:DeliveryCustomerParty><cac:Party><cac:PartyIdentification><cbc:ID schemeID="VKN">0246813572</cbc:ID></cac:PartyIdentification><cac:PartyName><cbc:Name>Örnek Ticaret Ltd. Şti.</cbc:Name></cac:PartyName></cac:Party></cac:DeliveryCustomerParty>
<cac:DespatchLine><cbc:ID>1</cbc:ID><cbc:DeliveredQuantity unitCode="KGM">12.5</cbc:DeliveredQuantity><cac:Item><cbc:Name>Kuru kayısı</cbc:Name></cac:Item></cac:DespatchLine>
</DespatchAdvice>"#
        .to_string()
}
