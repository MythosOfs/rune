//! Sloped linear `KIND_RADIAL` rows (`raster/linear.rs`) against the per-pixel oracle, byte for
//! byte.

use super::edge_coverage_tests::{CLEAR, paint_cpu, radial_inst, ref_paint_clipped, ref_paint_in_layer, ref_paint_top};
use super::shade::{self, Clip};
use crate::{Scene, Target, paint};
use rune_image::pixels::ImageAtlas;
use rune_paint::{Instance, LayerSpec, NO_CLIP, pack_clip_radii, pack_fade};
use rune_text::Atlas;

const SIZE: (u32, u32) = (203, 101);

/// A gradient's stops as the scene builds them: one instance per pair, open where they meet.
fn stops(rect: [f32; 4], radii: [f32; 4], uv: [f32; 2], at: &[(f32, [f32; 4])], clip: [f32; 4], fade: [u32; 4]) -> Vec<Instance> {
    let last = at.len() - 2;
    at.windows(2)
        .enumerate()
        .map(|(n, w)| {
            let open = |t: f32, inner: bool| if inner { t + rune_paint::shader_consts::RADIAL_OPEN_OFFSET } else { t };
            radial_inst(rect, radii, w[0].1, w[1].1, [open(w[0].0, n > 0), open(w[1].0, n < last)], [uv[0], uv[1], 0.0, 0.0], clip, fade)
        })
        .collect()
}

fn paint_dithered(scene: &[Instance], size: (u32, u32)) -> Vec<u8> {
    let (atlas, images) = (Atlas::new(), ImageAtlas::default());
    let mut out = vec![0u8; (size.0 * size.1 * 4) as usize];
    let scene = Scene::new(scene, &atlas, &images, size, CLEAR).dither(true);
    paint(&scene, &mut Target::new(&mut out, size.0, size.1), 2).expect("CPU paints scene");
    out
}

#[test]
fn multi_stop_rows_match_the_per_pixel_oracle() {
    let dark = |a: f32| [0.02 * a, 0.025 * a, 0.04 * a, a];
    let shade4 = [(0.0, dark(0.88)), (0.36, dark(0.6)), (0.72, dark(0.12)), (1.0, dark(0.12))];
    let colours = [(0.0, [0.9, 0.1, 0.2, 1.0]), (0.31, [0.1, 0.3, 0.2, 0.4]), (0.31, [0.0; 4]), (0.8, [0.2, 0.5, 0.5, 0.5]), (1.0, [1.0; 4])];
    let faint = [(0.0, [0.0; 4]), (0.5, [0.001, 0.001, 0.002, 0.003]), (1.0, [0.0; 4])];
    let round = [14.0, 10.0, 180.0, 88.0];
    let fade = [8.0, 6.0, 190.0, 91.0];
    let clips = [
        (NO_CLIP, [0; 4]),
        (round, [0, 0, 0, pack_clip_radii(round, [14.0, -10.0, 12.0, 8.0])]),
        (fade, pack_fade([0.0, 14.0, 0.0, 14.0], fade, fade)),
        (fade, pack_fade([12.0, 9.0, 7.0, 14.0], fade, fade)),
    ];
    let rects = [[0.0, 0.0, 203.0, 101.0], [7.3, 5.6, 180.7, 80.2], [-60.0, -20.0, 400.0, 160.0]];
    for at in [&shade4[..], &colours[..], &faint[..]] {
        for rect in rects {
            let (w, h) = (rect[2], rect[3]);
            for uv in [[1.0 / w, 0.0], [-1.0 / w, 0.0], [0.6 / w, 0.4 / h], [-0.5 / w, 0.5 / h], [1.0e-7, 1.0 / h], [0.0, 1.0 / h], [-0.0, -0.8 / h], [8.0 / w, -0.0]] {
                for radii in [[0.0; 4], [16.0, -12.0, 0.0, 30.0]] {
                    for (clip, fade) in clips {
                        let scene = stops(rect, radii, uv, at, clip, fade);
                        let (got, _) = paint_cpu(&scene, SIZE, CLEAR, 2);
                        assert_eq!(got, ref_paint_top(&scene, SIZE, CLEAR), "{at:?} {rect:?} {uv:?} {radii:?} {clip:?}");
                        let want = ref_paint_clipped(&scene, SIZE, CLEAR, true, Clip::of);
                        assert_eq!(paint_dithered(&scene, SIZE), want, "dithered {at:?} {rect:?} {uv:?} {radii:?} {clip:?}");
                    }
                }
            }
        }
    }
}

