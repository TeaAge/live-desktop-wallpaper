# Future plan: a cat on the desktop

A cat lives on the screen. She walks along the taskbar and window edges, sleeps on windows that
have not moved for a while, and moves between monitors. You can play with her, and she has a
mind of her own: if you ignore her for a long time, she gets offended. Optionally, AI can help
her “understand” what is happening and respond to it.

Three principles:

- **She stays in the background.** The cat is company, not a distraction. She stays near the
  edges, never interrupts work, and does not impose herself (section 4).
- **She may use more resources than the wallpaper.** Lively movement matters more here than
  the last percent of CPU (section 3). When she is not visible, she uses no resources.
- **You can play with her, and she remembers how you treat her** (sections 5 and 6).

This document was the plan. It has since been implemented; see [KATZE.md](KATZE.md) for how
to use the cat. Differences from the plan (German labels are quoted with the English label in parentheses):

- Instead of DirectComposition per monitor, a custom software renderer (the `windmill-cat`
  crate, with no dependencies) draws into a small window fitted around the cat, displayed with
  `UpdateLayeredWindow`. The cat runs as a separate process (`--katze`), so the wallpaper
  remains just as efficient and can run without her.
- Her body is a 3D skeleton of soft shapes with a fur pattern, highlights, and shadows, rather
  than a 2D mesh. There are no sprite-sheet skins; instead, she has nine coat types and a
  unique pattern generated from her seed.

## 1. Where the cat lives

The engine's wallpaper layer sits **behind** windows. A cat sitting on windows must be **in
front** of them, so she gets her own layer:

- One borderless window per monitor, `WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW |
  WS_EX_NOACTIVATE | WS_EX_TOPMOST`. It is transparent, clicks pass through, and it does not
  appear in the taskbar or Alt+Tab.
- Rendering uses DirectComposition and a swap chain with an alpha channel
  (`DXGI_ALPHA_MODE_PREMULTIPLIED`), on the same D3D11 device as the engine. Only the small
  area around the cat is redrawn, not the whole monitor.
- To let the cat be clicked (“petted”), `WS_EX_TRANSPARENT` is cleared only within her
  outline. A hit test on each mouse movement checks whether the pointer is over her.
- In fullscreen (games, videos), the cat hides or sleeps in a corner. The existing occlusion
  detection is sufficient for this.

## 2. The world as the cat sees it

Once per second, and immediately on window events (`SetWinEventHook` is already available),
a simple map of platforms is built:

- **Taskbar**: ground on every monitor.
- **Windows**: the top edge is a platform (title bar), and the side edges can be climbed.
  Z-order determines which edge is visible. Occluded parts are clipped from the map using the
  same regions as occlusion detection.
- **Monitor boundaries**: transitions to neighboring monitors are routes when the monitors
  are adjacent (from `EnumDisplayMonitors`). At different heights, the cat jumps.
- **Mouse pointer**: a toy. Its position comes from `GetCursorPos`, queried only while the cat
  is awake.

Windows move: if the cat is standing on a window that moves, she moves with it. If it is
closed or minimized, she falls with a brief startled animation.

## 3. Movement and animation

- **Physics**: simple 2D physics in Rust (gravity, jump arcs, precomputed landing point). No
  library is required.
- **Pathfinding**: a graph over the platforms (edges for walking, jumping, climbing, falling),
  with A* to the goal. Recomputed only when the map changes.
- **Animation**: skeletal animation (bones with joint angles) instead of many individual
  frames. It uses little memory, stays smooth at any size, and lets the head and tail respond
  independently, e.g. when the head follows the pointer. The existing mesh system renders
  soft, antialiased shapes. Sprite sheets for custom “cat skins” are another option.
- **Frame rate**: the monitor's full rate while playing (up to 144 frames/s), 60 while
  walking, 30 while sitting and breathing or wagging her tail, 10 while asleep (slow breathing).

### Performance: lively over frugal

Unlike the wallpaper, the cat may use noticeable resources so that she feels lifelike:

- **Budget**: up to about 5% of one CPU core and a little GPU while she is awake and visible.
  This allows more skeleton bones, soft deformation while walking and jumping, a fur shader
  with highlights and wind, shadows on windows and the taskbar, and finer physics (tail and
  ears as spring chains).
