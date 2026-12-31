use super::*;
use windows_sys::Win32::Graphics::GdiPlus::{GdiplusStartup, GdiplusStartupInput};

const SIDE: i32 = 16;
const CANVAS: i32 = 96;

/// A 16 px icon from rows of '#' (white digit pixel) and anything else (the badge's dark fill), all opaque.
unsafe fn icon(rows: &dyn Fn(i32, i32) -> bool) -> HICON {
    let dc = CreateCompatibleDC(null_mut());
    let (bmp, bits) = back_buffer(dc, SIDE, SIDE, true);
    assert!(!bits.is_null());
    for y in 0..SIDE {
        for x in 0..SIDE {
            *bits.add((y * SIDE + x) as usize) = if rows(x, y) { 0xffff_ffff } else { 0xff20_2020 };
        }
    }
    let mask = CreateBitmap(SIDE, SIDE, 1, 1, [0u16; SIDE as usize].as_ptr().cast());
    let info = ICONINFO { fIcon: 1, hbmColor: bmp, hbmMask: mask, ..std::mem::zeroed() };
    let out = CreateIconIndirect(&info);
    DeleteObject(mask);
    DeleteObject(bmp);
    DeleteDC(dc);
    assert!(!out.is_null());
    out
}

/// Draws the badge on a button icon of `size` px at (8, 8) and returns the brightness of every canvas pixel.
unsafe fn drawn(badge: HICON, size: i32) -> Vec<u32> {
    let (mut token, mut input): (usize, GdiplusStartupInput) = (0, std::mem::zeroed());
    input.GdiplusVersion = 1;
    GdiplusStartup(&mut token, &input, null_mut());
    let dc = CreateCompatibleDC(null_mut());
    let (bmp, bits) = back_buffer(dc, CANVAS, CANVAS, true);
    bits.write_bytes(0, (CANVAS * CANVAS) as usize);
    let old = SelectObject(dc, bmp);
    overlay_badge(dc, badge, 8, 8, size);
    GdiFlush();
    let out = (0..CANVAS * CANVAS).map(|i| (*bits.add(i as usize) >> 8) & 255).collect();
    SelectObject(dc, old);
    DeleteObject(bmp);
    DeleteDC(dc);
    out
}

/// At 100% the icon is 24 px and the badge must be the app's own 16 px bitmap, pixel for pixel.
#[test]
fn digits_are_copied_exactly_at_100_percent() {
    // "9+" and "17": one and two characters, one pixel strokes.
    const NINE_PLUS: [&str; 7] = ["###....", "#.#....", "#.#..#.", "###.###", "..#..#.", "..#....", "###...."];
    const SEVENTEEN: [&str; 7] = [".#..###", "##....#", ".#...#.", ".#...#.", ".#..#..", ".#..#..", "###.#.."];
    for glyphs in [NINE_PLUS, SEVENTEEN] {
        let lit = |x: i32, y: i32| (4..11).contains(&y) && (4..11).contains(&x) && glyphs[(y - 4) as usize].as_bytes()[(x - 4) as usize] == b'#';
        unsafe {
            let badge = icon(&lit);
            let out = drawn(badge, 24);
            for y in 0..SIDE {
                for x in 0..SIDE {
                    let got = out[((y + 16) * CANVAS + x + 16) as usize];
                    assert_eq!(got, if lit(x, y) { 255 } else { 0x20 }, "pixel {x},{y}");
                }
            }
            DestroyIcon(badge);
        }
    }
}

/// Button icons at 100, 125, 150 and 200%: no one pixel stroke of the digits may disappear.
#[test]
fn no_stroke_is_lost_at_any_scale() {
    let mut lost = Vec::new();
    for size in [24, 30, 36, 48] {
        for stroke in 0..SIDE {
            for vertical in [true, false] {
                unsafe {
                    let badge = icon(&|x, y| if vertical { x == stroke } else { y == stroke });
                    if drawn(badge, size).into_iter().max().unwrap() < 110 {
                        lost.push((size, stroke, if vertical { "column" } else { "row" }));
                    }
                    DestroyIcon(badge);
                }
            }
        }
    }
    assert_eq!(lost, []);
}

#[test]
fn the_badge_stays_inside_the_icon() {
    for size in [16, 24, 30, 36, 48] {
        assert!(badge_side(size) <= size && badge_side(size) > 0, "{size}");
    }
}
