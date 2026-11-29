//! Cell-relative block geometry avoids font gaps in QR/block art at fractional DPI.
pub fn blocks(ch: char) -> Option<Vec<[f32; 4]>> {
    let n = ch as u32;
    match n {
        0x2580 => Some(vec![[0., 0., 1., 0.5]]),
        0x2581..=0x2588 => {
            let h = (n - 0x2580) as f32 / 8.;
            Some(vec![[0., 1. - h, 1., h]])
        }
        0x2589..=0x258f => Some(vec![[0., 0., (0x2590 - n) as f32 / 8., 1.]]),
        0x2590 => Some(vec![[0.5, 0., 0.5, 1.]]),
        0x2594 => Some(vec![[0., 0., 1., 0.125]]),
        0x2595 => Some(vec![[0.875, 0., 0.125, 1.]]),
        0x2596..=0x259f => {
            let bits = [4, 8, 1, 13, 9, 7, 11, 2, 6, 14][(n - 0x2596) as usize];
            Some(
                (0..4)
                    .filter(|i| bits & (1 << i) != 0)
                    .map(|i| [(i % 2) as f32 / 2., (i / 2) as f32 / 2., 0.5, 0.5])
                    .collect(),
            )
        }
        _ => None,
    }
}