- **Zero when unseen**: in fullscreen, while locked, with the display off, or during Remote
  Desktop, nothing is rendered or simulated. The wallpaper's pause logic also applies; on
  return, a timer catches up on elapsed time.
- **Separate from the wallpaper**: the cat has her own budget. The wallpaper remains as
  efficient as before, even while she moves. On battery, budgets are halved.
- **Adjustable**: „Qualität“ (Quality) low, medium, high. Low matches the original plan (almost 0% while
  sitting); high uses the full budget.

## 4. Behavior (without AI)

Each second, a **utility AI** chooses what the cat “wants” most. Each activity gets a score
based on her needs (energy, curiosity, playfulness, desire for attention) and the situation:

| Activity | Score increases when… |
|---|---|
| Doze on the taskbar or at the screen edge | nothing is happening (the usual case) |
| Sleep on a title bar | a window has been still for a long time; low energy |
| Groom, stretch | nothing is happening |
| Watch the pointer | the mouse moves quickly; high playfulness |
| Invite you to play | it has been a while since playing; high playfulness; you are taking a break |
| Jump onto a window | a new window appears; high curiosity |
| Go to another monitor | the pointer is there, or she has not been there for a while |
| Watch you type | many keystrokes (frequency only, never content), from a safe distance |
| “Nudge” a window | very high playfulness (animation only; the window stays in place) |
| Sulk | she is offended (section 6) |

Needs change slowly through the day. The cat gets sleepier in the evening, which makes her
feel lifelike without seeming random.

### Staying in the background

The cat should be present without getting in the way. Most of the time she dozes, grooms, or
observes, staying small and near an edge:

- **Favorite spots** are the taskbar, screen edges, empty desktop areas, and title bars of
  windows that are not currently in use.
- **Never over your work**: she does not sit over the active window's content, where you type,
  or in front of videos. If a window moves over her, she gets up and moves aside.
- **Keep out of the way**: if the pointer approaches while you work (clicking, typing), she
  moves away instead of chasing it. Chasing happens only during play (section 5).
- **Quiet invitations**: when she wants to play, she sits near the pointer, looks at it, and
  wags her tail, at most every few hours. No thought bubbles in the middle of work, no sound,
  no notifications. She never invites you while you type or watch a game or video.
- **Hide completely**: a keyboard shortcut (e.g. Ctrl+Alt+K; Strg+Alt+K in the German interface) sends her to sleep until you call
  her again. This does not count as ignoring her.

Important: the cat **does not change anything**. She does not move windows, click anything, or
read content. Anything that looks like “playing with windows” is animation.

## 5. Playing with the cat

Play uses the mouse. The cat is clickable only where she is (section 1); elsewhere, clicks go
to windows as usual.

- **Start playing**: click the cat, accept her invitation (approach and click), or choose
  „Spielen“ (Play) in the tray menu. Clicking elsewhere, typing, or 30 seconds without movement ends
  play. The cat then returns to her spot.
- **Feather**: during play, a feather follows the pointer. The cat stalks, crouches, wiggles
  her hindquarters, and jumps. Quick zigzags excite her; slow movement in front of her nose
  makes her curious.
- **Laser pointer**: a red dot replaces the feather. The cat chases it along window edges and
  onto another monitor. She occasionally “catches” it; otherwise she gets frustrated, like
  real cats with laser pointers.
- **Throw a ball**: dragging the cat with the mouse button held and releasing throws a ball in
  that direction. It bounces off window edges and the taskbar using the physics from section 3;
  the cat runs after it and sometimes brings it back.
- **Petting**: move the pointer slowly along her back. She purrs, arches her back, or may roll
  over. Belly rubs may go well or end in a swat, depending on her mood.
- **Treats**: in the tray menu, at most a few per day. They help make up (section 6), but do
  not replace play.

The cat develops and remembers her own preferences over time (for example, preferring the
feather to the laser). After a long play session, she gets tired and sleeps for a while.

## 6. Mood: affection and offense

The cat remembers how you treat her. Two values are saved across restarts:

- **Affection** (0 to 100): increases through play, petting, and accepted invitations, and
  decreases very slowly. High affection makes her more cuddly and bolder: she sleeps closer
  to the pointer and invites you more often.
