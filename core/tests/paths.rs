//! Paths, sizes and lengths that were worked out by hand.
use gcode_core::{load_bytes, Error, Kind, LoadOptions, Model};
use std::f64::consts::PI;

fn read(text: &str) -> Model {
    load_bytes(text.as_bytes(), &LoadOptions::default()).unwrap_or_else(|e| panic!("{e}: {text}"))
}
fn message(text: &str) -> String {
    match load_bytes(text.as_bytes(), &LoadOptions::default()) {
        Err(Error::Message(m)) => m.into(),
        other => panic!("{:?}", other.map(|m| m.moves)),
    }
}
#[track_caller]
fn near(a: f64, b: f64, tolerance: f64) {
    assert!((a - b).abs() <= tolerance, "{a} is not {b}");
}
/// The box around the work.
#[track_caller]
fn is_box(m: &Model, lo: [f64; 3], hi: [f64; 3]) {
    for k in 0..3 {
        near(m.size[k], hi[k] - lo[k], 1e-6);
        near(m.center[k], (hi[k] + lo[k]) / 2.0, 1e-6);
    }
}
fn has(m: &Model, kind: Kind) -> bool {
    m.groups.iter().any(|g| g.kind == kind)
}
/// All rapid or travel moves, in file coordinates.
fn travel(m: &Model) -> Vec<[f64; 3]> {
    m.lines.iter().map(|p| [0, 1, 2].map(|k| ((f64::from(p[k]) + m.center[k]) * 1000.0).round() / 1000.0)).collect()
}

#[test]
fn lines_and_modal_moves() {
    let m = read("G21 G90\nG0 X10 Y10 Z5\nG1 Z-1 F100\nX30\nY25\nN40 X10\nG0 Z5\n");
    assert!(!m.print && m.notes.is_empty());
    is_box(&m, [10.0, 10.0, -1.0], [30.0, 25.0, 5.0]);
    near(m.length, 6.0 + 20.0 + 15.0 + 20.0, 1e-9);
    // The way to the first point isn't known, so only the last rapid is drawn.
    assert_eq!(travel(&m), [[10.0, 25.0, -1.0], [10.0, 25.0, 5.0]]);
    assert_eq!((m.moves, m.unit), (5, "mm"));
}

#[test]
fn relative_moves_inches_and_shifts() {
    let m = read("G20 G90\nG0 X1 Y1 Z0\nG91\nG1 X1 F10\nY.5\nX-1\n");
    is_box(&m, [25.4, 25.4, 0.0], [50.8, 38.1, 0.0]);
    near(m.length, 2.5 * 25.4, 1e-9);
    assert_eq!(m.unit, "in");
    // G92 gives the same place another name.
    is_box(&read("G21\nG1 X10 Y0 F9\nG92 X0\nG1 X5\nG92.1\nG1 X20\n"), [0.0; 3], [20.0, 0.0, 0.0]);
    is_box(&read("G21\nG52 X100\nG1 X0 Y0 F9\nG1 X5\nG52 X0\nG1 X110 Y3\n"), [0.0; 3], [110.0, 3.0, 0.0]);
}

#[test]
fn arcs_by_center() {
    // A quarter to the left around (0, 0).
    let m = read("G21 G17\nG0 X10 Y0 Z0\nG3 X0 Y10 I-10 J0 F100\n");
    is_box(&m, [0.0; 3], [10.0, 10.0, 0.0]);
    near(m.length, 5.0 * PI, 0.02);
    // The other way round: three quarters, through the lowest and leftmost points.
    let m = read("G21 G17\nG0 X10 Y0 Z0\nG2 X0 Y10 I-10 J0 F100\n");
    is_box(&m, [-10.0, -10.0, 0.0], [10.0, 10.0, 0.0]);
    near(m.length, 15.0 * PI, 0.03);
    // A full circle, and a helix with three turns.
    let m = read("G21\nG0 X10 Y5 Z0\nG2 I-5\n");
    is_box(&m, [0.0, 0.0, 0.0], [10.0, 10.0, 0.0]);
    near(m.length, 10.0 * PI, 0.03);
    let m = read("G21\nG0 X10 Y5 Z0\nG2 X10 Y5 Z-6 I-5 P3\n");
    is_box(&m, [0.0, 0.0, -6.0], [10.0, 10.0, 0.0]);
    near(m.length, (30.0 * PI).hypot(6.0), 0.08);
    // Absolute centers.
    is_box(&read("G21 G90.1\nG0 X30 Y20 Z0\nG3 X10 Y20 I20 J20\n"), [10.0, 20.0, 0.0], [30.0, 30.0, 0.0]);
}

