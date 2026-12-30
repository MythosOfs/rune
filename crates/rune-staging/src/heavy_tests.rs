use super::*;
use crate::tests::{flush_and_wait, gpu, kept_normal_bytes, texture};

/// A 360x540 RGBA8 poster: 829 KB with row padding, so each takes a 1 MiB chunk.
const POSTER: usize = 360 * 540 * 4;

fn burst(staging: &crate::Staging, page: &rune_gpu::Texture, posters: usize) {
    let pixels = vec![0x7fu8; POSTER];
    for _ in 0..posters {
        staging.write_texture_rect(page, 0, 0, 360, 540, &pixels);
    }
}

/// A fast image grid stages several posters in one frame, again and again. Only the first burst may
/// create buffers: a new one costs its allocation and page faults on the UI thread.
#[test]
fn repeated_poster_bursts_reuse_their_chunks() {
    let Some((device, queue)) = gpu() else { return };
    let page = texture(&device, 1024, 1024);
    for posters in [3, 6, 9] {
        let staging = crate::Staging::new(&device, &queue);
        for _ in 0..10 {
            burst(&staging, &page, posters);
            flush_and_wait(&device, &queue, &staging);
            for _ in 0..3 {
                staging.write_texture_rect(&page, 0, 0, 1, 1, &[0; 4]);
                flush_and_wait(&device, &queue, &staging);
            }
        }
        // One 1 MiB chunk per poster, and at most one small chunk for the frames between.
        let chunks = staging.stats().chunks;
        assert!(chunks <= posters as u64 + 1, "{posters} posters: {chunks} chunks");
    }
}

/// Two frames in flight of two posters each need four chunks, though each frame stays under `KEEP_BYTES`.
#[test]
fn overlapping_two_poster_frames_reuse_their_chunks() {
    let Some((device, queue)) = gpu() else { return };
    let page = texture(&device, 1024, 1024);
    let staging = crate::Staging::new(&device, &queue);
    for _ in 0..10 {
        let commands = [(); 2].map(|()| {
            burst(&staging, &page, 2);
            let mut encoder = device.create_command_encoder(&Default::default());
            staging.flush(&mut encoder);
            encoder.finish()
        });
        queue.submit(commands);
        device.poll(rune_gpu::PollType::wait_indefinitely()).unwrap();
    }
    assert_eq!(staging.stats().chunks, 4);
}

/// The memory a burst keeps is bounded, falls back to `KEEP_BYTES` once the bursts stop, and goes at rest.
#[test]
fn chunks_kept_for_bursts_are_bounded_and_released() {
    let Some((device, queue)) = gpu() else { return };
    let page = texture(&device, 1024, 1024);
    let staging = crate::Staging::new(&device, &queue);
    let light_frame = || {
        staging.write_texture_rect(&page, 0, 0, 1, 1, &[0; 4]);
        flush_and_wait(&device, &queue, &staging);
    };
    burst(&staging, &page, 15);
    flush_and_wait(&device, &queue, &staging);
    burst(&staging, &page, 15);
    flush_and_wait(&device, &queue, &staging);
    light_frame();
    let kept = kept_normal_bytes(&staging);
    assert!(kept > KEEP_BYTES && kept <= HEAVY_KEEP_BYTES, "{kept} bytes kept");
    for _ in 0..HEAVY_LIGHT_FLUSHES { light_frame(); }
    assert!(kept_normal_bytes(&staging) <= KEEP_BYTES);
    assert!(staging.residency().allocated_bytes <= KEEP_BYTES);

    burst(&staging, &page, 9);
    flush_and_wait(&device, &queue, &staging);
    staging.trim_oversized();
    assert!(staging.residency().allocated_bytes <= IDLE_KEEP_BYTES);
}

#[test]
fn heavy_state_transitions() {
    let last = State::Heavy { light_flushes: HEAVY_LIGHT_FLUSHES - 1 };
    for (from, event, to, effect) in [
        (State::Burst, Event::Overflow, State::Heavy { light_flushes: 0 }, None),
        (State::SmallActive, Event::Overflow, State::Heavy { light_flushes: 0 }, None),
        (last, Event::Overflow, State::Heavy { light_flushes: 0 }, None),
        (last, Event::LargeWrite, last, None),
        (State::Heavy { light_flushes: 0 }, Event::Flush { uploaded_bytes: 0 }, State::Heavy { light_flushes: 1 }, None),
        (last, Event::Flush { uploaded_bytes: KEEP_BYTES }, State::Burst, Some(Effect::TrimToBurst)),
        (last, Event::SoftTrim, State::SmallActive, Some(Effect::InvalidateAboveIdle)),
        (last, Event::TrimAll, State::SmallActive, Some(Effect::InvalidateAboveIdle)),
    ] {
        let mut state = from;
        assert_eq!(step(&mut state, event), effect, "{from:?} {event:?}");
        assert_eq!(state, to, "{from:?} {event:?}");
    }
}
