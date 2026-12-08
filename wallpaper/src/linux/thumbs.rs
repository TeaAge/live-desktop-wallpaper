//! Preview pictures of the library, the counterpart of the Windows `thumbs.rs`.

use std::sync::{Arc, Mutex};

use super::wake::Waker;
use crate::library::{Entry, Kind};
use crate::settings::Settings;

pub const W: u32 = 160;
pub const H: u32 = 90;

/// Pictures by entry index (BGRA, top-down, `W` x `H`), filled by the helper thread.
pub type Shared = Arc<Mutex<Vec<Option<Vec<u8>>>>>;

/// Start making the pictures of `entries` (index `first` on); `waker` is woken for each.
pub fn spawn(entries: Vec<Entry>, first: usize, out: Shared, _settings: Settings, waker: Waker) {
    for (i, e) in entries.iter().enumerate().skip(first) {
        deliver(&out, &waker, i, placeholder(e));
    }
}

fn deliver(out: &Shared, waker: &Waker, i: usize, picture: Vec<u8>) {
    if let Ok(mut v) = out.lock() {
        if v.len() <= i {
            v.resize(i + 1, None);
        }
        v[i] = Some(picture);
    }
    waker.wake();
}

/// A calm gradient with the kind's colour when nothing better is possible.
fn placeholder(e: &Entry) -> Vec<u8> {
    let c: [f32; 3] = match e.kind {
        Kind::Shader => [0.55, 0.25, 0.75],
        Kind::Video => [0.2, 0.35, 0.6],
        Kind::Folder => [0.6, 0.45, 0.2],
        _ => [0.25, 0.5, 0.45],
    };
    (0..H)
        .flat_map(|y| (0..W).map(move |x| 0.15 + 0.5 * (x + y) as f32 / (W + H) as f32))
        .flat_map(|t| [(c[2] * t * 255.0) as u8, (c[1] * t * 255.0) as u8, (c[0] * t * 255.0) as u8, 255])
        .collect()
}