#[test]
fn arcs_by_radius() {
    let m = read("G21\nG0 X0 Y0 Z0\nG2 X10 Y10 R10\n");
    is_box(&m, [0.0; 3], [10.0, 10.0, 0.0]);
    near(m.length, 5.0 * PI, 0.02);
    // A negative radius takes the long way: around (10, 0).
    let m = read("G21\nG0 X0 Y0 Z0\nG2 X10 Y-10 R-10\n");
    is_box(&m, [0.0, -10.0, 0.0], [20.0, 10.0, 0.0]);
    near(m.length, 15.0 * PI, 0.03);
    // Siemens.
    near(read("G21\nG0 X0 Y0 Z0\nG2 X=10 Y=10 CR=10\n").length, 5.0 * PI, 0.02);
    let m = read("G21\nG0 X0 Y0 Z0\nG2 X100 Y0 R10\nG1 X0\n");
    assert!(m.note().contains("1 arc with a wrong"), "{}", m.note());
}

#[test]
fn arcs_in_other_planes() {
    // G18: seen from +Y with Z to the right and X up, G2 is clockwise.
    // From (X0, Z0) around (X0, Z10) that is over X+.
    let m = read("G21 G18\nG0 X0 Y7 Z0\nG2 X0 Z20 I0 K10\n");
    is_box(&m, [0.0, 7.0, 0.0], [10.0, 7.0, 20.0]);
    // G19: seen from +X with Y to the right and Z up.
    let m = read("G21 G19\nG0 X3 Y0 Z0\nG2 Y20 Z0 J10 K0\n");
    is_box(&m, [3.0, 0.0, 0.0], [3.0, 20.0, 10.0]);
    near(m.length, 10.0 * PI, 0.03);
}

#[test]
fn drilling() {
    let start = "G21 G90 G17\nG0 X0 Y0 Z20\nG0 Z10\n";
    // Back to the first height, 10.
    let m = read(&format!("{start}G98 G81 X5 Y5 Z-3 R2 F50\nX15\nG80\nG0 X0 Y0\n"));
    assert!(has(&m, Kind::Drill) && !has(&m, Kind::Cut));
    is_box(&m, [5.0, 5.0, -3.0], [15.0, 5.0, 2.0]);
    near(m.length, 10.0, 1e-9);
    let t = travel(&m);
    assert_eq!(t[t.len() - 2..], [[15.0, 5.0, 10.0], [0.0, 0.0, 10.0]]);
    // Only back to R, 2.
    let t = travel(&read(&format!("{start}G99 G83 X5 Y5 Z-3 R2 Q1 F50\nX15\nG80\nG0 X0 Y0\n")));
    assert_eq!(t[t.len() - 2..], [[15.0, 5.0, 2.0], [0.0, 0.0, 2.0]]);
    // In G91, R counts from the first height and Z from R. Three holes.
    let m = read(&format!("{start}G91 G81 X10 Y0 Z-6 R-8 L3 F50\nG80\n"));
    is_box(&m, [10.0, 0.0, -4.0], [30.0, 0.0, 2.0]);
    near(m.length, 18.0, 1e-9);
}

