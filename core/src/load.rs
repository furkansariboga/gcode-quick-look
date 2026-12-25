use crate::input::{self, failed};
use crate::interpreter::{Bounds, Interpreter};
use crate::mesh;
use crate::model::{Error, Kind, LoadOptions, Model, Result};
use crate::words::{bit, Line, Words};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::time::Instant;

const MAX_FILE_SIZE: u64 = 4_000_000_000;
const NOT_GCODE: &str = "This doesn't look like G-code.";

pub fn load(path: &Path, options: &LoadOptions) -> Result<Model> {
    let info = std::fs::metadata(path).map_err(failed)?;
    if !info.is_file() {
        return Err("This is not a file.".into());
    }
    read(std::fs::File::open(path).map_err(failed)?, info.len(), options)
}

pub fn load_bytes(data: &[u8], options: &LoadOptions) -> Result<Model> {
    read(std::io::Cursor::new(data), data.len() as u64, options)
}

/// Files that share their extension with G-code.
fn check_content(file: &mut (impl Read + Seek)) -> Result<()> {
    file.seek(SeekFrom::Start(0)).map_err(failed)?;
    let mut head = Vec::new();
    file.take(65536).read_to_end(&mut head).map_err(failed)?;
    let starts = |s: &[u8]| head.starts_with(s);
    if head.is_empty() {
        return Err("The file is empty.".into());
    }
    if starts(b"GCDE") {
        return Ok(());
    }
    if starts(b"CDF\x01") || starts(b"CDF\x02") || starts(b"CDF\x05") || starts(b"\x89HDF") {
        return Err("This is a NetCDF data file, not G-code.".into());
    }
    if starts(b"PK\x03\x04") || starts(b"\x1f\x8b") {
        return Err("This is a compressed file. Unpack it to see the G-code.".into());
    }
    if head.iter().take(4096).any(|&c| c == 0) {
        return Err("This is a binary file, not G-code.".into());
    }
    Ok(())
}

/// Looks at the first lines. Returns whether this is for a 3D printer.
fn is_print(file: &mut (impl Read + Seek), options: &LoadOptions) -> Result<bool> {
    let mut words = Words::default();
    let (mut good, mut named, mut bad, mut motion) = (0u32, 0u32, 0u32, 0u32);
    let mut print = None;
    let deadline = Instant::now() + options.max_time / 4;
    let mut count = 0u64;
    let input = input::open(file)?;
    input::lines(input, options, |line| {
        count += 1;
        match words.read(line, &mut |_, _| ()) {
            Line::Empty => return Ok(!count.is_multiple_of(1024) || Instant::now() < deadline),
            Line::Program(_) => good += 1,
            Line::Named(_) => named += 1,
            Line::Words if words.invalid => bad += 1,
            Line::Words => {
                let moves = words.has & (bit(b'X') | bit(b'Y') | bit(b'Z')) != 0;
                good += u32::from(words.g_count + words.m_count > 0 || moves || words.has & !bit(b'N') != 0);
                motion += u32::from(moves);
                let extrudes = words.has & bit(b'E') != 0 && words.g_codes().iter().any(|&g| g <= 30 || g == 920);
                if extrudes || words.m_codes().iter().any(|m| matches!(m, 1040 | 1090 | 1400 | 1900 | 820 | 830)) {
                    print = Some(true);
                }
            }
        }
        // Start code can be long, so wait for some moves.
        Ok(print.is_none() && motion < 2000 && good + named + bad < 50_000)
    })?;
    if (good == 0 && bad + named > 0) || bad + named / 4 > good * 2 {
        return Err(NOT_GCODE.into());
    }
    Ok(print.unwrap_or(false))
}

