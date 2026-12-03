<?xml version="1.0" encoding="UTF-8"?>
<!--
  Pdfrp's own view of a UBL-TR document that carries no stylesheet: e-Fatura, e-Arşiv Fatura,
  e-İrsaliye, İrsaliye Yanıtı and Uygulama Yanıtı. Written for Pdfrp from the UBL 2.1 element names
  (OASIS); no other stylesheet was copied. MIT OR Apache-2.0, as Pdfrp.
-->
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:cac="urn:oasis:names:specification:ubl:schema:xsd:CommonAggregateComponents-2"
  xmlns:cbc="urn:oasis:names:specification:ubl:schema:xsd:CommonBasicComponents-2"
  exclude-result-prefixes="cac cbc">
  <xsl:output method="html" doctype-public="-//W3C//DTD HTML 4.01 Transitional//EN"/>
  <xsl:decimal-format name="tr" decimal-separator="," grouping-separator="." NaN=""/>

  <xsl:variable name="doc" select="/*"/>
  <xsl:variable name="kind" select="local-name(/*)"/>
  <xsl:variable name="currency" select="$doc/cbc:DocumentCurrencyCode"/>

  <xsl:template match="/">
    <html>
      <head>
        <title><xsl:value-of select="$doc/cbc:ID"/></title>
        <style>
          body { font-family: Arial, Helvetica, sans-serif; font-size: 9pt; color: #000; margin: 0; }
          h1 { font-size: 15pt; margin: 0 0 6pt 0; }
          h2 { font-size: 10pt; margin: 10pt 0 3pt 0; border-bottom: 1px solid #000; }
          table { border-collapse: collapse; width: 100%; }
          td, th { padding: 2pt 4pt; vertical-align: top; text-align: left; }
          .grid td, .grid th { border: 1px solid #555; }
          .grid th { background: #e6e6e6; }
          .num { text-align: right; white-space: nowrap; }
          .label { font-weight: bold; white-space: nowrap; width: 1%; }
          .party { width: 50%; }
          .totals { width: 50%; margin-left: 50%; margin-top: 8pt; }
          .totals td { border: 1px solid #555; }
          .note { margin: 2pt 0; }
          .footnote { margin-top: 14pt; padding-top: 4pt; border-top: 1px solid #555; font-size: 8pt; color: #333; }
        </style>
      </head>
      <body>
        <h1><xsl:call-template name="title"/></h1>
        <table>
          <tr>
            <td class="party"><xsl:call-template name="party"><xsl:with-param name="title" select="'Gönderen'"/><xsl:with-param name="p" select="$doc/cac:AccountingSupplierParty/cac:Party | $doc/cac:DespatchSupplierParty/cac:Party | $doc/cac:SenderParty"/></xsl:call-template></td>
            <td class="party"><xsl:call-template name="details"/></td>
          </tr>
          <tr>
            <td class="party"><xsl:call-template name="party"><xsl:with-param name="title" select="'Alıcı'"/><xsl:with-param name="p" select="$doc/cac:AccountingCustomerParty/cac:Party | $doc/cac:DeliveryCustomerParty/cac:Party | $doc/cac:ReceiverParty"/></xsl:call-template></td>
            <td/>
          </tr>
        </table>
        <xsl:choose>
          <xsl:when test="$kind = 'Invoice'"><xsl:call-template name="invoice-lines"/><xsl:call-template name="invoice-totals"/></xsl:when>
          <xsl:when test="$kind = 'DespatchAdvice'"><xsl:call-template name="despatch-lines"/></xsl:when>
          <xsl:when test="$kind = 'ReceiptAdvice'"><xsl:call-template name="receipt-lines"/></xsl:when>
          <xsl:when test="$kind = 'ApplicationResponse'"><xsl:call-template name="responses"/></xsl:when>
        </xsl:choose>
        <xsl:if test="$doc/cac:PaymentMeans/cac:PayeeFinancialAccount/cbc:ID">
          <h2>Ödeme</h2>
          <xsl:for-each select="$doc/cac:PaymentMeans">
            <div class="note">
              <xsl:if test="cbc:PaymentDueDate">Son ödeme tarihi: <xsl:value-of select="cbc:PaymentDueDate"/>. </xsl:if>
              <xsl:if test="cac:PayeeFinancialAccount/cbc:ID">Hesap: <xsl:value-of select="cac:PayeeFinancialAccount/cbc:ID"/></xsl:if>
            </div>
          </xsl:for-each>
        </xsl:if>
        <xsl:if test="$doc/cbc:Note[normalize-space()]">
          <h2>Notlar</h2>
          <xsl:for-each select="$doc/cbc:Note[normalize-space()]"><div class="note"><xsl:value-of select="."/></div></xsl:for-each>
        </xsl:if>
        <!-- Reviewed wording (02.12.2026), word for word. No GİB emblem is drawn. -->
        <div class="footnote">Bu sayfa XML dosyasındaki bilgilerden Pdfrp'nin kendi yerleşimiyle oluşturulmuştur; belgeyi düzenleyenin görünümü değildir.</div>
      </body>
    </html>
  </xsl:template>

  <xsl:template name="title">
    <xsl:choose>
      <xsl:when test="$kind = 'Invoice' and $doc/cbc:ProfileID = 'EARSIVFATURA'">e-Arşiv Fatura</xsl:when>
      <xsl:when test="$kind = 'Invoice'">e-Fatura</xsl:when>
      <xsl:when test="$kind = 'DespatchAdvice'">e-İrsaliye</xsl:when>
      <xsl:when test="$kind = 'ReceiptAdvice'">e-İrsaliye Yanıtı</xsl:when>
      <xsl:otherwise>Uygulama Yanıtı</xsl:otherwise>
    </xsl:choose>
  </xsl:template>

  <xsl:template name="party">
    <xsl:param name="title"/>
    <xsl:param name="p"/>
    <h2><xsl:value-of select="$title"/></h2>
    <xsl:for-each select="$p[1]">
      <div><b>
        <xsl:value-of select="cac:PartyName/cbc:Name"/>
        <xsl:if test="not(cac:PartyName/cbc:Name)"><xsl:value-of select="concat(cac:Person/cbc:FirstName, ' ', cac:Person/cbc:FamilyName)"/></xsl:if>
      </b></div>
      <xsl:for-each select="cac:PostalAddress">
        <div><xsl:value-of select="concat(cbc:StreetName, ' ', cbc:BuildingNumber)"/></div>
        <!-- District / city and postal code; the slash only between a district and a city. -->
        <xsl:if test="normalize-space(cbc:CitySubdivisionName) or normalize-space(cbc:CityName) or normalize-space(cbc:PostalZone)">
          <div>
            <xsl:value-of select="normalize-space(cbc:CitySubdivisionName)"/>
            <xsl:if test="normalize-space(cbc:CitySubdivisionName) and normalize-space(cbc:CityName)"> / </xsl:if>
            <xsl:value-of select="normalize-space(cbc:CityName)"/>
            <xsl:if test="normalize-space(cbc:PostalZone) and (normalize-space(cbc:CitySubdivisionName) or normalize-space(cbc:CityName))"><xsl:text> </xsl:text></xsl:if>
            <xsl:value-of select="normalize-space(cbc:PostalZone)"/>
          </div>
        </xsl:if>
      </xsl:for-each>
      <xsl:if test="cac:PartyTaxScheme/cac:TaxScheme/cbc:Name"><div>Vergi Dairesi: <xsl:value-of select="cac:PartyTaxScheme/cac:TaxScheme/cbc:Name"/></div></xsl:if>
      <xsl:for-each select="cac:PartyIdentification/cbc:ID[@schemeID = 'VKN' or @schemeID = 'TCKN']">
        <div><xsl:value-of select="@schemeID"/>: <xsl:value-of select="."/></div>
      </xsl:for-each>
      <xsl:if test="cac:Contact/cbc:ElectronicMail"><div>E-posta: <xsl:value-of select="cac:Contact/cbc:ElectronicMail"/></div></xsl:if>
      <xsl:if test="cac:Contact/cbc:Telephone"><div>Tel: <xsl:value-of select="cac:Contact/cbc:Telephone"/></div></xsl:if>
    </xsl:for-each>
  </xsl:template>

  <xsl:template name="row">
    <xsl:param name="label"/>
    <xsl:param name="value"/>
    <xsl:if test="normalize-space($value)"><tr><td class="label"><xsl:value-of select="$label"/></td><td><xsl:value-of select="$value"/></td></tr></xsl:if>
  </xsl:template>

  <xsl:template name="details">
    <table class="grid">
      <xsl:call-template name="row"><xsl:with-param name="label" select="'Senaryo'"/><xsl:with-param name="value" select="$doc/cbc:ProfileID"/></xsl:call-template>
      <xsl:call-template name="row"><xsl:with-param name="label" select="'Tip'"/><xsl:with-param name="value" select="$doc/cbc:InvoiceTypeCode | $doc/cbc:DespatchAdviceTypeCode | $doc/cbc:ReceiptAdviceTypeCode"/></xsl:call-template>
      <xsl:call-template name="row"><xsl:with-param name="label" select="'Belge No'"/><xsl:with-param name="value" select="$doc/cbc:ID"/></xsl:call-template>
      <xsl:call-template name="row"><xsl:with-param name="label" select="'Tarih'"/><xsl:with-param name="value" select="$doc/cbc:IssueDate"/></xsl:call-template>
      <xsl:call-template name="row"><xsl:with-param name="label" select="'Saat'"/><xsl:with-param name="value" select="$doc/cbc:IssueTime"/></xsl:call-template>
      <xsl:call-template name="row"><xsl:with-param name="label" select="'Sevk Tarihi'"/><xsl:with-param name="value" select="$doc/cac:Shipment/cac:Delivery/cac:Despatch/cbc:ActualDespatchDate"/></xsl:call-template>
      <xsl:call-template name="row"><xsl:with-param name="label" select="'ETTN'"/><xsl:with-param name="value" select="$doc/cbc:UUID"/></xsl:call-template>
      <xsl:call-template name="row"><xsl:with-param name="label" select="'Para Birimi'"/><xsl:with-param name="value" select="$currency"/></xsl:call-template>
      <xsl:for-each select="$doc/cac:OrderReference">
        <xsl:call-template name="row"><xsl:with-param name="label" select="'Sipariş'"/><xsl:with-param name="value" select="concat(cbc:ID, ' ', cbc:IssueDate)"/></xsl:call-template>
      </xsl:for-each>
      <xsl:for-each select="$doc/cac:DespatchDocumentReference | $doc/cac:BillingReference/cac:InvoiceDocumentReference">
        <xsl:call-template name="row"><xsl:with-param name="label" select="'İlgili Belge'"/><xsl:with-param name="value" select="concat(cbc:ID, ' ', cbc:IssueDate)"/></xsl:call-template>
      </xsl:for-each>
    </table>
  </xsl:template>

  <xsl:template name="amount">
    <xsl:param name="a"/>
    <xsl:if test="string($a) != ''"><xsl:value-of select="format-number($a, '###.##0,00', 'tr')"/>&#160;<xsl:value-of select="$a/@currencyID"/></xsl:if>
  </xsl:template>

  <xsl:template name="invoice-lines">
    <h2>Mal ve Hizmetler</h2>
    <table class="grid">
      <tr><th>Sıra</th><th>Mal / Hizmet</th><th class="num">Miktar</th><th class="num">Birim Fiyat</th><th class="num">İskonto</th><th class="num">KDV %</th><th class="num">KDV Tutarı</th><th class="num">Tutar</th></tr>
      <xsl:for-each select="$doc/cac:InvoiceLine">
        <tr>
          <td><xsl:value-of select="cbc:ID"/></td>
          <td><xsl:value-of select="cac:Item/cbc:Name"/><xsl:if test="cac:Item/cbc:Description"> — <xsl:value-of select="cac:Item/cbc:Description"/></xsl:if></td>
          <td class="num"><xsl:value-of select="format-number(cbc:InvoicedQuantity, '###.##0,####', 'tr')"/>&#160;<xsl:value-of select="cbc:InvoicedQuantity/@unitCode"/></td>
          <td class="num"><xsl:call-template name="amount"><xsl:with-param name="a" select="cac:Price/cbc:PriceAmount"/></xsl:call-template></td>
          <td class="num"><xsl:call-template name="amount"><xsl:with-param name="a" select="cac:AllowanceCharge[cbc:ChargeIndicator = 'false'][1]/cbc:Amount"/></xsl:call-template></td>
          <td class="num"><xsl:value-of select="cac:TaxTotal/cac:TaxSubtotal[cac:TaxCategory/cac:TaxScheme/cbc:TaxTypeCode = '0015'][1]/cbc:Percent"/></td>
          <td class="num"><xsl:call-template name="amount"><xsl:with-param name="a" select="cac:TaxTotal/cbc:TaxAmount"/></xsl:call-template></td>
          <td class="num"><xsl:call-template name="amount"><xsl:with-param name="a" select="cbc:LineExtensionAmount"/></xsl:call-template></td>
        </tr>
      </xsl:for-each>
    </table>
  </xsl:template>

  <xsl:template name="total-row">
    <xsl:param name="label"/>
    <xsl:param name="a"/>
    <xsl:if test="string($a) != ''"><tr><td class="label"><xsl:value-of select="$label"/></td><td class="num"><xsl:call-template name="amount"><xsl:with-param name="a" select="$a"/></xsl:call-template></td></tr></xsl:if>
  </xsl:template>

  <xsl:template name="invoice-totals">
    <xsl:variable name="t" select="$doc/cac:LegalMonetaryTotal"/>
    <table class="totals">
      <xsl:call-template name="total-row"><xsl:with-param name="label" select="'Mal Hizmet Toplam Tutarı'"/><xsl:with-param name="a" select="$t/cbc:LineExtensionAmount"/></xsl:call-template>
      <xsl:call-template name="total-row"><xsl:with-param name="label" select="'Toplam İskonto'"/><xsl:with-param name="a" select="$t/cbc:AllowanceTotalAmount"/></xsl:call-template>
      <xsl:for-each select="$doc/cac:TaxTotal/cac:TaxSubtotal">
        <xsl:call-template name="total-row">
          <xsl:with-param name="label" select="concat('Hesaplanan ', cac:TaxCategory/cac:TaxScheme/cbc:Name, ' (%', cbc:Percent, ')')"/>
          <xsl:with-param name="a" select="cbc:TaxAmount"/>
        </xsl:call-template>
      </xsl:for-each>
      <xsl:for-each select="$doc/cac:WithholdingTaxTotal/cac:TaxSubtotal">
        <xsl:call-template name="total-row">
          <xsl:with-param name="label" select="concat('Tevkifat ', cac:TaxCategory/cac:TaxScheme/cbc:Name, ' (%', cbc:Percent, ')')"/>
          <xsl:with-param name="a" select="cbc:TaxAmount"/>
        </xsl:call-template>
      </xsl:for-each>
      <xsl:call-template name="total-row"><xsl:with-param name="label" select="'Vergiler Dahil Toplam Tutar'"/><xsl:with-param name="a" select="$t/cbc:TaxInclusiveAmount"/></xsl:call-template>
      <xsl:call-template name="total-row"><xsl:with-param name="label" select="'Ödenecek Tutar'"/><xsl:with-param name="a" select="$t/cbc:PayableAmount"/></xsl:call-template>
    </table>
  </xsl:template>

  <xsl:template name="despatch-lines">
    <h2>Sevk Edilen Mallar</h2>
    <table class="grid">
      <tr><th>Sıra</th><th>Mal</th><th class="num">Miktar</th><th>Birim</th></tr>
      <xsl:for-each select="$doc/cac:DespatchLine">
        <tr>
          <td><xsl:value-of select="cbc:ID"/></td>
          <td><xsl:value-of select="cac:Item/cbc:Name"/></td>
          <td class="num"><xsl:value-of select="format-number(cbc:DeliveredQuantity, '###.##0,####', 'tr')"/></td>
          <td><xsl:value-of select="cbc:DeliveredQuantity/@unitCode"/></td>
        </tr>
      </xsl:for-each>
    </table>
  </xsl:template>

  <xsl:template name="receipt-lines">
    <h2>Teslim Alınan Mallar</h2>
    <table class="grid">
      <tr><th>Sıra</th><th>Mal</th><th class="num">Alınan</th><th class="num">Reddedilen</th><th class="num">Eksik</th><th>Birim</th></tr>
      <xsl:for-each select="$doc/cac:ReceiptLine">
        <tr>
          <td><xsl:value-of select="cbc:ID"/></td>
          <td><xsl:value-of select="cac:Item/cbc:Name"/></td>
          <td class="num"><xsl:value-of select="cbc:ReceivedQuantity"/></td>
          <td class="num"><xsl:value-of select="cbc:RejectedQuantity"/></td>
          <td class="num"><xsl:value-of select="cbc:ShortQuantity"/></td>
          <td><xsl:value-of select="cbc:ReceivedQuantity/@unitCode"/></td>
        </tr>
      </xsl:for-each>
    </table>
  </xsl:template>

  <xsl:template name="responses">
    <h2>Yanıt</h2>
    <table class="grid">
      <tr><th>Belge</th><th>Yanıt Kodu</th><th>Açıklama</th></tr>
      <xsl:for-each select="$doc/cac:DocumentResponse">
        <tr>
          <td><xsl:value-of select="cac:DocumentReference/cbc:ID"/></td>
          <td><xsl:value-of select="cac:Response/cbc:ResponseCode"/></td>
          <td><xsl:value-of select="cac:Response/cbc:Description"/></td>
        </tr>
      </xsl:for-each>
    </table>
  </xsl:template>
</xsl:stylesheet>
