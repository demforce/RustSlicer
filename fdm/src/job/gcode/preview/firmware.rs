//! Text records understood by BTT TFT and ColPic v3 displays.
use image::RgbaImage;
use std::{cmp::Reverse, collections::HashMap, fmt::Write};

fn rgb565([r, g, b]: [u8; 3]) -> u16 {
    (u16::from(r >> 3) << 11) | (u16::from(g >> 2) << 5) | u16::from(b >> 3)
}

pub(super) fn btt(image: &RgbaImage, out: &mut String, last: bool) {
    write!(out, ";{:04x}{:04x}\r\n", image.width(), image.height()).unwrap();
    for row in image.rows() {
        out.push(';');
        for p in row {
            let value = rgb565(std::array::from_fn(|i| {
                (u16::from(p[i]) * u16::from(p[3]) / 255) as u8
            }));
            match value {
                0x0020 | 0x0841 | 0x0861 => out.push_str("0000"),
                _ => write!(out, "{value:04x}").unwrap(),
            }
        }
        out.push_str("\r\n");
    }
    if last {
        out.push_str("; bigtree thumbnail end\r\n\r\n")
    }
}

pub(super) fn colpic(image: &RgbaImage, out: &mut String, first: bool, background: [u8; 3]) {
    let colors: Vec<_> = image
        .pixels()
        .map(|p| {
            rgb565(if p[3] == 0 {
                background
            } else {
                [p[0], p[1], p[2]]
            })
        })
        .collect();
    let mut frequency = HashMap::new();
    for (i, &c) in colors.iter().enumerate() {
        frequency.entry(c).or_insert((0usize, i)).0 += 1;
    }
    let mut palette: Vec<_> = frequency.keys().copied().collect();
    palette.sort_unstable_by_key(|c| Reverse(frequency[c]));
    // Single material shading has at most 256 shades plus background.
    palette.truncate(1024);
    let indices: HashMap<_, _> = palette.iter().enumerate().map(|(i, &c)| (c, i)).collect();
    let mut runs = Vec::new();
    let (mut cursor, mut bank) = (0, 0);
    while cursor < colors.len() {
        let color = colors[cursor];
        let count = colors[cursor..]
            .iter()
            .take(255)
            .take_while(|&&v| v == color)
            .count() as u8;
        let id = indices.get(&color).copied().unwrap_or(0);
        if id / 32 != bank {
            bank = id / 32;
            runs.push(0xe0 | bank as u8);
        }
        let slot = (id % 32) as u8;
        if count <= 6 {
            runs.push((count << 5) | slot)
        } else {
            runs.extend([slot, count])
        }
        cursor += count as usize;
    }
    let header = [
        3u32,
        image.width(),
        image.height(),
        0x05ddc33c,
        2 * palette.len() as u32,
        runs.len() as u32,
        0,
        0,
    ];
    let mut bytes: Vec<_> = header.into_iter().flat_map(u32::to_le_bytes).collect();
    bytes.extend(palette.into_iter().flat_map(u16::to_le_bytes));
    bytes.extend(runs);
    bytes.resize(bytes.len() + 3 - bytes.len() % 3, 0);
    out.push_str(if first {
        "\n\n;gimage:"
    } else {
        "\n\n;simage:"
    });
    // The display uses consecutive ASCII from '0', including '='.
    for block in bytes.chunks_exact(3) {
        let word = u32::from_be_bytes([0, block[0], block[1], block[2]]);
        for shift in [18, 12, 6, 0] {
            let code = 48 + ((word >> shift) & 63) as u8;
            out.push(if code == 92 { '~' } else { code as char });
        }
    }
    out.push_str("\n\n");
}