- **Offense** (0 to 100): increases when she is ignored and decreases with attention.

**What counts as ignoring her**: an invitation that gets no response and a long time without
any play. Only time when she is visible and you are at the computer counts. Time while the PC
is off, locked, in fullscreen, running a game, or she is hidden does not count. A long workday
without breaks therefore does not offend her; only missed invitations during breaks do.

**Stages**, each visible but never in the way:

| Stage | When (approximately) | How she shows it |
|---|---|---|
| Slightly annoyed | two or three ignored invitations | turns away, tail twitches, invites less often |
| Offended | ignored for a day | sits with her back to the pointer, ears pinned, ignores the first attempt to play, a short “Hmpf” |
| Sulking | ignored for several days | withdraws to another monitor or the edge of the taskbar, grooms pointedly, accepts petting only after several attempts |

**Making up**: keep trying. Playing, petting, or a treat gradually reduces offense. First she
softens (looks your way, comes a little closer), then all is forgiven, often with extra
purring. The greater her affection, the faster she forgives.

**Limits** keep it fun and avoid making you feel guilty:

- Offense is expressed only in body language. No messages or written reproaches (including
  through AI), no foreground sounds, and she never blocks anything.
- The most she does is sulk. She never runs away or disappears forever.
- A „Empfindlichkeit“ (Sensitivity) setting: off, relaxed, normal, diva. At “off”, she never gets offended.
- After a long absence (vacation, PC off for days), she is simply happy you are back.

## 7. With AI (optional, explicitly enabled)

Three levels, each independently controlled:

1. **Local, without screen content**: a small language model on your computer (for example via
   Ollama) receives only metadata: the time, how long the break has lasted, and which program
   is in the foreground (name only). It generates moods and, only during breaks, occasional
   small thought bubbles (“Three hours in the editor already… time for a break?”). It is
   inexpensive, and nothing leaves the computer.
2. **Local, with a screen crop**: an optional local vision model sees a reduced crop around
   the cat and can respond to it, for example by watching a ball in a video. Nothing leaves
   the computer in this mode either.
3. **Cloud (e.g. Claude)**: conversations with the cat in the tray menu and a personality that
   remembers previous days. Screen contents are never sent. This requires a separate API key,
   and every request is visible in the log.

Principles for all levels: off by default, clear indicators when something is analyzed, no
keyboard input or window text, and strict limits on CPU, GPU, and requests per hour. AI only
changes utility AI weights and influences mood. Movement and physics remain deterministic;
even with AI, the cat never makes verbal reproaches when offended.

## 8. Sound

Quiet purring while being petted, an “Mrrp” on waking, chirps and little jumps during play, a
short “Hmpf” when offended. Everything is quiet and occasional so she stays in the background.
Sounds use the existing mixer and follow the same audio rules as the rest: muted in fullscreen,
while other programs play audio, and so on. Outside of play, sounds require explicit opt-in.

## 9. Milestones

1. **Overlay layer**: transparent DirectComposition windows per monitor, with click-through;
   test with a circle that follows the mouse. Measure: 0% in fullscreen and while locked,
   stay within the CPU budget while awake.
2. **World map**: platforms from windows and taskbar, with a line-based debug view.
3. **Physics and pathfinding**: a rectangle walks, jumps, falls, and changes monitors.
4. **Cat**: skeleton, fur shader, animations (walk, jump, sit, sleep, groom, stalk, chase,
   turn away, sulk).
5. **Utility AI**: needs, daily rhythm, favorite spots near the edge, avoidance during work.
6. **Play**: cat hit test, feather, laser pointer, physics-based ball, petting.
7. **Mood**: saved affection and offense; invitations, stages, reconciliation.
8. **Settings**: size, coat color and skin, quality, sensitivity, monitor selection, sound,
   hide shortcut.
9. **AI levels 1 to 3**, each with its own toggle and privacy notice.

## 10. Risks

- **Games and anti-cheat**: topmost windows can interfere with some games. In fullscreen, the
  cat therefore disappears completely: her window is hidden rather than merely drawn empty.
- **Screen capture**: the cat appears in screenshots and screen shares. An option using
  `SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)` can prevent this.
- **Accessibility**: never appear over User Account Control dialogs or the lock screen. The
  desktop separation already ensures this.
