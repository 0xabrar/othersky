use anyhow::Result;
use fast_image_resize::{
    FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer,
    images::{Image, ImageRef},
};
use x11rb::protocol::xfixes::GetCursorImageReply;

fn overlay(frame: &mut [u8], [left, top, w, h]: [i32; 4], cursor: &GetCursorImageReply) {
    let x0 = i32::from(cursor.x) - i32::from(cursor.xhot) - left;
    let y0 = i32::from(cursor.y) - i32::from(cursor.yhot) - top;
    if cursor.width == 0 {
        return;
    }
    for (row, data) in cursor
        .cursor_image
        .chunks(cursor.width as usize)
        .enumerate()
    {
        let y = y0 + row as i32;
        if !(0..h).contains(&y) {
            continue;
        }
        for (col, pixel) in data.iter().enumerate() {
            let x = x0 + col as i32;
            if !(0..w).contains(&x) {
                continue;
            }
            let start = ((y * w + x) * 4) as usize;
            // XFixes supplies premultiplied ARGB.
            let inverse = 255 - (pixel >> 24);
            for (dst, src) in frame[start..start + 3].iter_mut().zip(pixel.to_le_bytes()) {
                *dst = src.saturating_add((u32::from(*dst) * inverse / 255) as u8);
            }
        }
    }
}

pub fn convert(
    resizer: &mut Resizer,
    frame: &mut [u8],
    layout: &othersky_core::Layout,
    cursor: &GetCursorImageReply,
) -> Result<Vec<u8>> {
    if layout
        .to_picture([cursor.x.into(), cursor.y.into()])
        .is_some()
    {
        overlay(frame, layout.screen.desktop, cursor)
    }
    let [_, _, w, h] = layout.screen.desktop;
    let [width, height] = layout.size;
    let src = ImageRef::new(w as u32, h as u32, frame, PixelType::U8x4)?;
    let mut dst = Image::new(width, height, PixelType::U8x4);
    let opts = ResizeOptions::new()
        .use_alpha(false)
        .resize_alg(ResizeAlg::Convolution(FilterType::CatmullRom));
    resizer.resize(&src, &mut dst, &opts)?;
    Ok(i420(dst.buffer(), width as usize))
}

// BT.601 limited range. Average each 2x2 block before subsampling chroma.
pub(crate) fn i420(data: &[u8], width: usize) -> Vec<u8> {
    let area = data.len() / 4;
    let mut planes = vec![0; area * 3 / 2];
    let (luma, chroma) = planes.split_at_mut(area);
    let (u, v) = chroma.split_at_mut(area / 4);
    for (index, px) in data.as_chunks::<4>().0.iter().enumerate() {
        let [b, g, r] = [px[0], px[1], px[2]].map(i32::from);
        luma[index] = (16 + ((66 * r + 129 * g + 25 * b + 128) >> 8)) as u8;
    }
    for (row, pair) in data.chunks_exact(width * 8).enumerate() {
        let (a, b) = pair.split_at(width * 4);
        for (col, (p, q)) in a
            .as_chunks::<8>()
            .0
            .iter()
            .zip(b.as_chunks::<8>().0)
            .enumerate()
        {
            let [blue, green, red] = [0, 1, 2].map(|i: usize| {
                i32::from(p[i]) + i32::from(p[i + 4]) + i32::from(q[i]) + i32::from(q[i + 4])
            });
            let i = row * width / 2 + col;
            u[i] = (128 + ((-38 * red - 74 * green + 112 * blue + 512) >> 10)) as u8;
            v[i] = (128 + ((112 * red - 94 * green - 18 * blue + 512) >> 10)) as u8;
        }
    }
    planes
}

#[test]
fn red_is_planar() {
    assert_eq!(
        i420(&[0, 0, 255, 0].repeat(4), 2),
        [82, 82, 82, 82, 90, 240]
    );
}
