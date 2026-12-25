//! Damaged and hostile files: no panic, no endless work, no unlimited memory.
use gcode_core::{load_bytes, raster, LoadOptions, Model};
use std::fmt::Write;
use std::time::{Duration, Instant};

const SECONDS: u64 = 20;

fn options() -> LoadOptions<'static> {
    LoadOptions { max_segments: 20_000, max_points: 100_000, max_time: Duration::from_secs(5), ..LoadOptions::default() }
}

fn check(m: &Model) {
    let options = options();
    assert!(m.positions.iter().chain(&m.normals).chain(&m.lines).flatten().all(|v| v.is_finite()));
    assert!(m.size.iter().chain(&m.center).chain([&m.reach]).all(|v| v.is_finite()));
    assert!(m.triangle_count() <= options.max_segments * 6 && m.lines.len() <= options.max_segments * 2);
    assert!(!m.steps.is_empty() && m.steps.iter().all(|z| z.is_finite()));
    for g in &m.groups {
        let limit = if g.kind.is_travel() { m.lines.len() } else { m.positions.len() };
        assert!(g.indices.iter().all(|&i| (i as usize) < limit));
        assert_eq!(g.ends.len(), m.steps.len());
        assert!(g.ends.windows(2).all(|w| w[0] <= w[1]) && *g.ends.last().unwrap() as usize == g.indices.len());
    }
}
fn try_it(name: &str, data: &[u8]) {
    let start = Instant::now();
    if let Ok(m) = load_bytes(data, &options()) {
        check(&m);
        raster::render(&m, 32, 32);
    }
    assert!(start.elapsed() < Duration::from_secs(SECONDS), "{name} took {:?}", start.elapsed());
}

struct Random(u64);
impl Random {
    fn next(&mut self) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 8) as usize
    }
    fn below(&mut self, n: usize) -> usize {
        self.next() % n
    }
}

const PRINT: &str = "M104 S200\nG28\nG90\nM83\n;LAYER_CHANGE\n;TYPE:Perimeter\n;WIDTH:0.45\n;HEIGHT:0.2\nG1 Z0.2 F600\nG0 X10 Y10\n\
    G1 X20 Y10 E1\nG1 E-1\nG0 X20 Y20\nG1 E1\nG2 X10 Y10 I-5 J-5 E2\n;LAYER_CHANGE\nG1 Z0.4\nG1 X30 E1\nM106 S255\nG92 E0\nG1 X10 Y30 E2\n";
const CNC: &str = "%\nO1000 (TEST)\nN10 G21 G17 G90 G54\nN20 G0 X0 Y0 Z5\nN30 G1 Z-1 F200\nN40 G2 X10 Y10 I5 J5\nN50 G3 X0 Y0 R-9\nN60 G18 G2 X5 Z-5 R5\n\
    N70 G98 G81 X5 Y5 Z-3 R2\nN80 G91 X5 L4\nN90 G80 G90\nN95 G28 Z0\nG20 G0 X1 Y1 Z1\nG52 X1\nG92 X0\nG1 X[#1+2] Y#3\nG68 R45\nG1 X4\nG69\nM98 P1\nM30\n%\n";

fn fuzz(seed: u64, count: usize) {
    let mut r = Random(seed);
    let bytes = b"GXYZIJKRFEMNSPLO0123456789.-+;()[]#%= \n\r\t/*<>\"\0\xff";
    let words = ["G2", "G3", "G81", "G91", "I0", "R0", "X1e9", "X999999", "X-999999", "Z0.00001", "L99999", "P1000", "G92 X5", "\n", "G90.1", "G18", "G19",
        "E-5", "M83", "G20", "O1 sub\n", "O1 endsub\n", ";LAYER_CHANGE\n", ";WIDTH:9999\n", ";HEIGHT:-1\n", "(", "G68\n", "G4 P1\n"];
    for i in 0..count {
        let mut data = if i % 2 == 0 { PRINT } else { CNC }.as_bytes().to_vec();
        for _ in 0..1 + r.below(12) {
            let at = r.below(data.len());
            match r.below(6) {
                0 => data[at] = bytes[r.below(bytes.len())],
                1 => data[at] = r.next() as u8,
                2 => data.truncate(at.max(1)),
                3 => {
                    let end = (at + r.below(40)).min(data.len());
                    let part = data[at..end].to_vec();
                    let to = r.below(data.len());
                    data.splice(to..to, part);
                }
                _ => {
                    data.splice(at..at, words[r.below(words.len())].bytes());
                }
            }
        }
        try_it(&String::from_utf8_lossy(&data), &data);
    }
}
#[test]
fn damaged_1() {
    fuzz(0x1234_5678_9abc, 40_000);
}
#[test]
fn damaged_2() {
    fuzz(0xfeed_beef_0042, 40_000);
}
#[test]
fn damaged_3() {
    fuzz(0x0bad_cafe_7777, 40_000);
}

