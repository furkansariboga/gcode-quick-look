//! The border to C: the interface in `include/gcode_core.h`. All `unsafe` code of the crate is here.
//!
//! Every function trusts its caller to follow the header: pointers are either
//! null or valid, and handles are not used after they were freed.

use crate::camera::{Camera, StandardView};
use crate::model::{Error, LoadOptions, Model};
use crate::{load, raster};
use std::ffi::{c_char, c_int, c_void, CStr, CString, OsStr};
use std::os::unix::ffi::OsStrExt;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;

/// Runs `f`. A panic must not unwind into C.
fn guard<T>(fallback: T, f: impl FnOnce() -> T) -> T {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or(fallback)
}

type Cancelled = Option<extern "C" fn(*mut c_void) -> bool>;

#[repr(C)]
pub struct CGroup {
    name: *const c_char,
    rgb: [u8; 3],
    travel: bool,
    indices: *const u32,
    index_count: usize,
    ends: *const u32,
}

/// `GQLModel`
pub struct ModelHandle {
    model: Model,
    groups: Vec<CGroup>,
    /// What the pointers in `groups` point to.
    _names: Vec<CString>,
    unit: CString,
    note: CString,
}

#[repr(C)]
pub struct ModelView {
    positions: *const f32,
    normals: *const f32,
    vertex_count: usize,
    lines: *const f32,
    line_vertex_count: usize,
    groups: *const CGroup,
    group_count: usize,
    steps: *const f32,
    step_count: usize,
    layer_count: usize,
    layers: bool,
    print: bool,
    size: [f64; 3],
    unit: *const c_char,
    note: *const c_char,
    filament: f64,
    time: f64,
    tube: f32,
    moves: u64,
}

