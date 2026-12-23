//! Binary G-code. The files are packed here.
use gcode_core::{load_bytes, LoadOptions};

const TEXT: &str = "M104 S200\nG28\nM83\n;TYPE:External perimeter\nG1 Z0.2\nG1 X10.5 Y0 E1\nG1 X10.5 Y20 E1.25\nG1 X0 Y20 E1\nG0 X0 Y0\n";

fn heatshrink(data: &[u8], window: usize) -> Vec<u8> {
    let mut bits = Vec::new();
    let mut put = |v: usize, n: usize| (0..n).rev().for_each(|i| bits.push(v >> i & 1 == 1));
    let mut at = 0;
    while at < data.len() {
        let (mut best, mut back) = (0, 0);
        for from in at.saturating_sub(1 << window)..at {
            let n = (0..16.min(data.len() - at)).take_while(|&i| data[from + i] == data[at + i]).count();
            if n > best {
                (best, back) = (n, at - from - 1);
            }
        }
        if best > 2 {
            put(0, 1);
            put(back, window);
            put(best - 1, 4);
            at += best;
        } else {
            put(1, 1);
            put(usize::from(data[at]), 8);
            at += 1;
        }
    }
    bits.chunks(8).map(|c| c.iter().enumerate().fold(0, |b, (i, &on)| b | u8::from(on) << (7 - i))).collect()
}

fn meatpack(text: &str) -> Vec<u8> {
    let code = |c: u8| b"0123456789. \nGX".iter().position(|&t| t == c).unwrap_or(15) as u8;
    let mut out = vec![0xff, 0xff, 251];
    for line in text.split_inclusive('\n') {
        let mut line = line.as_bytes().to_vec();
        if line.len() % 2 == 1 {
            line.push(b'\n'); // an empty line more doesn't matter
        }
        for pair in line.chunks(2) {
            let (a, b) = (code(pair[0]), code(pair[1]));
            out.push(a | b << 4);
            if a == 15 {
                out.push(pair[0]);
            }
            if b == 15 {
                out.push(pair[1]);
            }
        }
    }
    out
}

fn block(kind: u16, compression: u16, encoding: u16, size: usize, data: &[u8]) -> Vec<u8> {
    let mut out = [kind.to_le_bytes(), compression.to_le_bytes()].concat();
    out.extend((size as u32).to_le_bytes());
    if compression > 0 {
        out.extend((data.len() as u32).to_le_bytes());
    }
    out.extend(encoding.to_le_bytes());
    if kind == 5 {
        out.extend([16, 0, 16, 0]);
    }
    out.extend(data);
    out.extend([1, 2, 3, 4]); // a checksum, which isn't checked
    out
}

fn file(compression: u16, encoding: u16) -> Vec<u8> {
    let mut out = b"GCDE\x01\0\0\0\x01\0".to_vec();
    let facts = b"filament used [mm]=1234.5\nestimated printing time (normal mode)=1h 2m 3s\n";
    out.extend(block(3, 0, 0, facts.len(), facts));
    out.extend(block(5, 0, 0, 7, b"picture"));
    let (first, second) = TEXT.split_at(TEXT.find("G1 X10.5 Y20").unwrap());
    for part in [first, second] {
        let plain = if encoding == 0 { part.as_bytes().to_vec() } else { meatpack(part) };
        let packed = match compression {
            0 => plain.clone(),
            1 => miniz_oxide::deflate::compress_to_vec_zlib(&plain, 6),
            n => heatshrink(&plain, n as usize + 9),
        };
        out.extend(block(1, compression, encoding, plain.len(), &packed));
    }
    out
}

#[test]
fn all_packings_give_the_same_path() {
    let text = load_bytes(TEXT.as_bytes(), &LoadOptions::default()).unwrap();
    for compression in 0..4 {
        for encoding in 0..3 {
            let m = load_bytes(&file(compression, encoding), &LoadOptions::default()).unwrap_or_else(|e| panic!("{compression} {encoding}: {e}"));
            assert_eq!((m.size, m.length, m.moves), (text.size, text.length, text.moves), "{compression} {encoding}");
            assert_eq!((m.filament, m.time), (Some(1234.5), Some(3723.0)));
            assert!(m.notes.is_empty());
        }
    }
}

#[test]
fn damage_is_said() {
    let good = file(3, 2);
    for n in 0..good.len() {
        match load_bytes(&good[..n], &LoadOptions::default()) {
            Ok(m) => assert!(m.moves < 5 || m.note().contains("damaged") || n > good.len() - 8, "{n}"),
            Err(e) => assert!(!e.to_string().is_empty()),
        }
    }
}
