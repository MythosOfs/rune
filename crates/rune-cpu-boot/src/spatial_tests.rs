//! Box kinds under a spatial node (a scroll's content) against the per-pixel oracle, byte for byte.

use super::edge_coverage_tests::{CLEAR, radial_inst, rect_inst, ref_paint_clipped};
use super::shade::Clip;
use super::{Report, Scene, Target, paint};
use rune_image::pixels::ImageAtlas;
use rune_paint::{Instance, KIND_GRADIENT, NO_CLIP, SpatialNode, pack_fade};
use rune_text::Atlas;

const SIZE: (u32, u32) = (150, 90);

fn paint_under(nodes: &[SpatialNode], scene: &[Instance]) -> (Vec<u8>, Report) {
    let (atlas, images) = (Atlas::new(), ImageAtlas::default());
    let scene = Scene::new(scene, &atlas, &images, SIZE, CLEAR).dither(false).spatial_nodes(nodes);
    let mut out = vec![0u8; (SIZE.0 * SIZE.1 * 4) as usize];
    let report = paint(&scene, &mut Target::new(&mut out, SIZE.0, SIZE.1), 2).expect("the scene paints");
    (out, report)
}

fn boxes() -> Vec<Instance> {
    let rect = [6.0, 10.0, 130.0, 100.0];
    let plain = rect_inst(rect, [0.1, 0.2, 0.3, 1.0], [0.0; 4], NO_CLIP, [0; 4]);
    let mut bordered = rect_inst([20.5, 30.25, 90.0, 60.0], [0.2, 0.1, 0.05, 0.4], [12.0, -9.0, 0.0, 20.0], [0.0, 0.0, 100.0, 100.0], [0; 4]);
    (bordered.params[0], bordered.border) = (2.0, [0.5, 0.5, 0.5, 0.5]);
    let mut gradient = rect_inst([40.0, 22.0, 70.0, 50.0], [0.6, 0.1, 0.1, 0.8], [8.0; 4], NO_CLIP, [0; 4]);
    (gradient.params[1], gradient.uv) = (KIND_GRADIENT, [0.0, 0.1, 0.4, 0.6]);
    let linear = |uv: [f32; 2]| radial_inst(rect, [6.0; 4], [0.0, 0.0, 0.0, 0.8], [0.05, 0.02, 0.1, 0.1], [0.2, 1.0], [uv[0], uv[1], 0.0, 0.0], NO_CLIP, [0; 4]);
    let round = radial_inst(rect, [0.0; 4], [0.3, 0.3, 0.0, 0.3], [0.0; 4], [0.0, 1.0], [60.0, 40.0, 70.0, 50.0], NO_CLIP, [0; 4]);
    vec![plain, bordered, gradient, linear([1.0 / 130.0, 0.0]), linear([0.0, 0.01]), linear([0.004, 0.005]), round]
}

#[test]
fn scrolled_boxes_match_the_per_pixel_oracle() {
    let whole = [4.0, 8.0, 140.0, 80.0];
    let soft = pack_fade([0.0, 12.0, 0.0, 12.0], whole, whole);
    for offset in [[0.0, 0.0], [3.0, -17.0], [0.5, -7.25]] {
        for (clip, fade, opacity) in [(whole, [0; 4], 1.0), ([4.5, 8.25, 139.75, 80.5], [0; 4], 1.0), (whole, soft, 1.0), (whole, [0; 4], 0.6)] {
            let outer = SpatialNode { offset, opacity, meta: 0, clip, fade };
            let inner = SpatialNode { meta: 1 << 8, clip: [10.0, 0.0, 120.0, 90.0], fade: [0; 4], ..outer };
            let nodes = [SpatialNode::IDENTITY, outer, inner];
            for sid in [1, 2] {
                for i in boxes() {
                    let i = i.with_spatial_id(sid);
                    let mut moved = i;
                    moved.translate(offset[0], offset[1]);
                    let want = ref_paint_clipped(&[moved], SIZE, CLEAR, false, |i| Clip::of_spatial(&nodes, sid, i, [0.0; 2]));
                    assert_eq!(paint_under(&nodes, &[i]).0, want, "{offset:?} {clip:?} {fade:?} {opacity} {sid} {i:?}");
                }
            }
        }
    }
}

#[test]
fn a_box_under_a_whole_pixel_scroll_clip_is_painted_in_spans() {
    let node = SpatialNode { offset: [0.0, -5.0], clip: [0.0, 0.0, 150.0, 90.0], ..SpatialNode::IDENTITY };
    let (_, report) = paint_under(&[SpatialNode::IDENTITY, node], &[boxes()[0].with_spatial_id(1)]);
    assert_eq!((report.shaded_px, report.span_px), (0, 130 * 85));
}
