//! UI-thread cost of staging bursts of poster-sized texture writes, as a fast image grid makes them.
//!
//! `cargo run --profile perf -p rune-staging --example poster_burst [posters per burst] [frames between bursts]`
//!
//! Frames run at 120 Hz without presenting. Each prints as one line of times over the frames that
//! upload: `stage` is `write_texture_rect`, `flush` recording and submitting. `chunks` counts staging
//! buffers created; a buffer's first write also pays for its page faults.
use std::future::Future;
use std::pin::pin;
use std::task::{Context, Poll, Waker};
use std::time::{Duration, Instant};

const WIDTH: u32 = 360;
const HEIGHT: u32 = 540;
const FRAMES: usize = 480;
const PERIOD: Duration = Duration::from_micros(8333);

fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = pin!(future);
    let mut cx = Context::from_waker(Waker::noop());
    loop {
        if let Poll::Ready(out) = future.as_mut().poll(&mut cx) { return out; }
        std::thread::yield_now();
    }
}

#[allow(clippy::disallowed_methods)] // real time is what this measures
fn main() {
    let mut args = std::env::args().skip(1).map(|a| a.parse::<usize>().expect("a number"));
    let burst = args.next().unwrap_or(3);
    let every = args.next().unwrap_or(4).max(1);
    let instance = rune_gpu::Instance::new(rune_gpu::InstanceDescriptor::new_without_display_handle());
    let adapter = block_on(instance.request_adapter(&rune_gpu::RequestAdapterOptions::default())).expect("an adapter");
    let (device, queue) = block_on(adapter.request_device(&rune_gpu::DeviceDescriptor::default())).expect("a device");
    let page = device.create_texture(&rune_gpu::TextureDescriptor {
        label: Some("poster page"),
        size: rune_gpu::Extent3d { width: 1024, height: 1024, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: rune_gpu::TextureDimension::D2,
        format: rune_gpu::TextureFormat::Rgba8UnormSrgb,
        usage: rune_gpu::TextureUsages::COPY_DST | rune_gpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    let poster = vec![0x7fu8; (WIDTH * HEIGHT * 4) as usize];
    let staging = rune_staging::Staging::new(&device, &queue);
    let (mut stage, mut flush) = (Vec::new(), Vec::new());
    let mut next = Instant::now();
    for frame in 0..FRAMES {
        next += PERIOD;
        let start = Instant::now();
        let uploads = if frame % every == 0 { burst } else { 0 };
        for i in 0..uploads {
            staging.write_texture_rect(&page, (i as u32 % 2) * WIDTH, 0, WIDTH, HEIGHT, &poster);
        }
        let staged = start.elapsed();
        let mut encoder = device.create_command_encoder(&Default::default());
        staging.flush(&mut encoder);
        queue.submit([encoder.finish()]);
        device.poll(rune_gpu::PollType::Poll).expect("a live device");
        if uploads > 0 {
            stage.push(staged);
            flush.push(start.elapsed().saturating_sub(staged));
        }
        std::thread::sleep(next.saturating_duration_since(Instant::now()));
    }
    let show = |name: &str, times: &mut Vec<Duration>| {
        times.sort_unstable();
        let at = |q: f64| times[((times.len() - 1) as f64 * q) as usize].as_secs_f64() * 1e3;
        print!("{name} p50 {:.3} p99 {:.3} max {:.3} ms  ", at(0.5), at(0.99), at(1.0));
    };
    print!("{}: {burst} posters every {every} frames  ", adapter.get_info().name);
    show("stage", &mut stage);
    show("flush", &mut flush);
    println!("chunks {} for {} writes", staging.stats().chunks, staging.stats().writes);
}
