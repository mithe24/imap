#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

mod camera;
mod error;
use map_engine_core::{geo, imdf, routing};
mod gesture;
mod logging;
mod mesh;
mod overlay;
mod palette;
#[cfg(test)]
mod shader_tests;

#[cfg(target_arch = "wasm32")]
mod input;
#[cfg(target_arch = "wasm32")]
mod renderer;
#[cfg(target_arch = "wasm32")]
mod state;
#[cfg(target_arch = "wasm32")]
mod web;
