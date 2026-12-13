//! A cat that lives on the desktop.
//!
//! This crate is everything about the cat that does not depend on an operating system: her
//! body and how it moves, what she wants and feels, how she plays, and a software renderer
//! that turns a frame of her into premultiplied pixels. The Windows program only has to
//! describe the desktop (monitors, windows, taskbar, mouse), feed in what the person does,
//! and show the pixels in a transparent window.
//!
//! No dependencies, no I/O, no unsafe code.

#![forbid(unsafe_code)]

pub mod anim;
pub mod body;
pub mod brain;
pub mod coat;
pub mod critter;
pub mod critter_art;
pub mod dragon;
pub mod gif;
pub mod guest;
mod gesture;
pub mod house;
pub mod interact;
pub mod math;
pub mod model;
pub mod mood;
pub mod nav;
pub mod pixels;
pub mod play;
pub mod png;
pub mod pointer;
pub mod raster;
pub mod rig;
pub mod rng;
pub mod sim;
pub mod sleep;
pub mod slide;
pub mod encounter;
pub mod group;
pub mod scene;
pub mod social;
pub mod sprites;
pub mod together;
pub mod toys;
pub mod tree;
pub mod typing;
pub mod ui;
pub mod unpng;
pub mod voice;
pub mod world;