#[test]
fn what_is_not_supported_is_said() {
    for (text, part) in [
        ("G21\nG0 X0 Y0 Z0\nG1 X5\n#1=3\nG1 X#1\n", "variables"),
        ("G21\nG0 X0 Y0 Z0\nG1 X5\nM98 P100\n", "subprograms"),
        ("G21\nG0 X0 Y0 Z0\nG1 X5\nG65 P9010 X50\n", "subprograms"),
        ("G21\nG0 X0 Y0 Z0\nG1 X5\nIF [#1 GT 3] GOTO 10\n", "loops and conditions"),
        ("G21\nG0 X0 Y0 Z0\nG1 X5\nG68 X0 Y0 R45\nG1 X50\nG69\n", "rotated or scaled"),
        ("G21\nG0 X0 Y0 Z0\nG1 X5 A30\n", "rotary axes"),
        ("G21\nG0 X0 Y0 Z0\nG1 X5\nG5.1 Q1 X7\n", "G5.1"),
        ("G21\nG0 X0 Y0 Z0\nG1 X5\nG1 U20 W-3\n", "U, V, W"),
        ("G21 G18\nG96 S200\nG0 X0 Z0\nG1 X5\n", "lathe commands"),
        ("G21\nG0 X0 Y0 Z0\nG1 X5\nCYCLE81(5,0,2,-10)\n", "CYCLE81"),
    ] {
        let m = read(text);
        assert!(m.note().starts_with("Incomplete picture.") && m.note().contains(part), "{text}: {}", m.note());
        // Nothing is drawn where the position isn't known.
        near(m.size[0], 5.0, 1e-9);
    }
    let m = read("G21\nG54\nG0 X0 Y0 Z0\nG41 D1\nG1 X5\nG55\nG1 X9\nM30\nG1 X99\n");
    assert_eq!(m.note(), "Drawn without cutter compensation. Work offsets are drawn at the same zero. Moves after the program end are not drawn.");
    near(m.size[0], 9.0, 1e-9);
    // The body of a subprogram isn't the program.
    let m = read("o100 sub\nG1 X500\no100 endsub\nG21\nG0 X0 Y0 Z0\nG1 X5\n");
    near(m.size[0], 5.0, 1e-9);
}

#[test]
fn homing_hides_the_position() {
    let m = read("G21 G90\nG0 X0 Y0 Z5\nG1 Z0\nG1 X10\nG91 G28 Z0\nG90\nG0 X50 Y50\nG0 Z5\nG1 Z0\nG1 X60\n");
    assert!(m.notes.is_empty(), "{}", m.note());
    is_box(&m, [0.0, 0.0, 0.0], [60.0, 50.0, 5.0]);
    assert!(m.lines.is_empty());
    near(m.length, 5.0 + 10.0 + 5.0 + 10.0, 1e-9);
}

#[test]
fn a_laser_that_is_off_does_not_cut() {
    let m = read("G21 G90\nM4 S0\nG1 X0 Y0 F900\nG1 X50 S0\nG1 X60 S300\nG1 X70 S0\n");
    near(m.length, 10.0, 1e-9);
    is_box(&m, [50.0, 0.0, 0.0], [60.0, 0.0, 0.0]);
}

const START: &str = "M104 S200\nG28\nG21\nG90\n";

#[test]
fn extrusion_modes() {
    // Absolute, with a retraction that comes back and doesn't count twice.
    let m = read(&format!("{START}M82\nG92 E0\nG1 Z0.2\nG1 X10 E1\nG1 E0\nG0 X20\nG1 E1\nG1 X30 E2\nG92 E0\nG1 X40 E1.5\n"));
    assert!(m.print);
    near(m.filament.unwrap(), 3.5, 1e-9);
    near(m.length, 30.0, 1e-9);
    // Relative. G90 doesn't change that.
    let m = read(&format!("{START}M83\nG90\nG1 Z0.2\nG1 X10 E1\nG1 E-2\nG0 X20\nG1 E2\nG1 X30 E1\n"));
    near(m.filament.unwrap(), 2.0, 1e-9);
    near(m.length, 20.0, 1e-9);
    // G91 makes E relative as well.
    let m = read(&format!("{START}M82\nG1 Z0.2\nG91\nG1 X10 E1\nG1 X10 E1\n"));
    near(m.filament.unwrap(), 2.0, 1e-9);
}

