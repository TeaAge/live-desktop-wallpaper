# Windmill (Windmühle)

Animation of the windmill process from IMO 2011, Problem 2. When the line hits a point, a sound
plays. All of the logic lives in a platform-independent Rust core. The browser page is only for
debugging. The same core is meant to drive other front ends later, such as a desktop program or
a wallpaper.

| | | |
|---|---|---|
| ![Klassik](docs/styles/1-klassik.jpg) **1 Klassik (Classic)** | ![Aurora](docs/styles/2-aurora.jpg) **2 Aurora** | ![Tinte](docs/styles/3-tinte.jpg) **3 Tinte (Ink)** |
| ![Neon](docs/styles/4-neon.jpg) **4 Neon** | ![Minimal](docs/styles/5-minimal.jpg) **5 Minimal** | ![Fadenkunst](docs/styles/6-fadenkunst.jpg) **6 Fadenkunst (String art)** *(exp.)* |
| ![Kosmos](docs/styles/7-kosmos.jpg) **7 Kosmos (Cosmos)** *(exp.)* | ![Kaleidoskop](docs/styles/8-kaleidoskop.jpg) **8 Kaleidoskop (Kaleidoscope)** *(exp.)* | ![Oszilloskop](docs/styles/9-oszilloskop.jpg) **9 Oszilloskop (Oscilloscope)** *(exp.)* |
| ![Aquarell](docs/styles/10-aquarell.jpg) **10 Aquarell (Watercolour)** | | |

> The earlier version, written by hand in x86-64 machine code, now lives in
> [`maschinencode/`](maschinencode/). The old state of the repo is also marked with the tag
> `maschinencode-v1`.

```
core/   windmill-core  pure Rust: no dependencies, no unsafe, no I/O
        sim.rs    exact, event-driven simulation, start modes, trail, hit events
        audio.rs  pentatonic note mapping and additive synthesizer (pluck/bell/marimba/click)
        style.rs  the 10 styles as data (colors, sizes, effects)
ffi/    windmill-ffi   C ABI (cdylib) for the wasm view and for native hosts without Rust
        windmill.h     C header
web/    debug view (Canvas 2D + WebAudio), draws only what the core provides
tools/  run-wasi-tests.mjs  runs the core tests under Node (no native linker needed)
maschinencode/  the old version in pure x86-64 machine code (Linux terminal)
```

## Starting the debug view

Open `web/index.html` by double-clicking it. The wasm is embedded as base64 in
`web/windmill_wasm.js`. That is why `file://` works and no server is needed.

After changing the Rust code, rebuild:

```powershell
powershell -ExecutionPolicy Bypass -File build_web.ps1
```

Keys: `1`–`9`, `0` (style 10) or `←` `→` style · `Space` pause · `N` jump to the next pivot change ·
`R` new seed · `H` toggle settings · `M` mute · `Shift`+click adds a point.

In the settings menu:

| Control | Range | Step |
|---|---|---|
| Points | 2–80 | 1 |
| Speed | 1–90 °/s | 0.5 |
| Volume | 0–100 % | 1 |
| Max. notes | 1–20 per s | 1 |
| Trail | 0–3 s | 0.05 |
| Glow | 0–150 % | 5 % |

There are also style, rotation direction, start line, seed, instrument and debug overlays:
color points by side, pivot counter and statistics (with draw time per frame).

### Styles

Each style is a data record in the core (`core/src/style.rs`). The front end implements each
effect type once, and the style only chooses the parameters. That way a style looks the same on
every platform.

- **Klassik (Classic)**: golden line with a soft fan on night blue.
- **Aurora**: northern lights. The color follows the direction of the line, and the fan glows
  for a long time afterwards.
- **Tinte (Ink)**: ink on paper, ink rings at every hit, a red seal dot.
- **Neon**: synthwave with a grid floor out to the horizon.
- **Minimal**: black and white without effects.
- **Fadenkunst (String art)** *(experimental)*: At every hit the whole line stays behind as a
  thread. Envelope curves grow out of these.
