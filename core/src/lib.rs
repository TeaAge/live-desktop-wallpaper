//! Platform-independent core of the windmill animation (IMO 2011, Problem 2).
//!
//! Everything that defines *what* is shown and heard lives here, so every frontend
//! (browser debug viewer, desktop app, wallpaper, ...) behaves identically:
//!
//! * [`sim`]   – exact, event-driven windmill simulation (pivot changes, flashes, sweep trail,
//!               chords and ripples, hit events with timing for sound scheduling).
//! * [`audio`] – note mapping and a tiny synthesizer that renders hit sounds to PCM samples.
//! * [`style`] – the visual styles (colors, sizes, effect switches) as plain data.
//!
//! The crate has no dependencies, performs no I/O and contains no `unsafe` code.
//! Frontends only have to draw lines/circles/wedges and play sample buffers.
//!
//! Coordinate system: screen-like, origin top-left, x to the right, **y down**, units are
//! whatever the frontend passes to [`Windmill::new`]/[`Windmill::resize`] (typically pixels).
//! Angles are radians measured with `atan2(dy, dx)` in that system, so an *increasing* angle
//! looks clockwise on screen.

#![forbid(unsafe_code)]

pub mod audio;
pub mod geom;
pub mod rng;
pub mod sim;
pub mod style;

pub use audio::{note_frequency, render_note, Instrument, NOTE_COUNT};
pub use geom::Vec2;
pub use sim::{
    AddPointError, Chord, Config, HitEvent, Point, Ripple, Rotation, Side, SideCounts, StartMode,
    Sweep, Windmill, MAX_POINTS, MIN_POINTS,
};
pub use style::{Blend, Grid, PointShape, Rgba, Style, STYLES};
