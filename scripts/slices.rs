//! M5. A single owned worker, one bulk job and a fixed request after each
//! block is admitted. Time includes the last request. No scheduler changes.
use std::time::{Duration, Instant};
const BLOCKS: usize = 64;
const PARTS: usize = 16;
#[inline(never)]
fn step(mut x: u32, n: usize) -> u32 {
    for _ in 0..n {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
    }
    std::hint::black_box(x)
}
fn run(split: bool) -> (f64, Vec<f64>, (u32, u32)) {
    let mut data = 1729;
    let mut replies = 1;
    let mut waits = Vec::with_capacity(BLOCKS);
    let start = Instant::now();
    for _ in 0..BLOCKS {
        let request = Instant::now();
        for part in 0..PARTS {
            data = step(data, 65536);
            if part == if split { 0 } else { PARTS - 1 } {
                replies = step(replies, 16384);
                waits.push(request.elapsed().as_secs_f64() * 1000.);
            }
        }
        assert!(start.elapsed().as_secs() < 5);
    }
    let elapsed = start.elapsed().as_secs_f64() * 1000.;
    (elapsed, waits, (data, replies))
}
fn main() {
    assert!(std::thread::available_parallelism().unwrap().get() >= 4);
    let reference = run(false).2;
    println!("round,order,condition,elapsed_ms,p95_ms,events,bulk,reply");
    for r in 0..5 {
        for k in 0..3 {
            std::thread::sleep(Duration::from_millis(150));
            let split = (r + k) % 2 == 1;
            let (ms, mut waits, digest) = run(split);
            assert_eq!(digest, reference);
            assert_eq!(waits.len(), BLOCKS);
            waits.sort_unstable_by(f64::total_cmp);
            let delays: Vec<_> = waits.iter().map(|x| format!("{x:.6}")).collect();
            println!(
                "{r},{k},{},{ms:.4},{:.6},{},{},{}",
                if split { "B" } else { "A" },
                waits[(BLOCKS * 95).div_ceil(100) - 1],
                delays.join(" "),
                digest.0,
                digest.1
            );
        }
    }
}
