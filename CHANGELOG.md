# Changelog

This file lists every change to Windmühle in detail: what changed, why, and where it is in the
code. Releases are listed newest first. Changes made after the last release are under
**Unreleased**. Within each section, days are newest first, dated in German local time.

- Each entry names its issues (`#N`), the work branch it was merged from, and its commits, so
  `git show` leads to every detail. Commits are on the integration branch `v1.2` unless the
  entry says otherwise.
- For users, `packaging/release-notes/` describes each release. This file also records the
  reasons, measurements, tests and what was left open.
- Every agent that changes something adds an entry here. `CLAUDE.md` ("Changelog") says how.

## Unreleased

### 2026-12-14

- **Fix: the climbing cat hangs into the floor** (#34, committed on `v1.2`, owner's report with
  a screenshot). In 1.4.7 the pixel look showed the climbing picture partly below the taskbar
  when a climb started or ended at the floor. Also, when a climb started at a window's bottom
  edge above her feet, the picture stayed up to 130 px below her paws. After a big jump, the
  hanging picture was about 36 px below the window's top edge.
  - Cause: the 1.4.7 climb fix moved `Body::pos` by the change of the paws. This kept the
    distance from where she stood, not from her paws. The clinging picture also hangs below the
    foot point (hind legs and tail).
  - `cat/src/body.rs`: during a climb, `pos` is now at a fixed distance from the paws (14 cm
    below them going up, above them going down). The pull over the edge starts from there.
  - `cat/src/sim.rs`: the clinging picture never goes below the ground under her. During the
    hang after a big jump, the top of the picture (the front paws) is at the edge and moves
    with her when she slips or pulls herself up.
  - Tested with a temporary probe (three cats, one hour, four seeds): frames with the climbing
    picture below the floor went from 85 and 17 to 0. Only the planned slip after a missed jump
    remains. Checked in the pixel-look sheets `film reach:bigjump` and `reach:tree`. All 208
    `windmill-cat` tests pass.
  - Not changed: when a window's bottom edge is above her feet, her picture moves up to it when
    the climb starts (the drawn look does the same).

## 1.4.7 (released 2026-12-13)

Tag `v1.4.7` from `v1.2`. User notes are in `packaging/release-notes/v1.4.7.md`.

### 2026-12-13

- **Release 1.4.7.** Version 1.4.7 in `wallpaper/Cargo.toml` and `Cargo.lock`, and the release
  notes. Built and published by the release workflow from the tag.

- **Walking on elements inside programs is on by default** (#36, committed on `v1.2`, owner's
  decision). `programm_elemente` in `katze.ini` now defaults to `an`: a missing key means on, so
  existing installations get it too; `programm_elemente=aus` or the tray item switches it off.
  An unreadable value still means off. `wallpaper/src/katze/config.rs` (default and the config
  test, now `reading_other_programs_is_on_until_switched_off`), `docs/KATZE.md`.

- **The cat reaches any window on her own: a big athletic jump and a growing tree** (#34, branch
  `issue-34-high-windows`). A window floating high with nothing beneath it was unreachable. Two new
  ways up, chosen by the planner from height and boldness. Issue #34 stays open for its "other
  ideas" (vines, balloons, window-hopping chains), which were not built.
  - *Big jump:* new `LinkKind::BigJump` in `nav.rs` for rises from `Reach.up` up to `Reach.big`
    (`Reach::for_cat(bold)`: 1.6 to 2.5 times `up`). `body.rs` gets `Motion::Scramble`: a long
    crouch with the rear wiggle, an arc whose top is just above the edge (`big_arc`), front paws
    hanging on the edge (`Pose::rear_up`, kicking legs), a scramble up. About one in seven times
    she misses, slips, drops back and tires for 90 s (`big_cool`, `stuck`), then tries again.
  - *Tree:* new `cat/src/tree.rs` (plain data: `Tree` with growth 0..1, `Grove` planting and
    fading, and the pixel-look drawing). A tree is planted for a window that stayed still for 60 s
    and cannot be reached otherwise (at most two, oak, pine or beanstalk), grows in about 300 s,
    and only when grown does `World::set_trees` add its branch as `Surface::Tree` and `nav.rs`
    add `TreeUp` / `TreeDown` links (the trunk reuses `Motion::Climb`). It fades when the window
    moves or closes, when it was unused for 15 min, or 150 s after she used it. A sprout is data
    in `World::sprouts`; new activity `Kind::SniffTree` (`interact.rs`): she sniffs it or sits
    beneath and looks up.
  - *Planner:* big jump cost `60 + h * (2.4 - 1.6 * bold)`, trunk `120 + h * (0.5 + 0.8 * bold)`
    plus the jump from the branch, so a bold cat prefers the jump and a shy one the tree. Bodies
    that lose their target (window moved or closed during crouch, flight, hang or climb) fall
    gracefully (`Body::rehome`).
  - *Setting and host:* `katze.ini` key `baeume` (default `an`), tray item through `tr(...)`
    (`host.rs`, `config.rs`), `Settings.trees` (off in `Settings::default()`, on for the main cat
    only). New `wallpaper/src/katze/trees.rs` draws each tree in its own click-through sprite
    window (`Role::Other(-5)`, `-6`), hidden over fullscreen apps, while away or hidden; no new
    system calls, so Windows and Linux share it.
  - Files: `cat/src/{tree,nav,body,world,sim,brain,interact,guest,lib}.rs`,
    `cat/examples/film.rs` (`reach:bigjump`, `reach:tree`), `wallpaper/src/katze/{trees,host,
    config,mod}.rs`, `docs/KATZE.md`.
  - Tests: new ones for plant conditions, growth time, the two-tree cap, fading, drawing, the
    cat growing and climbing a tree, big jump success and miss, tiredness, closing during crouch
    and flight, climbing with a moved or closed window, path only over a fully grown tree and
    none over a removed one, config key. Existing tests unchanged. I looked at the rendered film
    frames (drawn look): crouch, launch, stretched flight, hang at the edge, scramble; the walk
    to the trunk, climb, branch and jump across. In the pixel look (the default) the hang at the
    edge now uses the clinging picture instead of the flat air picture.
  - *Climbing fix, also for window sides:* during a climb `Body::pos` stayed where she started,
    and the pixel look is drawn at `pos`, so she stood at the foot of the trunk (or window side)
    the whole climb and popped up at the end. `pos.y` now climbs with her paws (`body.rs`).
    Checked in the pixel-look sheets `reach:tree` and `reach:bigjump`: she goes up the trunk,
    sits on the branch and jumps across; crouch, flight, hang and scramble of the big jump.
  - Merged with #36: big jumps obey `ui::linkable` too, so she never jumps from one window's
    elements to another window's (`nav.rs`; caught by the #36 test after the merge).
  - Open: the trees are fairly plain (thin branch, small crown, no seasons); the window top must
    have free room beside it for a tree; companion cats and visitors never grow trees.

