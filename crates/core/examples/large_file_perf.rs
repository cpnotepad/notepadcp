// SPDX-License-Identifier: MIT
use notepadcp_core::{Document, Movement};
use std::{
    fs,
    time::{Duration, Instant},
};
fn median(mut t: Vec<Duration>) -> f64 {
    t.sort();
    t[t.len() / 2].as_secs_f64() * 1000.
}
fn memory_kib(field: &str) -> usize {
    fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with(field))
                .and_then(|l| l.split_whitespace().nth(1))
                .and_then(|s| s.parse().ok())
        })
        .unwrap_or(0)
}
fn main() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("large.txt");
    let line = b"2026-12-28 [INFO] editor performance: this is a sample text log.\r\n";
    {
        use std::io::Write;
        let mut file = std::io::BufWriter::new(fs::File::create(&path).unwrap());
        for _ in 0..(24 * 1024 * 1024 / line.len()) {
            file.write_all(line).unwrap();
        }
    }
    let mut timings = vec![];
    for _ in 0..5 {
        let now = Instant::now();
        let d = Document::open(&path).unwrap();
        timings.push(now.elapsed());
        std::hint::black_box(&d);
    }
    let mut d = Document::open(&path).unwrap();
    println!(
        "{} bytes, {} lines; open median {:.3} ms; process RSS {} KiB",
        d.text().len(),
        d.line_count(),
        median(timings),
        memory_kib("VmRSS:")
    );
    let mut timings = vec![];
    for _ in 0..301 {
        let now = Instant::now();
        d.replace_range(0..0, "字").unwrap();
        timings.push(now.elapsed());
        assert!(d.undo());
    }
    println!(
        "top insert median {:.3} ms; RSS {} KiB",
        median(timings),
        memory_kib("VmRSS:")
    );
    let p = d.text().len() - 10;
    let mut times = vec![];
    for _ in 0..5 {
        d.set_selection(p, p).unwrap();
        let now = Instant::now();
        d.move_cursor(Movement::WordLeft, false);
        times.push(now.elapsed());
    }
    println!("ctrl-left near end median {:.6} ms", median(times));
    // Linux-specific RSS/HWM; zero means the procfs metric is unavailable.
    println!("Process peak RSS {} KiB", memory_kib("VmHWM:"));
}