#[test]
fn damaged_binary() {
    let mut r = Random(77);
    let mut head = b"GCDE\x01\0\0\0\x01\0".to_vec();
    for i in 0..60_000 {
        head.truncate(10);
        for _ in 0..1 + r.below(3) {
            let size = r.below(300) as u32;
            head.extend((r.below(6) as u16).to_le_bytes());
            head.extend((r.below(4) as u16).to_le_bytes());
            head.extend((r.below(3000) as u32).to_le_bytes());
            head.extend(size.to_le_bytes());
            head.extend((r.below(3) as u16).to_le_bytes());
            head.extend((0..size).map(|_| r.next() as u8));
        }
        try_it(&format!("binary {i}"), &head);
    }
    // Sizes that aren't true.
    for size in [u32::MAX, 1 << 26, 1 << 25] {
        let mut data = b"GCDE\x01\0\0\0\0\0\x01\0\0\0".to_vec();
        data.extend(size.to_le_bytes());
        data.extend(b"\0\0G1 X5\n");
        assert!(load_bytes(&data, &options()).is_err());
    }
}

#[test]
fn strange_numbers() {
    let start = "G21 G90\nG0 X0 Y0 Z0\n";
    for word in ["NAN", "INF", "1e308", "-0", "0.0000000000000000000000001", "99999999999999999999999999", "--5", ".", "-", "1.2.3", "0x10"] {
        for line in ["G1 X", "G2 X5 I", "G2 X5 R", "G3 I", "G81 Z-5 R", "G81 R2 Z", "G92 X", "G91 G81 X1 Z-1 R0 L", "G2 I5 P", "G1 X5 F", "G", "M"] {
            try_it(line, format!("{start}{line}{word}\nG1 X10 Y10\nG1 X{word} Y{word} Z{word}\nG1 X1\n").as_bytes());
        }
    }
    try_it("far away", format!("{start}{}", "G91 G1 X999999 Y999999\n".repeat(100_000)).as_bytes());
}

#[test]
fn endless_arcs() {
    let mut text = String::from("G21 G90\nG0 X0 Y0 Z0\n");
    for i in 0..300_000 {
        writeln!(text, "G2 X0 Y0 I{} P1000", 1000 + i % 7).unwrap();
    }
    try_it("arcs", text.as_bytes());
}

#[test]
fn endless_holes() {
    let mut text = String::from("G21 G91\nG0 X0 Y0 Z5\nG81 Z-5 R-2 L0\n");
    for _ in 0..100_000 {
        text += "X1 Y1 L100000\n";
    }
    try_it("holes", text.as_bytes());
}

#[test]
fn many_short_paths() {
    // Nothing that belongs together, so nothing can be simplified.
    let mut text = String::from("M83\nG28\n");
    let mut r = Random(5);
    for _ in 0..400_000 {
        writeln!(text, "G0 X{} Y{}\nG1 X{} Y{} E1", r.below(300), r.below(300), r.below(300), r.below(300)).unwrap();
    }
    try_it("short paths", text.as_bytes());
    // Every move is a layer of its own.
    text = String::from("M83\nG28\n");
    for i in 0..300_000 {
        writeln!(text, "G1 X{} Z{} E1", i % 2 * 50, i as f64 * 0.05).unwrap();
    }
    try_it("layers", text.as_bytes());
}

#[test]
fn no_line_ends() {
    let mut data = b"G21\nG0 X0 Y0\n".to_vec();
    data.extend(b"G1 X1 Y1 ".repeat(1_000_000));
    try_it("one line", &data);
    try_it("one comment", &[b"G1 X1\n;".to_vec(), vec![b'a'; 20_000_000]].concat());
    try_it("brackets", &[b"G1 X1\nX[".to_vec(), vec![b'['; 5_000_000]].concat());
    try_it("empty lines", &vec![b'\n'; 20_000_000]);
}

