/// Filters one row or column. Samples outside the line repeat the nearest edge pixel.
fn blur_line(
    src: &[u8],
    dst: &mut [u8],
    start: usize,
    stride: usize,
    length: usize,
    radius: usize,
    inv_window: f32,
) {
    let last = length - 1;
    let mut sum = [0u32; 4];
    for c in 0..4 {
        sum[c] = src[start + c] as u32 * (radius + 1) as u32
            + src[start + last * stride + c] as u32 * radius.saturating_sub(last) as u32;
    }
    for pos in 1..=radius.min(last) {
        let offset = start + pos * stride;
        for c in 0..4 {
            sum[c] += src[offset + c] as u32;
        }
    }
    for pos in 0..length {
        let offset = start + pos * stride;
        let outgoing = start + pos.saturating_sub(radius) * stride;
        let incoming = start + pos.saturating_add(radius + 1).min(last) * stride;
        for c in 0..4 {
            dst[offset + c] = (sum[c] as f32 * inv_window).round() as u8;
            sum[c] = sum[c] - src[outgoing + c] as u32 + src[incoming + c] as u32;
        }
    }
}

pub fn blur_bgra_box(
    pixels: &mut [u8],
    width: usize,
    height: usize,
    radius: usize,
    passes: usize,
    sat_factor: f32,
) {
    let Some(byte_len) = width.checked_mul(height).and_then(|n| n.checked_mul(4)) else {
        return;
    };
    if byte_len == 0 || pixels.len() < byte_len {
        return;
    }
    let pixels = &mut pixels[..byte_len];
    if radius > 0 && passes > 0 {
        // Each channel accumulates at most 255 per sample.
        if radius > ((u32::MAX / 255 - 1) / 2) as usize {
            return;
        }
        let inv_window = 1.0 / (radius * 2 + 1) as f32;
        let row_bytes = width * 4;
        let mut scratch = vec![0; byte_len];
        for _ in 0..passes {
            for y in 0..height {
                blur_line(
                    pixels,
                    &mut scratch,
                    y * row_bytes,
                    4,
                    width,
                    radius,
                    inv_window,
                );
            }
            for x in 0..width {
                blur_line(&scratch, pixels, x * 4, row_bytes, height, radius, inv_window);
            }
        }
    }
    if (sat_factor - 1.0).abs() > 0.01 {
        for px in pixels.chunks_exact_mut(4) {
            let b = px[0] as f32;
            let g = px[1] as f32;
            let r = px[2] as f32;
            let luma = 0.299 * r + 0.587 * g + 0.114 * b;
            px[0] = (luma + (b - luma) * sat_factor).round().clamp(0.0, 255.0) as u8;
            px[1] = (luma + (g - luma) * sat_factor).round().clamp(0.0, 255.0) as u8;
            px[2] = (luma + (r - luma) * sat_factor).round().clamp(0.0, 255.0) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sliding_window_matches_clamped_samples_for_rows_and_columns() {
        let src: Vec<_> = (0..60).map(|i| (i * 57 % 256) as u8).collect();
        for radius in [1, 3, 7] {
            for (start, stride, length) in [(0, 4, 1), (4, 4, 5), (8, 12, 5)] {
                let mut dst = vec![0; src.len()];
                let window = (radius * 2 + 1) as f32;
                blur_line(&src, &mut dst, start, stride, length, radius, 1.0 / window);
                for pos in 0..length {
                    for channel in 0..4 {
                        let expected: u32 = (0..radius * 2 + 1)
                            .map(|k| {
                                let idx = (pos + k).saturating_sub(radius).min(length - 1);
                                src[start + idx * stride + channel] as u32
                            })
                            .sum();
                        assert_eq!(
                            dst[start + pos * stride + channel],
                            (expected as f32 / window).round() as u8
                        );
                    }
                }
            }
        }
    }
}
