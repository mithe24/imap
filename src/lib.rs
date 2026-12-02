#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

mod camera;
mod error;
mod geo;
mod imdf;
mod logging;
mod mesh;
mod overlay;
mod routing;

#[cfg(target_arch = "wasm32")]
mod input;
#[cfg(target_arch = "wasm32")]
mod renderer;
#[cfg(target_arch = "wasm32")]
mod state;
#[cfg(target_arch = "wasm32")]
mod web;
