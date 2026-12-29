//! Headless CPU paint time for linear gradients and scaled images across one 1280x800 frame.
//!
//! `cargo run --profile perf -p rune-cpu-boot --example row_paint`
//!
//! Prints the median paint time and the pixels painted through each path. The scene holds plain
//! linear gradients (horizontal and sloped) and bilinear-scaled images, no window and no GPU.

use rune_core::time::now;
use rune_cpu_boot::{Scene, Target, paint};
use rune_image::pixels::{ImageAtlas, Pixels};
use rune_paint::{Instance, KIND_IMAGE, KIND_RADIAL, NO_CLIP};
use rune_text::Atlas;

const WIDTH: u32 = 1280;
const HEIGHT: u32 = 800;
const WARMUP: usize = 5;
const FRAMES: usize = 30;
const CLEAR: [f32; 4] = [0.05, 0.06, 0.08, 1.0];

fn gradient(rect: [f32; 4], uv: [f32; 2], start: [f32; 4], end: [f32; 4]) -> Instance {
    Instance {
        rect,
        radii: [0.0; 4],
        fill: start,
        border: end,
        params: [0.0, KIND_RADIAL, 0.0, 1.0],
        uv: [uv[0], uv[1], 0.0, 0.0],
        clip: NO_CLIP,
        fade: [0; 4],
    }
}

fn image(rect: [f32; 4], placed: rune_image::pixels::Placed) -> Instance {
    Instance {
        rect,
        radii: [0.0; 4],
        fill: [0.0, 0.0, 0.0, 1.0],
        border: [0.0; 4],
        params: [placed.page as f32, KIND_IMAGE, 0.0, 1.0],
        uv: placed.rect.map(|v| v as f32),
        clip: NO_CLIP,
        fade: [0; 4],
    }
}

fn pixels(width: u32, height: u32) -> Vec<u8> {
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let r = (x.wrapping_mul(37).wrapping_add(y.wrapping_mul(13)) & 0xff) as u8;
            let g = (x.wrapping_mul(17).wrapping_add(y.wrapping_mul(53)) & 0xff) as u8;
            let b = (x.wrapping_mul(71).wrapping_add(y.wrapping_mul(29)) & 0xff) as u8;
            let a = if (x + y) % 7 == 0 { 160 } else { 255 };
            rgba.extend_from_slice(&[r, g, b, a]);
        }
    }
    rgba
}

fn main() {
    let mut images = ImageAtlas::default();
    let source = Pixels::from_rgba(256, 256, pixels(256, 256));
    let placed = images
        .place(&source, [256.0, 256.0])
        .expect("places the source image in the atlas");

    let mut instances = Vec::new();
    let (cols, rows) = (10usize, 8usize);
    let (cell_w, cell_h) = (WIDTH as f32 / cols as f32, HEIGHT as f32 / rows as f32);
    for row in 0..rows {
        for col in 0..cols {
            let rect = [col as f32 * cell_w, row as f32 * cell_h, cell_w, cell_h];
            if row < rows / 2 {
                let uv = if col % 2 == 0 {
                    [1.0 / cell_w, 0.0]
                } else {
                    [0.6 / cell_w, 0.8 / cell_h]
                };
                instances.push(gradient(rect, uv, [0.92, 0.15, 0.2, 1.0], [0.1, 0.2, 0.85, 1.0]));
            } else {
                let inset = [rect[0] + 2.0, rect[1] + 2.0, rect[2] - 4.0, rect[3] - 4.0];
                instances.push(image(inset, placed));
            }
        }
    }

    let atlas = Atlas::new();
    let scene = Scene::new(&instances, &atlas, &images, (WIDTH, HEIGHT), CLEAR).srgb_blend(true);
    let mut target = vec![0u8; (WIDTH * HEIGHT * 4) as usize];
    let paint_once = |target: &mut [u8]| {
        paint(&scene, &mut Target::new(target, WIDTH, HEIGHT), 1).expect("the scene paints on the CPU")
    };
    for _ in 0..WARMUP {
        paint_once(&mut target);
    }
    let mut times = Vec::with_capacity(FRAMES);
    let mut report = None;
    for _ in 0..FRAMES {
        let start = now();
        report = Some(paint_once(&mut target));
        times.push(start.elapsed().as_secs_f64() * 1e3);
    }
    times.sort_unstable_by(f64::total_cmp);
    let median = times[times.len() / 2];
    let report = report.expect("painted at least once");
    println!(
        "row_paint: {cols}x{rows} cells, {median:.3} ms median over {FRAMES} frames, span_px {} shaded_px {}",
        report.span_px, report.shaded_px
    );
}
