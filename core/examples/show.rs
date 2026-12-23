//! Prints what the reader finds in a file, and draws it:
//! cargo run --release --example show -- file.gcode [picture.bmp [pixels]]
use gcode_core::{load, raster, LoadOptions};
use std::path::Path;

fn main() {
    let arguments: Vec<String> = std::env::args().collect();
    let picture = arguments.get(2);
    let options = if picture.is_some() { LoadOptions::thumbnail() } else { LoadOptions::default() };
    let start = std::time::Instant::now();
    let model = match load(Path::new(&arguments[1]), &options) {
        Ok(model) => model,
        Err(e) => {
            println!("{e}  ({:.2?})", start.elapsed());
            std::process::exit(1);
        }
    };
    let size = model.size.map(|v| (v * 1000.0).round() / 1000.0);
    println!("{} {size:?} center {:.3?} unit {:?}", if model.print { "print" } else { "cnc" }, model.center, model.unit);
    println!("moves {} steps {} layers {} filament {:?} time {:?}", model.moves, model.steps.len(), model.layer_count, model.filament, model.time);
    println!("triangles {} lines {} read in {:.2?}", model.triangle_count(), model.lines.len() / 2, start.elapsed());
    let mut names: Vec<String> = Vec::new();
    for g in &model.groups {
        let name = format!("{:?}", g.kind);
        if names.last() != Some(&name) {
            names.push(name);
        }
    }
    println!("{}", names.join(", "));
    println!("note: {}", model.note());
    if let Some(path) = picture {
        let side: u32 = arguments.get(3).map_or(512, |s| s.parse().unwrap());
        let pixels = raster::render(&model, side, side);
        let mut bmp = b"BM".to_vec();
        for v in [54 + side * side * 4, 0, 54, 40, side, side.wrapping_neg(), 32 << 16 | 1, 0, 0, 2835, 2835, 0, 0] {
            bmp.extend(v.to_le_bytes());
        }
        for p in pixels.chunks_exact(4) {
            let over = |c: u8| c + 255 - p[3];
            bmp.extend([over(p[2]), over(p[1]), over(p[0]), 255]);
        }
        std::fs::write(path, bmp).unwrap();
    }
}
