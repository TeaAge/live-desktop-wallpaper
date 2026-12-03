# Windmühle (Windmill) – wallpaper engine for Windows

A small, very frugal wallpaper engine for Windows, written in Rust. It draws behind the desktop
icons, on every monitor:

- **Simulations**: the windmill from IMO 2011 (problem 2), Game of Life, bird flock,
  reaction-diffusion, double pendulum, Lorenz attractor, Fourier epicycles, the solar system in
  real time, Mandelbrot zoom, sky by time of day, aurora, plasma, a sound spectrum that reacts
  to the sound of the PC, and the cat house with pixel cats (see
  [docs/KATZE.md](docs/KATZE.md)).
- **Shaders**: your own HLSL files and Shadertoy GLSL (`mainImage`, `iTime`, `iMouse`, sound as
  `iChannel0`).
- **Videos**: its own decoder for H.264 and HEVC directly on the graphics card (no Windows
  extension needed), everything else through Media Foundation, with sound on request.
- **Pictures and GIFs**.

On top of that, independent of the background: **a cat that lives on the desktop**. She walks
over the taskbar and window edges, sleeps on quiet windows, plays with a feather, a laser dot
and a ball, lets herself be petted and remembers how she is treated; with AI if you want it
(local through Ollama, conversations through Claude). See [docs/KATZE.md](docs/KATZE.md).

