//! Embedded production frontend assets and procedural vector-rasterized app icon.

const INDEX_HTML: &[u8] = include_bytes!("../assets/dist/index.html");
const APP_JS: &[u8] = include_bytes!("../assets/dist/app.js");
const APP_CSS: &[u8] = include_bytes!("../assets/dist/app.css");

/// Resolves an embedded asset for the custom `d50://localhost/` protocol handler.
pub fn serve_asset(path: &str) -> (&'static str, &'static [u8], u16) {
    match path {
        "" | "/" | "/index.html" => ("text/html; charset=utf-8", INDEX_HTML, 200),
        "/app.js" => ("application/javascript; charset=utf-8", APP_JS, 200),
        "/app.css" => ("text/css; charset=utf-8", APP_CSS, 200),
        _ => ("text/plain; charset=utf-8", b"Not Found", 404),
    }
}

/// Generates a clean metallic-crimson geometric D50 prism icon (`RGBA`, `size x size`).
pub fn generate_app_icon_rgba(size: u32) -> Vec<u8> {
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    let s = size as f32;
    let half = s * 0.5;

    for y in 0..size {
        for x in 0..size {
            let fx = (x as f32 + 0.5 - half) / half;
            let fy = (y as f32 + 0.5 - half) / half;
            let ax = fx.abs();
            let ay = fy.abs();

            // Chamfered octagon background badge
            let badge_dist = ax.max(ay).max((ax + ay) * 0.72);
            let idx = ((y * size + x) * 4) as usize;

            if badge_dist > 0.92 {
                continue;
            }

            // Sharp crimson diagonal prism stripes ("X" motif) inside dark graphite shell
            let diag_a = (fx - fy).abs();
            let diag_b = (fx + fy).abs();
            let in_arm = ax < 0.58 && ay < 0.58 && (diag_a < 0.21 || diag_b < 0.21);
            let is_border = badge_dist > 0.80;

            if in_arm {
                let glow = (1.0 - (ax + ay) * 0.35).clamp(0.0, 1.0);
                rgba[idx] = (210.0 + 45.0 * glow) as u8;
                rgba[idx + 1] = (12.0 + 28.0 * glow) as u8;
                rgba[idx + 2] = (46.0 + 36.0 * glow) as u8;
                rgba[idx + 3] = 255;
            } else if is_border {
                rgba[idx] = 68;
                rgba[idx + 1] = 68;
                rgba[idx + 2] = 74;
                rgba[idx + 3] = 255;
            } else {
                // Dark brushed tungsten-grey interior
                let shade = (22.0 + (1.0 - fy) * 8.0) as u8;
                rgba[idx] = shade;
                rgba[idx + 1] = shade;
                rgba[idx + 2] = shade + 3;
                rgba[idx + 3] = 255;
            }
        }
    }

    rgba
}
