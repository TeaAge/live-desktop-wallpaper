# Future plan: a cat on the desktop

A cat lives on the screen. She walks over the taskbar and window edges, sleeps on a window that
has not been moved for a long time, and moves between monitors. You can play with her, and she
has a mind of her own: whoever ignores her for a long time has an offended cat. Optionally, she
can "understand" what is happening with the help of AI and react to it.

Three principles:

- **She stays in the background.** The cat is company, not a distraction. She stays at the edge,
  never disturbs while you work and does not push herself forward (section 4).
- **She may use more performance than the wallpaper.** Lively movement matters more here than
  the last percent of CPU (section 3). When she is not visible, she needs nothing all the same.
- **You can play with her, and she remembers how she is treated** (sections 5 and 6).

This document was the plan. It has since been implemented; how to use the cat is described in
[KATZE.md](KATZE.md). Deviations from the plan:

- Instead of DirectComposition per monitor, an own software renderer (crate `windmill-cat`,
  without dependencies) draws into a small window exactly around the cat, which is shown with
  `UpdateLayeredWindow`. The cat is a process of her own (`--katze`), so the wallpaper stays as
  frugal as before and also runs without her.
- The body is a 3D skeleton of soft shapes, drawn with a fur pattern, gloss and shadows, instead
  of a 2D mesh; there are no sprite-sheet skins, but nine kinds of fur and an individual pattern
  from her seed.

## 1. Where the cat lives

The wallpaper layer of the engine lies **behind** the windows. A cat that sits on windows has to
be **in front** of them, though. So she gets a layer of her own:

- One borderless window per monitor, `WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW |
  WS_EX_NOACTIVATE | WS_EX_TOPMOST`. It is transparent, clicks go through it, and it does not
  appear in the taskbar or in Alt+Tab.
- Drawing is done with DirectComposition and a swap chain with an alpha channel
  (`DXGI_ALPHA_MODE_PREMULTIPLIED`), on the same D3D11 device as the engine. Only the small area
  around the cat is redrawn, not the whole monitor.
- When the cat is to be clickable ("petting"), `WS_EX_TRANSPARENT` is lifted only within her
  outline. A hit test on every mouse movement checks whether the pointer is over her.
- In full screen (games, videos) the cat hides or sleeps in a corner. The existing covered
  detection is enough for that.

## 2. The world as the cat sees it

Once per second, and immediately on window events (`SetWinEventHook` already exists), a simple
map of platforms is built:

- **Taskbar**: floor on every monitor.
- **Windows**: their top edge as a platform (title bar), side edges for climbing up. The z-order
  decides which edge is visible. Covered parts are cut out of the map, with the same regions as
  the covered detection.
- **Monitor borders**: transitions to neighbouring monitors count as paths if the monitors lie
  next to each other (from `EnumDisplayMonitors`). With different heights the cat jumps.
- **Mouse pointer**: toy. The position comes from `GetCursorPos`, queried only while the cat is
  awake.

Windows move: if the cat stands on a window that is moved, she rides along. If it is closed or
minimised, she falls with a small startle animation.

## 3. Movement and animation

- **Physics**: simple 2D physics in Rust (gravity, jump parabolas, landing point calculated
  ahead). No library is needed for this.
- **Pathfinding**: a graph over the platforms (edges: walk, jump, climb, fall), A* to the goal.
  It is recalculated only when the map changes.
- **Animation**: skeletal animation (bones with joint angles) instead of many single frames.
  This needs little memory, is smooth at any size and lets head and tail react independently,
  for example when the head follows the mouse pointer. Drawing uses the existing mesh system as
  soft, antialiased shapes. As a second way, sprite sheets for custom "cat skins" are possible.
- **Frame rate**: while playing, the full frame rate of the monitor (up to 144 frames/s), while
  walking 60, while breathing and wagging the tail when sitting 30, asleep 10 (slow breathing).

### Performance: lively rather than frugal

Unlike the wallpaper, the cat may use noticeable performance so that she feels real:

- **Budget**: up to about 5 % of one CPU core and a little GPU, as long as she is awake and
  visible. That is enough for more bones in the skeleton, soft deformation when walking and
  jumping, a fur shader with gloss and wind, shadows on windows and the taskbar and finer
  physics (tail and ears as spring chains).
