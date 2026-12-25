//! Pick an image out of an .ico file, pure. Windows does it only for icons in
//! a program's resources; ours are plain bytes in the program.

/// The image for `size` pixels: the smallest that is at least that large, else
/// the largest. None when the file is not an icon.
pub fn image(ico: &[u8], size: u32) -> Option<&[u8]> {
    let u16_at = |at: usize| Some(u16::from_le_bytes(ico.get(at..at + 2)?.try_into().ok()?));
    let u32_at = |at: usize| Some(u32::from_le_bytes(ico.get(at..at + 4)?.try_into().ok()?) as usize);
    if (u16_at(0)?, u16_at(2)?) != (0, 1) {
        return None;
    }
    let mut best: Option<(u32, &[u8])> = None;
    for i in 0..usize::from(u16_at(4)?) {
        let entry = 6 + i * 16;
        // 0 means 256.
        let width = match *ico.get(entry)? {
            0 => 256,
            w => u32::from(w),
        };
        let (len, at) = (u32_at(entry + 8)?, u32_at(entry + 12)?);
        let data = ico.get(at..at.checked_add(len)?)?;
        let better = best.is_none_or(|(b, _)| {
            if b < size {
                width > b
            } else {
                (size..b).contains(&width)
            }
        });
        if better {
            best = Some((width, data));
        }
    }
    best.map(|(_, data)| data)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ico(images: &[(u8, &[u8])]) -> Vec<u8> {
        let mut out = vec![0, 0, 1, 0, images.len() as u8, 0];
        let mut at = 6 + 16 * images.len();
        for (w, data) in images {
            out.extend([*w, *w, 0, 0, 1, 0, 32, 0]);
            out.extend((data.len() as u32).to_le_bytes());
            out.extend((at as u32).to_le_bytes());
            at += data.len();
        }
        images.iter().for_each(|(_, data)| out.extend(*data));
        out
    }

    #[test]
    fn the_nearest_size_that_is_large_enough_wins() {
        let file = ico(&[(16, b"16"), (0, b"256"), (32, b"32"), (24, b"24")]);
        for (size, want) in [(16, "16"), (20, "24"), (32, "32"), (40, "256"), (300, "256"), (1, "16")] {
            assert_eq!(image(&file, size).unwrap(), want.as_bytes(), "{size}");
        }
    }

    #[test]
    fn a_broken_file_is_none_and_never_a_crash() {
        let file = ico(&[(16, b"image")]);
        for n in 0..file.len() {
            assert_eq!(image(&file[..n], 16), None, "{n} bytes");
        }
        assert_eq!(image(b"\x89PNG....", 16), None);
        assert_eq!(image(&[0, 0, 1, 0, 0, 0], 16), None, "no images");
    }
}
