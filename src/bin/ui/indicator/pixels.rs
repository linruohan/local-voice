/// Warm-orange microphone glyph: coverage of the shape at one badge size,
/// 0.0–1.0 per pixel. The shape never changes between frames, so the
/// distance field is evaluated once and each pulse only scales the alpha.
pub(crate) struct MicMask {
    size: u32,
    cover: Vec<f32>,
}

impl MicMask {
    pub(crate) fn new(size: u32) -> Self {
        let size = size.max(1);
        let mut cover = vec![0.0f32; (size * size) as usize];
        let scale = size as f32 / 45.0;
        for y in 0..size {
            for x in 0..size {
                let px = (x as f32 + 0.5) / scale;
                let py = (y as f32 + 0.5) / scale;
                cover[(y * size + x) as usize] = mic_coverage(px, py);
            }
        }
        Self { size, cover }
    }

    pub(crate) fn size(&self) -> u32 {
        self.size
    }

    /// Premultiplied BGRA at `opacity`, written into `out` (which must be
    /// `size` × `size` × 4 bytes).
    pub(crate) fn pixels_into(&self, opacity: f32, out: &mut [u8]) {
        let opacity = opacity.clamp(0.0, 1.0);
        debug_assert_eq!(out.len(), (self.size * self.size * 4) as usize);
        for (index, cover) in self.cover.iter().enumerate() {
            let alpha = (cover * opacity * 255.0).round().clamp(0.0, 255.0) as u8;
            let slot = &mut out[index * 4..index * 4 + 4];
            if alpha == 0 {
                slot.fill(0);
                continue;
            }
            let premul = |channel: u8| ((u16::from(channel) * u16::from(alpha)) / 255) as u8;
            slot[0] = premul(11);
            slot[1] = premul(158);
            slot[2] = premul(245);
            slot[3] = alpha;
        }
    }
}

/// Warm-orange microphone on a clear background, `size` × `size` premultiplied BGRA.
#[cfg(test)]
pub(crate) fn mic_pixels(size: u32, opacity: f32) -> Vec<u8> {
    let mask = MicMask::new(size);
    let mut pixels = vec![0u8; (mask.size() * mask.size() * 4) as usize];
    mask.pixels_into(opacity, &mut pixels);
    pixels
}

fn mic_coverage(x: f32, y: f32) -> f32 {
    let capsule = capsule_distance(x, y, 22.5, 9.0, 22.5, 20.5, 5.2);
    let arc = (distance(x, y, 22.5, 21.0) - 9.2).abs() - 1.35;
    let arc = if y + 0.4 < 21.0 { 8.0 } else { arc };
    let stem = capsule_distance(x, y, 22.5, 30.0, 22.5, 35.2, 1.25);
    let base = capsule_distance(x, y, 16.8, 36.4, 28.2, 36.4, 1.25);
    let dist = capsule.min(arc).min(stem).min(base);
    (0.65 - dist).clamp(0.0, 1.0)
}

fn capsule_distance(x: f32, y: f32, x0: f32, y0: f32, x1: f32, y1: f32, radius: f32) -> f32 {
    let vx = x1 - x0;
    let vy = y1 - y0;
    let wx = x - x0;
    let wy = y - y0;
    let len2 = vx * vx + vy * vy;
    let t = if len2 <= f32::EPSILON {
        0.0
    } else {
        ((wx * vx + wy * vy) / len2).clamp(0.0, 1.0)
    };
    distance(x, y, x0 + vx * t, y0 + vy * t) - radius
}

fn distance(x: f32, y: f32, cx: f32, cy: f32) -> f32 {
    let dx = x - cx;
    let dy = y - cy;
    (dx * dx + dy * dy).sqrt()
}

pub(crate) fn pulse_opacity(base: f32) -> f32 {
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis())
        .unwrap_or(0);
    let wave = ((millis / 80) % 10) as f32 / 10.0;
    let pulse = 0.72 + 0.28 * (1.0 - (wave - 0.5).abs() * 2.0);
    (base * pulse).clamp(0.0, 1.0)
}