- **Zero when nobody sees her**: with full screen, lock, screen off and remote desktop, nothing is
  drawn and nothing is simulated. The same resting logic as for the wallpaper applies; when she
  is back, a timer recalculates the elapsed time.
- **Separate from the wallpaper**: the cat gets a budget of her own. The wallpaper stays as
  frugal as before, even when the cat is walking. On battery, half the values apply.
- **Adjustable**: "Quality" low, medium, high. Low corresponds to the old plan (almost 0 % when
  sitting), high uses the full budget.

## 4. Behaviour (without AI)

A **utility AI** chooses every second what the cat "wants" most. Every activity has a score from
needs (energy, curiosity, playfulness, hunger for attention) and the situation:

| Activity | rises when … |
|---|---|
| Dozing on the taskbar or at the screen edge | nothing is happening (the normal case) |
| Sleeping on a title bar | a window has been still for a long time, energy low |
| Grooming, stretching | nothing is happening |
| Watching the mouse pointer | the mouse moves fast, playfulness high |
| Inviting to play | not played for a long time, playfulness high, the human is taking a break |
| Jumping onto a window | a new window appears, curiosity high |
| Going to the other monitor | the mouse is there, or she has not been there for a long time |
| Watching typing | many key presses (only frequency, never content), from a safe distance |
| "Nudging" a window | playfulness very high (only an animation, the window stays where it is) |
| Sulking | she is offended (section 6) |

The needs change slowly over the day. In the evening the cat gets more tired. This makes her
lively without seeming random.

### Staying in the background

The cat should be there but not disturb. Most of the time she dozes, grooms or watches, small
and at the edge:

- **Favourite places** are the taskbar, the screen edges, free spots on the desktop and the title
  bars of windows that are not being used at the moment.
- **Never above the work**: she does not sit over the content of the active window, not over the
  spot where typing happens and not in front of videos. If a window comes to where she lies, she
  gets up and moves aside.
- **Getting out of the way**: if the mouse pointer approaches while working (clicks, typing),
  she moves away instead of chasing it. Chasing exists only in play (section 5).
- **Quiet invitations**: if she wants to play, she sits near the mouse, looks at it and wags her
  tail, at most every few hours. No thought bubbles in the middle of work, no sound, no
  notifications. Whoever is typing or in a game or video is not invited at all.
- **Hiding completely**: a hotkey (for example Ctrl+Alt+K) sends her to sleep until she is
  called again. This does not count as ignoring.

Important: the cat **changes nothing**. She does not move windows, does not click anything and
does not read any content. Everything that looks like "playing with windows" is animation.

## 5. Playing with the cat

Playing is done with the mouse. The cat can only be clicked where she herself is (section 1);
otherwise all clicks go to the windows as usual.

- **Starting a game**: click the cat, accept her invitation (walk up to her and click) or "Play"
  in the tray menu. A click anywhere else, typing or 30 seconds without movement end the game.
  The cat then goes back to her place.
- **Feather**: during the game a feather hangs on the mouse pointer. The cat sneaks up, crouches,
  wiggles her behind and jumps. Fast zigzags make her wild, slow pulling in front of her nose
  makes her curious.
- **Laser dot**: a red dot instead of the feather. The cat chases it over window edges and as far
  as the other monitor. Now and then she "catches" it, otherwise she gets frustrated, like real
  cats with laser pointers.
- **Throwing a ball**: dragging the cat with the mouse button held down and letting go throws a
  ball in that direction. It bounces off window edges and the taskbar with the physics from
  section 3, the cat runs after it and sometimes brings it back.
- **Petting**: move the pointer slowly over her back. She purrs, arches her back, maybe rolls
  onto her back. Scratching the belly can go well or end with a swat of the paw, depending on her
  mood.
- **Treats**: in the tray menu, at most a few a day. They help with making up (section 6) but
  do not replace playing.

The cat has preferences of her own that develop over time (for example feather over laser) and
are saved. After a long game she is tired and sleeps for a while.

## 6. Mood: affection and being offended

The cat remembers how she is treated. Two values that are saved and survive a restart:

- **Affection** (0 to 100): rises through playing, petting and accepted invitations, falls very
  slowly. High affection makes her cuddlier and braver: she sleeps closer to the mouse pointer
  and invites more often.