- **The cat walks on elements inside browsers and File Explorer** (#36, branch
  `issue-36-ui-elements`, first supported case; Linux and other programs are open). Until now a
  window was one flat surface. With the new setting she can also stand on the tab strip, the
  toolbar, the address bar and the buttons of Chromium-based browsers (Chrome, Edge, Brave, Opera,
  Vivaldi) and of File Explorer.
  - *Pure part (`cat/`):* new `cat/src/ui.rs`. The host passes plain data per window
    (`UiWindow`: window id, its frame at the time of the read, and `UiElement`s of rectangle and
    `UiRole` only: TabStrip, Tab, Toolbar, Button, Edit, ControlBar, Header). `World::set_ui`
    turns the good ones into platforms with the new `Surface::Ui(u64)`: wide enough, thin, not a
    hair, inside the window and below its edge, room above within the monitor, not under a window
    in front, not over the caption buttons; the same level over the same stretch counts once; at
    most 14 per window and 20 in all (the way-finding looks at every pair). An element becomes a
    ledge only after it was in two reads in a row (flickering ones never count). Ids come from the
    role and the place inside the window, so they survive moving the window; elements move along
    with a moved window and are not used after a resize until read again. `nav.rs`: one call to
    `ui::linkable` in the pair loop: elements link only to their own window (its top and other
    elements), and from an element only downwards to anything else (drop to the page); walking,
    small hops between buttons and the jump from toolbar to tab strip come from the existing link
    rules. `Cat::set_ui` (like `set_icons`), `Body::rehome` lets her ride along with the window
    when she stands on an element, a fast drag makes her hop off (as for a window top), an element
    that vanishes under her makes her drop startled to what is below. While the user clicks (10 s)
    or types (20 s after the last key) the elements near the click, or near the pointer if there
    was no click, are no ledges, and if she stands on one she walks off (`Avoid`). Small ledges
    may be picked as spots (a button), and `Explore` likes them a little.
  - *Windows reading:* new `wallpaper/src/katze/windows/ui.rs`, hand-declared COM (no new
    dependency): `CoCreateInstance` of `CUIAutomation`, `ElementFromHandleBuildCache`, the control
    view tree walker with a cache request of bounding rectangle, control type, enabled, off-screen
    and password flag. Nothing else is asked: no name, value, text, address or title. The walk does
    not enter documents, lists or trees, stops at 9 levels, 400 elements visited, 200 kept and
    400 ms, and skips password boxes, disabled and off-screen elements. Only the programs on a
    short list are read (the browsers above and `explorer`), never the ones in the user's
    exclusion list, never windows whose title says Incognito, InPrivate and the like (the title is
    only looked at and not kept). It runs on a worker thread that owns COM and the automation
    object (every interface is released on drop), asks one question at a time and ends after a
    quiet minute. Failure of any step means no elements. `battery_saver()` uses
    `GetSystemPowerStatus` (already declared).
  - *Host (shared):* new `wallpaper/src/katze/elements.rs`: only the window she is on or next to
    (and that has a top she can stand on), at most every second (every three seconds once two
    reads were equal), not while she rests or sleeps, not in battery saver, fullscreen, away,
    hidden or while she is in the cat house; elements are kept per window id and dropped when the
    window is closed, resized or the data is 30 s old; companion cats get the same data. The cost
    is logged every 30 reads in `katze.log`. There is no screen-sharing detector in the code base,
    so none is used; nothing read is displayed or stored, only where she stands.
  - *Setting:* `katze.ini` keys `programm_elemente` (off by default at first; on by default since the entry above) and `programm_ausnahmen`
    (program names, comma separated); menu entry „Katze darf auf Elementen in Programmen laufen“
    / "The cat may walk on elements inside programs" with a one-line explanation (only rectangles
    and roles, never content), left out where `sys::ui::AVAILABLE` is false (Linux).
  - *Linux:* `katze/linux/ui.rs` with `AVAILABLE = false` and a `Reader` that never answers
    (AT-SPI is open); `docs/PLATFORMS.md` and `docs/KATZE.md` describe it.
  - *Files:* `cat/src/ui.rs` (new), `cat/src/{world,nav,sim,body,brain,lib}.rs` (small additions),
    `cat/examples/browser.rs` (new), `wallpaper/src/katze/{elements,config,host,mod}.rs`,
    `wallpaper/src/katze/{windows,linux}/{ui,mod}.rs`, `docs/KATZE.md`, `docs/PLATFORMS.md`.
  - *Measured:* a read of a real Chromium-based (Electron) window with 59 elements (11 tabs, a tab
    strip, 4 toolbars, 41 buttons, an edit field) took 146 ms for the first read and 56 to 72 ms
    for the next ones, on the worker thread (never on the cat's frame), so at most about 6 % of
    one core at the busiest rate of one read a second and nothing while she rests or the setting
    is off. The planner with the browser layout (14 ledges) builds the graph and plans a path in
    well under a millisecond (`the_planner_stays_cheap_with_many_ledges`).
  - *Tests:* `cat/src/ui.rs` (ledges of at least three kinds, tiny/tall/covered/blocked/new
    elements left out, elements follow a moved window and vanish on resize, a way onto the tab
    strip, along the toolbar, between three kinds and down, no links across windows, cost; with a
    `Cat`: she uses elements, and when they all vanish she is never left standing in the air, and
    she keeps away from the element that was clicked), `wallpaper` role/password/private
    title/exclusion tests, config round trip, target choice, and an ignored test that reads the
    foreground window and prints only counts and roles (`cargo test reads_the_foreground_window --
    --ignored --nocapture`). The `cat` example `browser` renders a browser-like window with tabs,
    toolbar and buttons and the tour; the frames were looked at.
  - *Open:* other browsers (Firefox) and programs (editors, Electron apps), elements inside the
    page (video control bars; the page is not walked), Linux (AT-SPI), screen-sharing detection,
    reacting to a click when she is not typing beyond leaving the clicked element, and tuning how
    often she chooses elements.

### 2026-12-12

- **Cats keep apart, nap together, groom each other and play chase** (#11, branch
  `issue-11-social`). Issue #11 listed what was still open for several cats:
  not walking through each other, napping together, mutual grooming, play fights. Built on the
  perception and bond layer (`social.rs`, `group.rs`), not as a new system.
  - *Not walking through each other:* `Body` gets `others` (the other cats on the same surface,
    filled by `Cat::update` from the peers), `apart` (30 cm) and `held_back`. A walking cat stops
    before it would step into another one; after its patience runs out (the cat with the higher
    id after 1.5 s, the other after 5 s) it stops and turns away (`gave_way`), so two cats
    meeting on a title bar never freeze. Moving apart from an overlap is always allowed.
  - *New activities* (`Kind::NapTogether`, `Allogroom`, `PlayChase`, new `Gesture::Groom`,
    `Bow`, `Chase`) in the new `cat/src/together.rs`. Each is one cat's wish (a score in the
    brain, gated by a quiet per-minute dice roll that uses no random numbers, a long pause between
    repeats, and a good bond: affinity of at least 0.35/0.5/0.4) and the friend answers from what
    it sees. Napping: a tired cat lies down 40 cm beside a sleeping (rarely a resting) friend and
    sleeps with the ordinary `Nap`. Grooming: sit face to face, lick the friend's head with the
    existing lick motion for 6-10 s, then be licked in turn. Chase: play bow, run after the friend,
    whoever is caught chases back, five rounds at most, ends by itself (and when either stops).
    Good meetings raise the bond. Without peers there are no urges, so a single cat is unchanged
    (its existing tests are untouched and pass).
  - Files: `cat/src/together.rs` (new), `body.rs`, `sim.rs`, `brain.rs` (kinds, `lick` made
    crate-visible), `social.rs` (gestures, helpers), `lib.rs`, `cat/examples/meet.rs` (scenarios
    `nap`, `groom`, `chase`, env `OFFSET`), `wallpaper/src/katze/host.rs` (tray texts),
    `docs/KATZE.md`.
  - Tests (8, in `together.rs`): no walking through a sleeper and no freezing, head-on meeting,
    napping beside a sleeping friend (touching, 3 of 6 seeds at least; strangers never), grooming
    in turn that ends, a chase with swapped roles that ends within 50 s, rarity over 6 cat-hours,
    and a single cat never doing any of it. The "done when" cases already existed
    (`group.rs` strangers become friends, `encounter.rs` naps and chase, the single-cat
    comparison). `windmill-cat` 188 tests green; `windmill-wallpaper` checks warning-free.
  - Looked at on rendered frames (`meet` contact sheets), not yet on a real desktop.
  - Still open: stepping around each other (cats only wait and turn), play fights with contact,
    competing for toys, queueing on narrow windows, other species, the AI seeing the others.
    The pixel sprites do not show the licking itself (they show sitting cats face to face).
    These behaviours live in the brain; the host's own `encounter.rs` meetings still run beside
    them and may sometimes overlap.

- **The last German texts around the repository are English** (#8, branch `issue-8-english`).
  An audit found `docs/KATZE.md`, `docs/ZUKUNFT-KATZE.md`, `docs/PLATFORMS.md`,
  `docs/github-about.md`, `packaging/SIGNING.md`, `packaging/winget/README.md` and
  `cat/assets/petcats/README.md` already in English; their only German is the program's quoted
  menu labels (each with the English label in parentheses) and the setting keys.
  - `wallpaper/Cargo.toml`: the crate `description` is now English.
  - GitHub release titles: „Vorschau 1“ to „Vorschau 6“ of 1.2.0 are now „Preview 1“ to
    „Preview 6“, and 1.1.0 is „Wallpaper engine“ (edited on GitHub, not in the repository).
  - Still German on purpose: the German winget locale manifest, the bodies of the old releases
    1.0.0 to 1.2.0 preview 6 and their release notes, older changelog entries, setting keys and
    file names.

## 1.4.6 (released 2026-12-12)

Tag `v1.4.6` from `v1.2`. User notes are in `packaging/release-notes/v1.4.6.md`.

### 2026-12-12

- **Release 1.4.6.** Version 1.4.6 in `wallpaper/Cargo.toml` and `Cargo.lock`, and the release
  notes. Built and published by the release workflow from the tag.

- **The Modelmaker's Window: every clock shows the real time** (committed on `v1.2`, owner's
  request). The three clocks in the scene had hands drawn at a fixed time: the pendulum clock in
  the attic, the clock tower of the first model town and the clock on the observatory's dome.
  Their hands are now drawn each frame at the local time (`GetLocalTime`), the minute hand
  moving smoothly with the seconds.
  - `wallpaper/src/scenes/modelmakers_window/`: new motion marks `Moving::Hands`,
    `TowerHands` and `DomeHands` (`paint.rs`, dispatched in `mod.rs`) take the place of the
    fixed hands in `room.rs` (`dial`), `town.rs` (`tower`, dial position `TOWER_DIAL`) and
    `observatory.rs` (`station`). `room::local_hours` and `room::hand_angles` are shared.
  - Tested: `clock_hands_show_the_time` (12:00, 15:00, 6:30, 21:45); the offline frames
    (`frames`, `MODEL_FRAMES`) rendered at 22:28 and 22:30 were looked at, and all three clocks
    showed that time. Compiles without warnings. Tests see a fixed time (10:10): a test that
    draws the same moment twice failed on CI because the minute hand had moved in between.

## 1.4.5 (released 2026-12-12)

Tag `v1.4.5` from `v1.2`. User notes are in `packaging/release-notes/v1.4.5.md`.

### 2026-12-12

- **Sharper curves and finer detail in The Modelmaker’s Window** (`v1.2`, commit `f659c99`).
  - The fixed 640×360 canvas made circles and diagonal edges look stepped on a large
    display. The Windows scene now projects the artwork into actual target pixels.
    `wallpaper/src/scenes/modelmakers_window/vector.rs` batches the visible shapes for
    Direct3D 11. `shapes.hlsl` evaluates edge coverage per pixel. The scene keeps three
    layers of local artwork and recycles the oldest layer as a new room comes into view.
  - Redrew the clock faces, task lamp, greenhouse and arched bridge. Added a GPU check
    for a dial moving by eighths of a pixel and a byte-for-byte comparison across
    a window crossing at the same instant.

- **Six rooms and interactive windows** (`v1.2`, commit `3889186`).
  - A mountain observatory, paper lantern workshop and seaside studio alternate with
    the original desks. Each group of six visits all the rooms and towns once.
    The ornament on a building reappears on the next desk. The mountain railway,
    falling petals, tea steam and boats keep moving as the camera travels.
  - `interaction.rs` uses the existing mouse preference. Hovering clears the glass
    or animates a nearby prop. A fresh click on the visible pane brings the camera
    closer without speeding up the room animations. The launcher preview also
    remembers short clicks between frames. The desktop keeps handling its own input.
  - Tests cover 1,024 crossings, 1,024 six-room tours, pointer projection, held
    clicks and drags, pauses and frame rates from 15 to 144 Hz. GPU comparisons
    include all six rooms, portrait, ultrawide, 4K, preview size and a one-pixel target.
  - Windows checks passed locally with 400 workspace tests and four additional scene
    and thumbnail checks on a GeForce GTX 1080 Ti. The isolated CPU test projected
    1,800 frames at test profile opt-level 1. Median time was 0.263 ms and the 95th
    percentile was 0.526 ms. Reusable scene buffers peaked at 2,378,784 bytes.
    These figures exclude GPU rendering, presentation and other application work.

- **Release 1.4.5.** Updated the Windows app version in `wallpaper/Cargo.toml` and
  `Cargo.lock`. The update uses the existing gallery entry and keeps saved settings.

## 1.4.4 (released 2026-12-12)

Tag `v1.4.4` from `v1.2`, after merging `modelmakers-window` in `c3886af` and
`issue-update-handoff` in `6b19ed7`. User notes are in `packaging/release-notes/v1.4.4.md`.
The earlier `v1.4.3` build (`b6b4b7d`) stayed in draft so the wallpaper and the
Windows startup control could ship in a single update.

### 2026-12-12

- **Start with Windows in the Settings sidebar** (`v1.2`, commit `507713f`).
  - Moved the switch out of System → Controls in `wallpaper/src/launcher.rs` so it is
    visible on all six pages. First setup keeps the existing default of on. Start saves
    that choice. After installation, clicks apply immediately for the current user.
  - Reflect tray changes while Settings is open. Applying unrelated settings or
    resetting them no longer overwrites the sign-in choice. If Windows rejects the
    change, the switch returns to the saved state and the user sees a warning.
  - `wallpaper/src/install.rs` creates the per-user Run key on demand when enabling
    startup and treats an absent key as already disabled.
  - The opt-in `capture_settings_window` test clicks the button before installation
    and checks visibility and state across navigation and refresh on an isolated
    desktop. It covers English and German, light and dark themes and 96, 144 and
    192 DPI. This check leaves the real startup entry alone.

- **Release 1.4.4.** Updated the Windows app version in `wallpaper/Cargo.toml` and
  `Cargo.lock`. The tagged release workflow runs the locked workspace tests and builds
  `Windmuehle.exe` on Windows. The checksum appears in both the release notes for the
  in-app updater and the accompanying `.sha256` file.

