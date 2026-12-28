use super::sixel;
use anyhow::{Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use crossterm::terminal::window_size;
use image::DynamicImage;
use ratatui::layout::Rect;
use std::io::Write;

pub(super) fn cell_size() -> (u16, u16) {
    // TIOCGWINSZ may report only rows and columns, especially over SSH.
    window_size()
        .ok()
        .and_then(|s| {
            Some((
                s.width.checked_div(s.columns)?,
                s.height.checked_div(s.rows)?,
            ))
        })
        .filter(|&(w, h)| w > 0 && h > 0)
        .unwrap_or((8, 16))
}

fn center(area: Rect, width: u16, height: u16) -> Rect {
    Rect::new(
        area.x + (area.width - width) / 2,
        area.y + (area.height - height) / 2,
        width,
        height,
    )
}

pub(super) fn fit(image: &DynamicImage, area: Rect, (cw, ch): (u16, u16)) -> Rect {
    // Compare the aspect ratios in pixels, then round up to whole cells.
    let w = u64::from(image.width()) * u64::from(ch);
    let h = u64::from(image.height()) * u64::from(cw);
    let cols = u64::from(area.width);
    let rows = u64::from(area.height);
    center(
        area,
        cols.min((rows * w).div_ceil(h)) as u16,
        rows.min((cols * h).div_ceil(w)) as u16,
    )
}

pub(super) fn kitty(frame: &[u8], rect: Rect, id: u32, passthrough: bool) -> Result<Vec<u8>> {
    // Each APC has at most 4096 base64 bytes. tmux needs a separate DCS
    // envelope per APC, with both embedded escapes doubled.
    let (start, end) = if passthrough {
        ("\x1bPtmux;\x1b\x1b_G", "\x1b\x1b\\\x1b\\")
    } else {
        ("\x1b_G", "\x1b\\")
    };
    let mut out = Vec::with_capacity(frame.len().div_ceil(3) * 4);
    let chunks = frame.chunks(3072);
    let count = chunks.len();
    for (index, chunk) in chunks.enumerate() {
        // tmux invalidates the client's cursor after each raw DCS. Erasing
        // one empty cell makes it apply the pane offset before placement.
        if passthrough && index + 1 == count {
            out.extend_from_slice(b"\x1b[1X");
        }
        out.extend_from_slice(start.as_bytes());
        if index == 0 {
            write!(
                out,
                "a=T,f=100,i={id},C=1,c={},r={},",
                rect.width, rect.height
            )?;
        }
        let more = u8::from(index + 1 < count);
        write!(out, "q=2,m={more};")?;
        out.extend_from_slice(STANDARD.encode(chunk).as_bytes());
        out.extend_from_slice(end.as_bytes());
    }
    Ok(out)
}

pub(super) fn iterm(frame: &[u8], rect: Rect, passthrough: bool) -> Vec<u8> {
    let options = format!(
        "inline=1;width={};height={};preserveAspectRatio=1",
        rect.width, rect.height
    );
    let mut out = String::new();
    // Keep individual OSCs below 1 MiB on iTerm2. Other implementations
    // such as WezTerm support the original single-file command.
    let large_iterm = frame.len() > 750 * 1024
        && std::env::var("TERM_PROGRAM").is_ok_and(|s| s.eq_ignore_ascii_case("iterm.app"));
    if passthrough || large_iterm {
        let (start, end) = if passthrough {
            ("\x1bPtmux;\x1b\x1b]1337;", "\x07\x1b\\")
        } else {
            ("\x1b]1337;", "\x07")
        };
        out += &format!("{start}MultipartFile={options}{end}");
        for chunk in frame.chunks(3072) {
            out += start;
            out += "FilePart=";
            STANDARD.encode_string(chunk, &mut out);
            out += end;
        }
        if passthrough {
            out += "\x1b[1X";
        }
        out += &format!("{start}FileEnd{end}");
    } else {
        out += &format!("\x1b]1337;File={options}:");
        STANDARD.encode_string(frame, &mut out);
        out.push('\x07');
    }
    out.into_bytes()
}

pub(super) fn raster(
    image: &DynamicImage,
    area: Rect,
    (cw, ch): (u16, u16),
    max_bytes: usize,
) -> Result<(Rect, Vec<u8>)> {
    // Sixel has no cell-based scaling. Never enlarge a small source or
    // exceed the client's pixel rectangle or tmux's input buffer.
    let mut width = area.width.saturating_mul(cw);
    let mut height = area.height.saturating_mul(ch);
    loop {
        let thumb;
        let frame = if image.width() > width.into() || image.height() > height.into() {
            thumb = image.thumbnail(width.into(), height.into());
            &thumb
        } else {
            image
        };
        let cols = (frame.width() as u16).div_ceil(cw);
        let rows = (frame.height() as u16).div_ceil(ch);
        match sixel::encode(frame, max_bytes) {
            Ok(data) => return Ok((center(area, cols, rows), data)),
            Err(err) if max_bytes == usize::MAX => return Err(err),
            Err(_) => {
                width = frame.width() as u16 / 2;
                height = frame.height() as u16 / 2;
                ensure!(width > 0 && height > 0, "Sixel exceeds the tmux buffer");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_uses_pixel_aspect_and_pane_offset() {
        let area = Rect::new(4, 6, 80, 20);
        let image = DynamicImage::new_rgba8(40, 40);
        assert_eq!(fit(&image, area, (9, 18)), Rect::new(24, 6, 40, 20));
        let wide = DynamicImage::new_rgba8(400, 1);
        assert_eq!(fit(&wide, area, (10, 20)), Rect::new(4, 15, 80, 1));
    }

    #[test]
    fn kitty_chunks_reassemble_and_each_passes_through_tmux() -> Result<()> {
        let bytes = vec![0xa7; 6145];
        let rect = Rect::new(0, 0, 16, 8);
        let data = String::from_utf8(kitty(&bytes, rect, 42, false)?)?;
        let mut encoded = String::new();
        let mut wrapped = String::new();
        for (index, body) in data.split_terminator("\x1b\\").enumerate() {
            let (header, payload) = body.split_once(';').unwrap();
            let expected = match index {
                0 => "\x1b_Ga=T,f=100,i=42,C=1,c=16,r=8,q=2,m=1",
                1 => "\x1b_Gq=2,m=1",
                _ => "\x1b_Gq=2,m=0",
            };
            assert_eq!(header, expected);
            assert!(payload.len() <= 4096);
            encoded.push_str(payload);
            if index == 2 {
                wrapped += "\x1b[1X";
            }
            wrapped += &format!("\x1bPtmux;\x1b{body}\x1b\x1b\\\x1b\\");
        }
        assert_eq!(STANDARD.decode(encoded)?, bytes);
        assert_eq!(kitty(&bytes, rect, 42, true)?, wrapped.as_bytes());
        Ok(())
    }

    #[test]
    fn iterm_uses_inline_png_and_cell_bounds() -> Result<()> {
        let bytes = crate::media::png(&DynamicImage::new_rgba8(5, 5))?;
        let rect = Rect::new(7, 3, 10, 5);
        let data = String::from_utf8(iterm(&bytes, rect, false))?;
        let encoded = data
            .strip_prefix("\x1b]1337;File=inline=1;width=10;height=5;preserveAspectRatio=1:")
            .unwrap()
            .strip_suffix('\x07')
            .unwrap();
        assert_eq!(STANDARD.decode(encoded)?, bytes);
        let wrapped = String::from_utf8(iterm(&[0; 3073], rect, true))?;
        assert!(wrapped.starts_with("\x1bPtmux;\x1b\x1b]1337;MultipartFile=inline=1;"));
        assert_eq!(wrapped.matches("FilePart=").count(), 2);
        assert!(
            wrapped.ends_with(
                "FilePart=AA==\x07\x1b\\\x1b[1X\x1bPtmux;\x1b\x1b]1337;FileEnd\x07\x1b\\"
            )
        );
        Ok(())
    }

    #[test]
    fn sixel_fits_pane_and_retries_with_a_smaller_raster() -> Result<()> {
        let area = Rect::new(10, 4, 20, 8);
        let image = DynamicImage::new_rgba8(400, 200);
        let (rect, data) = raster(&image, area, (10, 20), usize::MAX)?;
        assert_eq!(rect, Rect::new(10, 5, 20, 5));
        assert!(data.starts_with(b"\x1bP0;1q\"1;1;200;100"));
        let (smaller, short) = raster(&image, area, (10, 20), data.len() - 1)?;
        assert!(short.len() < data.len() && smaller.width < rect.width);
        assert!(raster(&image, area, (10, 20), 1).is_err());
        Ok(())
    }
}
