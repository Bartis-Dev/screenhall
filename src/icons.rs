//! Service logos, built into the program (assets/icons). An SVG logo is a glyph drawn small on the
//! service's tile colour; a PNG logo fills the tile.

use crate::model::SERVICES;

pub fn glyph(i: usize) -> bool {
    SERVICES[i].icon.starts_with(b"<svg")
}

/// The logo as a data URL.
pub fn url(i: usize) -> String {
    let mime = if glyph(i) { "image/svg+xml" } else { "image/png" };
    format!("data:{mime};base64,{}", crate::base64(SERVICES[i].icon))
}

/// The logo as HTML for the mini player.
pub fn html(i: usize) -> String {
    let class = if glyph(i) { "glyph" } else { "" };
    format!(r#"<img alt="" class="{class}" style="background:{}" src="{}">"#, SERVICES[i].tile, url(i))
}
