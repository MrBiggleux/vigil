//! The tray icon, drawn in code (no image decoder needed): Vigil's accent
//! colour in a rounded square with a pulse line.

#[cfg_attr(not(windows), allow(dead_code))]
pub fn rgba() -> (Vec<u8>, u32, u32) {
    const S: i32 = 32;
    let mut px = vec![0u8; (S * S * 4) as usize];
    let accent = [0x4f, 0x6e, 0xf7];
    for y in 0..S {
        for x in 0..S {
            // Rounded square (radius 7).
            let (cx, cy) = (x.clamp(7, S - 8), y.clamp(7, S - 8));
            let d2 = (x - cx).pow(2) + (y - cy).pow(2);
            if d2 > 49 {
                continue;
            }
            let i = ((y * S + x) * 4) as usize;
            px[i..i + 4].copy_from_slice(&[accent[0], accent[1], accent[2], 255]);
        }
    }
    // A white pulse line: flat, up, down, flat.
    let line = |px: &mut Vec<u8>, x: i32, y: i32| {
        for dy in 0..2 {
            let i = (((y + dy) * S + x) * 4) as usize;
            px[i..i + 4].copy_from_slice(&[255, 255, 255, 255]);
        }
    };
    for x in 6..12 {
        line(&mut px, x, 16);
    }
    for (k, x) in (12..16).enumerate() {
        line(&mut px, x, 16 - 2 * k as i32);
    }
    for (k, x) in (16..20).enumerate() {
        line(&mut px, x, 10 + 3 * k as i32);
    }
    for x in 20..26 {
        line(&mut px, x, 16);
    }
    (px, S as u32, S as u32)
}
