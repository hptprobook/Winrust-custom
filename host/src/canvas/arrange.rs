//! Finding room on the design for widgets, so they do not lie over each other.

use super::STAGE;

const STEP: f32 = 8.0;
const GAP: f32 = 8.0;
/// Room for the row of buttons.
const TOP: f32 = 32.0;

/// Left, top, width, height in design units.
pub type Place = (f32, f32, f32, f32);

fn touch(a: Place, b: Place) -> bool {
    a.0 < b.0 + b.2 + GAP && b.0 < a.0 + a.2 + GAP && a.1 < b.1 + b.3 + GAP && b.1 < a.1 + a.3 + GAP
}

/// The first free spot, row by row, for a box of `width` by `height`.
pub fn free(width: f32, height: f32, taken: &[Place]) -> Option<(f32, f32)> {
    let mut y = TOP;
    while y + height <= STAGE.1 {
        let mut x = STEP;
        while x + width <= STAGE.0 - STEP {
            let here = (x, y, width, height);
            match taken.iter().find(|&&t| touch(here, t)) {
                // on to the first step past what is in the way
                Some(t) => x = (((t.0 + t.2 + GAP) / STEP).ceil() * STEP).max(x + STEP),
                None => return Some((x, y)),
            }
        }
        y += STEP;
    }
    None
}

/// One scale for all boxes, as large as it can be down to half, and a place for each, in their order.
pub fn pack(sizes: &[(f32, f32)]) -> Option<(f32, Vec<(f32, f32)>)> {
    let mut order: Vec<usize> = (0..sizes.len()).collect();
    order.sort_by(|&a, &b| (sizes[b].0 * sizes[b].1).total_cmp(&(sizes[a].0 * sizes[a].1)));
    (0..=10).map(|i| 1.0 - i as f32 * 0.05).find_map(|scale| {
        let mut taken = Vec::new();
        let mut places = vec![(0.0, 0.0); sizes.len()];
        for &i in &order {
            let (w, h) = (sizes[i].0 * scale, sizes[i].1 * scale);
            let (x, y) = free(w, h, &taken)?;
            taken.push((x, y, w, h));
            places[i] = (x, y);
        }
        Some((scale, places))
    })
}
