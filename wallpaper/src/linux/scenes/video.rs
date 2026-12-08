//! Video wallpapers (owned by the video package of issue #9). NOT WRITTEN YET.
//!
//! Wanted: GStreamer loaded with `dlopen`, an `appsink` that hands over DMABufs or YUV planes
//! ([`crate::linux::gl::video`]). The decoder's thread calls [`Env::waker`]`.wake()` for a new
//! frame; [`Scene::pace`] then answers `At(when it is due)`, else `Idle`, so nothing polls and
//! no frame rate is capped. `set_playing(false)` pauses the pipeline, `set_volume` its sound,
//! `frame_rate` lets the engine apply the frame rate limit. More files go into
//! `scenes/video/` as submodules of this one.
//!
//! [`Env::waker`]: crate::linux::scene::Env

use std::path::Path;

use crate::linux::scene::{Env, Scene};

/// The video at `path`, shown with the fit of `env.settings`.
pub fn create(_path: &Path, _title: &str, _env: &Env) -> Result<Box<dyn Scene>, String> {
    Err(crate::i18n::tr("Videos gibt es unter Linux noch nicht", "Videos are not available on Linux yet").to_string())
}