#[test]
fn many_small_holes_far_apart_are_not_all_lost() {
    // Every hole is far smaller than the simplification of the whole.
    let text = format!("G21 G90\nG0 X0 Y0 Z5\nG81 X0 Y0 Z-5 R1 F100\nG91\n{}", "X9 Y9 L100000\n".repeat(20));
    let options = LoadOptions { max_points: 100_000, max_segments: 10_000, ..LoadOptions::default() };
    let model = gcode_core::load_bytes(text.as_bytes(), &options).unwrap();
    assert!(model.size[0] > 1e5, "{:?}", model.size);
    assert!(!model.groups.is_empty());
}

#[test]
fn a_thumbnail_of_large_areas_ends_soon() {
    let mut text = String::from("M83\nG28\n;WIDTH:19\n;HEIGHT:0.2\n");
    for i in 0..200_000 {
        writeln!(text, "G1 X{} Y{} Z{:.2} E1", i % 2 * 200, i * 7 % 200, 0.2 + (i % 50) as f64 * 0.01).unwrap();
    }
    for text in [text.clone(), text.replace("M83\nG28\n", "G21\n").replace(" E1", "")] {
        let model = load_bytes(text.as_bytes(), &LoadOptions::thumbnail()).unwrap();
        // More than this keeps a GPU busy for seconds.
        assert!(model.triangle_count() < 400_000, "{}", model.triangle_count());
        assert!(model.note().contains("Very large file"));
        let start = Instant::now();
        let picture = raster::render(&model, 1024, 1024);
        assert!(start.elapsed() < Duration::from_secs(SECONDS), "{:?}", start.elapsed());
        assert!(picture.chunks_exact(4).filter(|p| p[3] > 0).count() > 100_000);
    }
}

#[test]
fn a_jagged_path_is_simplified_soon() {
    let mut text = String::from("G21 G90\nG0 X0 Y0 Z0\n");
    for i in 0..3_000_000u32 {
        writeln!(text, "G1 X{:.1} Y{:.3}", f64::from(i % 1024) * 0.1, f64::from(i % 2 * (i % 1024)) * 0.03 + 0.001 * f64::from(i)).unwrap();
    }
    let start = Instant::now();
    let options = LoadOptions { max_segments: 200_000, max_points: 1_000_000, ..LoadOptions::default() };
    let model = load_bytes(text.as_bytes(), &options).unwrap();
    assert!(model.triangle_count() <= 200_000 * 6);
    assert!(start.elapsed() < Duration::from_secs(SECONDS), "{:?}", start.elapsed());
}

#[test]
fn binary_blocks_that_say_nothing() {
    // Each is an empty picture. A file can hold millions of them.
    let mut data = b"GCDE\x01\0\0\0\0\0".to_vec();
    data.extend(b"\x05\0\0\0\0\0\0\0\0\0\0\0\0\0".repeat(1_000_000));
    data.extend(b"\x01\0\0\0\x06\0\0\0\0\0G1 X5\n");
    assert!(load_bytes(&data, &options()).is_err());
}

#[test]
fn moves_that_alternate_with_travel_are_not_all_lost() {
    let mut text = String::from("G21 G90\nG0 X0 Y0 Z0\n");
    let mut r = Random(9);
    for _ in 0..200_000 {
        writeln!(text, "G0 X{} Y{}\nG1 X{} Y{}", r.below(300), r.below(300), r.below(300), r.below(300)).unwrap();
    }
    let model = load_bytes(text.as_bytes(), &options()).unwrap();
    assert!(model.triangle_count() > 5_000 && model.lines.len() > 1_000, "{} {}", model.triangle_count(), model.lines.len());
}

#[test]
fn many_open_comments() {
    try_it("comments", &[b"G21\nG0 X0 Y0\nG1 X5\n".to_vec(), b"(()".repeat(2_000_000)].concat());
    try_it("open", &[b"G21\nG0 X0 Y0\nG1 X5\n".to_vec(), b"(".repeat(5_000_000)].concat());
}