- **Offended** (0 to 100): rises when she is ignored and falls through attention.

**What counts as ignoring**: an invitation that gets no reaction, and a long time without any
play. Only time in which she is visible and you are at the computer is counted. Switched off,
locked, in full screen, while playing a game or with "hide" nothing counts. A long working day
without a break therefore does not offend her, only missed invitations in the breaks.

**Levels**, each visible but never in the way:

| Level | when (roughly) | how she shows it |
|---|---|---|
| Slightly out of sorts | two, three ignored invitations | turns away, tail twitches, invites less often |
| Offended | ignored for a day | sits with her back to the mouse pointer, ears flat, does not react to the first attempt to play, a short "hmpf" |
| Sulking | ignored for several days | withdraws to the other monitor or the edge of the taskbar, grooms demonstratively, lets herself be petted only after several attempts |

**Making up**: keep at it. Playing, petting or a treat lower the offence step by step. First she
shows herself gracious (looks over, comes a bit closer), then everything is forgotten, often
with an especially lot of purring. The higher the affection, the faster she forgives.

**Limits**, so that it stays fun and does not cause a bad conscience:

- Being offended is only body language. No messages, no reproaches in text form (not even
  through the AI), no sound in the foreground, and she never blocks anything.
- At most "sulking". She does not run away and does not disappear for good.
- A setting "Sensitivity": off, relaxed, normal, diva. With "off" she is never offended.
- After a long absence (holiday, PC off for days) she is simply happy that you are back.

## 7. With AI (optional, to be switched on explicitly)

Three stages, each can be switched off on its own:

1. **Local, without screen content**: a small language model on your own computer (for example
   through Ollama) gets only metadata: time, how long the break has lasted, which program is in
   the foreground (only the name). From this come moods and, only in breaks, occasionally small
   thought bubbles ("Three hours in the editor already … break?"). This is cheap, and nothing
   leaves the computer.
2. **Local, with a screen crop**: a local image model sees, on request, a scaled-down crop around
   the cat and can react to it, for example look after a ball in a video. Here too nothing
   leaves the computer.
3. **Cloud (for example Claude)**: conversations with the cat in the tray menu and a personality
   that remembers earlier days. Screen contents are never sent. It needs an API key of your own,
   and every request is visible in the log.

Principles for all stages: off by default, clearly visible when something is analysed, no
keyboard input and no window texts, hard limits for CPU, GPU and requests per hour. The AI only
changes weights in the utility AI and colours the mood. Movement and physics stay deterministic,
and even with AI the cat never makes reproaches in words when she is offended.

## 8. Sound

Quiet purring when petted, a "mrrp" on waking up, trilling and small jumps in play, a short
"hmpf" when she is offended. All quiet and rare, so that she stays in the background. This runs
through the existing mixer and obeys the same sound conditions as the rest, so silent with full
screen, when other programs play sound, and so on. Outside of play there is sound only if you
switch it on explicitly.

## 9. Steps

1. **Overlay layer**: transparent DirectComposition windows per monitor, clicks go through; for
   testing a circle that follows the mouse. Measure: 0 % with full screen and lock, keep the
   CPU budget while awake.
2. **World map**: platforms from windows and the taskbar, debug view as lines.
3. **Physics and pathfinding**: a rectangle walks, jumps, falls, changes monitor.
4. **Cat**: skeleton, fur shader, animations (walking, jumping, sitting, sleeping, grooming,
   stalking, hunting, turning her back, sulking).
5. **Utility AI**: needs, daily rhythm, favourite places at the edge, getting out of the way while
   working.
6. **Playing**: hit test on the cat, feather, laser dot, ball with physics, petting.
7. **Mood**: affection and offence, saved; invitations, levels, making up.
8. **Settings**: size, fur colour and skin, quality, sensitivity, which monitors, sound, hotkey
   for hiding.
9. **AI stages 1 to 3**, each with its own switch and privacy notice.

## 10. Risks

- **Games and anti-cheat**: windows on top disturb some games. So in full screen the cat
  disappears completely; the window is hidden, not just drawn empty.
- **Screen capture**: the cat appears in screenshots and screen sharing. Remedy:
  `SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)` as an option.
- **Accessibility**: never above User Account Control dialogs or the lock screen. This is the case
  anyway because of the desktop separation.