#[test]
fn multi_stop_rows_match_in_a_layer() {
    let at = [(0.0, [0.1, 0.2, 0.3, 0.9]), (0.4, [0.3, 0.1, 0.0, 0.5]), (1.0, [0.0, 0.0, 0.0, 0.1])];
    let size = (109, 77);
    for uv in [[1.0 / 92.0, 0.0], [-0.7 / 92.0, 0.3 / 60.0]] {
        let inner = stops([8.0, 8.0, 92.0, 60.0], [8.0; 4], uv, &at, NO_CLIP, [0; 4]);
        let whole = [0.0, 0.0, size.0 as f32, size.1 as f32];
        let mut scene = vec![Instance::begin_layer(whole, NO_CLIP, LayerSpec { opacity: 0.7, ..LayerSpec::default() })];
        scene.extend_from_slice(&inner);
        scene.push(Instance::end_layer());
        assert_eq!(paint_cpu(&scene, size, CLEAR, 2).0, ref_paint_in_layer(&inner, 0.7, NO_CLIP, [0; 4], size, CLEAR));
    }
}

#[test]
fn drawn_range_is_the_open_stop_test_at_every_pixel() {
    for uv in [[0.01, 0.0], [0.0, 0.01], [0.0, -0.02], [-0.01, 0.002], [3.0e-9, 0.01], [-7.0, 0.3]] {
        for t in [[0.0, 1.0], [2.2, 2.7], [0.2, 2.5], [2.5, 0.9], [2.7, 2.2], [2.5, 2.5]] {
            let i = radial_inst([3.7, 2.1, 140.3, 60.9], [0.0; 4], [1.0; 4], [1.0; 4], t, [uv[0], uv[1], 0.0, 0.0], NO_CLIP, [0; 4]);
            for y in 0..70 {
                let py = y as f32 + 0.5;
                let (from, to) = shade::linear_row_drawn(&i, py, 5, 69);
                for x in 5..69 {
                    let drawn = shade::radial(&i, [x as f32 + 0.5, py], true, false, true) != [0.0; 4];
                    assert_eq!((from..to).contains(&x), drawn, "{uv:?} {t:?} at ({x}, {y})");
                }
            }
        }
    }
}

/// A linear-light root and an additive root blend each pixel through `put`: the row must equal the
/// same colours painted as one-pixel boxes.
#[test]
fn rows_on_linear_and_additive_roots_match_one_pixel_boxes() {
    let size = (64, 8);
    let whole = [0.0, 0.0, size.0 as f32, size.1 as f32];
    let i = radial_inst(whole, [0.0; 4], [0.5, 0.1, 0.0, 0.5], [0.1, 0.4, 0.6, 0.8], [0.0, 1.0], [1.0 / 64.0, 0.0, 0.0, 0.0], NO_CLIP, [0; 4]);
    let (atlas, images) = (Atlas::new(), ImageAtlas::default());
    let render = |scene: &[Instance], srgb: bool, additive: bool| {
        let mut s = Scene::new(scene, &atlas, &images, size, [0.2, 0.3, 0.1, 1.0]).srgb_blend(srgb).dither(false).software_effects(true);
        s.sw_fx.root_additive = additive;
        let mut out = vec![0u8; (size.0 * size.1 * 4) as usize];
        paint(&s, &mut Target::new(&mut out, size.0, size.1), 1).expect("CPU paints scene");
        out
    };
    for (srgb, additive) in [(true, false), (false, false), (true, true), (false, true)] {
        let boxes: Vec<_> = (0..size.1)
            .flat_map(|y| (0..size.0).map(move |x| (x as f32, y as f32)))
            .map(|(x, y)| Instance {
                rect: [x, y, 1.0, 1.0],
                fill: shade::radial(&i, [x + 0.5, y + 0.5], true, false, srgb),
                params: [0.0, rune_paint::KIND_RECT, 0.0, 1.0],
                clip: NO_CLIP,
                ..bytemuck::Zeroable::zeroed()
            })
            .collect();
        assert_eq!(render(&[i], srgb, additive), render(&boxes, srgb, additive), "srgb {srgb}, additive {additive}");
    }
}
