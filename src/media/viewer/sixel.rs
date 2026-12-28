use anyhow::{Context, Result, ensure};
use image::DynamicImage;
use std::io::{self, Write};

// A 6×6×6 colour cube, 39 neutral shades and one transparent sentinel.
const COLORS: usize = 255;
const TRANSPARENT: u8 = 255;

fn palette_index([r, g, b, a]: [u8; 4]) -> u8 {
    if a < 128 {
        return TRANSPARENT;
    }
    if r == g && g == b {
        return 216 + (u16::from(r) * 39 / 256) as u8;
    }
    let level = |v: u8| (u16::from(v) * 6 / 256) as u8;
    level(r) * 36 + level(g) * 6 + level(b)
}

fn repeat(out: &mut Vec<u8>, count: usize, bits: u8) -> io::Result<()> {
    let ch = b'?' + bits;
    if count > 3 {
        write!(out, "!{count}")?;
        out.push(ch);
    } else {
        out.extend(std::iter::repeat_n(ch, count));
    }
    Ok(())
}

pub(super) fn encode(image: &DynamicImage, max_bytes: usize) -> Result<Vec<u8>> {
    let image = image.as_rgba8().context("Expected an RGBA preview")?;
    let (width, height) = image.dimensions();
    ensure!(width > 0 && height > 0, "Empty image");
    // P2=1 leaves unset pixels transparent, including the final partial band.
    let mut out = format!("\x1bP0;1q\"1;1;{width};{height}").into_bytes();

    // Average each occupied bin so flat colours in screenshots stay accurate.
    let mut palette = [[0u32; 4]; COLORS];
    let mut indices = Vec::with_capacity((width * height) as usize);
    for pixel in image.pixels() {
        let index = palette_index(pixel.0);
        indices.push(index);
        if index != TRANSPARENT {
            let bin = &mut palette[usize::from(index)];
            for (sum, component) in bin[..3].iter_mut().zip(pixel.0) {
                *sum += u32::from(component);
            }
            bin[3] += 1;
        }
    }
    for (index, [r, g, b, n]) in palette.into_iter().enumerate() {
        if n > 0 {
            let percent = |sum: u32| (((sum + n / 2) / n) * 100 + 127) / 255;
            write!(
                out,
                "#{index};2;{};{};{}",
                percent(r),
                percent(g),
                percent(b)
            )?;
        }
    }

    // Keep only nonempty columns per colour, in increasing x order. Each
    // column stores six vertical pixels with the top one in the low bit.
    let mut planes: [Vec<(usize, u8)>; COLORS] = std::array::from_fn(|_| Vec::new());
    let width = width as usize;
    for (y, band) in indices.chunks(6 * width).enumerate() {
        if y > 0 {
            out.push(b'-');
        }
        for x in 0..width {
            for (bit, &index) in band[x..].iter().step_by(width).enumerate() {
                if index == TRANSPARENT {
                    continue;
                }
                let plane = &mut planes[usize::from(index)];
                if let Some((column, mask)) = plane.last_mut()
                    && *column == x
                {
                    *mask |= 1 << bit;
                } else {
                    plane.push((x, 1 << bit));
                }
            }
        }
        let mut first = true;
        for (index, plane) in planes.iter_mut().enumerate() {
            if plane.is_empty() {
                continue;
            }
            if !first {
                out.push(b'$');
            }
            first = false;
            write!(out, "#{index}")?;
            let mut cursor = 0;
            for run in plane.chunk_by(|a, b| a.0 + 1 == b.0 && a.1 == b.1) {
                let (x, mask) = run[0];
                repeat(&mut out, x - cursor, 0)?;
                repeat(&mut out, run.len(), mask)?;
                cursor = x + run.len();
            }
            plane.clear();
        }
        ensure!(out.len() + 2 <= max_bytes, "Sixel exceeds the buffer");
    }
    out.extend_from_slice(b"\x1b\\");
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};

    #[test]
    fn sixel_combines_columns_and_skips_transparent_pixels() -> Result<()> {
        let mut image = RgbaImage::new(2, 7);
        image.put_pixel(0, 0, Rgba([0, 0, 255, 255]));
        image.put_pixel(0, 5, Rgba([0, 0, 255, 255]));
        image.put_pixel(1, 1, Rgba([255, 0, 0, 255]));
        image.put_pixel(0, 6, Rgba([255, 0, 0, 255]));
        let bytes = encode(&DynamicImage::ImageRgba8(image), usize::MAX)?;
        assert_eq!(
            bytes,
            b"\x1bP0;1q\"1;1;2;7#5;2;0;0;100#180;2;100;0;0#5`$#180?A-#180@\x1b\\"
        );
        Ok(())
    }

    #[test]
    fn sixel_compresses_runs_and_counts_the_terminator() -> Result<()> {
        let image = DynamicImage::ImageRgba8(RgbaImage::from_pixel(120, 6, Rgba([255; 4])));
        let expected = b"\x1bP0;1q\"1;1;120;6#254;2;100;100;100#254!120~\x1b\\";
        assert_eq!(encode(&image, expected.len())?, expected);
        assert!(encode(&image, expected.len() - 1).is_err());
        Ok(())
    }
}