fn read(mut file: impl Read + Seek, size: u64, options: &LoadOptions) -> Result<Model> {
    options.check()?;
    if size > MAX_FILE_SIZE {
        return Err("The file is too large to preview.".into());
    }
    let deadline = options.deadline();
    check_content(&mut file)?;
    let print = is_print(&mut file, options)?;
    let mut program = Interpreter::new(print, options);
    let (mut count, mut checked, mut cut) = (0u32, 0, false);
    let result = input::lines(input::open(&mut file)?, options, |line| {
        count = count.wrapping_add(1);
        // One line can be a long arc.
        if count.is_multiple_of(4096) || program.generated - checked > 100_000 {
            checked = program.generated;
            if Instant::now() > deadline {
                cut = true;
                return Ok(false);
            }
        }
        program.line(line)
    });
    let mut damaged = false;
    match result {
        // The part before the damage may still be useful.
        Err(Error::Message(_)) if program.path.moves > 0 => damaged = true,
        other => other?,
    }

    let missing = &program.missing;
    let mut notes = Vec::new();
    if damaged {
        notes.push("The file is damaged. Only the part before the damage is shown.".to_string());
    }
    if cut || missing.limit {
        notes.push("The file is very long. Only its first part is shown.".to_string());
    }
    let mut parts: Vec<String> = Vec::new();
    for (on, text) in [
        (missing.subprograms, "subprograms"),
        (missing.variables, "variables"),
        (missing.logic, "loops and conditions"),
        (missing.transforms, "rotated or scaled coordinates"),
        (missing.rotary, "rotary axes"),
        (missing.lathe, "lathe commands"),
    ] {
        if on {
            parts.push(text.into());
        }
    }
    parts.extend(missing.codes.iter().take(5).cloned());
    if missing.codes.len() > 5 {
        parts.push(format!("{} more commands", missing.codes.len() - 5));
    }
    if !parts.is_empty() {
        notes.push(format!("Incomplete picture. Not supported: {}.", parts.join(", ")));
    }
    if missing.moves > 0 && !parts.is_empty() {
        notes.push(match missing.moves {
            1 => "1 move is not drawn.".into(),
            n => format!("{n} moves are not drawn."),
        });
    }
    if missing.bad_arcs > 0 {
        notes.push(format!("{} with a wrong center or radius.", if missing.bad_arcs == 1 { "1 arc".into() } else { format!("{} arcs", missing.bad_arcs) }));
    }
    if missing.compensation {
        notes.push("Drawn without cutter compensation.".into());
    }
    if missing.offsets {
        notes.push("Work offsets are drawn at the same zero.".into());
    }
    if missing.after_end {
        notes.push("Moves after the program end are not drawn.".into());
    }

    if program.path.runs.is_empty() {
        return Err(if cut {
            "The file is too long. No move was found in its first part.".into()
        } else if missing.moves > 0 {
            Error::Message(format!("No move can be drawn. {}", notes.join(" ")).into())
        } else {
            "This file has no G-code moves.".into()
        });
    }

    let mut model = Model { print, notes, moves: program.path.moves, length: program.path.length, ..Model::default() };
    model.unit = match program.inch {
        Some(true) => "in",
        Some(false) => "mm",
        None if print => "mm",
        None => "",
    };
    model.time = program.comments.time;
    model.filament = program.comments.filament.or((print && !program.volumetric && program.filament > 0.0).then_some(program.filament));

    // The object, without what is printed around it.
    let join = |wanted: &dyn Fn(Kind) -> bool| {
        let mut all = Bounds::default();
        mesh::KINDS.iter().filter(|k| wanted(**k)).for_each(|&k| all.join(&program.bounds[k as usize]));
        all
    };
    let everything = join(&|_| true);
    let first = |choices: [Bounds; 3]| choices.into_iter().find(|b| !b.is_empty()).unwrap_or(everything);
    let work = join(&|k| !k.is_travel());
    let object = first([join(&|k| !k.is_travel() && !k.is_helper()), work, everything]);
    let view = first([join(&|k| !k.is_travel() && !matches!(k, Kind::Tower | Kind::Other)), work, everything]);
    for k in 0..3 {
        model.size[k] = object.hi[k] - object.lo[k];
        model.view_size[k] = view.hi[k] - view.lo[k];
        model.center[k] = (view.hi[k] + view.lo[k]) / 2.0;
    }
    model.reach = (0..3).map(|k| (everything.hi[k] - model.center[k]).max(model.center[k] - everything.lo[k]).powi(2)).sum::<f64>().sqrt();

    let use_layers = program.comments.layer > 1;
    mesh::build(program.path, use_layers, &mut model, options)?;
    Ok(model)
}