#[test]
fn a_cube_has_its_real_size() {
    // The middle of the outer line is half a line width inside of the cube.
    let mut text = format!("{START}M83\n;WIDTH:0.5\n;HEIGHT:0.2\n");
    text += "G0 X0 Y0 Z0.3\n;TYPE:Custom\nG1 X200 E9\n"; // a purge line
    for i in 1..=50 {
        text += &format!(";LAYER_CHANGE\nG0 X10.25 Y10.25\nG1 Z{:.1}\n;TYPE:External perimeter\nG1 X19.75 E1\nG1 Y19.75 E1\nG1 X10.25 E1\nG1 Y10.25 E1\n", f64::from(i) * 0.2);
    }
    let m = read(&text);
    is_box(&m, [10.0, 10.0, 0.0], [20.0, 20.0, 10.0]);
    assert!(m.layers && m.layer_count == 50 && m.steps.len() == 50);
    near(f64::from(m.steps[24]), 5.0, 1e-5);
    assert!(m.reach > 184.9 && m.reach < 186.0);
    // The first step has the purge line and four sides; each side has four triangles.
    let count = |step: usize, kind: Kind| m.groups.iter().filter(|g| g.kind == kind).map(|g| g.ends[step]).sum::<u32>() / 12;
    assert_eq!((count(0, Kind::Other), count(0, Kind::OuterWall)), (1, 4));
    assert_eq!((count(49, Kind::Other), count(49, Kind::OuterWall)), (1, 200));
}

#[test]
fn layers_without_comments() {
    let mut text = format!("{START}M83\n");
    for i in 1..=30 {
        // Lifting the nozzle between moves isn't a layer.
        let z = f64::from(i) * 0.3;
        text += &format!("G1 Z{z:.1}\nG1 X20 E1\nG0 Z{:.1}\nG0 Y5\nG0 Z{z:.1}\nG1 X0 E1\nG0 Y0\n", z + 0.4);
    }
    let m = read(&text);
    assert_eq!(m.layer_count, 30);
    near(m.size[2], 9.0, 1e-5);
    assert!(has(&m, Kind::Extrusion));
}

#[test]
fn printed_arcs() {
    let m = read(&format!("{START}M83\nG1 Z0.2\nG0 X10 Y0\nG3 X0 Y10 I-10 J0 E1\n"));
    near(m.length, 5.0 * PI, 0.02);
    near(m.size[0], 10.0, 1e-6);
}

#[test]
fn other_files() {
    assert_eq!(message(""), "The file is empty.");
    assert_eq!(message("; nothing\nM104 S0\n"), "This file has no G-code moves.");
    assert_eq!(message("CDF\u{1}xxxx"), "This is a NetCDF data file, not G-code.");
    for text in ["Dear reader,\nthis is a letter.\nBye.\n", "1..4\nok 1 - works\nnot ok 2 - fails\nok 3\n", "{\"a\": [1, 2]}\n",
        "LoadPackage(\"smallgrp\");\nG := SymmetricGroup(5);\nfor x in G do\n Print(x);\nod;\n"] {
        assert_eq!(message(text), "This doesn't look like G-code.", "{text}");
    }
    assert!(load_bytes(b"a\0b\0c", &LoadOptions::default()).is_err());
}

#[test]
fn large_files_are_simplified_and_say_so() {
    let mut text = format!("{START}M83\nG1 Z0.2\n");
    for i in 0..60_000 {
        let t = f64::from(i) * 0.01;
        text += &format!("G1 X{:.3} Y{:.3} E0.01\n", 100.0 + (50.0 + t / 20.0) * t.cos(), 100.0 + (50.0 + t / 20.0) * t.sin());
    }
    let all = read(&text);
    let options = LoadOptions { max_segments: 5_000, max_points: 20_000, ..LoadOptions::default() };
    let few = load_bytes(text.as_bytes(), &options).unwrap();
    assert!(all.notes.is_empty() && few.note().contains("Simplified"), "{}", few.note());
    assert!(few.triangle_count() <= 5_000 * 4);
    (0..3).for_each(|k| near(all.size[k], few.size[k], 1e-9)); // the size stays exact
    let cancelled = LoadOptions { cancelled: &|| true, ..LoadOptions::default() };
    assert_eq!(load_bytes(text.as_bytes(), &cancelled).unwrap_err(), Error::Cancelled);
}

