//! The part of G-code Quick Look that reads untrusted files and does the math.
//! `unsafe` is allowed only in `ffi`, at the border to C.
#![deny(unsafe_code)]
#![allow(clippy::needless_range_loop)] // indices read better in math

mod bgcode;
pub mod camera;
mod comments;
#[allow(unsafe_code)]
mod ffi;
mod input;
mod interpreter;
mod load;
mod mesh;
mod model;
mod path;
pub mod raster;
mod words;

pub use load::{load, load_bytes};
pub use model::{Error, Group, Kind, LoadOptions, Model, Result};
