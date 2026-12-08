//! Preview pictures of the library (owned by the settings package of issue #9), the counterpart
//! of the Windows `thumbs.rs`. NOT WRITTEN YET. Pictures can be read with
//! [`super::scenes::picture::decode`].

#![allow(dead_code)] // used by the settings window

use crate::library::Entry;

/// A `w` x `h` RGBA preview of `entry` (cropped to fill), or None if there is none.
pub fn thumbnail(_entry: &Entry, _w: u32, _h: u32) -> Option<Vec<u8>> {
    None
}