#[no_mangle]
pub unsafe extern "C" fn gql_model_load(
    path: *const c_char,
    thumbnail: bool,
    cancelled: Cancelled,
    context: *mut c_void,
    out: *mut *mut ModelHandle,
    error: *mut c_char,
    error_size: usize,
) -> c_int {
    // SAFETY: the caller passes a C string and a place for the result.
    let path = Path::new(OsStr::from_bytes(unsafe { CStr::from_ptr(path) }.to_bytes()));
    unsafe { *out = std::ptr::null_mut() };
    let is_cancelled = || cancelled.is_some_and(|f| f(context));
    let options = LoadOptions { cancelled: &is_cancelled, ..if thumbnail { LoadOptions::thumbnail() } else { LoadOptions::default() } };
    let result = guard(Err("The file is damaged.".into()), || load(path, &options));
    match result {
        Ok(model) => {
            let names: Vec<CString> = model.groups.iter().map(|g| CString::new(g.name).unwrap_or_default()).collect();
            let groups = model
                .groups
                .iter()
                .zip(&names)
                .map(|(g, name)| CGroup {
                    name: name.as_ptr(),
                    rgb: g.color,
                    travel: g.kind.is_travel(),
                    indices: g.indices.as_ptr(),
                    index_count: g.indices.len(),
                    ends: g.ends.as_ptr(),
                })
                .collect();
            let unit = CString::new(model.unit).unwrap_or_default();
            let note = CString::new(model.note()).unwrap_or_default();
            unsafe { *out = Box::into_raw(Box::new(ModelHandle { model, groups, _names: names, unit, note })) };
            0
        }
        Err(e) => {
            if !error.is_null() && error_size > 0 {
                let message = e.to_string();
                let mut n = message.len().min(error_size - 1);
                while !message.is_char_boundary(n) {
                    n -= 1;
                }
                // SAFETY: n + 1 <= error_size.
                unsafe {
                    std::ptr::copy_nonoverlapping(message.as_ptr().cast(), error, n);
                    *error.add(n) = 0;
                }
            }
            if e == Error::Cancelled {
                2
            } else {
                1
            }
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn gql_model_view(model: *const ModelHandle, view: *mut ModelView) {
    let handle = unsafe { &*model };
    let m = &handle.model;
    let result = ModelView {
        positions: m.positions.as_ptr().cast(),
        normals: m.normals.as_ptr().cast(),
        vertex_count: m.positions.len(),
        lines: m.lines.as_ptr().cast(),
        line_vertex_count: m.lines.len(),
        groups: handle.groups.as_ptr(),
        group_count: handle.groups.len(),
        steps: m.steps.as_ptr(),
        step_count: m.steps.len(),
        layer_count: m.layer_count,
        layers: m.layers,
        print: m.print,
        size: m.size,
        unit: handle.unit.as_ptr(),
        note: handle.note.as_ptr(),
        filament: m.filament.unwrap_or(0.0),
        time: m.time.unwrap_or(0.0),
        tube: m.tube,
        moves: m.moves,
    };
    unsafe { view.write(result) };
}

#[no_mangle]
pub unsafe extern "C" fn gql_model_free(model: *mut ModelHandle) {
    if !model.is_null() {
        drop(unsafe { Box::from_raw(model) });
    }
}

#[no_mangle]
pub unsafe extern "C" fn gql_model_thumbnail(model: *const ModelHandle, width: u32, height: u32, pixels: *mut u8, size: usize) -> bool {
    let model = unsafe { &(*model).model };
    let out = unsafe { std::slice::from_raw_parts_mut(pixels, size) };
    guard(false, || {
        let image = raster::render(model, width, height);
        if image.len() != out.len() {
            return false;
        }
        out.copy_from_slice(&image);
        true
    })
}

/// `GQLCamera`
pub struct CameraHandle {
    camera: Camera,
    pivot: [f64; 3],
}

#[no_mangle]
pub extern "C" fn gql_camera_new() -> *mut CameraHandle {
    Box::into_raw(Box::new(CameraHandle { camera: Camera::default(), pivot: [0.0; 3] }))
}
#[no_mangle]
pub unsafe extern "C" fn gql_camera_free(camera: *mut CameraHandle) {
    if !camera.is_null() {
        drop(unsafe { Box::from_raw(camera) });
    }
}
#[no_mangle]
pub unsafe extern "C" fn gql_camera_set_model(camera: *mut CameraHandle, model: *const ModelHandle) {
    let (c, m) = unsafe { (&mut *camera, &(*model).model) };
    c.camera.set_model(m.view_size, m.reach);
    c.pivot = [0.0; 3];
}
#[no_mangle]
pub unsafe extern "C" fn gql_camera_set_viewport(camera: *mut CameraHandle, width: f64, height: f64, side: f64) {
    let camera = &mut unsafe { &mut *camera }.camera;
    camera.set_side(side);
    camera.set_viewport(width, height);
}
#[no_mangle]
pub unsafe extern "C" fn gql_camera_set_standard_view(camera: *mut CameraHandle, view: c_int) {
    let view = match view {
        1 => StandardView::Front,
        2 => StandardView::Back,
        3 => StandardView::Left,
        4 => StandardView::Right,
        5 => StandardView::Top,
        6 => StandardView::Bottom,
        _ => StandardView::Iso,
    };
    unsafe { &mut *camera }.camera.set_standard_view(view);
}
#[no_mangle]
pub unsafe extern "C" fn gql_camera_fit(camera: *mut CameraHandle) {
    unsafe { &mut *camera }.camera.fit();
}
#[no_mangle]
pub unsafe extern "C" fn gql_camera_begin_rotation(camera: *mut CameraHandle, model: *const ModelHandle, x: f64, y: f64) {
    let (c, m) = unsafe { (&mut *camera, &(*model).model) };
    c.pivot = guard([0.0; 3], || c.camera.pivot(m, x, y));
}
#[no_mangle]
pub unsafe extern "C" fn gql_camera_rotate(camera: *mut CameraHandle, dx: f64, dy: f64) {
    let c = unsafe { &mut *camera };
    c.camera.rotate(dx, dy, c.pivot);
}
#[no_mangle]
pub unsafe extern "C" fn gql_camera_roll(camera: *mut CameraHandle, radians: f64) {
    unsafe { &mut *camera }.camera.roll(radians);
}
#[no_mangle]
pub unsafe extern "C" fn gql_camera_pan(camera: *mut CameraHandle, dx: f64, dy: f64) {
    unsafe { &mut *camera }.camera.pan(dx, dy);
}
#[no_mangle]
pub unsafe extern "C" fn gql_camera_zoom(camera: *mut CameraHandle, factor: f64, x: f64, y: f64) {
    unsafe { &mut *camera }.camera.zoom(factor, x, y);
}

#[repr(C)]
pub struct CameraState {
    quaternion: [f64; 4],
    eye: [f64; 3],
    half_height: f64,
    near: f64,
    far: f64,
    radius: f64,
    magnification: f64,
}
#[no_mangle]
pub unsafe extern "C" fn gql_camera_state(camera: *const CameraHandle, state: *mut CameraState) {
    let c = &unsafe { &*camera }.camera;
    let result = CameraState {
        quaternion: c.quaternion(),
        eye: c.eye(),
        half_height: c.half_height(),
        near: c.near(),
        far: c.far(),
        radius: c.radius(),
        magnification: c.magnification(),
    };
    unsafe { state.write(result) };
}
