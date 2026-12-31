use aho_corasick::AhoCorasick;
use byte_sentry::Database;
use std::{fmt::Write, hint::black_box, time::Instant};

fn measure(size_mib: usize, mut scan: impl FnMut()) -> f64 {
    let start = Instant::now();
    for _ in 0..3 {
        scan();
    }
    (size_mib * 3) as f64 / start.elapsed().as_secs_f64()
}

fn main() {
    for size_mib in [1, 16] {
        let bytes = vec![0x11; size_mib * 1024 * 1024];
        for rules in [1, 32, 128] {
            let mut source = String::from("byte-sentry-v1\n");
            let mut patterns = Vec::new();
            for index in 0..rules as u16 {
                let [hi, lo] = index.to_be_bytes();
                patterns.push([0x11, 0, hi, lo]);
                writeln!(source, "rule-{index} 1100{index:04x}").unwrap();
            }
            let start = Instant::now();
            let database = Database::parse(black_box(&source)).unwrap();
            let custom_setup = start.elapsed();
            let start = Instant::now();
            let automaton = AhoCorasick::new(black_box(&patterns)).unwrap();
            let ac_setup = start.elapsed();

            let custom = measure(size_mib, || {
                database
                    .scan(black_box(bytes.as_slice()), |_, _| Ok(()))
                    .unwrap();
            });
            let ac = measure(size_mib, || {
                black_box(
                    automaton
                        .stream_find_iter(black_box(bytes.as_slice()))
                        .count(),
                );
            });
            println!(
                "{size_mib:2} MiB | {rules:3} правил | AC (custom) {custom:8.1} MiB/s ({custom_setup:?}) | AC (crate) {ac:8.1} MiB/s ({ac_setup:?})"
            );
        }
    }
}
