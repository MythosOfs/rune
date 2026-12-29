//! Row colours for linear `Kind::Radial` stop segments whose colour moves along the row
//! (`shade::radial` with `uv[2] == 0` and `uv[0] != 0`): the pixels outside the open stops are
//! found once instead of shaded, a horizontal gradient's colours are kept for every row of the
//! tile, and the row is blended through the SIMD `composite_row_by`.

use super::super::blend;
use super::super::shade;
use super::{Painter, TILE_W};
use rune_paint::Instance;

/// One tile row of a linear segment's premultiplied colours, undithered and at whole coverage.
pub(super) struct LinearRow {
    /// Colours of pixels `x0..`, valid inside `drawn`.
    colours: [[f32; 4]; TILE_W as usize],
    x0: u32,
    x1: u32,
    /// Pixels between the open stops, `[from, to)`.
    drawn: (u32, u32),
    /// The row the colours were taken at; any row will do when `horizontal`.
    taken: Option<u32>,
    horizontal: bool,
}

impl LinearRow {
    /// A row over the tile's pixels `x0..x1` when `i` is a linear segment with a slope along x
    /// and finite geometry, so `t` is monotone along the row.
    pub(super) fn new(i: &Instance, x0: u32, x1: u32) -> Option<LinearRow> {
        let sloped = i.uv[2] == 0.0 && i.uv[0] != 0.0;
        let finite = i.rect.iter().chain(&i.uv).chain(&i.fill).chain(&i.border).all(|v| v.is_finite());
        if !sloped || !finite || x1 <= x0 || x1 - x0 > TILE_W { return None; }
        Some(LinearRow {
            colours: [[0.0; 4]; TILE_W as usize],
            x0,
            x1,
            drawn: (x0, x0),
            taken: None,
            horizontal: i.uv[1] == 0.0,
        })
    }

    /// Row `y`'s colours for pixels `a..b`, cut to those between the stops, and where they start.
    fn span(&mut self, i: &Instance, y: u32, a: u32, b: u32, srgb_blend: bool) -> (u32, &[[f32; 4]]) {
        if self.taken != Some(y) && !(self.horizontal && self.taken.is_some()) {
            let py = y as f32 + 0.5;
            self.drawn = shade::linear_row_drawn(i, py, self.x0, self.x1);
            for x in self.drawn.0..self.drawn.1 {
                self.colours[(x - self.x0) as usize] = shade::radial(i, [x as f32 + 0.5, py], true, false, srgb_blend);
            }
            self.taken = Some(y);
        }
        let a = a.max(self.drawn.0);
        let b = b.min(self.drawn.1).max(a);
        (a, self.colours.get((a - self.x0) as usize..(b - self.x0) as usize).unwrap_or_default())
    }
}

impl Painter<'_, '_> {
    /// Blends row `y`'s pixels `a..b` of linear segment `i`, whole but for the clip's `row_alpha`.
    pub(super) fn linear_span(&mut self, row: &mut LinearRow, i: &Instance, y: u32, a: u32, b: u32, row_alpha: f32) {
        let (a, colours) = row.span(i, y, a, b, self.scene.srgb_blend);
        self.put_row(a, y, colours, row_alpha);
    }

    /// Blends premultiplied `colours` into row `y` from pixel `a` on, each times `row_alpha`.
    pub(super) fn put_row(&mut self, a: u32, y: u32, colours: &[[f32; 4]], row_alpha: f32) {
        if colours.is_empty() { return; }
        if self.depth == 0 {
            return blend::composite_row_by(self.surface.row(a, y, colours.len() as u32), colours, row_alpha);
        }
        for (x, c) in (a..).zip(colours) {
            if *c != [0.0; 4] { self.put(x, y, if row_alpha == 1.0 { *c } else { c.map(|v| v * row_alpha) }); }
        }
    }
}