- **Kosmos (Cosmos)** *(experimental)*: starry sky. Consecutive pivots are connected into
  constellations.
- **Kaleidoskop (Kaleidoscope)** *(experimental)*: rotated six times and mirrored, in all the
  colors of the rainbow.
- **Oszilloskop (Oscilloscope)** *(experimental)*: green phosphor with a grid and scanlines.
- **Aquarell (Watercolour)**: watercolour on rough paper. Overlapping fan washes glaze like real
  layers; the hue follows the line's angle (sienna, ochre, meadow green, cerulean). Each hit
  leaves an uneven drop of pigment that spreads, dries pale in the middle and fades.

When switching, the styles fade smoothly into one another.

### Performance

`windmillBench()` in the browser console measures the draw time per frame for each style,
including the GPU work. Measured at 1024×768:

| | Klassik | Aurora | Tinte | Neon | Minimal | Fadenkunst | Kosmos | Kaleidoskop | Oszilloskop |
|---|---|---|---|---|---|---|---|---|---|
| Default (24 points, 30 °/s) | 0.32 ms | 0.62 ms | 0.43 ms | 0.47 ms | 0.38 ms | 0.32 ms | 0.62 ms | 5.2 ms | 0.42 ms |
| Maximum (80 points, 60 °/s) | 0.62 ms | 1.07 ms | 1.07 ms | 0.69 ms | 0.48 ms | 0.39 ms | 0.93 ms | 12.8 ms | 0.68 ms |

To keep it this fast:
- Each frame, the geometry is batched into a few paths by color and brightness.
- Background, grid, vignette, scanlines and the glow are pre-rendered.
- Kaleidoskop draws everything twelve times and therefore renders at 1× pixel density.

Start lines:
- **Balanced (proof)**: the construction from the proof. Every point becomes the pivot in every
  half turn, and the L/R count in the statistics never changes.
- **Random**: random pivot and random direction.
- **Hull edge**: a supporting line of the convex hull. Only the corners of the hull are ever
  visited. This shows why the choice of start line matters.

## Tests

The core's unit tests check the invariants from the proof:
- The number of points on each side stays constant.
- In "Balanced" mode every point is visited.
- In "Hull edge" mode one side stays empty.
- Resizing preserves the sides.
- Very high speeds do not cause a hang.
- Chords and rings are created at every hit and disappear after their lifetime.
- All styles produce valid JSON and have unique names.

```powershell
cargo test -p windmill-core                     # needs a native linker (MSVC Build Tools)
```

Without the MSVC Build Tools, the tests can be run as WASI wasm under Node:

```powershell
rustup target add wasm32-wasip1
cargo test -p windmill-core --release --target wasm32-wasip1 --no-run
node tools/run-wasi-tests.mjs <path from the output of the previous command>
```

## Porting to other platforms

A front end has four jobs:

1. Call `step(dt)` every frame (`dt = 0` while paused).
2. Draw trail wedges, chords, rings, the line, points with their flash, and the pivot.
   Colors, sizes and effects come from the chosen `Style` (`STYLES`). A front end implements
   each effect type once. `web/app.js` is the reference implementation.
3. For every audible `HitEvent`, play the sound `render_note(instrument, note, sample_rate)`.
   Cache the samples per (instrument, note), schedule them at `event.time` within the frame,
   and place them in the stereo image with `event.pan`.
4. Call `resize` when the window or wallpaper size changes.

- **Rust hosts** (e.g. winit + wgpu/softbuffer or macroquad for a standalone program, a native
  wallpaper): depend on `windmill-core` directly.
- **Hosts without Rust** (C, C++, C#, ...): build `windmill-ffi` as a native library and use
  `ffi/windmill.h`. On Windows this needs the MSVC Build Tools.
- **Web-based wallpaper programs**: can take the `web/` folder unchanged.

Coordinates are screen-style (y points down), in the unit the host passes in (usually pixels).
