//! Row colours for linear `Kind::Radial` stop segments whose colour moves along the row
//! (`shade::radial` with `uv[2] == 0`, and `uv[0] != 0` or dithered): the pixels outside the open stops are
//! found once instead of shaded, a horizontal gradient's colours are kept for every row of the
//! tile, dithering is laid over the kept colours, and the row is blended through the SIMD `composite_row_by`.

use super::super::blend;
use super::super::shade;
use super::{Painter, TILE_W};
use rune_paint::Instance;
use rune_paint::dither::{GRADIENT_ALPHA_DITHER, GRADIENT_RGB_DITHER, dither_gradient, pcg2d};

#[derive(Clone, Copy, PartialEq, Eq)]
enum RowMode {
    /// Every row has the same colours; the first row computes them.
    Horizontal,
    /// Each row has its own colours.
    Sloped,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Dither {
    Off,
    On,
}

/// One tile row of a linear segment's premultiplied colours at whole coverage.
pub(super) struct LinearRow {
    /// Undithered colours of pixels `x0..`, valid inside `drawn`.
    colours: [[f32; 4]; TILE_W as usize],
    x0: u32,
    x1: u32,
    /// Pixels between the open stops, `[from, to)`.
    drawn: (u32, u32),
    /// The row the colours were taken at; any row will do in `RowMode::Horizontal`.
    taken: Option<u32>,
    mode: RowMode,
    dither: Dither,
    /// `colours` with the current row's grain, when `dither`.
    grained: [[f32; 4]; TILE_W as usize],
}

impl LinearRow {
    /// A row over the tile's pixels `x0..x1` when `i` is a linear segment whose colour moves
    /// along x, by its slope or by `dither`, with finite geometry, so `t` is monotone along the row.
    pub(super) fn new(i: &Instance, x0: u32, x1: u32, dither: bool) -> Option<LinearRow> {
        let sloped = i.uv[2] == 0.0 && (i.uv[0] != 0.0 || dither);
        let finite = i.rect.iter().chain(&i.uv).chain(&i.fill).chain(&i.border).chain(&i.params).all(|v| v.is_finite());
        if !sloped || !finite || x1 <= x0 || x1 - x0 > TILE_W { return None; }
        Some(LinearRow {
            colours: [[0.0; 4]; TILE_W as usize],
            x0,
            x1,
            drawn: (x0, x0),
            taken: None,
            mode: if i.uv[1] == 0.0 { RowMode::Horizontal } else { RowMode::Sloped },
            dither: if dither && i.fill != i.border { Dither::On } else { Dither::Off },
            grained: [[0.0; 4]; TILE_W as usize],
        })
    }

    /// Row `y`'s colours for pixels `a..b`, cut to those between the stops, and where they start.
    fn span(&mut self, i: &Instance, y: u32, a: u32, b: u32, srgb_blend: bool) -> (u32, &[[f32; 4]]) {
        let reused = self.mode == RowMode::Horizontal && self.taken.is_some();
        if self.taken != Some(y) && !reused {
            let py = y as f32 + 0.5;
            self.drawn = shade::linear_row_drawn(i, py, self.x0, self.x1);
            let (from, to) = self.drawn;
            let colour = |x: u32| shade::radial(i, [x as f32 + 0.5, py], true, false, srgb_blend);
            if i.uv[0] == 0.0 {
                if from < to { self.colours[(from - self.x0) as usize..(to - self.x0) as usize].fill(colour(from)); }
            } else {
                for x in from..to { self.colours[(x - self.x0) as usize] = colour(x); }
            }
            self.taken = Some(y);
        }
        let a = a.max(self.drawn.0);
        let b = b.min(self.drawn.1).max(a);
        let at = (a - self.x0) as usize..(b - self.x0) as usize;
        if self.dither == Dither::Off { return (a, self.colours.get(at).unwrap_or_default()); }
        let local_y = y as f32 + 0.5 - i.rect[1];
        dither_row(&mut self.grained[at.clone()], &self.colours[at.clone()], i, [a as f32 + 0.5, local_y], srgb_blend);
        (a, &self.grained[at])
    }
}

/// `dither_gradient` over a row of `i`'s colours, the first at pixel centre `from[0]` and all at
/// element-local height `from[1]`.
fn dither_row(out: &mut [[f32; 4]], colours: &[[f32; 4]], i: &Instance, from: [f32; 2], srgb_blend: bool) {
    if !srgb_blend {
        for ((x, out), c) in (0u16..).zip(out).zip(colours) {
            *out = dither_gradient(*c, i.fill, i.border, [from[0] + f32::from(x) - i.rect[0], from[1]], false);
        }
        return;
    }
    #[cfg(target_arch = "x86_64")]
    if blend::has_avx2() {
        // SAFETY: AVX2 is verified by `has_avx2()`.
        #[allow(unsafe_code)]
        return unsafe { dither_row_avx2(out, colours, i, from) };
    }
    dither_row_srgb(out, colours, i, from);
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
fn dither_row_avx2(out: &mut [[f32; 4]], colours: &[[f32; 4]], i: &Instance, from: [f32; 2]) {
    dither_row_srgb(out, colours, i, from);
}

/// `dither_gradient` without branches, for the compiler to vectorize: the row's grain first, then
/// each colour. Geometry and stops are finite here, so its guards against the rest are left out.
#[inline(always)]
fn dither_row_srgb(out: &mut [[f32; 4]], colours: &[[f32; 4]], i: &Instance, from: [f32; 2]) {
    let mut grain = [0.0f32; TILE_W as usize];
    let ly = from[1].floor() as i32 as u32;
    for (x, n) in grain.iter_mut().enumerate() {
        let h = pcg2d([(from[0] + x as f32 - i.rect[0]).floor() as i32 as u32, ly]);
        *n = (h[0] >> 8) as f32 * (1.0 / 16_777_216.0) + (h[1] >> 8) as f32 * (1.0 / 16_777_216.0) - 1.0;
    }
    let opaque = i.fill[3] >= 1.0 && i.border[3] >= 1.0;
    for ((out, c), n) in out.iter_mut().zip(colours).zip(&grain) {
        let alpha = if opaque { 1.0 } else { (c[3] + n * GRADIENT_ALPHA_DITHER).clamp(0.0, 1.0) };
        let mut d = c.map(|v| ((v / c[3]).clamp(0.0, 1.0) + n * GRADIENT_RGB_DITHER).clamp(0.0, 1.0) * alpha);
        d[3] = alpha;
        *out = if c[3] <= 0.0 { *c } else { d };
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
        // A linear-light or additive root blends through `put`.
        if self.depth == 0 && !self.scene.linear_target() && !self.scene.sw_fx.root_additive {
            return blend::composite_row_by(self.surface.row(a, y, colours.len() as u32), colours, row_alpha);
        }
        for (x, c) in (a..).zip(colours) {
            if *c != [0.0; 4] { self.put(x, y, if row_alpha == 1.0 { *c } else { c.map(|v| v * row_alpha) }); }
        }
    }
}
