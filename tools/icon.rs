//! Draws UpdateMaster's icon (two refresh arrows in violet and sky blue around an up arrow on a dark rounded square) and writes
//! assets/logo.png and assets/app.ico (sizes 16-256, PNG inside). Run: cargo run --bin icon
use std::path::PathBuf;

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

/// Colour of one point of the 256x256 icon (sampled several times per pixel for smooth edges).
fn sample(x: f32, y: f32) -> [f32; 4] {
    let s = 256.0;
        // rounded square
    let r = 52.0;
    let (qx, qy) = ((x - s / 2.0).abs() - (s / 2.0 - 8.0 - r), (y - s / 2.0).abs() - (s / 2.0 - 8.0 - r));
    let d = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r;
    if d > 0.0 {
        return [0.0; 4];
    }
    let mut c = mix([0.05, 0.06, 0.09], [0.09, 0.07, 0.14], y / s);
    if d > -3.0 {
        c = mix(c, [0.35, 0.22, 0.55], 0.7);
    }
    let violet = [0.66, 0.52, 1.0];
    let sky = [0.22, 0.74, 0.97];
    let (cx, cy) = (s / 2.0, s / 2.0);
    let (dx, dy) = (x - cx, y - cy);
    let dist = (dx * dx + dy * dy).sqrt();
    // angle clockwise from the top, 0..360
    let mut ang = dx.atan2(-dy).to_degrees();
    if ang < 0.0 {
        ang += 360.0;
    }
    // two refresh arcs with gaps at 2 and 8 o'clock, each ending in an arrowhead
    let (r_in, r_out) = (74.0, 94.0);
    let rm = (r_in + r_out) / 2.0;
    let arcs = [(70.0f32, 230.0f32), (250.0f32, 410.0f32)];
    for (a0, a1) in arcs {
        let a = if ang < a0 { ang + 360.0 } else { ang };
        if dist > r_in && dist < r_out && a > a0 && a < a1 - 18.0 {
            let t = ((a - 70.0) / 340.0).clamp(0.0, 1.0);
            c = mix(violet, sky, t);
        }
        // arrowhead at the arc's end, pointing clockwise
        let tip = (a1).to_radians();
        let base = (a1 - 26.0).to_radians();
        let (tx, ty) = (cx + rm * tip.sin(), cy - rm * tip.cos());
        let (bx, by) = (cx + rm * base.sin(), cy - rm * base.cos());
        // triangle: tip, and base +- 22 along the radius
        let (nx, ny) = (base.sin(), -base.cos());
        let p1 = (bx + nx * 24.0, by + ny * 24.0);
        let p2 = (bx - nx * 24.0, by - ny * 24.0);
        let inside = |p: (f32, f32), q: (f32, f32), r: (f32, f32)| {
            let cross = |a: (f32, f32), b: (f32, f32), c: (f32, f32)| (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
            let (d1, d2, d3) = (cross(p, q, (x, y)), cross(q, r, (x, y)), cross(r, p, (x, y)));
            !((d1 < 0.0 || d2 < 0.0 || d3 < 0.0) && (d1 > 0.0 || d2 > 0.0 || d3 > 0.0))
        };
        if inside((tx, ty), p1, p2) {
            let t = (((a1 - 70.0) / 340.0) - 0.04).clamp(0.0, 1.0);
            c = mix(violet, sky, t);
        }
    }
    // up arrow in the middle
    let (ax, ay) = (dx, dy + 6.0);
    let shaft = ax.abs() < 9.0 && ay > -16.0 && ay < 34.0;
    let head = ay > -44.0 && ay < -10.0 && ax.abs() < (ay + 44.0) * 0.95;
    if shaft || head {
        c = [0.96, 0.97, 1.0];
    }
    [c[0], c[1], c[2], 1.0]
}

fn render(size: u32) -> Vec<u8> {
    let ss = 4;
    let scale = 256.0 / size as f32;
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for py in 0..size {
        for px in 0..size {
            let mut acc = [0.0f32; 4];
            for sy in 0..ss {
                for sx in 0..ss {
                    let x = (px as f32 + (sx as f32 + 0.5) / ss as f32) * scale;
                    let y = (py as f32 + (sy as f32 + 0.5) / ss as f32) * scale;
                    let c = sample(x, y);
                    for k in 0..3 {
                        acc[k] += c[k] * c[3];
                    }
                    acc[3] += c[3];
                }
            }
            let n = (ss * ss) as f32;
            let a = acc[3] / n;
            let px_col = |k: usize| if acc[3] > 0.0 { (acc[k] / acc[3]).clamp(0.0, 1.0) } else { 0.0 };
            out.extend_from_slice(&[(px_col(0) * 255.0) as u8, (px_col(1) * 255.0) as u8, (px_col(2) * 255.0) as u8, (a * 255.0) as u8]);
        }
    }
    out
}

fn png(size: u32, rgba: &[u8]) -> Vec<u8> {
    let mut buf = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut buf, size, size);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut w = enc.write_header().expect("png");
        w.write_image_data(rgba).expect("png");
    }
    buf
}

fn main() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets");
    let _ = std::fs::create_dir_all(&root);
    let sizes = [16u32, 24, 32, 48, 64, 128, 256];
    let images: Vec<(u32, Vec<u8>)> = sizes.iter().map(|&s| (s, png(s, &render(s)))).collect();
    std::fs::write(root.join("logo.png"), &images.last().expect("img").1).expect("write logo");
    // ICO: header, one directory entry per size, then the PNG data
    let mut ico = Vec::new();
    ico.extend_from_slice(&[0, 0, 1, 0]);
    ico.extend_from_slice(&(images.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * images.len() as u32;
    for (s, data) in &images {
        let b = if *s >= 256 { 0 } else { *s as u8 };
        ico.extend_from_slice(&[b, b, 0, 0]);
        ico.extend_from_slice(&1u16.to_le_bytes());
        ico.extend_from_slice(&32u16.to_le_bytes());
        ico.extend_from_slice(&(data.len() as u32).to_le_bytes());
        ico.extend_from_slice(&offset.to_le_bytes());
        offset += data.len() as u32;
    }
    for (_, data) in &images {
        ico.extend_from_slice(data);
    }
    std::fs::write(root.join("app.ico"), ico).expect("write ico");
    println!("icon: wrote assets/logo.png and assets/app.ico");
}
