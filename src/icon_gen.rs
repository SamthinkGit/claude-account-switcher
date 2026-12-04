//! Generación procedural del icono de la app (bandeja, ventana y .exe).
//!
//! Se comparte con `build.rs` mediante `#[path]`, así que no depende de
//! ningún crate: solo `std`.

/// Renderiza el icono en RGBA (`size * size * 4` bytes).
///
/// Diseño monocromo: un cuadrado redondeado casi blanco con dos anillos
/// negros entrelazados (dos cuentas). Se ve bien tanto en barras de tareas
/// claras como oscuras.
pub fn render_rgba(size: u32) -> Vec<u8> {
    let s = size as f32;
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    let half = s / 2.0;
    let radius = s * 0.24;
    let ring_r = s * 0.205;
    let ring_w = (s * 0.085).max(1.15);
    let offset = s * 0.115;
    let bg = 242.0_f32;
    let fg = 10.0_f32;

    for y in 0..size {
        for x in 0..size {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;

            // Cuadrado redondeado.
            let qx = (px - half).abs() - (half - radius);
            let qy = (py - half).abs() - (half - radius);
            let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
            let d_box = outside + qx.max(qy).min(0.0) - radius;
            let a_box = coverage(d_box);

            // Dos anillos.
            let d1 = ((px - (half - offset)).hypot(py - half) - ring_r).abs() - ring_w / 2.0;
            let d2 = ((px - (half + offset)).hypot(py - half) - ring_r).abs() - ring_w / 2.0;
            let a_ring = coverage(d1.min(d2));

            let c = bg + (fg - bg) * a_ring;
            let c = c.round().clamp(0.0, 255.0) as u8;
            out.extend_from_slice(&[c, c, c, (a_box * 255.0).round() as u8]);
        }
    }
    out
}

fn coverage(d: f32) -> f32 {
    (0.5 - d).clamp(0.0, 1.0)
}

/// Construye un fichero `.ico` con varias resoluciones (DIB de 32 bits).
#[allow(dead_code)]
pub fn build_ico(sizes: &[u32]) -> Vec<u8> {
    let mut images: Vec<Vec<u8>> = Vec::new();
    for &size in sizes {
        let rgba = render_rgba(size);
        let mask_row = size.div_ceil(32) * 4;
        let mut dib = Vec::new();
        let push32 = |v: &mut Vec<u8>, n: u32| v.extend_from_slice(&n.to_le_bytes());
        let push16 = |v: &mut Vec<u8>, n: u16| v.extend_from_slice(&n.to_le_bytes());
        push32(&mut dib, 40);
        push32(&mut dib, size);
        push32(&mut dib, size * 2);
        push16(&mut dib, 1);
        push16(&mut dib, 32);
        push32(&mut dib, 0);
        push32(&mut dib, size * size * 4 + mask_row * size);
        for _ in 0..4 {
            push32(&mut dib, 0);
        }
        for y in (0..size).rev() {
            for x in 0..size {
                let i = ((y * size + x) * 4) as usize;
                dib.extend_from_slice(&[rgba[i + 2], rgba[i + 1], rgba[i], rgba[i + 3]]);
            }
        }
        dib.extend(std::iter::repeat_n(0u8, (mask_row * size) as usize));
        images.push(dib);
    }

    let mut ico = Vec::new();
    ico.extend_from_slice(&0u16.to_le_bytes());
    ico.extend_from_slice(&1u16.to_le_bytes());
    ico.extend_from_slice(&(sizes.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * sizes.len() as u32;
    for (i, &size) in sizes.iter().enumerate() {
        let dim = if size >= 256 { 0 } else { size as u8 };
        ico.extend_from_slice(&[dim, dim, 0, 0]);
        ico.extend_from_slice(&1u16.to_le_bytes());
        ico.extend_from_slice(&32u16.to_le_bytes());
        ico.extend_from_slice(&(images[i].len() as u32).to_le_bytes());
        ico.extend_from_slice(&offset.to_le_bytes());
        offset += images[i].len() as u32;
    }
    for img in images {
        ico.extend_from_slice(&img);
    }
    ico
}
