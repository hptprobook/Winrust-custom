//! The grid of tiles: 12 columns by 8 rows on the design. Tiles never lie over each other.

pub const COLS: u8 = 12;
pub const ROWS: u8 = 8;
/// Margins, cell and gap in design units: 16 + 12 * 93 + 11 * 12 + 16 = 1280, and 720 downwards.
pub const LEFT: f32 = 16.0;
pub const TOP: f32 = 14.0;
pub const CELL: (f32, f32) = (93.0, 76.0);
pub const GAP: f32 = 12.0;
/// From one cell to the next.
pub const STEP: (f32, f32) = (CELL.0 + GAP, CELL.1 + GAP);

/// The cells a tile takes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Cells {
    pub col: u8,
    pub row: u8,
    pub cols: u8,
    pub rows: u8,
}

impl Cells {
    pub fn overlaps(self, other: Cells) -> bool {
        self.col < other.col + other.cols
            && other.col < self.col + self.cols
            && self.row < other.row + other.rows
            && other.row < self.row + self.rows
    }

    pub fn fits(self) -> bool {
        self.cols > 0
            && self.rows > 0
            && u16::from(self.col) + u16::from(self.cols) <= u16::from(COLS)
            && u16::from(self.row) + u16::from(self.rows) <= u16::from(ROWS)
    }

    /// Fits the grid and lies over none of `taken`.
    pub fn free_in(self, taken: &[Cells]) -> bool {
        self.fits() && !taken.iter().any(|&t| self.overlaps(t))
    }

    /// Left, top, width, height in design units.
    pub fn place(self) -> (f32, f32, f32, f32) {
        (
            LEFT + f32::from(self.col) * STEP.0,
            TOP + f32::from(self.row) * STEP.1,
            f32::from(self.cols) * STEP.0 - GAP,
            f32::from(self.rows) * STEP.1 - GAP,
        )
    }
}

/// The first free spot, row by row, for a tile of `cols` by `rows`.
pub fn free(cols: u8, rows: u8, taken: &[Cells]) -> Option<Cells> {
    (0..ROWS).flat_map(|row| (0..COLS).map(move |col| Cells { col, row, cols, rows })).find(|c| c.free_in(taken))
}

/// A place for every size, large ones first, in the order given. `None` when they do not all fit.
pub fn pack(sizes: &[(u8, u8)]) -> Option<Vec<Cells>> {
    let mut order: Vec<usize> = (0..sizes.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse((u16::from(sizes[i].1), u16::from(sizes[i].0))));
    let mut taken = Vec::new();
    let mut places = vec![Cells { col: 0, row: 0, cols: 1, rows: 1 }; sizes.len()];
    for i in order {
        let cells = free(sizes[i].0, sizes[i].1, &taken)?;
        taken.push(cells);
        places[i] = cells;
    }
    Some(places)
}
