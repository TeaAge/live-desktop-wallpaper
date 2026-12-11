# Windmühle – Wallpaper Engine for Windows

*Deutsche Kurzfassung: [siehe unten](#deutsch).*

A small, efficient wallpaper engine for Windows, written in Rust. The program is called
Windmühle (Windmill). It renders behind the desktop icons on every monitor. The interface is
in German or English. Where this document quotes a German label, the English one follows in
parentheses.

- **Simulations**: the windmill from IMO 2011 (Problem 2), Game of Life, flocking, reaction
  and diffusion, double pendulum, Lorenz attractor, Fourier epicycle, real-time solar system,
  Mandelbrot zoom, time-of-day sky, aurora, plasma, an audio spectrum that responds to PC
  audio, and the cat house with pixel cats (see [docs/KATZE.md](docs/KATZE.md)).
- **Parkour runner**: a small figure sprints endlessly over procedurally generated rooftops,
  jumping gaps, vaulting crates, sliding under ducts, running up and kicking off walls and
  somersaulting on the long drops, with speed, theme (dusk, night, sunrise) and seed settings on
  the Look page.

  ![Parkour runner](docs/parkour.png)
- **Bouncing logo (DVD screen saver)**: the idle screen of old DVD players, redrawn as crisp
  vector graphics at any resolution: an original WINDMILL logo drifts over a black screen,
  bounces off the edges, changes colour at every bounce and now and then hits a corner exactly,
  which is celebrated and counted in the lower right (about every few minutes).
- **Shaders**: custom HLSL files and Shadertoy GLSL (`mainImage`, `iTime`, `iMouse`, audio
  as `iChannel0`).
- **Videos**: custom H.264 and HEVC decoders directly on the graphics card (without Windows
  extensions); everything else uses Media Foundation, with optional audio.
- **Images and GIFs**.

Separately from the wallpaper, there is **a cat that lives on the desktop**. She walks along
the taskbar and window edges, sleeps on windows that stay still, plays with a feather, laser
pointer and ball, lets you pet her, and remembers how you treat her. AI is optional (local
through Ollama, conversations through Claude). See [docs/KATZE.md](docs/KATZE.md).
Now and then she slides down the screen from the top edge, scratching softly (this can be
switched off). By default this never happens over fullscreen apps or games. An optional
setting allows it over borderless fullscreen windows and video players, but never over
exclusive fullscreen. It never touches a game's process: it is a plain click-through window,
with no hooks or injection.

Wallpapers are discovered from **Wallpaper Alive**, video wallpapers from **Wallpaper
Engine**, the **Lively Wallpaper** library, and custom folders. The only external library is
the video parser from [cros-codecs](https://github.com/chromeos/cros-codecs) (BSD-3-Clause).

This branch contains the wallpaper engine and the desktop cat. The browser debug view,
C interface, and older machine-code version are on `main`.

**Download:** get `Windmuehle.exe` from the
[releases](https://github.com/TeaAge/live-desktop-wallpaper/releases/latest), double-click it, then click
„Starten“ (Start).

**Layout of the repository:**

```
core/       windmill-core       pure Rust: windmill simulation, styles, sounds (no unsafe)
cat/        windmill-cat        pure Rust: the cat (body, animation, behavior, mood, toys,
                                voice, software renderer; no unsafe)
wallpaper/  windmill-wallpaper  the application
            app.rs        monitors, frame timing, pause rules, audio conditions, playlist, tray menu
            gpu.rs        one D3D11 device for everything: triangles, shaders, swap chains
            scene.rs      scene interface, library value → scene
            scenes/       windmill, sims (life, flocking, pendulum, …), reaction, shader (HLSL),
                          glsl (Shadertoy, OpenGL), picture, video
            dxva.rs       custom H.264 and HEVC decoder on the GPU (D3D11/DXVA)
            video.rs      videos: custom decoder or Media Foundation
            mp4.rs        MP4 reader (avcC/hvcC, sample tables)
            sound.rs      mixer (WASAPI), video audio, “another program is playing audio”, loopback spectrum
            desktop.rs    wallpaper layer (including Windows 11 24H2), monitors, occlusion detection
            library.rs    discover wallpapers (Wallpaper Alive, Wallpaper Engine, Lively, folders)
            launcher.rs   settings window with previews; thumbs.rs generates them
            settings.rs   wallpaper.ini
            i18n.rs       German or English texts
            update.rs     update check (optional, SHA-256 verified)
            install.rs    setup, startup, uninstall
            katze/        the cat as a separate process (--katze): windows, desktop map,
                          tray menu, audio, katze.ini, optional AI (ki.rs, chat.rs)
            house_*.rs    link between the cat process and the cat house wallpaper
packaging/  winget manifests, signing guide, release notes
docs/       images, KATZE.md (the desktop cat), ZUKUNFT-KATZE.md (its original plan)
```

## The windmill

| | | |
|---|---|---|
| ![Klassik](docs/stile/1-klassik.jpg) **1 Klassik** (Classic) | ![Aurora](docs/stile/2-aurora.jpg) **2 Aurora** | ![Tinte](docs/stile/3-tinte.jpg) **3 Tinte** (Ink) |
| ![Neon](docs/stile/4-neon.jpg) **4 Neon** | ![Minimal](docs/stile/5-minimal.jpg) **5 Minimal** | ![Fadenkunst](docs/stile/6-fadenkunst.jpg) **6 Fadenkunst** (String art) *(experimental)* |
| ![Kosmos](docs/stile/7-kosmos.jpg) **7 Kosmos** (Cosmos) *(experimental)* | ![Kaleidoskop](docs/stile/8-kaleidoskop.jpg) **8 Kaleidoskop** (Kaleidoscope) *(experimental)* | ![Oszilloskop](docs/stile/9-oszilloskop.jpg) **9 Oszilloskop** (Oscilloscope) *(experimental)* |

The style names are German in both interface languages.

### Styles

Each style is essentially a data record (`core/src/style.rs`). The renderer implements each
effect type once; each style only selects its parameters. This keeps it looking the same on
every platform.

- **Klassik** (Classic): a gold line with a soft fan on a midnight-blue background.
- **Aurora**: aurora borealis. Color follows the line's direction, and the fan glows for a long time.
- **Tinte** (Ink): ink on paper, ink rings on every hit, and a red seal point.
- **Neon**: synthwave with a grid floor stretching to the horizon.
- **Minimal**: black and white, without effects.
- **Fadenkunst** (String art) *(experimental)*: the entire line remains as a thread after every hit,
  forming envelopes over time.
- **Kosmos** (Cosmos) *(experimental)*: a starfield. Successive pivot points are connected into
  constellations.
- **Kaleidoskop** (Kaleidoscope) *(experimental)*: rotated and reflected sixfold in every rainbow color.
- **Oszilloskop** (Oscilloscope) *(experimental)*: green phosphor with a grid and scanlines.

Styles crossfade smoothly when switching.

Starting lines:
- **Balanced (proof)**, German „Ausgewogen (Beweis)“: the construction from the proof. Every point becomes the pivot in
  every half-rotation.
- **Random** („Zufällig“): a random pivot and direction.
- **Hull edge** („Hüllenkante“): a support line of the convex hull. Only hull vertices are visited, showing
  why the choice of starting line matters.

## The wallpaper

### Setup

1. Download [`Windmuehle.exe`](https://github.com/TeaAge/live-desktop-wallpaper/releases/latest).
2. Double-click it. For new, unsigned programs, Windows may show “Windows protected your PC”:
   click “More info” and then “Run anyway”.
3. Choose a wallpaper on the left and click **„Starten“** (Start). Done.

Requirements: Windows 10 or 11 (64-bit) with Direct3D 11. It has been tested on Windows 10
with an NVIDIA card and two monitors. Windows 11 (including 24H2) and other graphics cards
have not yet been tested.

Clicking „Starten“ (Start) copies the program to `%LOCALAPPDATA%\Programs\Windmuehle`, adds a Start
menu entry, configures Windmühle to start with Windows (optional), and launches it immediately.
Dropping a file onto the executable immediately sets it as the wallpaper.

The program speaks the language Windows is set to: German on a German system, else English. It
does not ask. The language can be changed in the settings window, which also updates the Start
menu entry and the “Apps & Features” entry.

![Settings window](docs/launcher.png)

The settings window shows a thumbnail of each wallpaper on the left, with search, type
filters, and favorites. Choose **„Live-Vorschau …“** (Live preview) to open the selected scene at a larger size
without sound. Simulations are rendered by the engine; video thumbnails use the source
preview or the Windows thumbnail. Choose what to run at the top:

- **„Ein Hintergrund“** (One wallpaper): Click an image to select it. Choose the same
  wallpaper on all monitors, individual wallpapers, or one wallpaper spanning them all. In
  individual mode, **„Anordnung …“** (Layout) shows the position of each monitor and lets you
  pick it directly. The first entries of the gallery include **„Kein Hintergrund“** (No
  wallpaper): the program draws nothing and your own system wallpaper stays visible, while the
  tray icon, the settings window and the desktop cat keep working (see below).
- **„Playlist (wechselt ab)“** (Playlist, takes turns): Click an image to add or remove it,
  and use **„Hoch“** and **„Runter“** (Move up, Move down) to change its position. Set the
  interval and random order above the list.

**Adding and removing images:** **„Andere Datei …“** (Other file …) and dropping a file on the
window put a single video, image, GIF or shader into the gallery (group „Einzelne Dateien“,
Single files). It stays there the next time the window opens (settings key `eigene_dateien`). To
take it off again, right-click it and choose **„Aus der Liste entfernen“** (Remove from list), or
select it and press **Delete**. The file on disk is never deleted. The entry also leaves the
playlist, favourites and categories, and if it was the wallpaper the windmill takes its place.
**„Ordner hinzufügen …“** (Add folder …, next to „Andere Datei …“) or dropping a folder on the
window adds a whole folder: its media appear in the gallery with a slide show of the folder.
The right-click menu of such a picture offers **„Ordner aus der Liste entfernen“** (Remove folder
from list); the list of folders is also on the page „Wechsel“ (Changing). Nothing is deleted
either way.

A navigation on the left leads to six pages:
„Hintergrund“ (Wallpaper, the gallery above) and the five below. **„Abschnitt zurücksetzen …“**
(Reset section) restores the defaults for the active page:

- **„Darstellung“** (Look): video and image adjustments, frame rate for all animations (videos keep
  their own); for the windmill, style, points, speed, direction, starting line, trail,
  brightness, automatic transitions, and progress.
- **„Ton“** (Sound): on/off, volume, windmill sound, and when audio is allowed (see below).
- **„Wechsel“** (Changing): crossfade, schedule (e.g. windmill from 7 a.m., night video from 8 p.m.), custom folders (add and remove).
- **„Katze“** (Cat): the cat on the desktop on or off, coat, size, sensitivity, personality and
  her sounds. Changes are written to her own file and apply at once. Until the program is
  installed, the choice „Katze auf dem Desktop“ is also offered at the bottom of the navigation.
- **System**: battery mode, pause when the desktop is obscured, remote access and selected
  programs, hand still images to Windows, mouse, keyboard shortcuts, language (German/English),
  appearance, update checks and startup. **„Design“** (Appearance) follows
  Windows by default, with light and dark overrides. Windows high contrast takes precedence.

While a wallpaper is running, every change takes effect immediately without a restart. The
taskbar icon menu contains the main settings, plus pause, next wallpaper, sound, and quit.

**No wallpaper** („Kein Hintergrund“, setting value `keiner`) is an entry like any other, in the
gallery, in the tray menu and in the settings file (`hintergrund = keiner`). It can be chosen for
all monitors or for one monitor only. The program then opens no window on that monitor, so
Windows' (or the desktop's) own wallpaper shows, also the one a still image of ours had replaced.
Nothing is drawn and the program rests (about 0 % CPU); it stays running, so the tray icon, the
settings window and the cat work as always: the cat is switched on and off in the same places
(Cat page, tray menu, `--katze`). In a playlist it is one turn like the others (the own
wallpaper shows for that long); in the schedule it means „from this time on nothing“. Choosing a
wallpaper again brings the window back. There is no live preview for it. A plain
`--hintergrund` start with `hintergrund = keiner` and the cat on gives a program that only
hosts the cat.

**Keyboard shortcuts** (can be disabled): Ctrl+Alt+P pause, Ctrl+Alt+N next wallpaper,
Ctrl+Alt+M sound on/off. In the German interface these read Strg+Alt+… If a shortcut is
already in use, it is noted in the log.

**Uninstall:** In Windows Settings, go to “Apps & Features” → “Windmühle” → “Uninstall”, or
choose **„Deinstallieren …“** (Uninstall …) in the settings window. The command line switch
`--deinstallieren` does the same.

### What it can display

| Type | Rendering path |
|---|---|
| Windmill and other simulations | Rust, rendered as triangles with one upload per frame |
| Reaction and diffusion | Gray-Scott on the GPU (two alternating float textures) |
| Mandelbrot, sky, aurora, plasma, custom `.hlsl` | D3D11 pixel shaders; soft shaders at half resolution |
| Shadertoy GLSL (`.glsl`, `.frag`) | OpenGL 3.3, loaded only while such a shader is running |
| H.264 and HEVC video (MP4) | custom decoder: GPU hardware decoder directly through D3D11/DXVA; frames stay on the GPU |
| WebM/VP9, AV1, MKV video, … | Media Foundation (VP9/AV1 require the free Windows extensions) |
| GIF | each frame uploaded once as a texture; a timer wakes only for the next frame |
| Image | drawn once, then idle; Windows can take over if desired |

Custom shaders go in `%APPDATA%\Windmill\shader` (two examples are added on first launch),
or can be selected from anywhere with **„Andere Datei …“** (Other file …). HLSL shaders implement
`float4 mainImage(float2 fragCoord)` and have `iTime`, `iResolution`, `iMouse`, `iDate`,
`iFrame`, `iAudio[8]` (32 frequency bands), and `iChannel0`. GLSL shaders use Shadertoy code
as-is.

**Multiple monitors**: Each monitor has its own window. If two monitors display the same video
or GIF, they share the decoder and textures. Only scaling is per-monitor. If a fullscreen game
covers one monitor, only that monitor pauses.

**Transitions**: Playlists, schedules, and folder slideshows crossfade smoothly (configurable).

### Sound

Sound is off by default. When enabled, videos play their soundtrack, and the windmill plays a
note on every hit (plucked string, bell, marimba, or click, pentatonic). Audio is audible only
when every selected condition is met:

- no window is open (unobstructed desktop),
- the desktop is in the foreground,
- no other program is currently playing audio (checked through Windows audio sessions).

Audio is muted during fullscreen, lock, pause, and when the desktop is obscured. Sound fades
in and out over a quarter of a second. With the custom decoder, audio is the clock and the
image follows it. The audio device stays closed when nothing is playing.

### Efficient

Measured on a GTX 1080 Ti (i7-7700) with a 200 Hz monitor; CPU usage is a share of one core.
Versions 1.1 and 1.2 ran back to back under identical conditions. Videos were measured in a
high power-saving mode (absolute values are higher than at full clock, but relative values
still apply); the windmill and simulations ran at full clock. At 200 Hz, “60 frames/s” renders
every third frame, or 67 frames/s.

| Wallpaper | 1.1 | 1.2 |
|---|---|---|
| Windmühle, 1920×1080 window, 60 frames/s | 6.0%, 159 MB RAM | **5.3%, 63 MB RAM** |
| Windmühle wallpaper on two monitors (2560×1440 + 1920×1080) | – (single monitor only) | 8–11% |
| Video 4K60 H.264, 1920×1080 window | 33 % (Media Foundation) | **11 %** (custom decoder) |
| Video 4K30 H.264, 1920×1080 window | 16 % | **11 %** |
| Video 4K30 HEVC, 1920×1080 window | 17 % | **9 %** |
| Image wallpaper (also handed off to Windows) | – | **0.0%** |
| Game of Life (15/s) / flocking (67/s) / sky (20/s) / Mandelbrot (33/s), two monitors | – | 10 % / 5 % / 4 % / 3 % |
| Covered, locked, or display off | 0 % | 0 % |
| Settings window, open and idle | 0 % | 0 % |

What makes it efficient:
- **One graphics device**: Everything renders with D3D11. OpenGL is loaded only for GLSL shaders.
- **One upload per frame**: All triangles for a frame are sent to the GPU in one batch.
- **Waitable swap chain**: The program renders only after the previous frame is displayed,
  waiting in the kernel rather than in a loop.
- **Timing**: Simulations wait for every nth refresh (`D3DKMTWaitForVerticalBlankEvent`).
  Videos using the custom decoder wake exactly when the next frame is due instead of on every
  refresh of a 200 Hz monitor.
- **Pausing**:
  - when a window covers the monitor, including when several windows cover it together,
  - on the lock screen and when the display is off,
  - during Remote Desktop (optional),
  - while a selected program is running (e.g. `game.exe`),
  - on battery, at half frame rate or fully paused.
- **Handing still images to Windows**: Windows can display the image itself. The previous
  Windows wallpaper is restored when switching or quitting.

### Reliability

- **Windows 11 24H2**: Icons and the wallpaper layer are both in `Progman`. The engine detects
  this and inserts its window between them. This is untested because Windows 11 is unavailable here.
- **Driver reset**: If the D3D11 device is lost (driver update, standby), the engine rebuilds
  the device and swap chains. The windmill retains its state.
- **Explorer restart or monitor changes**: Windows are reattached.

### Updates

The check for a new version is on by default. It asks GitHub for the latest release when the
program starts (at most once every ten minutes), again every 12 hours while the wallpaper keeps
running, and when the settings window opens. It only requests `api.github.com` with a generic
user agent and sends no identifiers. On a metered connection (a mobile hotspot or data plan, as
Windows reports it) the automatic check waits for a free connection. You can switch it off in
the System page; then nothing is contacted unless you ask.

A new version that the running, installed wallpaper finds is installed by itself, with a short
tray notice; while a game with exclusive fullscreen or a presentation is in front it waits.
Each version is tried only once. With „Neue Versionen von selbst installieren“ (Install new
versions by itself) switched off on the System page, the tray icon says so once and its menu
offers „Update installieren“ (Install update). The System page has „Jetzt nach Updates sehen“
(Look for updates now) with a status line; once a version is found, the same button installs it. Installing downloads the
executable in the background, checks its SHA-256 against the release notes, stops the wallpaper
and the cat, replaces the installed version and starts the wallpaper again. Settings are
preserved, and nothing is installed when the checksum does not match.

Preview versions: the System page option „Auch Vorschauversionen anbieten“ (Also offer preview
versions, off by default) also offers prereleases such as `1.2.1-preview.2`. Without it, only
the latest stable release counts. Existing installs with the check switched off get one quiet
tray notice pointing to the setting.

### Build it yourself

```powershell
powershell -ExecutionPolicy Bypass -File build_wallpaper.ps1 -Start
```

This builds `dist\windmill-wallpaper.exe` (and the same file as `dist\Windmuehle.exe` for
releases) and launches it as the wallpaper. Without Visual C++ Build Tools, the script
installs the GNU version of Rust on first run; it includes its own linker and needs no
administrator rights. Settings are in `%APPDATA%\Windmill\wallpaper.ini`; the log is
`wallpaper.log`. The keys are German (for example `ordner` for custom folders, `updates` for
the update check, `zugeklappt` for collapsed groups in the picture list, `kategorie` for
custom categories); the file has a comment above each one.

GitHub Actions builds and tests every push (`.github/workflows/ci.yml`). A `v*` tag builds the
release executable, optionally signs it through SignPath (`packaging/SIGNING.md`), and creates
a draft release with a checksum. The winget manifests are in `packaging/winget`.

| Option | Effect |
|---|---|
| *(none)* | Open settings window |
| `DATEI` | Set and display this file (or folder) as the wallpaper |
| `--hintergrund` | Start as wallpaper (used by startup). Also `--background` |
| `--deinstallieren` | Uninstall Windmühle (after confirmation). Also `--uninstall` |
| `--aktualisieren` | Finish an update (started by the updater). Also `--update` |
| `--szene X` | Display X: `windmuehle`, `leben`, `schwarm`, `reaktion`, `pendel`, `lorenz`, `fourier`, `sonnensystem`, `mandelbrot`, `himmel`, `polarlicht`, `plasma`, `spektrum`, `katzenhaus`, `parkour`, `dvd`, or a file. Also `--scene` |
| `--fenster` | Open in a regular window instead of as wallpaper (keys `1`–`9`, `←` `→`, Space, `N`, `R`, `Esc`, right-click = menu). Also `--window` |
| `--beenden` | Quit the running wallpaper. Also `--quit` |
| `--katze` | Start the desktop cat (with `--beenden`: dismiss her), see [docs/KATZE.md](docs/KATZE.md) |
| `--stil N` | Start with style N. Also `--style` |
| `--screenshot DATEI --frames N --vorlauf S` | Simulate ahead S seconds, save as BMP after N frames, and quit |
| `--stunden H` | Start the windmill as if it had already run for H hours |
| `--diagnose` | Write monitors, wallpaper layer, graphics, and covering windows to the log |

For measurements and testing: `WINDMILL_STATS=1` writes frame rate and timings to the log
every 10 seconds, `WINDMILL_INI=datei` selects another settings file,
`WINDMILL_IMMER_ZEICHNEN=1` also renders behind windows, and `WINDMILL_MEDIA_ENGINE=1` plays
videos through Media Foundation instead of the custom decoder.

### Windmill progress

The dots show how long the windmill has been running. Everything depends only on line hits
(`wallpaper/src/progress.rs`):

It works like an odometer with three wheels:

1. **Growth**: At first, every dot is small and pale (30% of its normal size). Each hit makes
   the hit dot a little larger until it reaches 125% of normal size. The increment is sized so
   that the least frequently hit dots (about one hit per half-rotation) fill in roughly 40
   minutes at any speed.
2. **Purple rounds**: After that, every hit makes the hit dot a little darker purple. After
   20 hits it is fully dark purple. When **all** dots are fully dark purple, a random dot gets
   a **green blessing**, and all dots turn pale again.
3. **Green core**: Green is not a tint. A blessed dot has a green core that grows with each
   green blessing (20 blessings = the largest core, 75% of the radius). The ball around it
   looks like the others and turns purple again in each round. The core remains.
4. **Red**: Once **all** dots have the largest core, the cores disappear, all dots turn pale,
   and a random dot gets a **red blessing**. Red is permanent: that dot's purple becomes redder.
   After 3 red blessings it is fully red. Progress is complete when all dots are fully red.

Randomness uses a fixed sequence and always chooses among dots that can still receive a
blessing. This keeps everything dependent only on hits.

**Dot S** is a regular windmill dot, always the same size and color as the others. It is drawn
as a very thin outline whose interior fills clockwise from 12 o'clock. The filled portion
represents the average size progress of all dots: at 25%, a quarter circle is filled.

Measured at 10°/s and 24 dots: full growth takes about 40 minutes. A purple round takes about
6 minutes. All 480 green blessings are distributed after about 49 hours, followed by the
first red blessing. It takes about 150 days of runtime to distribute all 72 red blessings.

![Progress after 45 min, 4 h, 30 h, and 52 h](docs/fortschritt-lang.png)
![Green cores after 30 h (enlarged)](docs/gruener-kern.png)
![Dot S after 6, 12, 20, and 30 minutes (enlarged)](docs/punkt-s.png)

**Rendering pauses do not change progress**: The simulation follows the real clock. While
nothing is rendered (fullscreen, maximized window, lock screen), it continues in the
background, hit by hit. When the desktop returns, progress is exactly where it would have
been without interruption. A test compares three hours at 66.7 frames per second with three
hours including ten-minute gaps: hits, blessings, and random choices are identical. Replaying
52 hours takes about one second. Only „Pause“ in the tray menu truly stops time.

In the tray menu under „Fortschritt“ (Progress): show/hide, count from when Windmühle starts
(„Zählt ab Start der Windmühle“) or when Windows starts („Zählt ab Windows-Start“; then it
catches up on the full runtime at launch), or reset („Von vorn beginnen“, Start over). `--stunden H` starts as if it
had already run for H hours.
Note: With Windows Fast Startup, “from Windows startup” counts from the last full restart,
not the last shutdown.

## Linux

The Linux version runs on X11 and on GNOME under Wayland (through XWayland). It draws on the GPU
(OpenGL ES), or in software where there is none.

Build it with `cargo build --release -p windmill-wallpaper` and run `windmill-wallpaper`. Without
arguments it opens the settings. “Start” installs it for your user, without admin rights: the
program in `~/.local/bin`, an application entry, autostart and a GNOME Shell extension, which
GNOME loads at the next login. `--deinstallieren` removes all of it, settings included.

- **Wallpapers:** the windmill, the Game of Life, flocking birds, double pendulums, the Lorenz
  attractor, Fourier epicycles, the solar system, the parkour runner, the bouncing logo, the four shader animations
  (Mandelbrot zoom, sky, aurora, plasma; these need a graphics chip), pictures, GIFs, HEIC, videos
  and your own shaders, behind the desktop icons. Videos play through GStreamer; on Ubuntu install the decoders with
  `sudo apt install gstreamer1.0-plugins-bad gstreamer1.0-libav intel-media-va-driver`.
- **Also there:** pause rules, playlists and a schedule, a tray icon, the hotkeys Ctrl+Alt+P
  (pause), N (next) and M (sound), and sound that gives way to other programs.
- **Cat:** `windmill-wallpaper --katze` starts the desktop cat (the wallpaper brings her along
  unless she was switched off). She is the same cat as on Windows, from the same code: she walks
  on windows and the panel, plays with her toys, has visitors, the dragon and the slide, her
  sounds, the local AI through Ollama, her menu (right click on her, or her tray icon) and
  Ctrl+Alt+K. She needs a compositing window manager for her transparency.
  `--katze --beenden` sends her away.
- **Settings files:** `~/.config/windmill/wallpaper.ini` and `katze.ini`.
- **CPU use** on an Intel UHD 620, as a share of one core: the windmill at 60 fps about 5 %, a
  still picture 0 %, a 1080p30 video about 6 %.

Not yet on Linux: reaction-diffusion, the sound spectrum and the cat house (the windmill is shown
instead), audio input for shaders, talking to the cat through Claude, desktop icons for her and
hiding her from screenshots, and automatic updates. File dialogs need `zenity`.
See issue #9 for the plan, and `docs/PLATFORMS.md` for how the code is shared.

## Tests

Core unit tests check the invariants from the proof:
- The number of points on each side stays constant.
- In “Balanced” mode, every point is visited.
- In “Hull edge” mode, one side remains empty.
- Resizing preserves the sides.
- Very high speeds do not hang.
- Chords and rings appear on each hit and disappear after their lifetime.
- All styles produce valid JSON and have unique names.

Cat tests (`cat/`) also run on Linux and cover, among other things: platforms from windows
and taskbars, occluded edges, routes across windows and monitors, falling when a window
closes and riding along when it moves, paw grip, offense levels and reconciliation, the treat
limit, a full simulated day, and playing, petting, and the ball. On Windows, tests also cover
the settings file, JSON, and local AI address validation.

```powershell
cargo +stable-x86_64-pc-windows-gnu test --workspace --release
```

## Deutsch

**Was ist das?** Windmühle ist eine kleine, sparsame Hintergrundbild-Engine für Windows, in
Rust geschrieben. Sie zeigt Simulationen (zum Beispiel die Windmühle aus der IMO 2011,
Aufgabe 2), Shader, Videos, Bilder und GIFs hinter den Desktop-Symbolen, auf jedem Monitor.
Unabhängig davon lebt auf dem Desktop eine Katze (siehe [docs/KATZE.md](docs/KATZE.md),
englisch).

**Installation:** `Windmuehle.exe` von den
[Releases](https://github.com/TeaAge/live-desktop-wallpaper/releases/latest) herunterladen und starten. Das
Programm nimmt die Sprache von Windows (Deutsch, sonst Englisch). Ein Klick auf „Starten“ kopiert das Programm nach
`%LOCALAPPDATA%\Programs\Windmuehle`, legt einen Startmenü-Eintrag an, richtet auf Wunsch den
Autostart ein und startet die Windmühle sofort. Das geht ohne Administratorrechte. In den
Einstellungen lässt sich die Sprache ändern. Windows meldet
bei neuen, unsignierten Programmen „Der Computer wurde durch Windows geschützt“: auf „Weitere
Informationen“ und dann „Trotzdem ausführen“ klicken.

**Einstellungen:** im Einstellungsfenster (Seiten „Hintergrund“, „Darstellung“, „Ton“, „Wechsel“, „Katze“, „System“)
und im Menü des Symbols im Infobereich. Gespeichert werden sie in
`%APPDATA%\Windmill\wallpaper.ini`, das Protokoll steht in `wallpaper.log`. Die
Einstellungen der Katze liegen in `%APPDATA%\Windmill\katze.ini`.

**Kein Hintergrund:** In der Auswahl gibt es den Eintrag „Kein Hintergrund“ (`hintergrund = keiner`).
Dann zeichnet das Programm nichts, dein eigener Windows-Hintergrund bleibt sichtbar, und die Katze
lässt sich trotzdem einschalten und benutzen. Das geht auch für einen einzelnen Monitor.

**Deinstallieren:** Windows-Einstellungen → „Apps & Features“ → „Windmühle“ →
„Deinstallieren“, oder „Deinstallieren …“ im Einstellungsfenster.

Die Dokumentation ist auf Englisch. Fragen und Fehlermeldungen gern auch auf Deutsch.
