# One program on Windows and Linux

How the code is split between the systems, why, and what is still to do. The aim: a feature is
written once and appears on both systems; a platform module only translates it into system
calls.

## The cat: shared since December 2026

```
wallpaper/src/katze/
  host.rs, ki.rs, bubble.rs,      her life on the desktop, her menu, the AI, the thought bubble,
  dragon.rs, slide.rs, config.rs  the dragon, the slide, katze.ini: the same on every system
  windows/                        the Windows layer (Win32, WASAPI, the cat house, the chat window)
  linux/                          the Linux layer (X11, D-Bus, PulseAudio/PipeWire)
wallpaper/src/menu.rs             a menu as data, built by the shared code
```

`katze/mod.rs` picks the layer with `cfg` and calls it `sys`. Both layers offer the same names
with the same signatures: `Shell` (her windows' events, the tray, the hotkey, notifications, the
popup menu), `Sprite`, `DeskWatch`, `SoundOut`, `hand`, `icons`, `chat`, `house` and a handful
of functions (`confirm`, `grab`, `http`, `store_secret`, ...). There are no traits and no dynamic
dispatch: the host is compiled against whichever layer is there.

### Adding something to the cat

- **Behaviour, menu entries, settings, texts:** only in the shared files. Her menu is a
  `crate::menu::Item`; Windows shows it with `TrackPopupMenu`, Linux in the tray (dbusmenu) and
  as a popup of its own (`katze/linux/popup.rs`). A new entry shows up on both.
- **A new kind of system call:** add it to both layers with the same signature. The other
  system's build says what is missing (`cargo check --target x86_64-pc-windows-gnu` from Linux;
  `cargo build` on Linux).
- **Something one system cannot do:** a constant in its layer that the shared code asks
  (`CAN_HIDE_FROM_CAPTURE`, `chat::AVAILABLE`, `house::AVAILABLE`), so the menu leaves the entry
  out. No `cfg` in the shared files.
- **Elements inside other programs (issue #36):** `sys::ui::{AVAILABLE, battery_saver, Reader}`.
  Windows reads the layout of Chromium-based browsers and File Explorer through UI Automation
  (hand-declared COM in `katze/windows/ui.rs`: `CoCreateInstance` of `CUIAutomation`,
  `ElementFromHandleBuildCache`, a tree walker with a cache request of bounding rectangle, control
  type, enabled, offscreen and password flag; no names or values), on a worker thread that owns
  COM. On Linux it is the constant `AVAILABLE = false` in `katze/linux/ui.rs`
  (AT-SPI is open), so the menu leaves the entry out. The cat only gets rectangles and roles
  (`windmill_cat::ui`).

### The cat on Linux

She runs on X11 and on GNOME under Wayland through XWayland, as her own process
(`windmill-wallpaper --katze`), with the same look, behaviour and menu as on Windows:

| Windows | Linux |
| --- | --- |
| layered windows (`UpdateLayeredWindow`) | override-redirect ARGB windows, pictures through MIT-SHM, the input shape follows her silhouette |
| `EnumWindows`, DWM frames | `_NET_CLIENT_LIST_STACKING`, `_NET_FRAME_EXTENTS`, `_NET_WORKAREA`, RandR monitors |
| exclusive fullscreen (`SHQueryUserNotificationState`) | a fullscreen window that sets `_NET_WM_BYPASS_COMPOSITOR` |
| tray icon and `TrackPopupMenu` | StatusNotifierItem with dbusmenu (`linux/sni.rs`); right click on her: `katze/linux/popup.rs` |
| `RegisterHotKey` Ctrl+Alt+K | an X key grab; on GNOME a custom keybinding that runs `--katze --umschalten` |
| WASAPI, audio sessions | `libpulse-simple`, and libpulse's stream list for "another program plays" (both `dlopen`ed) |
| balloon notifications | `org.freedesktop.Notifications` |
| DPAPI for the API key | a file only the user may read (mode 600) |
| `--katze` a second time calls her | the same, by SIGUSR1 to the running cat |

Not yet on Linux, each hidden from her menu or quietly absent:

- **Talking through Claude** (the chat window and HTTPS). `katze/linux/chat.rs` is a stub with
  `AVAILABLE = false`, and `http` speaks plain HTTP only, which is enough for Ollama on
  127.0.0.1. Wanted: a chat window built on `linux/settings_window/` (text field, log, send) and
  HTTPS (rustls with the system's certificates is allowed on Linux).
- **Desktop icons:** the file managers that draw them do not say where.
- **Hiding from screenshots:** X11 has no way.
- **The cat house:** a Windows program.
- **Pushing the pointer on Wayland:** the pointer belongs to the compositor there.

### Efficiency

The Linux layer follows the Windows one: the same frame rates (30 frames/s while she moves, 12
sitting, 6 asleep, 4 in deep sleep, up to 60 for the fur), and her process sleeps in `ppoll` on
the X connection, the session bus and one eventfd until an event comes or her next frame is due;
nothing polls.

- A frame is one copy into shared memory and one short request per window. The memory is
  written again only after a round trip (the pointer query of the next frame), so there is no
  extra wait.
- The pointer and the idle time are asked in one round trip; the monitors only when RandR or
  the work area say they changed.
- She hears of the programs' windows moving, appearing and going through their own
  StructureNotify events, so she rides along at once. Her own windows, which move every frame,
  send nothing back to her.
- The tray menu is sent once, and again only when the tray opens it.
- Sound has its own thread, which keeps the output open only while there is something to play.

Measured over 60 seconds in Xvfb (no compositor, no GPU) on the build machine, release build,
the cat awake and walking:

| Look | her process | the X server | wakeups |
| --- | --- | --- | --- |
| pixel art | 0.3 % of one core | 0.2 % | 37 per second |
| fur | 6.5 % of one core | 0.4 % | 72 per second |

She needs about 11 MB of memory and two threads (her loop and the sound). On Windows pixel art
takes just over 1 % of one core (`docs/KATZE.md`); a real desktop's compositor adds its share on
both systems.

## The wallpaper: still two programs

The wallpaper engine is not shared yet: `app.rs` and `launcher.rs` on Windows,
`linux/app.rs`, `linux/tray/`, `linux/settings_window/` on Linux. Shared already are the
settings (`settings.rs`), the library (`library.rs`), pacing and progress, the mixing of sound
(`mixing.rs`), the windmill itself (`core/`), and the simulations `scenes/sims.rs`,
`scenes/parkour.rs` and `scenes/dvd.rs` (through the shim in `linux/shared/`).

The plan, in the order that pays most:

1. **The tray menu.** `linux/tray/menu.rs` already builds the wallpaper's menu as a
   `crate::menu::Item` from the settings and the running state. Move that builder to a shared
   file and let `app.rs` show it with the same `TrackPopupMenu` code the cat uses; Windows-only
   entries become constants as in the cat. New entries then appear on both.
2. **The rules.** Pause rules, playlist and schedule (`linux/rest.rs`, `linux/rotation.rs`,
   the matching parts of `app.rs`) become pure functions in shared files, fed by each system's
   facts (fullscreen, on battery, other sound, the time), as `pacing.rs` is.
3. **The scenes.** Extend the shim in `linux/shared/` until the windmill, picture and video
   scenes compile on both (`gpu.batch`, `texture`, `quad`), or the other way round: give
   `crate::gpu` a Linux side.
4. **The settings window.** The pages (fields, labels, actions) described once as data, shown by
   Win32 controls on Windows and by `linux/settings_window/` on Linux.

Each step is done when the Windows and the Linux code of that part are gone in favour of one
shared file and the CI on both systems passes.