#[test]
fn g80_goes_back_to_the_motion_before_the_cycle() {
    let start = "G21 G90 G17\nG0 X0 Y0 Z5\n";
    // A G0 on the line of the G80 counts, on either side of it.
    for line in ["G0 G80 Z50", "G80 G0 Z50"] {
        let m = read(&format!("{start}G1 Z-1 F100\nG1 X10\n{line}\nG0 X20\n"));
        assert_eq!(travel(&m), [[10.0, 0.0, -1.0], [10.0, 0.0, 50.0], [10.0, 0.0, 50.0], [20.0, 0.0, 50.0]], "{line}");
    }
    // A usual first line of a CAM program.
    let m = read(&format!("{start}G0 G17 G40 G49 G80 G90\nX50 Y50\nZ-1\nG1 X60 F100\n"));
    is_box(&m, [50.0, 50.0, -1.0], [60.0, 50.0, -1.0]);
    let m = read(&format!("{start}G81 X5 Y5 Z-3 R2 F50\nG80\nX40 Y40\nG1 Z-1\nX50\n"));
    is_box(&m, [5.0, 5.0, -3.0], [50.0, 40.0, 5.0]);
}

#[test]
fn brackets_in_a_comment() {
    for comment in ["(TOOL (1/4 END) X500 Y500)", "(A ( B)", "((A) (B) X500)"] {
        let m = read(&format!("G21 G90\nG0 X0 Y0 Z5\nG1 X5 F100\n{comment}\nG1 Y5\n"));
        is_box(&m, [0.0, 0.0, 5.0], [5.0, 5.0, 5.0]);
    }
    // The first bracket that closes ends a comment that is never complete.
    near(read("G21\nG0 X0 Y0 Z0\n( A ( B ) G1 X7\n").size[0], 7.0, 1e-9);
}

#[test]
fn variables_in_arcs_and_cycles_are_not_guessed() {
    let start = "G21 G90\nG0 X0 Y0 Z5\n";
    for arc in ["G2 X10 Y0 I#1 J0", "G2 X10 Y0 R#1", "G2 X10 Y0 R[#1+2]"] {
        let m = read(&format!("{start}{arc} F100\nG1 X20\n"));
        assert_eq!(m.note(), "Incomplete picture. Not supported: variables. 1 move is not drawn.", "{arc}");
        is_box(&m, [10.0, 0.0, 5.0], [20.0, 0.0, 5.0]);
    }
    // Not with the depth of the hole before.
    for hole in ["X10 Y5 Z#1", "X10 Y5 R#1"] {
        let m = read(&format!("{start}G81 X5 Y5 Z-3 R2 F50\n{hole}\nG80\n"));
        assert!(m.note().contains("variables") && m.note().contains("1 move is not drawn"), "{}", m.note());
        is_box(&m, [5.0, 5.0, -3.0], [5.0, 5.0, 2.0]);
    }
}

#[test]
fn units_of_siemens_controls() {
    let m = read("G71 G90 G17 G54\nG0 X0 Y0 Z5\nG1 Z-1 F100\nG1 X10\n");
    assert!(m.notes.is_empty() && m.unit == "mm", "{}", m.note());
    near(read("G70\nG0 X0 Y0 Z0\nG1 X1\n").size[0], 25.4, 1e-9);
    assert!(read("G21\nG0 X0 Y0 Z0\nG1 X5\nG71 U2 R1\n").note().contains("lathe"));
}

#[test]
fn arcs_are_one_move_and_repeat() {
    let m = read("G21 G90\nG0 X0 Y0 Z0\nG2 X10 Y0 I5 J0 F100\nI-5 J0\n");
    is_box(&m, [0.0, -5.0, 0.0], [10.0, 5.0, 0.0]);
    near(m.length, 15.0 * PI, 0.05);
    assert_eq!(m.moves, 2);
}

#[test]
fn filament_in_inches_and_of_absurd_length() {
    let m = read("M104 S200\nG28\nG20\nG90\nM82\nG92 E1\nG1 Z0.01\nG1 X1 E2\n");
    near(m.filament.unwrap(), 25.4, 1e-9);
    let m = read(&format!("{START}M83\nG1 Z0.2\nG1 X10 E1\nG1 X20 E{}\nG1 X30 E1\n", "9".repeat(400)));
    near(m.filament.unwrap(), 2.0, 1e-9);
}
