//! The built-in simulations are written once, in the Windows `scenes/` folder. Those that only
//! draw meshes and pixel pictures compile on Linux unchanged: [`gpu`], [`scene`] and [`scenes`]
//! give them what they use of the Windows renderer, under the same names (`main.rs` makes them
//! `crate::gpu`, `crate::scene` and `crate::scenes`). `scenes/simulation.rs` turns one into a
//! scene of the Linux engine.

pub mod gpu;
pub mod scene;
pub mod scenes;
