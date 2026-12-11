//! `crate::scenes` on Linux: the simulation files of Windows, compiled as they are.

/// The spectrum is in the same file but needs captured sound, so it is not offered.
#[path = "../../scenes/sims.rs"]
#[allow(dead_code)]
pub mod sims;

#[path = "../../scenes/parkour.rs"]
pub mod parkour;

#[path = "../../scenes/dvd.rs"]
pub mod dvd;

/// What the simulations take from the Windows windmill.
pub mod windmill {
    pub fn random_seed() -> u64 {
        crate::linux::new_seed() & 0xFFFF_FFFF
    }
}