- **The Modelmaker’s Window** (branch `modelmakers-window`, commits `27175af` and
  `ae0b592`). The Windows gallery now includes `modellfenster` in German and English.
  Follow a tram through a miniature town and look through its upstairs window into the
  next workshop. A small keepsake from each roof returns on the next desk.
  - `wallpaper/src/library.rs`, `scene.rs` and `scenes/mod.rs` use the existing gallery,
    preview and playlist paths. No new dependencies, settings or services.
  - `wallpaper/src/scenes/modelmakers_window/` projects the town and the room behind the
    glass together. Three reusable drawing lists keep even the next window visible.
    The camera hands over once the frame is outside the view. The attic lintel extends
    above the normal landscape crop for portrait screens and views from the preceding room.
    A single RGBA texture feeds the existing D3D11 quad. Pause stops the clock and device
    replacement preserves the view.
  - Windows GNU Rust, locked workspace tests and release build passed. Tests cover 1,024
    handoffs, frame rates, pause, resize and pixel continuity. Opt-in checks in the scene
    and `thumbs.rs` exercised preview switching, device replacement, the 256×144 gallery
    tile and output up to 3840×2160, including ultrawide and portrait. For frame exports,
    set `MODEL_FRAMES` to an existing directory and run
    `cargo test -p windmill-wallpaper --locked modelmakers_window::tests::frames -- --ignored`.
  - On an i7-7700, 1,800 release draws sampled every 0.2 simulated seconds at 640×360
    took 2.23 ms median and 3.18 ms p95 on the CPU, just over the 3 ms target. The canvas
    and drawing lists peaked at 2.40 MiB, excluding GPU resources. In a separate 1920×1080
    window on a GTX 1080 Ti at 200 Hz, the app logged 2.66 ms average draw time and 32.3
    presents per second over the opening ten seconds with a requested pace of 30 fps.
  - Tested in a window and offscreen. Live desktop attachment, battery behaviour and
    covered-monitor policy were not exercised. No Linux changes or checks.

### 2026-12-11

- **An update found by the settings window is installed by itself again** (branch
  `issue-update-handoff`). The owner had „Neue Versionen von selbst installieren“ on, but 1.4.2
  was only offered as a button. Cause, from the log: opening the settings window at 17:48:38
  looked for updates and wrote that time to `updates_geprueft`; the wallpaper started twelve
  seconds later, saw a check less than ten minutes old and did not look itself. Only the
  wallpaper installs by itself, so nothing happened (and a wallpaper that runs for days would
  only have looked again after twelve hours).
  - `wallpaper/src/launcher.rs` (`update_check_on_open`): the window no longer remembers the
    time of its check, neither in the file nor in its own copy of the settings that later saves
    write. It looks once per opening.
  - When the window finds a newer version it tells a running wallpaper
    (`install::tell_update_found`, new message `WM_LOOK_FOR_UPDATE` = `WM_APP + 7` on the
    control window), which looks at once (`Event::LookForUpdate` in `wallpaper/src/app.rs`) and
    then installs by itself under the usual conditions (switched on, running from the installed
    copy, no game in front, not a version that already failed).
  - Tested: compiles without warnings, update tests pass. Not yet seen doing an update for real;
    that needs a release after this one.

## 1.4.2 (released 2026-12-11)