Wallpapers are found in **Wallpaper Alive**, video wallpapers in **Wallpaper Engine**, the
library of **Lively Wallpaper**, and your own folders. The only third-party library is the video
parser from [cros-codecs](https://github.com/chromeos/cros-codecs) (BSD-3-Clause).

This branch contains only the wallpaper engine (`core/`, `cat/` and `wallpaper/`). The browser
debug view, the C interface and the old machine-code version are on `main`.

**Download:** get `Windmuehle.exe` from the
[releases](https://github.com/TeaAge/windmill/releases/latest), double-click it, press
"Start".

```
core/       windmill-core       pure Rust: windmill simulation, styles, sounds (no unsafe)
cat/        windmill-cat        pure Rust: the cat (body, animation, behaviour, mood, toys,
                                voice, software renderer; no unsafe)
wallpaper/  windmill-wallpaper  the program
            app.rs        monitors, frame pacing, pause rules, sound conditions, playlist, tray menu
            gpu.rs        one D3D11 device for everything: triangles, shaders, swap chains
            scene.rs      scene interface, library value → scene
            scenes/       windmill, sims (Life, flock, pendulum, …), reaction, shader (HLSL),
                          glsl (Shadertoy, OpenGL), picture, video
            dxva.rs       own H.264 and HEVC decoder on the GPU (D3D11/DXVA)
            video.rs      videos: own decoder or Media Foundation
            mp4.rs        MP4 reader (avcC/hvcC, sample tables)
            sound.rs      mixer (WASAPI), video sound, "another program plays sound", loopback spectrum
            desktop.rs    wallpaper layer (also Windows 11 24H2), monitors, covered detection
            library.rs    finding wallpapers (Wallpaper Alive, Wallpaper Engine, Lively, folders)
            launcher.rs   settings window with thumbnails, thumbs.rs makes them
            update.rs     update check (can be switched off, SHA-256 verified)
            install.rs    setup, autostart, uninstall
            katze/        the cat as her own process (--katze): window, desktop map,
                          tray menu, sound, katze.ini, optional AI (ki.rs, chat.rs)
packaging/  winget manifests, signing guide
docs/       pictures, KATZE.md (the desktop cat), ZUKUNFT-KATZE.md (her original plan)
```

## The windmill

| | | |
|---|---|---|
| ![Klassik](docs/stile/1-klassik.jpg) **1 Klassik** | ![Aurora](docs/stile/2-aurora.jpg) **2 Aurora** | ![Tinte](docs/stile/3-tinte.jpg) **3 Tinte** |
| ![Neon](docs/stile/4-neon.jpg) **4 Neon** | ![Minimal](docs/stile/5-minimal.jpg) **5 Minimal** | ![Fadenkunst](docs/stile/6-fadenkunst.jpg) **6 Fadenkunst** *(exp.)* |
| ![Kosmos](docs/stile/7-kosmos.jpg) **7 Kosmos** *(exp.)* | ![Kaleidoskop](docs/stile/8-kaleidoskop.jpg) **8 Kaleidoskop** *(exp.)* | ![Oszilloskop](docs/stile/9-oszilloskop.jpg) **9 Oszilloskop** *(exp.)* |

### Styles

At its core, every style is a data record (`core/src/style.rs`). The user interface implements
each effect type once, and the style only chooses the parameters. That way it looks the same on
every platform. The style names are the same in both languages.

- **Klassik** (classic): golden line with a soft fan on night blue.
- **Aurora**: northern lights. The colour follows the direction of the line, the fan glows for a
  long time.
- **Tinte** (ink): ink on paper, ink rings at every hit, a red seal dot.
- **Neon**: synthwave with a grid floor out to the horizon.
- **Minimal**: black and white without effects.
- **Fadenkunst** (string art, *experimental*): at every hit the whole line stays behind as a
  thread. Envelope curves grow out of it.
- **Kosmos** (cosmos, *experimental*): starry sky. Consecutive pivots are connected into
  constellations.
- **Kaleidoskop** (kaleidoscope, *experimental*): rotated sixfold and mirrored, in all the
  colours of the rainbow.
- **Oszilloskop** (oscilloscope, *experimental*): green phosphor with a grid and scanlines.

When switching, the styles blend softly into each other.

Start lines:
- **Balanced (proof)**: the construction from the proof. Every point becomes a pivot in every
  half turn.
- **Random**: random pivot and random direction.
- **Hull edge**: a supporting line of the convex hull. Only the corners of the hull are ever
  visited. This shows why the choice of the start line matters.

## The wallpaper

### Setting up

1. Download [`Windmuehle.exe`](https://github.com/TeaAge/windmill/releases/latest).
2. Double-click it. For new, unsigned programs Windows may show "Windows protected your PC":
   click "More info" and then "Run anyway".
3. Choose a wallpaper on the left and click **Start**. Done.

Requirements: Windows 10 or 11 (64-bit) with Direct3D 11. It is tested on Windows 10 with an
NVIDIA card and two monitors. Windows 11 (also 24H2) and other graphics cards are still
untested.

"Start" copies the program to `%LOCALAPPDATA%\Programs\Windmuehle`, creates an entry in the Start
menu, starts the windmill with Windows (can be switched off) and starts it right away. A file
dragged onto the exe immediately becomes the wallpaper.

![Settings window](docs/launcher.png)

The settings window shows every wallpaper as a thumbnail on the left. Simulations are briefly
rendered for real for this; videos show the thumbnail of their source or the Windows
thumbnail. At the top you choose what should run:

- **One wallpaper**: a click on a picture takes it. Above it are the monitors: all the same,
  only monitor 1, 2, … (each one gets its own picture) or one picture spanned over all of them.
- **Playlist**: a click adds a picture or removes it again; next to it are the interval and
  random order.

You can drag files and folders into the window. On the right are four tabs:

- **Look**: fit of videos and pictures, frame rate of all animations (videos keep their own);
  if the windmill is chosen, its style, points, speed, direction, start line, trail, glow,
  automatic changes, progress.
- **Sound**: on/off, volume, the windmill's sound and when sound is allowed (see below).
- **Changing**: crossfade, schedule (e.g. the windmill from 7 o'clock, a night video from 20
  o'clock), own folders.
- **System**: battery operation, resting while the desktop is covered, with remote access and
  with certain programs, handing still images to Windows, mouse, hotkeys, language
  (German/English), theme (like Windows, light or dark), update check, autostart.

While the wallpaper is running, every change takes effect immediately, without a restart. The
menu on the tray icon has the most important settings, plus pause, next wallpaper, sound and
quit.

**Theme**: by default the settings window, its title bar, the tray menus and the cat's menu,
chat window and thought bubble follow the Windows setting for apps (light or dark) and switch
live when it changes. "Theme" in the System tab, in the tray menu and in the cat's settings menu
forces light or dark; the choice is stored as `design = system|hell|dunkel` in `wallpaper.ini`
and shared by the wallpaper and the cat. Windows' high contrast mode always wins. Dark popup
menus need Windows 10 1903 or later; older versions keep the light menus.

**Hotkeys** (can be switched off): Ctrl+Alt+P pause, Ctrl+Alt+N next wallpaper, Ctrl+Alt+M
sound on/off. If a hotkey is already taken, the log says so.

**Removing:** in the Windows settings under "Apps & features" → "Windmühle" → Uninstall, or
"Uninstall …" in the settings window.

### What it can show

| Kind | How |
|---|---|
| Windmill and other simulations | Rust, drawn as triangles with one upload per frame |
| Reaction-diffusion | Gray-Scott on the GPU (two float textures used alternately) |
| Mandelbrot, sky, aurora, plasma, your own `.hlsl` | pixel shaders on D3D11; soft shaders at half resolution |
| Shadertoy GLSL (`.glsl`, `.frag`) | OpenGL 3.3, only while such a shader is running |
| Video H.264 and HEVC (MP4) | own decoder: the GPU's hardware decoder directly through D3D11/DXVA, the picture stays on the GPU |
| Video WebM/VP9, AV1, MKV, … | Media Foundation (VP9/AV1 need the free Windows extensions) |
| GIF | every single frame once as a texture, a timer wakes only for the next frame |
| Picture | drawn once, nothing runs afterwards; Windows itself takes over on request |

Your own shaders live in `%APPDATA%\Windmill\shader` (with two examples on first start) or
anywhere, through "Other file …". HLSL shaders write `float4 mainImage(float2 fragCoord)` and
have `iTime`, `iResolution`, `iMouse`, `iDate`, `iFrame`, `iAudio[8]` (32 frequency bands) and
`iChannel0`. GLSL shaders are Shadertoy code as it is.

**Several monitors**: every monitor has its own window. If two monitors show the same video or
GIF, they share the decoder and the textures. Only the scaling runs per monitor. If a
full-screen game covers one monitor, only that one rests.

**Changing**: playlist, schedule and folder slide shows crossfade softly (adjustable).

### Sound

Off by default. When switched on, videos with a sound track play their sound, and the windmill
plays a note at every hit (pluck, bell, marimba or click, pentatonic). Sound is only heard when
all chosen conditions hold:

- no window is open (free desktop),
- the desktop is in front,
- no other program is playing sound at the moment (through the audio sessions of Windows).

During full screen, lock, pause and a covered desktop it is silent anyway. The sound fades in
and out within a quarter of a second. With the own decoder the sound is the clock and the
picture follows it. While nothing is playing, the audio device is closed.

### Frugal

Measured on a GTX 1080 Ti (i7-7700) with a 200 Hz monitor, CPU share of one core. 1.1 and 1.2
were each run directly one after the other under the same conditions. The videos were measured
in a strong power-saving mode (the absolute values are higher there than at full clock speed,
the ratios still hold); the windmill and the simulations at full clock speed. On 200 Hz,
"60 frames/s" draws every third frame, so 67 frames/s.

| Wallpaper | 1.1 | 1.2 |
|---|---|---|
| Windmill, window 1920×1080, 60 frames/s | 6.0 %, 159 MB RAM | **5.3 %, 63 MB RAM** |
| Windmill as wallpaper on two monitors (2560×1440 + 1920×1080) | – (only one monitor) | 8–11 % |
| Video 4K60 H.264, window 1920×1080 | 33 % (Media Foundation) | **11 %** (own decoder) |
| Video 4K30 H.264, window 1920×1080 | 16 % | **11 %** |
| Video 4K30 HEVC, window 1920×1080 | 17 % | **9 %** |
| Picture as wallpaper (also handed to Windows) | – | **0.0 %** |
| Game of Life (15/s) / flock (67/s) / sky (20/s) / Mandelbrot (33/s), two monitors | – | 10 % / 5 % / 4 % / 3 % |
| Covered, locked, screen off | 0 % | 0 % |
| Settings window, open without input | 0 % | 0 % |

What makes this possible:
- **One graphics device**: everything draws with D3D11. OpenGL is only loaded for GLSL shaders.
- **One upload per frame**: all triangles of a frame go to the GPU in one piece.
- **Waitable swap chain**: the program only renders once the last frame has been shown, and
  waits in the kernel while doing so, not in a loop.
- **Pacing**: simulations wait for every n-th vertical blank
  (`D3DKMTWaitForVerticalBlankEvent`). Videos with the own decoder wake up exactly when the next
  frame is due, instead of at every vertical blank of a 200 Hz monitor.
- **Resting**:
  - when a window covers the monitor, also when several windows together cover it completely,
  - on the lock screen and with the screen switched off,
  - in remote desktop sessions (can be switched off),
  - when a chosen program is running (e.g. `game.exe`),
  - on battery, at half the frame rate or paused completely.
- **Still images to Windows**: on request Windows itself shows the picture. When switching or
  quitting, the previous Windows wallpaper comes back.

### Robust

- **Windows 11 24H2**: there, icons and the wallpaper layer both live in `Progman`. The engine
  detects this and puts its window in between. This is untested, because no Windows 11 runs
  here.
- **Driver reset**: if the D3D11 device is lost (driver update, standby), the engine rebuilds
  the device and swap chains. The windmill keeps its state.
- **Explorer restart, monitors change**: the windows are attached again.

### Updates

In the System tab you can switch on that the engine looks once a day on GitHub for a new
version. Only `api.github.com` is asked, with a generic user agent. If there is one, the tray
icon shows a notice. "Install update" downloads the exe, compares its SHA-256 with the release
notes and replaces the installed version. The settings stay.

### Building it yourself

```powershell
powershell -ExecutionPolicy Bypass -File build_wallpaper.ps1 -Start
```

This builds `dist\windmill-wallpaper.exe` (and the same file as `dist\Windmuehle.exe` for
releases) and starts it as the wallpaper. Without the Visual C++ build tools the script installs
the GNU variant of Rust on first use, which brings its own linker (without admin rights). The
settings are in `%APPDATA%\Windmill\wallpaper.ini`, a log in `wallpaper.log`.

GitHub Actions builds and tests every push (`.github/workflows/ci.yml`). A tag `v*` builds the
release exe, signs it through SignPath if wanted (`packaging/SIGNING.md`) and creates a draft
release with a checksum. Manifests for winget are in `packaging/winget`.

| Option | Effect |
|---|---|
| *(none)* | open the settings window |
| `FILE` | set this file (or this folder) as the wallpaper and show it |
| `--hintergrund` | start as the wallpaper (this is how autostart starts it) |
| `--deinstallieren` | remove the wallpaper (after asking) |
| `--szene X` | show X: `windmuehle`, `leben`, `schwarm`, `reaktion`, `pendel`, `lorenz`, `fourier`, `sonnensystem`, `mandelbrot`, `himmel`, `polarlicht`, `plasma`, `spektrum` or a file |
| `--fenster` | in a normal window instead of as the wallpaper (keys `1`–`9`, `←` `→`, space, `N`, `R`, `Esc`, right click = menu) |
| `--beenden` | quit the running wallpaper |
| `--stil N` | start with style N |
| `--screenshot FILE --frames N --vorlauf S` | simulate S seconds ahead, save as BMP after N frames and quit |
| `--stunden H` | start the windmill as if it had already been running for H hours |
| `--diagnose` | write monitors, wallpaper layer, graphics and covering windows to the log |

For measurements and tests: `WINDMILL_STATS=1` writes frame rate and timings to the log every
10 s, `WINDMILL_INI=file` uses a different settings file, `WINDMILL_IMMER_ZEICHNEN=1` also
draws behind windows, `WINDMILL_MEDIA_ENGINE=1` plays videos through Media Foundation instead of
the own decoder.

### Progress of the windmill

The points show how long the windmill has been running. Everything depends only on the hits of
the line (`wallpaper/src/progress.rs`):

It works like an odometer with three wheels:

1. **Growing**: at the beginning all points are pale and small (30 % of the normal size). Every
   hit makes the point that was hit a little bigger, until it is 125 % of the normal size. A
   step is sized so that the points that are hit most rarely (about one hit per half turn) are
   full after about 40 minutes, at any speed.
2. **Purple rounds**: after that, every point that is hit becomes a little darker purple with
   every hit. After 20 hits it is completely dark purple. When **all** are completely dark
   purple, a random point gets a **green blessing**, and all points become pale again.
3. **Green core**: green is not a tint. A blessed point has a green core in the middle that gets
   bigger with every green blessing (20 blessings = largest core, 75 % of the radius). Around
   it, the ball looks like all the others and turns purple again in every round. The core stays.
4. **Red**: when **all** points have the largest core, the cores disappear, everything becomes
   pale, and a random point gets a **red blessing**. Red stays forever: from then on the purple
   of this point is redder. After 3 red blessings it is completely red. When all are completely
   red, the progress is finished.

The randomness is a fixed sequence of numbers and always chooses among the points that can still
accept a blessing. That way everything depends only on the hits.

**Point S** is a normal point of the windmill, always the same size and colour as the others.
But it is drawn as a very thin outline whose inside fills clockwise from 12 o'clock. The filled
share is the average size progress of all points: at 25 % a quarter circle is filled.

At 10 °/s and 24 points (measured): fully grown after about 40 min. One purple round takes about
6 min. All 480 green blessings are handed out after about 49 h, then the first red blessing
comes. Until all 72 red blessings are handed out, about 150 days of running time go by.

![Progress after 45 min, 4 h, 30 h and 52 h](docs/fortschritt-lang.png)
![Green cores after 30 h (enlarged)](docs/gruener-kern.png)
![Point S after 6, 12, 20 and 30 minutes (enlarged)](docs/punkt-s.png)

**No difference from pauses in drawing**: the simulation follows the real clock. As long as
nothing is drawn (full screen, maximised window, lock screen), it keeps calculating in the
background, hit by hit. When the desktop is back, everything stands exactly where it would
stand without the interruption. A test compares 3 hours at 66.7 frames per second with 3 hours
with 10-minute gaps: hits, blessings and randomness are identical. Catching up 52 hours takes
about a second. Only "Pause" in the menu really stops the time.

In the menu under "Progress": show on/off, count from the start of the windmill or from the
Windows start (then the whole uptime is caught up at start), start over. `--stunden H` starts as
if it had already been running for H hours.
Note: with Windows fast startup, "from Windows start" counts from the last real restart, not
from the last shutdown.

## Tests

The unit tests of the core check the invariants from the proof:
- The number of points on each side stays constant.
- In "Balanced" mode every point is visited.
- In "Hull edge" mode one side stays empty.
- Resizing preserves the sides.
- Very high speeds do not cause a hang.
- Chords and rings are created at every hit and disappear after their lifetime.
- All styles produce valid JSON and have unique names.

The tests of the cat (`cat/`) also run on Linux and check, among other things: platforms from
windows and the taskbar, covered edges, paths over windows and monitors, that she falls when a
window closes and moves along when it moves, that paws do not slide, levels of being offended
and making up, the treat limit, a whole simulated day, and playing, petting and the ball. On
Windows the settings file, JSON and the address check of the local AI are added.

```powershell
cargo +stable-x86_64-pc-windows-gnu test --workspace --release
```
