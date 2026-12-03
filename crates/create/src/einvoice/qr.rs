//! The QR code an e-invoice stylesheet would draw with JavaScript, drawn here instead: its text
//! encoded with qrcodegen at error correction M (as the stylesheets ask) into a black and white
//! PNG, `MODULE` pixels a module, with a quiet zone of `BORDER` modules.

use base64::Engine;
use qrcodegen::{QrCode, QrCodeEcc};

/// Pixels per module.
pub const MODULE: usize = 4;
/// Modules of white around the code.
pub const BORDER: usize = 4;

/// The modules of the QR code for `text`, row by row (`true` = dark).
pub fn modules(text: &str) -> Result<Vec<Vec<bool>>, String> {
    let qr = QrCode::encode_text(text, QrCodeEcc::Medium).map_err(|_| "the QR code's content is too long for a QR code".to_string())?;
    let n = qr.size();
    Ok((0..n).map(|y| (0..n).map(|x| qr.get_module(x, y)).collect()).collect())
}

/// The QR code for `text` as a PNG: (bytes, side in pixels).
pub fn png(text: &str) -> Result<(Vec<u8>, usize), String> {
    let m = modules(text)?;
    let side = (m.len() + 2 * BORDER) * MODULE;
    let mut pixels = vec![255u8; side * side];
    for (y, row) in m.iter().enumerate() {
        for (x, dark) in row.iter().enumerate() {
            if !dark {
                continue;
            }
            for dy in 0..MODULE {
                let start = ((y + BORDER) * MODULE + dy) * side + (x + BORDER) * MODULE;
                if let Some(px) = pixels.get_mut(start..start + MODULE) {
                    px.fill(0);
                }
            }
        }
    }
    let side32 = u32::try_from(side).map_err(|_| "the QR code is too large".to_string())?;
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, side32, side32);
    encoder.set_color(png::ColorType::Grayscale);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(&pixels).map_err(|e| e.to_string())?;
    writer.finish().map_err(|e| e.to_string())?;
    Ok((out, side))
}

/// The QR code for `text` as a `data:` URI for an `<img>`.
pub fn data_uri(text: &str) -> Result<String, String> {
    let (bytes, _) = png(text)?;
    Ok(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)))
}