Tag `v1.4.2`, from `v1.2` after the parkour rework (#33) and the bouncing logo, „No wallpaper“
and own files and folders were merged. The owner tried a test build of the parkour first; the
other three were only compiled for Windows. User notes: `packaging/release-notes/v1.4.2.md`.

### 2026-12-11

- **Release 1.4.2.** Version 1.4.2 in `wallpaper/Cargo.toml` and `Cargo.lock`, and the release
  notes. Built and published by the release workflow from the tag.

- **New built-in wallpaper: bouncing logo (DVD screen saver)** (branch
  `claude/wizardly-darwin-cqatcv`, cut from `v1.2`; no issue). The owner asked for the DVD
  screen saver of old players, in high quality. Setting value `dvd`, „Springendes Logo
  (DVD-Bildschirmschoner)“ / "Bouncing logo (DVD screen saver)".
  - **Look** (`scenes/dvd.rs`): an original logo, not the DVD-Video artwork: WINDMILL in a bold,
    rounded, slanted stroke font drawn in code, over a small four-sailed windmill rotor between
    two thin bars. It is vector geometry (antialiased lines, discs and a convex-polygon helper
    on top of `mesh.rs`), rebuilt every frame at the exact sub-pixel position and size, so it
    stays crisp at any resolution and DPI. Pure black background, a soft glow of additive
    sprites along the letters (a little brighter for a moment after each bounce), the rotor
    turning slowly. The logo is about a quarter of the screen width (less on flat screens).
  - **Motion:** exact event-based reflection in f64 device pixels, so the path does not depend
    on the frame rate (test: 24, 60, 144 and 239.7 fps give the same position after two
    minutes) and runs at the monitor rate (`Pace::Vsync(0)`, capped by the frame-rate setting).
    Paused it stops (`Pace::Idle`); a resize or monitor change keeps the relative place and
    direction and scales the speed (14 % of the shorter screen side per second).
  - **Colours:** eight saturated colours of similar brightness; every bounce picks one that is
    neither of the last two, with a short crossfade.
  - **Corners:** two walls hit within one pixel of travel count as a corner, and the logo is
    set exactly into it. Left alone that happens about once in one or two hours on full HD, so
    after a random wait (uniform, 300 to 7080 s, the same for the first corner after the start
    and after each corner) a planner looks at the next six wall hits of each axis at a bounce
    and picks one that a change of at most 3.5 % of one speed component (about a degree,
    invisible; the angle stays between 30 and 60 degrees) turns into an exact corner. The aimed
    corner comes within about a minute and a half, so a corner arrives between five minutes and
    two hours after the start or the previous corner (`CORNER_WAIT`; the owner's choice). Natural
    corners count too and restart the wait. Test: 24 seeds, two corners each, all gaps at most
    two hours, spread over more than half an hour. A corner gives a flash, three
    coloured ripples and sparks out of it, lifts the logo towards white, spins the rotor up,
    and counts up a small dim number in the lower right (shown after the first corner, lit in
    the colour for a few seconds); the count is not kept across restarts.
  - **Both systems:** registered in `library.rs` (`BUILTINS`), `scenes/mod.rs`, `scene.rs`; on
    Linux compiled unchanged through the shim (`linux/shared/scenes.rs`) and offered by
    `linux/scenes/simulation.rs`. No sound.
  - **Docs:** `README.md` (feature list, `--szene` values, Linux wallpapers),
    `docs/PLATFORMS.md`.
  - **Tested:** unit tests for the reflection, corner tolerance and exact landing, frame-rate
    independence, the planner (200 random screens and speeds: the planned corner comes at the
    planned moment), colours never repeating, the logo's box and glyphs, the corner rate over a
    simulated hour, and resizing; the Linux simulation tests (software and OpenGL on Mesa) now
    include it, and frames rendered offline in software were looked at. `cargo test
    --workspace` and `cargo check --target x86_64-pc-windows-gnu --workspace --all-targets`
    pass without new warnings. Not run on Windows (Direct3D path untried on a real desktop).

- **Added images can be taken off the list again, and a dropped folder becomes a library folder**
  (branch `claude/wizardly-darwin-cqatcv`, cut from `v1.2`; no issue). The owner asked that
  added images can be removed from the choice again and that folders can be added.
  - **Files added by hand are kept.** „Andere Datei …“ and dropping a file only put an entry into
    the open window's list; it was gone at the next start and could not be removed. They now go
    into a new setting `eigene_dateien` (`Settings.added_files`, `|`-separated like `ordner`; the
    settings file gets a comment line for it). `library::scan` lists these files in the group
    „Einzelne Dateien“ (source `Datei`); a file that is missing, no longer a media file, or already
    listed through a folder or another source is skipped quietly (`added_file_entries`; it comes
    back when the file does). `scan_cached` keys on the folders and the added files.
    `Settings::clamp` drops empty entries and doubles (any case) and caps the list at
    `MAX_ADDED_FILES` (2000). Helpers: `settings::add_file`, `remove_file`, `drop_file`.
  - **Remove from list.** The right-click menu of such a picture has „Aus der Liste entfernen (die
    Datei bleibt erhalten)“ / "Remove from list (the file stays on disk)", and the Delete key does
    the same (new `Event::Remove` in the Linux grid, `LVN_KEYDOWN` on Windows). The file on disk
    is never touched. The value leaves `added_files`, the playlist, the favourites and the
    categories (`library::drop_value`, `settings::drop_file`); a wallpaper on any monitor that was
    this file falls back to the windmill; a schedule entry falls back to the first entry like it
    does when a folder goes (`rebuild_library`). Only entries with source `Datei` offer it
    (`library::is_removable`); built-in, Steam, Lively and Wallpaper Engine pictures do not. A
    picture that comes from an added folder offers „Ordner aus der Liste entfernen (nichts wird
    gelöscht)“ instead, which removes that folder like „Ordner entfernen“ does.
  - **Single files that are still named stay listed.** A rescan (folder added or removed, file
    removed) used to forget session-only entries; a single file that is still the wallpaper, in
    the playlist or in the schedule is now carried over, which also covers settings written
    before `eigene_dateien` existed.
  - **Folders.** Dropping a folder on the settings window used to be treated like a file (a slide
    show for this session only). It now does exactly what „Ordner hinzufügen …“ does (`add_folder`
    in both settings windows: into the folder list, selected there, its slide show chosen).
    Files and folders can be dropped together. „Ordner hinzufügen …“ is also on the gallery page
    now, next to „Andere Datei …“; before it was only on the page „Wechsel“.
  - **Both systems.** `wallpaper/src/launcher.rs` (Windows) and
    `wallpaper/src/linux/settings_window/launcher.rs` (+ `ui.rs`) have the same actions and menu
    texts (all bilingual). Both also save `eigene_dateien` when the window closes without the
    wallpaper running, like the categories.
  - **Docs:** `README.md` (adding and removing images and folders).
  - **Tested:** round trip, clamp, add/remove helpers (`settings.rs`); scan helper and
    `is_removable` (`library.rs`); on Linux the settings window: drop adds to the list once,
    context menu and removal clean playlist, favourites, categories, wallpaper and schedule, a
    dropped folder becomes a library folder (`cargo test --workspace`). The Windows window was only
    compiled (`cargo check --target x86_64-pc-windows-gnu --workspace --all-targets`), not run.
  - **Open:** the entries of a library folder cannot be removed one by one (only the folder);
    the Windows change needs a manual check (settings window: add a file, restart, remove it
    with the menu and with Delete; drop a folder on the window).

- **"No wallpaper": the program draws nothing, the cat still works** (branch
  `claude/wizardly-darwin-cqatcv`, cut from `v1.2`; no issue). The owner asked that no wallpaper
  can be chosen, with the system's own wallpaper staying visible and the desktop cat still
  switchable and usable.
  - **One new setting value, `keiner`** (`library::NONE`, `library::is_none`): a normal value
    everywhere (`hintergrund`, `hintergrund_N` per monitor, playlist, schedule, favourites,
    categories), so settings load, save and clamp need no special case and unknown values behave
    as before. `library.rs` lists it as an entry „Kein Hintergrund“ / "No wallpaper" (kind
    simulation, source built-in) **second** in the library, right after the windmill: several
    lists fall back to their first entry when a value vanished, and a vanished file must not
    turn into a blank desktop. `find` knows it without a scan. The settings window and the tray
    menus take it from the library, so both systems show it; the launcher hint says what it
    does (`library::none_description`), the live preview says there is nothing to show, and the
    gallery picture is a neutral grey placeholder instead of a rendered scene (`thumbs.rs`,
    `launcher_preview.rs`, `launcher.rs`, `linux/thumbs.rs`, `linux/settings_window/`).
  - **Windows** (`app.rs`): a screen can be `blank` (like `native`, which has no window because
    Windows shows our still image, but without handing anything over). Switching a screen to
    the value destroys its window, swap chain and scene, undoes a still image handed to Windows
    through the existing restore (`restore_native`) and has Explorer repaint its own wallpaper
    (`desktop::restore_wallpaper`). Switching back first recreates the window, then the scene,
    so scenes with a window of their own work. Nothing assumes a drawing screen any more: the
    attach/re-attach, display-change and GPU-recovery checks count blank screens as done, the
    cover check skips them, and with only blank screens the loop sleeps a second at a time
    (the same idle path as paused or covered). The cat, her thread (`keep_cat`), the `CatOn`
    event and the tray menu do not look at the screens, so they are unchanged. In the test
    window (`--fenster`) the value shows the windmill with an error, as there is no desktop to
    show through.
  - **Linux** (`linux/app.rs`): the same `blank` state hides the screen's X window
    (`set_visible`) and draws nothing; the windows of blank screens are hidden at start (no
    black flash), after a display change, and are not brought back by the still-image hand-over.
  - **Playlist and schedule** (`rotate.rs`, `linux/rotation.rs`): no change in the rules. In a
    playlist it is one turn like the others (the own wallpaper shows for that long), in the
    schedule "from this time on nothing". With "each monitor its own" it can be set for one
    monitor.
  - **Docs:** `README.md` (wallpaper section, English and German part), `docs/KATZE.md`.
  - **Tested:** unit tests for the library entry and lookup, the settings round trip and clamp
    with the value in every list, the rotation rules (playlist, schedule, per monitor, both
    engines) and the Linux tray menu; `cargo test --workspace` and
    `cargo check --target x86_64-pc-windows-gnu --workspace --all-targets` pass without new
    warnings. The Windows program was not run: the window handling in `app.rs` is untried on a
    real desktop (choose „Kein Hintergrund“ with a video running, with the cat on, on one of two
    monitors, then choose a wallpaper again). Open: the gallery could show the hint as a
    tooltip, and a description line in the tray menu.
- **Parkour: deep night most of the way** (#33, branch `issue-33-night`). The owner finds the
  night theme the best looking and asked for it 90 % of the time. Without a picked theme the
  colours now follow one "day" of 30 000 units (about four minutes at normal speed): 90 % night,
  then a short sunrise and a short dusk (5 % each), blending over 900 units; before, the three
  themes took a third each. Every run starts at night; the seed only moves where in the night.
  A theme picked in the settings still stays fixed. `wallpaper/src/scenes/parkour.rs`
  (`DAY`, `palette_at`); the test checks the order, that no colour jumps and that at least 85 %
  of the day is pure night (the blends make up the rest).

- **Parkour runner: 37 techniques, more obstacles and roof shapes, 20 % faster** (#33, branch
  `issue-33-parkour-moves`). The owner asked for a complete rework with many more fluid moves,
  more varied roofs and obstacles, and a smoother, faster feel. The bulk was written by an
  outside assistant from a snapshot of `c111475` without a compiler; it was then built, tested,
  rendered and fixed here.
  - `wallpaper/src/scenes/parkour.rs`: a catalogue of 37 techniques (`REPERTOIRE`): hops, jumps
    and leaps (tuck, pike, scissor, hitch kick, split, sail), four hurdle styles, three
    somersault shapes, three slides, two rolls, three landings, two drops, two hangs, two
    mantles, wall ascent, wall kick and the old double jump. Selection is seeded per obstacle,
    so a replay is identical. Hands and soles touch the ledge, wall or roof in world space.
    Many techniques are pose variants of the same physical action; hand-supported vaults, bars,
    rails, wall runs along a side wall, tic-tacs and side or corkscrew flips are not in yet.
  - Seven new blocking obstacles (low wall, air conditioner, framed skylight, long crate,
    bulkhead, sign, scaffold), each from one size table that the generator and the tests share,
    four new shallow roof profiles (pitched, stepped, sloped, glazed) whose collision is the
    drawn surface, and new scenery (billboard, crane, fire escape, railing).
  - `TIME_SCALE` 1.2 -> 1.44 (20 % faster; the speed setting still multiplies it). The camera
    follows with a critically damped spring that does not depend on the frame rate.
  - Fixes after the first real run: a slide lowered the body too fast (a joint moved 17 units in
    one frame), so the slides take twice as long to get down; the double jump, split landing,
    scissor jump and feet-first drop got calmer take-off poses; getting up out of a slide or roll
    and dropping off an edge blend over 0.22 / 0.2 s instead of 0.14 s. Joint jumps over the
    limit went from 3091 to 62 in 200 000 frames.
  - Tests: 11 new ones (every technique happens and gets a film strip, every obstacle size has
    a working plan, roof collision matches the drawing, 48 long runs over all speeds and
    30/60/144/240 Hz, replay across frame rates, the camera, contact points). Three old tests
    were adjusted to the new tempo and course: the per-frame movement limits grow with the
    20 % (5 -> 6, 8 -> 9.6), the obstacle-coverage check now counts over all seeds, and fewer
    wall runs are required because walls now have several answers.
  - Checked: builds without warnings on Windows; all parkour tests pass; film strips of all 37
    techniques and the landscape pictures looked at. Not yet seen running on a real screen;
    CPU cost not measured.

## 1.4.1 (released 2026-12-11)

Tag `v1.4.1`, from `v1.2` after the cat page and monitor chooser were merged. It also brings the
shared cat host for Windows and Linux that was left out of 1.4.0; the owner tried a test build of
this state on screen first. User notes: `packaging/release-notes/v1.4.1.md`.

### 2026-12-11

- **Release 1.4.1.** Version 1.4.1 in `wallpaper/Cargo.toml` and `Cargo.lock`, and the release
  notes. Built and published by the release workflow from the tag.

### 2026-12-10

- **A desktop shortcut, and a Start menu entry the search finds by any word** (branch
  `issue-22-shortcuts`). The owner found that the Windows search only showed the program when
  the full name was typed, and asked for a desktop shortcut.
  - The Start menu entry is now named „Windmühle – Live Wallpaper“, so „live“ or „wallpaper“
    finds it too, without the umlaut. The old entry „Windmühle“ is removed when the new one is
    written (`wallpaper/src/install.rs`, `write_start_entry`).
  - A first installation puts „Windmühle“ on the desktop (the real desktop folder through
    `SHGetKnownFolderPath`, also when OneDrive moved it). An update from 1.4.0 or older adds it
    once; later updates never bring back a shortcut the user deleted. A change of language
    rewrites it only if it is still there. Uninstalling removes all three shortcuts.
  - Tested: compiles; not run, so not seen on a real desktop.
- **The cat's page has every setting of her menu; the monitor is chosen after the picture**
  (#12; branch `issue-12-cat-and-monitors`, cut from `v1.2`). The owner asked that everything
  about the cat can be set on the Cat page, and that the wallpaper page asks for the monitor
  after a click on a picture instead of having a row of buttons above the gallery.
  - **Cat page** (`wallpaper/src/launcher.rs`): cards in the new design for Presence (on/off,
    cat house, main monitor only), Right now (call, treat, basket/wake, talk, invite a guest,
    the five toys, stop playing: buttons that ask the running cat, gray while she is not there),
    Looks (coat, size, frame rate, portrait), Personality and behaviour (personality,
    sensitivity, pointer push), Visitors (guests, dragon, slide with their frequencies and the
    fullscreen option), Other cats (four slots), Sounds, Shortcut and screenshots, and AI
    (local mood, bubbles, vision, cloud). The button "Open the cat's menu" stays; her menu is
    unchanged. Settings go to `katze.ini`; the running cat (embedded or standalone, the same
    `host.rs`) already reads that file again twice a second (`check_config_file`), so no new
    reload path was needed. The three AI stages ask before they are switched on, with the same
    words as her menu (the texts moved to `consent_local/vision/cloud` in `katze/ki.rs`).
  - **Asking the cat** (`katze/windows/mod.rs`, `katze/host.rs`, `katze/mod.rs`): a new window
    message `WM_DO` carries the id of one of her menu entries and is handled as `Ev::Command`,
    so a button does exactly what the menu entry does. Nothing changes on Linux (the ids are
    only made `pub`; the window is Windows-only).
  - **Scrolling** (`wallpaper/src/launcher_scroll.rs`, new): the page is longer than the window,
    so its controls sit in a child window that scrolls (mouse wheel, a thin bar, the keyboard
    reaching a control out of sight), clips them below the header and paints the cards. Drop-down
    lists pass the wheel on instead of changing their value (`launcher_widgets.rs`).
  - **Monitor chooser** (`wallpaper/src/launcher_monitors.rs`, new): with more than one monitor
    a click on a picture (or Enter) opens a small window showing every monitor as a box in its
    real arrangement (numbered, main one marked, size, what it shows now), plus "All monitors"
    and "Spanned over all"; a click on a box (or its number key) sets the picture for that
    monitor only. The settings model is unchanged (`monitor_mode` 0/1/2, `monitor_wallpapers`).
    With one monitor a click applies directly. The old button row and the "Layout ..." dialog
    are gone; the line under the title says what runs where. A playlist still toggles on a click.
  - Tested: `cargo test --release --workspace` (see below for the count); pictures of the window
    in light and dark at 100, 150 and 200 % (`launcher_shots.rs` now also scrolls the cat page
    and shows the chooser with two and three made-up monitors). Not tried: a real running cat,
    real monitors, keyboard use, a high-contrast theme.

- **Gallery previews come at once, and a click leaves no half-drawn frame** (#12; branch
  `issue-12-fast-thumbs`). The owner saw the previews of the settings window load very slowly
  and a frame flash when picking another picture.
  - **Previews** (`wallpaper/src/thumbs.rs`): each built-in scene was rendered for 1.5 seconds of
    real time (with a 30 ms sleep per frame), one after the other, so the 15 built-ins took over
    20 seconds on a fresh cache. The 45 frames now run on a made-up clock (`ctx.now` advances
    33 ms per frame, no sleep); every scene takes its time from `ctx.now`, so the picture is the
    same, only made as fast as the graphics card draws.
  - **Selection** (`wallpaper/src/launcher.rs`): a card (frame and name line) is larger than the
    rectangle the list control repaints for an item, so after a click the old frame stayed half
    drawn for a moment. A change of selection, focus or tick now repaints the whole list, as hover
    already did (the list is double-buffered).
  - Tested: compiles; not yet seen on screen.
- **The repository is now `TeaAge/live-desktop-wallpaper`** (#22; branch `issue-22-rename`).
  Renamed on GitHub after release 1.4.0, the first release that looks for updates under both
  names (`wallpaper/src/update.rs`, `REPOS`). GitHub forwards the old name, so 1.3.0 still finds
  updates as long as the forwarding lasts. Links now use the new name: the installer's
  `URLInfoAbout` (`install.rs`), the exe's version info (`build.rs`), `README.md`, `CLAUDE.md`,
  `docs/github-about.md` and the GNOME extension's metadata. The winget manifests for 1.2.0 stay
  as they were released. The program is still called Windmühle and `Windmuehle.exe`.
- **The cat on Linux runs the same code as on Windows** (#9; branch
  `claude/funny-ramanujan-9jg2cf`, `8edef38`, `2b0f732`). Until now the Linux cat was a separate,
  much smaller program in `linux/mod.rs`. She walked on windows, but had no toys, visitors,
  dragon, slide, sounds, menu or AI, and every new Windows feature would have had to be built a
  second time.
  - **Shared code:** the host `katze/host.rs` and its neighbours (`ki.rs`, `bubble.rs`,
    `dragon.rs`, `slide.rs`, `config.rs`) are shared. They reach the system only through
    `sys`: `katze/windows/` or the new `katze/linux/`, with the same names and signatures.
  - **Her menu** is data (`menu.rs`). Windows shows it with `TrackPopupMenu`. Linux shows it in
    the tray (dbusmenu) and, on a right click on her, as a popup in the Windows look
    (`katze/linux/popup.rs`).
  - **What a system cannot do** is a constant there (`CAN_HIDE_FROM_CAPTURE`,
    `chat::AVAILABLE`, `house::AVAILABLE`), and her menu leaves the entry out.
  - **The Linux layer:**
    - Pictures go into ARGB override-redirect windows through MIT-SHM, and the input shape is
      her silhouette.
    - The desktop map comes from the window manager's lists.
    - Ctrl+Alt+K is an X key grab, or on GNOME a keybinding that runs
      `--katze --umschalten`.
    - Her voice goes through libpulse-simple, notifications over D-Bus.
    - A second `--katze` calls her over (SIGUSR1); `--katze --beenden` ends her.
  - **Efficiency:**
    - The same frame rates as on Windows.
    - Her process sleeps in `ppoll` until the X server, the session bus or her next frame
      wakes it.
    - Pointer and idle time come in one round trip, and the monitors stay cached until they
      change.
    - The programs' windows are watched through their StructureNotify events. She rides along
      with a moved window at once, and her own moves wake nothing.
    - Measured over 60 s in Xvfb, release build: the pixel look takes 0.3 % of a core and
      wakes 37 times a second; the fur takes 6.5 %. She needs 11 MB and two threads.
  - **Shared Linux modules:**
    - `linux/sni.rs` (StatusNotifierItem and dbusmenu), which the wallpaper's tray now uses
      too.
    - `linux/pulse.rs`.
    - `hotkeys.rs` adds and removes single GNOME keybindings, so the wallpaper no longer
      removes the cat's.
    - The wallpaper starts the cat as on Windows, unless she was switched off.
  - **Tests against a private Xvfb:** her window takes clicks only on her silhouette; a
    program window's move wakes her, and her own moves do not.
  - **Documentation:** `docs/PLATFORMS.md` describes how the code is shared, what Linux lacks,
    and a four-step plan to share the wallpaper too. `CLAUDE.md` gains the rule "One cat on
    every system".
  - **Not on Linux yet:** talking through Claude (chat window, HTTPS), desktop icons, hiding
    from screenshots, the cat house, and pushing the pointer on Wayland. Only checked in Xvfb,
    not on a real desktop.
- **This changelog** (branch `claude/funny-ramanujan-9jg2cf`). The whole history since
  2026-11-28 is written up from the commits, merges, tags and release notes. `CLAUDE.md` now
  requires an entry for every change.
## 1.4.0 (released 2026-12-10)

Tag `v1.4.0` points to `5097f87` (`Release 1.4.0` on top of `ad6e958`). It holds everything below
and not the entries under Unreleased above (the shared cat host for Windows and Linux and this
changelog), which were merged into `v1.2` minutes before the tag and are left for the next
release until they have been tried on screen. User notes: `packaging/release-notes/v1.4.0.md`.

### 2026-12-10

- **Release 1.4.0** (`5097f87`). Version 1.4.0 in `wallpaper/Cargo.toml` and `Cargo.lock`, and
  the release notes. Built and published by the release workflow from the tag.
- **The cat house at the desktop cat's size** (#24, closed; `issue-24-house-size`, `43bbfab`,
  merged in `ad6e958`). The room drew 8 screen pixels per sprite pixel at 1440p, the desktop cat
  5. Both now use `zoom_for(size, display)` in `cat/src/sprites.rs`; the `groesse` setting
  reaches the room through the house link (`wallpaper/src/house_protocol.rs`, magic bumped) and
  rebuilds it. The room is composed from the screen size with more furniture, doors are 16x24 and
  the tree levels hold every pose. A geometry test covers 8 screens, 5 scalings and 4 sizes.
  Open: on small screens with a large size the room's zoom is capped below the cat's; the room
  uses system scaling, the cat per-monitor DPI; not seen on a real screen.

- **A ladybird visits by day** (#10, #18; `issue-10-ladybird`, `a9d0d41`, `c48b14c`).
  - It comes from 9 to 18 h, lands on the taskbar or a title bar, and crawls there for 20–45 s
    at 2.5 cm/s, turning before the end of what it sits on.
  - A paw, a cat or the pointer sends it up, and it lands somewhere else; after four frights it
    flies away.
  - It is drawn at 3/5 of the cat's pixel size: two crawling steps, and flying with the wings
    up.
  - The cat watches it, creeps closer and pats at it (the butterfly's `Flutterwatch`). Its
    weight among guests is 0.12 by day.
  - `examples/visit` takes `ladybird`, and with `LOOK=fell` it draws the cats in the drawn look.
- **A firefly visits late at night** (#10, #18; `issue-10-firefly`, `8f8dd92`).
  - It comes from 21 to 3 h: a small light drifting near the cat, blinking about half the time,
    never landing.
  - Its light is not dimmed by the night lighting, and it draws 15 frames/s.
  - The cat watches it and bats at it when it comes within reach; it always gets away. Its
    weight is 0.14 late at night.
- **A snail visits when it is damp** (#10, #18; `issue-10-more-animations`, `5db26dd`).
  - It comes from 19 to 9 h, glides in 25–70 cm at 3.5 cm/s and stops to feel about.
  - A cat within 22 cm, a paw or the pointer sends it into its shell, and it comes out again
    afterwards.
  - It is drawn at 2/5 of the cat's pixel size, so it stays small next to her.
  - The cat watches it for 8–16 s, sniffs it and pats it gently, then shakes the wet off her
    paw and licks it; the flehmen face may follow.
  - She now notices a visiting animal only once it is on the screen. A snail stays 2–3.5
    minutes, with a weight of 0.14 when it is damp.
- **Pixel cat: a real head shake, a flop and a bunny kick** (#10; `cf83fc8`, `5d9596d`).
  - Three gestures borrowed pictures meant for something else: the head shake played the
    ear-scratch strip, and rolling over and the bunny kick played the stretch.
  - New derived frames:
    - shake: the head a column back and forward, the ear tips a column further, at 14
      frames/s;
    - flop: flat out with the front paws reaching forward;
    - kick: flat out with the hind feet kicking.
  - Each plays only in its posture, so no flat picture flashes up while she still stands.
  - Turning her onto her back by flipping the picture was tried and dropped: at 50 px it cannot
    be read.
- **A butterfly visits** (#10; `issue-10-many-animations` part 2, `be09158`).
  - It comes from 10 to 17 h and flutters on a wavering, bobbing line near the cat. Now and
    then it lands on the taskbar or a title bar and basks for 5–16 s.
  - A cat or a paw within 30 cm, or the pointer, sends it off; after four frights, or when its
    time is up, it leaves the screen.
  - The cat follows it with her eyes and head, chatters, creeps closer while it sits, and bats
    at it when it comes down within reach; it always gets away. Its weight is 0.16 in the warm
    hours.
- **Six new gestures, and ear flicks in the pixel look** (#10, #18; `4deefcd`).
  - The gestures, each with a pose for the drawn cat, a pixel picture, a fitting reason and a
    long pause before it comes again:
    - a head tilt at a pointer that just stopped near her;
    - a blep, mostly after a wash;
    - a silent meow, when she wants attention and the person is not working;
    - flehmen, only after sniffing an icon, a cat or a hedgehog;
    - a paw shake;
    - a tail wrap.
  - `Brain::make` now routes only `PeekOver..=Swat` to `interact`, so kinds added later are not
    swallowed.
  - Measured over 8 hours: 6 bleps, 4 silent meows, 1 paw shake and 13 tail wraps.
  - The meeting test now samples 24 pairs instead of 6, because 6 fixed seeds happened to give
    only 3 distinct scenes.
- **Pixel cat: faces, derived poses, and hanging properly when held** (#10;
  `issue-10-many-animations` part 1, `23cace5`).
  - Before, the pixel look showed nothing in her face for blinks, yawns or a sneeze.
  - The new `cat/src/pixels.rs` finds each pack cat's eyes, nose and ear tips. It draws
    expressions over any frame (eyes shut, mouth open, a yawn, a blep, ears laid back) and
    builds new frames (kneading, a nod, a head tilt, a flicking tail tip).
  - Held by the scruff, she used to show the sitting picture turned a quarter. Now each pack
    cat has a drawn picture in its own colours: head up, the back half hanging, and the lower
    body swaying with the pendulum the body already simulates.
  - New clips: Knead, SitTail, Nod, Tilt and Held.
  - New examples `pixels` and `dump`; `film` takes VIEW/SHOTS/COLS, and `life` has a "held"
    scenario.
- **An invited guest waits until the screen is free** (#23; `c928e36`). "Invite a guest now"
  during a fullscreen film or game used to be dropped without a word.
- **The cat runs on her own when the wallpaper is only a window** (`ab6e671`). `--katze` handed
  her to any running Windmühle, also one started with `--fenster`, which never draws her. Now
  only a real wallpaper answers that it took her.
- **Guests come at night too** (#23; `7c303d1`). Hedgehogs prefer evening and night, robins
  the daylight.
- **The pointer shoos the visiting animals** (#18; `3dae4e8`). A hedgehog rolls up and a robin
  flies off; after three times the robin leaves for good.
- **Sounds for the newer gestures** (#10; `1078b13`). A synthesised sneeze, hiss and squeaking
  yawn replace the generic "Hmpf". They follow the sound switches, so they are silent by
  default; they were checked numerically but not listened to.
- **A reworked settings window** (#12, #28, #23; `issue-12-ui`, `829f08c`).
  - A side navigation with six pages (Wallpaper, Look, Sound, Changing, Cat, System) replaces
    the tabs.
  - The page design:
    - rounded cards;
    - switches instead of tick boxes;
    - flat drop-downs, buttons and fields with hover and focus states;
    - a footer with the status and Start/Stop;
    - a larger gallery (256×144 sources) with group headers.
  - It is still made of ordinary Win32 controls, so the keyboard and screen readers keep
    working. High contrast falls back to native painting, and dark mode, both languages and
    DPI scaling are kept. `launcher_colors.rs` became `launcher_widgets.rs`.
  - The ignored test `launcher_shots.rs` renders the window off-screen to PNGs
    (`WINDMILL_SHOTS=<dir>`).
  - The Cat page has the personality choice (#28) and, before installation, "Cat on the
    desktop" (#23).
- **Envy** (#11; `27ad9eb`). A cat who knows another and wants attention may watch a play
  session with a lashing tail, then push in or turn her back, offended; at most once an hour.
- **Guests: neighbour cats, strangers, a hedgehog and a robin** (#23; `issue-23-guests`,
  `a263afc`).
  - Guests walk in through the edge of the screen, meet the cat who lives here, and walk out
    again.
  - Three neighbour cats come back and are remembered through the bonds; a stranger comes now
    and then. The hedgehog prefers the evening and the robin the daytime.
  - `cat/guest.rs` has the schedule and the welcome rules (switch, fullscreen, locked, basket,
    idle, quiet hours). `critter.rs` and `critter_art.rs` hold the animals in hand-drawn pixel
    art and the cat's Investigate and Birdwatch activities.
  - The tray menu has on/off, frequency and "invite now" (key `besuchshaeufigkeit`).
  - New examples: `visit` and `critters`.
- **Two Linux test fixes** (#9; `7e02ee0`).
  - The control test waits for the lock, which a process started by another test (the private
    Xvfb) held until its exec.
  - The resize test no longer expects many colours from the first Game of Life picture.
  - `CLAUDE.md` says how the shared simulations keep compiling on Linux.
- **Updates under the repository's new name** (#22; `issue-22-new-name`, `d7b7abb`). The check
  asks `live-desktop-wallpaper` first and falls back to the old name, so a version released now
  finds updates before and after the rename.
- **Linux shows the built-in animations** (#9; `issue-9-linux`, `79c1b9b`).
  - Eleven of the other fourteen built-ins now run; before, each fell back to the windmill.
  - Game of Life, flocking birds, double pendulums, Lorenz attractor, Fourier epicycles, solar
    system and parkour runner compile from the Windows files (`scenes/sims.rs`,
    `scenes/parkour.rs`) against a shim (`linux/shared/`), with OpenGL or the software
    rasterizer.
  - Mandelbrot, sky, aurora and plasma are GLSL ports and need a GPU.
  - The settings window has thumbnails and live previews of the simulations.
  - The OpenGL tests used to be skipped in CI. They now run on Mesa in a private Xvfb, and CI
    fails if OpenGL is missing (`WINDMILL_REQUIRE_GL`).
  - Still missing: reaction-diffusion, the sound spectrum and the cat house.

### 2026-12-09

- **A paw that looks like hers** (#25; `issue-25-swat-paw`, `454de09`). The swipe was a thick
  outlined bar sticking out of the sitting picture. She now turns side-on and lifts her own
  front leg, in her colours. It is used for the swat, the close button and the desktop icons.
- **The parkour runner sprints** (#26; `issue-26-parkour-sprint`, `34728b4`, `6aca7ca`).
  - **Speed:**
    - about 112 units/s at the normal tempo (1.2: 55, and 77 at its fast setting), building
      up to a full sprint on long roofs;
    - jumps keep their speed, and slides and wall kicks no longer brake;
    - she can take off straight out of a landing or a roll.
  - **Wall kicks work:** touching the wall on the way up counted as a failed jump.
  - **Animation:** the lean follows speed and acceleration. New moves: a glance over the
    shoulder, a lazy vault, a stretched somersault and a second slide. Limbs blend round a
    fixed side, so they cannot jump across.
  - **Picture:**
    - sun, moon, clouds and skyline are back to about their 1.2 size;
    - the camera no longer jolts on landings;
    - speed lines only show at the top of a sprint.
  - **Tests** run every tempo, several frame rates and many seeds; `WM_PARKOUR_PNG` renders
    moves frame by frame. `34728b4` was an unfinished state handed over to a cloud session.
- **The cat plays with windows, desktop icons and the pointer** (#25, closed;
  `issue-25-cat-interactions`, `da20679`).
  - Eight things with windows: peek over, hang and pull up, slide down, scratch the frame, tap
    at the close button, ride, hop off, wonder.
  - Five with desktop icons: sniff, paw, sit, stalk, bat the recycle bin.
  - Five with the pointer: stalk, chase, rub, wait for attention, swat.
  - The swat may really move the pointer, 40 to 120 px. A pure, tested function
    (`cat/src/pointer.rs`) decides, and refuses whenever something speaks against it or cannot
    be found out:
    - a button held, the pointer moving, or recent typing;
    - fullscreen, a game or a presentation;
    - a remote session;
    - camera, microphone or screen capture in use;
    - the pointer hidden or captured;
    - a screen reader;
    - the cooldown, or the setting off.
  - The swat is on by default, switched in her menu, and explained the first time.
  - Desktop icon positions are read through the shell's COM interface every 30 s, read only.
- **A calmer cat, personalities and a long deep sleep** (#28; `issue-28-calm-cat`, `c989795`).
  - **Why:** the cat moved far too much. A rest was marked "just done" the moment it started,
    so almost anything interrupted it.
  - **Rest:** resting now holds unless something happens, and after a trip she stays put for a
    time that depends on her personality.
  - **Personalities:** `charakter` = faul, ruhig, neugierig, verspielt, wild or zufall, chosen
    in her menu; calm by default.
  - **Deep sleep:** many minutes with slow breathing, ear flicks, paw twitches, a soft purr or
    snore and "z z z" at a low frame rate. She wakes by herself, or when called, touched,
    offered a toy or treat, or when a window is pushed onto her.
  - **Measured** over 8 cats × 8 h, per hour:

    | Personality | Moving | Trips | Asleep |
    | --- | --- | --- | --- |
    | before | 146 s | 27 | 7 min |
    | lazy | 7 s | 1 | 37 min |
    | calm | 45 s | 6 | 10 min |
    | curious | 102 s | 13 | 7 min |
    | playful | 100 s | 15 | 7 min |
    | lively | 119 s | 21 | 6 min |
    | random | 57 s | 7 | 9 min |
- **Desktop cats and cat house cats look the same** (#24; `issue-24-same-cats`, `ce3c320`,
  `6e20856`).
  - Everything that decides a cat's look is in `cat/src/sprites.rs`. The house residents wear
    the menu's coats (`HOUSE_COATS`), and frame choice and animation speed come from one
    function.
  - She casts the room's shadow, and dims at night only while the cat house wallpaper runs.
  - Her size stays DPI-based; the room keeps its own zoom, which remains open in #24.
  - New: the example `twins`, `WM_CATHOUSE_PNG`, and a screenshot in `docs/KATZE.md`.
- **The language comes from the system without asking** (#17; `issue-17-system-language`,
  `b8cb0dd`). The first-run question is gone on Windows and Linux; the language can still be
  changed in the settings window.

## 1.3.0 (released 2026-12-09)

Tag `v1.3.0` points to `7ee3fae`. Versions 1.3.0-preview.1 to .3 were set for local tests only
and not published.

### 2026-12-09

- **A Linux tray test waits for the bus** (`7ee3fae`). The check right after dropping the tray
  failed in CI now and then.
- **Windmühle 1.3.0** (`release-1.3.0`, `4306bc8`): the version number and the release notes.
- **Fixes from the pre-release review** (`a37d8bf`):
  - the parkour course starts over after about a day, instead of freezing from f32 rounding;
  - a quiet update download that failed is tried again, and switching auto-install off cancels
    a waiting one;
  - the cat menu's design choice now reaches the wallpaper;
  - the wallpaper no longer waits on a standalone cat that has a dialog open;
  - a cat switched off while starting leaves, and a desk without monitors is ignored.
- **The cat is on by default inside the wallpaper, and updates install themselves** (#23, #19;
  `issue-23-cat-default`, `9926023`).
  - The cat runs as a thread of the wallpaper unless switched off (`aktiv` in `katze.ini`).
    There is no second tray icon; the wallpaper's menu opens hers.
  - Without a wallpaper, `--katze` still runs her on her own, and a wallpaper started later
    takes her in.
  - A new version found by the installed wallpaper is installed without asking
    (`updates_installieren`, on by default): once per version, and not over exclusive
    fullscreen. A failed install restarts the old version.
- **She no longer slides or peeks upside down** (#20; `2fc341d`). The picture was mirrored
  before it was turned upright, which swaps head and tail. Half of all slides and every peek to
  the left showed her on her head.
- **Toys stay when picked from the menu** (#29; `issue-29-toys`, `c4edbef`).
  - **Why:** the host took any new input with an unchanged pointer for a key press, which a
    mouse reporting many times per pixel causes all the time, and typing ends play.
  - **Fix:** `cat/src/typing.rs` now needs a mouse that has been quiet for 0.6 s and two
    key-like inputs within 2 s; still no key is ever looked at. A fresh toy stays at least 3 s.

### 2026-12-08

- **The Linux port, step by step** (#9; the `issue-9-linux-*` branches). Newest first:
  - **Windmill sound and scaling** (`ed16e87`):
    - the windmill plays its notes through libpulse-simple (`dlopen`), with the stream open
      only while something plays;
    - voice mixing and the master volume moved to the shared `mixing.rs`;
    - the scale comes from Xft.dpi, and the clock includes time asleep.
  - **User shaders** (`e94e31a`, `94c72ec`):
    - Shadertoy GLSL compiles directly (GLSL ES 3.00), and simple HLSL through a few
      definitions;
    - audio inputs are silent;
    - a shader that does not compile reports the driver's message, and the windmill is shown;
    - scenes can ask for the pointer (`maus`).
  - **The settings window** (`bacfddb`): a port of the Windows launcher with the same 920×640
    layout, texts and tabs.
    - It draws in its own x11rb window, on a software canvas, with text through swash, in light
      and dark.
    - It writes `wallpaper.ini` and reloads the running wallpaper over the control socket.
    - File dialogs come from zenity, and the live preview shows the windmill and pictures.
    - The follow-ups made it complete:
      - category editing (`2585ae9`);
      - drag and drop, including files from a file manager over XDND (`7b4714c`);
      - pasting with Ctrl+V and Shift+Insert (`07fcf54`).
  - **Library previews** (`8ca5098`). The windmill is rendered and pictures are scaled down.
    Videos use their preview picture or `gst-video-thumbnailer`. The previews are made on a
    helper thread and cached.
  - **Install and uninstall for the current user** (`853012b`):
    - the program goes to `~/.local/bin`, with an application entry, icon and autostart, and
      the embedded GNOME Shell extension is switched on;
    - uninstalling removes all of it and the settings.
  - **Sound gives way to other programs** (`be0877e`):
    - libpulse (also served by PipeWire) is subscribed to playback streams, so nothing polls;
    - a running stream counts however quiet it is, but corked and muted ones do not;
    - the sound returns 3 s after the last stream.
  - **Video wallpapers** (`d4986c6`):
    - GStreamer is loaded with `dlopen`, so the program starts without it;
    - pictures reach the GPU as DMABufs (zero copy) or uploaded planes, and monitors share one
      player per file;
    - a missing codec is named with the packages to install;
    - 1080p30 H.264 on an Intel UHD 620 takes 5.9 % of a core.
  - **Quit with the X server** (`d771575`). A lost X connection left the socket readable
    forever, so the loop spun at a full core.
  - **Tray icon and global hotkeys** (`b08308a`): the tray has the menu of the Windows tray.
  - **Pause rules and covered monitors** (`194c089`):
    - locked screen, display off, remote session, battery, listed programs, covered monitors,
      and the desktop sound rules;
    - the GNOME extension reports covered monitors over D-Bus.
  - **Playlists, schedule and folder slideshows** (`0b0d2ff`): the rules moved out of the
    Windows app into the shared `rotate.rs`.
  - **Pictures** (`215ba3c`): GIF, HEIC, and handing still pictures to the desktop background.
  - **Engine foundation** (`260a776`, with a test race fixed in `083b979`):
    - one window per monitor and the wallpaper chosen as on Windows;
    - crossfade, live reload, monitor changes and an event-driven loop (a still picture costs
      no CPU);
    - a scene trait and a small GPU API;
    - a single instance with a control socket;
    - fit modes and frame pacing moved to shared modules, and the language follows the locale.
  - **Behind the desktop icons on GNOME** (`98feab3`). The "below" state lifted the window over
    the icon window (DING). The program now asks to be lowered (`_NET_RESTACK_WINDOW`), and a
    small GNOME Shell extension does it on every restack.
  - **Drawing on the GPU** (`f545eb5`): OpenGL ES 2 through EGL, loaded at run time, with the
    software rasterizer as the fallback (`WINDMILL_SOFTWARE=1` forces it). On an i5-8265U with
    UHD 620: 38 % of a core at 24 fps before, 2.8 % at 30 fps after.
  - **Clicks on the cat's silhouette, and faster drawing** (`498022f`):
    - the input shape had been her whole rectangle, and on XWayland she probably never saw the
      pointer;
    - the wallpaper blends with SSE2 and AVX2: 14.7 → 11.4 ms per frame, 52 → 38 % of a core.
  - **Vignette in shared memory** (`38056d4`): the overlay is blended while the frame goes into
    the MIT-SHM segment. 17 % of a core at 24 fps in Xvfb.
  - **The cat no longer stalls at walk links, and frames go through shared memory**
    (`0db102b`):
    - `body.rs` only took the next path link at speeds below 30, so she stood at a window's
      foot for minutes in 51 of 60 seeds; Windows benefits too;
    - frames go through MIT-SHM: 8–10 ms instead of 13–21;
    - a cap of 24 fps.
  - **A 45× faster software rasterizer** (`f851747`). It is now a span rasterizer with cached
    static layers and an SSE2 overlay: 1060 → 13 ms per frame at 1920×1080. `cros-codecs` became
    a Windows-only dependency.
  - **The windmill wallpaper on X11** (`1fd3304`): a software rasterizer for the meshes of
    `mesh.rs` in one desktop-type window per monitor, with autostart entries.
  - **The first Linux cat** (`c5d597d`, CI `c581c45`):
    - x11rb as a Linux-only dependency;
    - RandR monitors, windows in stacking order with frame extents, pointer and idle time;
    - an ARGB override-redirect window that is click-through (XShape) except over her;
    - settings in `$XDG_CONFIG_HOME/windmill`.
  - **A Linux CI job** (`74e425d`). Library group names became portable: `Path::file_name` did
    not split `\` on Linux.
  - **Agent notes** (`cbcd6de`, `5b768e8`). `CLAUDE.md` came from `claude/cat-work-1` and was
    extended with:
    - one integration branch;
    - looking for existing branches first;
    - the dependency rule (none new on Windows, crates allowed for Linux only);
    - the commit identity.
- **Perception, bonds, first meetings and the scene map** (#11; `issue-11-social-merge`,
  `5208cb7`). The old `social.rs` became `encounter.rs`. `social.rs`, `group.rs` and `scene.rs`
  came from `claude/cat-work-1`, and each cat in the host sees the others as peers. Not taken:
  `antics.rs` and that branch's dark mode.
- **The toy mouse and the cardboard box** (#18; `issue-18-toys`, `dd1c79a`): a mouse that
  skitters away, and a box to sit in.
- **Nine new cat behaviours** (#10; `issue-10-behaviours`):
  - `e78d842`: yawn, slow blink, dust mote, tail flick and awake kneading, chosen by the
    utility system with cooldowns;
  - `b9bd6e1`: wiggle, doze, tap and scoot.
- **Parkour runner** (#21):
  - **Wall run, front flip, vault variants (kong, speed, dive) and a tucked jump**
    (`issue-21-parkour-moves`, `c2d05b6`). The pace drifts between 0.88× and 1.14×, she
    squashes on landings, and pops and limb flips are gone. Tests check that she never
    teleports.
  - **Smaller, smooth scrolling, no rain, a runner who flows** (`0e94858`, version
    1.3.0-preview.3). There are twice as many rows on screen. She is drawn between physics
    steps, and the camera snaps to whole pixels. Ledge grabs went from about 2000 to under 40
    on the test runs.
  - **A readable head, and settings** (`issue-21-settings`, `33d65ef`): `parkour_tempo`,
    `parkour_thema` and `parkour_seed`.
- **Library: drag pictures onto category headers** (#16; `issue-16-dragdrop`, `20df2ea`,
  `f1973a7`). A dropped entry moves into the category; a drop elsewhere takes it out.
- **A shorter update checkbox label** (#12; `issue-12-ui-polish`, `39b6fa3`), so it is not
  clipped.
- **Updates in the background** (#19; `c822223`, `2e2da88`).
  - The download runs on a helper thread, and the tray says so.
  - A wallpaper that runs for days looks again every 12 hours.
  - Metered connections wait (`GetNetworkConnectivityHint`).
  - The balloon comes once per version (`updates_gemeldet`).
  - The System tab has "Look for updates now".
  - Failed checks are logged.
  - Version 1.3.0-preview.2.
- **English documentation** (#8; `issue-8-english`, `ce779d8`; `issue-8-comments`, `51f4156`).
  The README is English first, with a German summary, and the labels were checked against the
  code. `docs/github-about.md` is new, and the last German code comments are translated.

### 2026-12-07

- **Version 1.3.0-preview.1** for local testing (`2e97ded`).
- **Parkour polish** (#21; `issue-21-polish`, `64e1f21`).
  - The figure is 1.3× larger, with wall kicks, double jumps and fall-and-get-up.
  - New: birds, plane lights, speed lines, a landing shake and night rain.
  - Passability is unchanged, because the planner uses the same physics.
- **Random cat slide down the screen** (#20; `issue-20-slide`, `4e2476a`).
  - Scheduling, four variants, a scratch trail and the sound are in `cat/src/slide.rs` and
    `voice.rs`; the host part is in `katze/slide.rs`.
  - It is off over fullscreen apps by default, and never runs over exclusive fullscreen.
- **User categories in the library** (#16 part 3; `issue-16-usercats`, `ee81d15`). They are
  stored as `kategorie = Name | value | ...` lines, each its own group before the automatic
  ones. The context menu can rename, delete and play.
- **Preview versions option and a one-time hint** (#19; `issue-19-rest`, `0428dd3`):
  `updates_vorschau`, and `updates_hinweis` for installs with the check off.
- **The cat house: she moves in at a loose end** (#14; `6b7a995`).
  - She used to vanish into the house whenever a 30 s timer ran out: out of a nap, a meal, a
    game or the user's hands.
  - Now she moves in only while resting, strolling, watching, sulking, grooming, stretching,
    shaking or basking, never asleep.
  - After a call she stays out for 4–10 minutes.
- **The parkour runner, first version** (#21; `issue-21-parkour`, `cbacee3`):
  - a chunked, seeded rooftop generator with gaps that can always be passed;
  - fixed-step physics with a look-ahead AI;
  - procedural limbs, a parallax skyline, three themes and dust puffs.
- **Collapsible library groups** (#16 part 2; `issue-16-categories`, `b0d210f`): one group per
  source and per added folder, with item counts. Folded groups are remembered
  (`zugeklappt`).
- **The installer language** (#17; `issue-17-language`, `f1f407a`). Install, update and
  uninstall work in German and English.
- **The dragon flees when its window is moved or resized** (#15; `issue-15-dragon`,
  `38dbca2`).
- **Dark mode** (#13; `issue-13-dark`, `e8c4dd7`): a design choice in the cat's menu, and
  dark edit fields and combo boxes.
- **The folder list has a Remove button** (#16 part 1; `issue-16-folders`, `c700f7b`,
  `3906a66`).
- **The update check is on by default, at every start** (#19; `33022c9`).

### 2026-12-06

- **The winget manifest** has the checksum of the published 1.2.0 exe (`c49e7ad`).

## 1.2.0 (released 2026-12-06)

Previews 1 to 8 were published from 2026-12-02 to 2026-12-04. The engine work of 2026-12-02
was done on the branch `wallpaper-engine`, and the cat on `katze`.

### 2026-12-06

- **Windmühle 1.2.0** (`2ecccde`): the version, and release notes that cover the cat, the cat
  house and the fixes since the previews.
- **No window titles in the log** (`d7dd2a4`). The "monitor rests" line logged the covering
  window's title, which can show what someone reads; now only the class is kept. A video
  without sound is now named as such instead of logged as a failure.

### 2026-12-04

- **No cut-off or popping cats at the house doors** (`f770599`). The clip box was 4 px wider
  than the wall, and she switched in front or behind at the wrong moment. Walk distances now
  come from the walk sprites' real extent.
- **Preview 8** (`fdfced5`, `0738dbb`):
  - muting for other programs' sound watches active streams on every playback device, with a
    3 s hold;
  - dark mode gets dark tab panels, readable checkbox labels and dark drop-downs
    (`launcher_colors.rs`).
- **Preview 7** (`e2fbb49`, `4d9a4aa`; #8, #10, #11, #12, #13, #14, #15):
  - companion cats and their social memory (`cat/src/social.rs`);
  - twelve short gestures (`gesture.rs`);
  - a visiting pixel dragon (`cat/src/dragon.rs`, `katze/dragon.rs`);
  - a better hand-off to the cat house (`house_protocol.rs`);
  - light, dark or system design (`theme.rs`);
  - in the settings window: search, favourites, a silent live preview
    (`launcher_preview.rs`), playlist ordering and a clickable monitor arrangement;
  - translated documentation.

### 2026-12-03

- **The desktop cat can live in the cat house** (#14; `e78a8d5`). Drawing is handed to the
  wallpaper through a session-local lease (`house_link.rs`, `house_guest.rs`,
  `house_protocol.rs`). The cat process keeps her mood, treats, memory and AI, and a cached
  light field is shared by the room, the cats and the effects.
- **A review round** (branches `audit-*`, merged into `audit`):
  - **Local AI data stays on this PC** (`85064bb`).
    - WinHTTP runs without a proxy or redirects, to a loopback address only.
    - Ollama cloud models are refused.
    - Stale jobs are dropped by generation.
    - Every HTTP request counts toward the hourly limit and is logged in `ki.log`.
  - **Timed media follow the frame rate and battery caps** (`12fb873`): own-decoder videos and
    GIFs. The audio thread wakes on the first PCM.
  - **MP4 edit lists** are honoured, or the file is left to Media Foundation (`5791f42`).
  - **The updater** (`8922605`): SemVer comparison with previews, and an atomic exe swap with
    rollback. The build script stops both copies.
  - **Settings** (`afd77fb`): the folder slideshow no longer restarts; settings are written
    atomically, and no exit save goes over a newer file.
  - **Non-finite `katze.ini` numbers are rejected**, and cats leaving the house are capped at
    the wanted count (`8611a48`).
  - **The video player** (`e813c4e`): its cache knows whether sound is on, errors are sticky,
    and HEVC falls back to Media Foundation.
  - **The windmill no longer skips a hit** after a direction change or a resize (`252aab8`,
    `core/`).
  - **Windows' own wallpaper is restored by monitor id**, and fit changes apply at once
    (`1d759d7`).
- **The cat in pixel art, visiting cats and the cat house wallpaper** (`e7522e3`).
  - She wears the six cats of LuizMelo's Pet Cats Pack (CC0); `aussehen=fell` brings back the
    drawn cat. A small PNG decoder keeps the crate free of dependencies.
  - Another cat drops by every 25–70 minutes.
  - **The "Katzenhaus" wallpaper:** a pixel room that follows the time of day, with a cat tree,
    a lamp, three houses and two to four of the six cats.
  - **Fixes:**
    - she stayed hidden while Wallpaper Alive's invisible window made Windows report "busy";
    - she froze every 3 s while her sound was on;
    - she ran away after any click.
  - CPU went from about 25 % to about 1 % of a core.
- **Smooth animations** (`98ee68f`).
  - Each monitor is paced on its own vertical blanks.
  - "Bildrate" became a general setting.
  - The audio session check runs on its own thread (25 % of a core → almost nothing).
  - The Mandelbrot zoom loops endlessly (a Misiurewicz point, computed by perturbation).
  - The statistics show frame times.
- **The desktop cat arrives** (branch `katze`, `e827c78` to `67f54c6`).
  - **Renderer** (`e827c78`): the crate `windmill-cat` has no dependencies. The cat is
    procedural, built of round cones in a skeleton, with fur, coat patterns and a pseudo-3D
    light, in premultiplied BGRA.
  - **Animation, the desktop map, way finding, body physics, mood, toys and voice**
    (`12170e9`):
    - gaits matched to speed;
    - platforms from window tops and taskbars, with jump, climb and walk links;
    - jumps, climbing, falling, and riding moved windows;
    - needs, affection and hurt;
    - a feather, a laser dot, a ball of wool and treats;
    - synthesised meows, trills and purring.
  - **Behaviour by a utility AI, play, petting and the whole simulation** (`5de51b8`).
  - **The Windows process** (`46498d3`, `--katze`):
    - layered topmost windows, a live desktop map, and idle and key timing (never which key);
    - her own tray icon and menu, stereo sound that yields, autostart, a hotkey and hot reload
      of `katze.ini`;
    - an optional AI in stages: Ollama for mood and thought bubbles, a local vision crop, and
      Claude for talking, with the key kept by DPAPI.
  - **`docs/KATZE.md`** (`baeec6b`). The AI stays quiet after ten minutes without input.
  - **The AI model is chosen again when the settings change** (`67f54c6`).
- **Preview 5: videos at their full frame rate** (`aaacb01`).
  - A frame that was due right on time was skipped, so a 30 fps video showed 7.7 frames/s on
    two monitors.
  - Decoding ahead now goes on until the next presentation frame is there.
  - Videos lock to a monitor's vertical blanks (`VBlankClock`).

### 2026-12-02

- **Preview 4: the settings window reworked** (`4c60ac3`).
  - One wallpaper or a playlist, and the monitors as buttons.
  - While the wallpaper runs, every change applies live, and the main button reads "Fertig".
- **Preview 3: the clicked wallpaper wins over the playlist** (`21293fa`), with a visible
  selection.
- **The cat plan** (`e049e30`, `docs/ZUKUNFT-KATZE.md`): a performance budget, staying in the
  background, play and sulking.
- **Preview 2: fixes from the live tests** (`d860bfa`).
  - A launcher busy loop kept a core at 100 % and starved repaints.
  - Frame pacing skipped every other wake-up (33 instead of 60 frames/s).
  - The playlist is checked every 2 s, because still images draw no frames.
  - Windows' fit setting is saved and restored.
- **GitHub Actions** (`5271879`, `25f12e0`, `dd56d46`, `74b3b5e`). CI runs on every push, and
  release drafts are made on version tags; preview tags are left alone. Also new: the winget
  manifests and `packaging/SIGNING.md`.
- **Preview 1** (`584bea4`, `dc5c512`). Surfaces never take the focus, and there are live and
  off-screen tests. The README and notes cover 1.2.0. Measurements are only compared under
  the same conditions.
- **Fixed busy loops, and shared resources** (`5271879`, `b280368`):
  - pacing now compares with the current time and waits on the swap chain;
  - only new video frames count;
  - decoders and picture textures are shared across monitors;
  - sound is the video clock.
- **Settings window 1.2** (`ce3d177`, `thumbs.rs`): a preview gallery with playlist ticks, drag
  and drop, tabs and an English interface; version 1.2.0.
- **Efficiency** (`3bada89`): exact video pacing, batched draws, a waitable swap chain, and
  soft shaders at half resolution.
- **The engine groundwork for 1.2** (`7fced07`):
  - one D3D11 device (`gpu.rs`), with OpenGL only for GLSL shaders;
  - scenes per monitor (same, each or spanned) and crossfades;
  - its own H.264 decoder next to HEVC (`dxva.rs`);
  - a WASAPI mixer for video sound, other programs' sound and the loopback spectrum
    (`sound.rs`);
  - HLSL and GLSL shaders, and nine new simulations;
  - pause rules, playlist, schedule, hotkeys and device-loss recovery;
  - the Windows 11 24H2 desktop layer;
  - Wallpaper Engine, Lively and own folders in the library;
  - the update check (`update.rs`).

## 1.1.0 (released 2026-12-02)

### 2026-12-02

- **Its own HEVC decoder on the GPU** (`f0a2a04`). Windows only plays HEVC with an extension
  that is not free everywhere. The engine now drives the GPU's H.265 decoder through DXVA:
  - `mp4.rs` reads the tracks;
  - parsing comes from ChromeOS cros-codecs (BSD-3-Clause);
  - `dxva.rs` keeps the decoded picture buffer per H.265 8.3.2.

  A 4K30 HEVC video takes about 6 % of a core and 59 MB.
- **Only the wallpaper engine on this line** (`f5742c6`, branch `wallpaper-engine`): `core/` and
  `wallpaper/`. The browser view, the C interface and the machine code stay on `main`.
- **A wallpaper engine** (`d76be6a`):
  - videos through the Media Foundation Media Engine with hardware decoding into a DXGI swap
    chain;
  - pictures and GIFs through WIC;
  - Wallpaper Alive's Steam Workshop items played in place.

  Measured at 2560×1440: a picture 0.2 %, a GIF 0.8 %, 1080p video about 2 %, and 4K60 video
  9–14 % of a core.

## 1.0.0 (released 2026-12-01)

### 2026-12-01

- **Release 1.0.0** (`d55feff`).
  - Without arguments, the program opens a settings window.
  - "Starten" installs per user without admin rights: the Start menu, autostart and Apps &
    Features. Changes apply live.
  - `build.rs` embeds the icon, manifest and version info.
- **Retrying when the desktop is not ready at start** (`f098f38`), as with an autostart before
  Explorer.
- **Ignoring windows maximized on another monitor** (`c42ee73`). Their invisible resize border
  overlapped the next monitor and kept the wallpaper resting.
- **Progress display** (`dd68306`, `df331ea`, `5f9df6a`).
  - Points grow with each hit, then go through purple rounds, a green core and a red blessing.
  - The clock goes on while nothing is drawn.
  - `--stunden H` is for trying it out.
- **The Windows wallpaper** (`17d5a9d`). The native windmill draws behind the desktop icons, in
  Win32 and OpenGL 1.1 (`mesh.rs`).
  - It has a tray menu and INI settings.
  - Pacing uses the monitor's refresh, at about 4 % of a core.
  - It rests under maximized or fullscreen windows and while the PC is locked.

## Before 1.0

### 2026-12-01

- **Nine switchable styles, a faster renderer and finer controls** (PR #2, branch `styles`,
  `cb3c13a`). Klassik, Aurora, Tinte, Neon and Minimal, plus the experimental Fadenkunst,
  Kosmos, Kaleidoskop and Oszilloskop.
- **A portable Rust core with a browser debug view** (PR #1, branch `rust-core`, `7a254f5`):
  - `core/` holds the simulation, with tests for the invariants from the proof;
  - `ffi/` is the C interface;
  - `web/` is the debug view;
  - the machine code version moved to `maschinencode/`.

### 2026-11-28

- **The windmill simulation (IMO 2011, problem 2) in hand-written x86-64 machine code**
  (`32ba9f2`, tag `maschinencode-v1`).

## Other branches

### `main`: the browser view and the C interface

`main` split from the engine's line on 2026-12-01 (after `55028f7`). It keeps the older layout
with the browser debug view, the C interface and the machine code.

- 2026-12-10: PR #30 was merged.
- 2026-12-09:
  - **The tenth style, "Aquarell"** (`8e526e0`): watercolour on rough paper, with hits drawn as
    pigment drops. It exists only in the web view.
  - **Five simulation bugs fixed, with 20+ tests** (`34ea1d0`):
    1. `compute_next` after a resize, an added point or a direction change;
    2. non-finite sizes and margins;
    3. a 7× faster collinearity check;
    4. `HitEvent.time` clamped to `dt`;
    5. an angle tolerance that grows with the angle.

    `v1.2` has its own fix for the first one (`252aab8`), but not the others.
  - English README, CI (`ad22ca1`, `c107240`).
- 2026-12-03: agent notes and the `future` issue template (`c6642b7`).

### `claude/cat-work-1`: not merged

Work done in parallel to `v1.2` on 2026-12-03, partly duplicated there:

- dark mode;
- several animals with perception, bonds and first meetings;
- the cat scene map;
- five behaviours;
- English docs.

Perception, bonds and the scene map were ported to `v1.2` on 2026-12-08 (`5208cb7`). The rest
is superseded by `v1.2`'s own versions.
