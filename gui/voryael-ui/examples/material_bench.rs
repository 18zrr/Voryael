//! Host CPU microbenchmark. Excludes desktop traversal and device presentation.
use std::{hint::black_box, time::Instant};
use voryael_ui::{
    geometry::Rect,
    paint::{glass, GlassCache},
};
fn main() {
    let source: Vec<u32> = (0..1280 * 720u32)
        .map(|p| p.wrapping_mul(1234567) & 0xffffff)
        .collect();
    let mut scene = source.clone();
    for (name, width, height) in [
        ("panel", 484, 64),
        ("search", 516, 348),
        ("control", 440, 462),
    ] {
        for (level, hit) in [(0, false), (2, false), (3, false), (2, true)] {
            let mut cache = GlassCache::new();
            let rect = Rect::new(150, 90, width, height);
            let mut timings = Vec::with_capacity(200);
            for _ in 0..200 {
                scene.copy_from_slice(&source);
                let start = Instant::now();
                let blurred = if hit {
                    cache.draw(
                        black_box(&mut scene),
                        1280,
                        rect,
                        18,
                        0x201b31,
                        level,
                        0,
                        false,
                    )
                } else {
                    glass(black_box(&mut scene), 1280, rect, 18, 0x201b31, level)
                };
                timings.push(start.elapsed().as_micros());
                assert_eq!(blurred, level != 0);
                black_box(&scene);
            }
            timings.sort_unstable();
            println!(
                "{name} level {level} reuse={hit} p50/p95/p99 {}/{}/{} us",
                timings[99], timings[189], timings[197]
            );
        }
    }
}
