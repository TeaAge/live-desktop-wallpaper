# The desktop cat

![Some of her poses](katze.png)

A small cat lives on your screen. She walks along the taskbar and window title bars, climbs
window edges, sleeps on windows that have been still for a while, and moves between monitors.
You can play with her, pet her, and give her treats; she remembers how you treat her. AI is
optional (see “With AI”); she is just as lively without it.

The original plan is in [ZUKUNFT-KATZE.md](ZUKUNFT-KATZE.md).

The program is bilingual. Menu labels are quoted below in German with the English label in
parentheses. The setting keys in `katze.ini` are German and do not change with the language.

## Appearance: pixel art

She uses pixel art from LuizMelo's [Pet Cats Pack](https://luizmelo.itch.io/pet-cat-pack)
(CC0, `cat/assets/petcats`): six cats with sprite strips for walking, running, sitting,
lying down, sleeping, grooming, scratching, stretching, and meowing. Her behavior remains her
own and selects the matching strip; sprites are enlarged without smoothing. Each coat in the
menu is one of the six cats with slightly shifted colors. Set `aussehen=fell` in `katze.ini`
to restore the rendered, furred cat.

The pack's strips are extended in the same style (`cat/src/pixels.rs`): her face shows blinks,
slow blinks, yawns, a blep, an open mouth and laid-back ears, and an ear flicks now and then;
she nods off, tilts her head, flicks her tail tip while sitting, treads with her front paws,
wraps her tail round her paws and shakes a lifted paw. Picked up, she hangs straight from the
scruff with her paws dangling and her lower body swinging with your hand; this picture is
drawn for each of the six cats.

### The same cats as in the cat house

The desktop cat and the cats of the [cat house](#the-cat-house) wallpaper are drawn alike
(`cat/src/sprites.rs`): the same coats, the same frames at the same speed and the same shadow.
While the cat house wallpaper is running, she is also dimmed in the evening and at night as the
room is. The six house cats wear the red tabby, black, Siamese, tabby-and-white, calico and gray
tabby coats from the menu.

Their size is the same too: the room's pixels are as big as hers (`sprite_zoom` in
`cat/src/sprites.rs`, from the `groesse` setting and the display scaling), so on a 1440p monitor at 100 %
both are drawn at 5 screen pixels per pixel of art. The cat house is built as big as she is: a
smaller cat or a bigger screen gives a bigger room with more wall, floor and furniture, a bigger
cat a smaller one, and the houses, doors, levels of the cat tree and beds always fit the cats. Her size setting
reaches the room in the hand-over packets (`size` in `Request`). Only when the screen is too small
for a room at her size (it needs 128 rows and 232 columns of art) the room's cats are drawn
somewhat smaller than hers.

![In each pair a cat of the house and the desktop cat of the same coat, by day and at night](cats-match.png)

## Visitors

Now and then someone drops by for a few minutes, walks in from the edge of the screen, and leaves
the same way. By default it is about once an hour of real use, day and night,
never twice at once. Who comes:

- **Three neighbour cats** (always the same three for your cat, each with its own coat). She gets
  to know them over the weeks: the first meetings are careful, later ones friendlier. They are
  the most common guests.
- **A stranger**, a cat nobody has seen before, now and then.
- **A hedgehog**, mostly in the evening. It snuffles along the taskbar and rolls up when someone
  comes close. The cat looks, walks over, sniffs it, pats it, gets pricked and licks her paw.
- **A robin**, mostly by day. It lands on the taskbar or a window's title bar, hops and pecks,
  and flies off when a cat gets too close. The cat flattens herself and stalks it, always a
  moment too late.
- **A butterfly**, only in the warm hours of the day. It flutters about near the cat, rests on
  the taskbar or a title bar opening and closing its wings, and flutters on. The cat follows it
  with her eyes, chatters, edges closer while it sits and, when it comes down within reach, sits
  up and bats at it. It always gets away; after a few frights it leaves.
- **A snail**, when it is damp: in the evening, at night and early in the morning. It glides in
  very slowly along the taskbar, stops to feel about with its feelers and pulls into its shell
  when touched. The cat watches it for a while, walks over, sniffs it, pats it carefully, shakes
  the wet off her paw and licks it clean, sometimes with a funny face at the smell.
- **A firefly**, late at night (21–3 h). A small light that drifts about near the cat, blinking
  on and off; it never settles. She follows it with her eyes and, when it comes down within
  reach, bats at it. It always gets away.
- **A ladybird**, by day (9–18 h). It flies in, lands on the taskbar or a title bar and crawls
  about there for a while, stopping now and then. The cat watches, creeps closer and pats at
  it; it flies off and lands somewhere else, and after a few pats it is gone.

Guests are shy (clicks pass through them) and they never wake a cat that is sleeping deeply. They
do not appear while a fullscreen program or game is in front, the screen is locked, or the cat
is in her basket or in the cat house; a guest that is there when a game starts goes home at once.

You can also shoo them: a hedgehog rolls up and a snail pulls into its shell when the
pointer comes near it, a robin, a butterfly, a firefly or a ladybird flies off.

Tray menu, Settings: "Visits from other cats and animals" (on/off), "Visit frequency" (rare:
about every 3 hours, normal: hourly, often: every half hour), and "Invite a guest now". In
`katze.ini`: `besuch=aus` and `besuchshaeufigkeit=0..2`. Set the environment variable
`WINDMILL_KATZE_BESUCH` to get the first guest after five seconds (for testing).

`cargo run --release -p windmill-cat --example visit -- out friend|stranger|hedgehog|robin|butterfly|snail|firefly|ladybird [seed]`
renders a whole visit as a contact sheet, `--example critters` the animals' pictures.

## Companion cats and dragon visits

Open **„Weitere Katzen“** (Other cats) in the tray to add a companion or manage an existing one. Each cat has
her own personality and memory. The `begleiter` key in `katze.ini` selects slots 2 through 5;
their numbered settings and memory files include `katze-2.ini` and
`katze-2-gedaechtnis.txt`. Familiar cats may rest together or take turns chasing each other.
Removing a companion keeps her saved settings and memory.

Cats also notice each other on their own (`social.rs`, `group.rs`): she looks, walks over and
touches noses, ignores the other, or hisses and backs off, depending on mood, character and how
well they know each other (strangers are cautious; the bond is kept in each cat's memory as
`bindung_<id>=…` lines and grows over the days). This sits beside the meetings the host
arranges (`encounter.rs`: resting together, grooming, taking turns chasing, keeping apart).
When one cat is being played with and another who knows her is not, the other may watch with a lashing
tail (activity `Envy`) and then either push in or turn her back, offended; at most once an hour.
Visiting neighbours, strangers, a hedgehog and a robin are described under "Visitors".

Cats also do not walk through each other: on a shared surface the one in the way is waited for
(the higher id gives way after 1.5 s, the other after 5 s) and then she turns away. Close friends
now and then (`together.rs`, rare and never alone) lie down side by side and nap
(`NapTogether`), wash each other in turn (`Allogroom`), or play a chase with a bow and
alternating roles that ends by itself (`PlayChase`); `meet -- out nap|groom|chase` renders them.
`scene.rs` is a map of a cat-themed wallpaper (houses, scratching post, tree levels, beds) that a
host can give her with `Cat::set_scene`; the wallpaper does not feed one yet. The examples
`meet` and `home` render these (`cargo run --release -p windmill-cat --example meet -- out`).

A rare pixel-art dragon can also visit the desktop. Visits are on by default; set
`drache=aus` to turn them off (tray: „Seltenen Drachenbesuch erlauben“, Allow rare dragon
visits). `drachenhaeufigkeit` sets their frequency (0 is rare, the default, up to 2 for more
frequent visits). The dragon remembers trust in `drachen-gedaechtnis.txt`.

## The cat slide

Now and then, at random, a cat (in her own coat) slides down the glass from the top edge of one
monitor, claws scratching softly, sometimes stopping halfway to look at you, sometimes climbing
back up. She leaves faint scratch marks that fade. It takes a few seconds, never takes focus
and clicks go straight through. The scratching is quiet and follows the cat's volume and sound
switch (`toene`).

* `rutsche=an|aus`: master switch (default on). Tray: „Einstellungen“ (Settings), „Zufällige Katzen-Rutsche über den Bildschirm“ (Random
  cat slide down the screen).
* `rutschhaeufigkeit=0|1|2`: about every two hours, hourly (default) or every half hour, with
  a minimum gap of ten minutes. The next time is remembered loosely in
  `rutsche-gedaechtnis.txt`, so a restart does not trigger a slide at once.
* `rutsche_vollbild=aus|an`: also over borderless fullscreen apps, games and video players.
  Default **off**. Tray: „Rutsche auch über Vollbild-Apps und Spielen …“ (Slide also over fullscreen apps and games).

It stays away while the session is locked, the display is off, or the cat is hidden, and is
left out of screenshots and sharing when `aufnahmen=verstecken` is set. **Exclusive fullscreen
(Direct3D) and presentation mode are never drawn over**, whatever the checkbox says; Windows
reports that state through `SHQueryUserNotificationState`. The slide is a normal separate
window like the cat's other windows: no hooks, no injection, nothing that touches a game's
process, so anti-cheat software has nothing to see. If you play competitive games, leave
the fullscreen option (`rutsche_vollbild`) off.

## The cat house

Among the wallpapers is **Katzenhaus** (Cat house; scene name `katzenhaus`): a pixel-art room with a window (the sky changes with
the time of day and is dark with lamplight at night), a scratching post, and three small
houses. Two to four of the six cats wander around, walk, sleep, groom themselves, and jump on
the scratching post; occasionally one goes home through a door and another comes out. Click a
cat to make her meow, or click the floor to call over the next awake cat.

The cat remembers which houses she has visited and which cats she has greeted. These memories
help her choose familiar houses and companions on later visits. When the desktop cat joins the
room, she makes a little hop after coming out of the doorway and runs toward a familiar spot.
She greets nearby cats, scratches at the post, and carries what she learned back to the desktop.

## Living in the cat house

When the cat house is active and **„Im Katzenhaus wohnen“** (Live in the cat house) is enabled, the desktop cat can join the room as one of its cats. Her desktop window is hidden while she is represented in the scene; her mood, memory, menu, treats, and AI keep running as usual. The setting is stored as `katzenhaus=an` or `katzenhaus=aus` in `katze.ini` and is on by default.

The **„In Bildschirmaufnahmen verstecken“** (Hide from screenshots and sharing) setting only applies to the desktop cat window. While she is drawn as part of the cat house wallpaper, that setting cannot exclude her from screenshots or screen sharing.

## Starting and quitting

The cat is on by default: she comes with the wallpaper and is part of the same program, with
no icon of her own. Switching her off is remembered (`aktiv=nein` in `katze.ini`), also across
updates.

- **Windmühle settings window**, **Katze** (Cat) page: „Katze auf dem Desktop“ (Cat on the desktop), coat, size, sensitivity, personality and sounds.
- **Windmühle tray menu**: „Katze auf dem Desktop“ (Cat on the desktop) switches her on and
  off, „Katzenmenü …“ (Cat menu …) opens her menu. Right-clicking the cat opens it too.
- **Her menu**: „Katze ausschalten“ (Turn the cat off). When she goes, she saves what she has
  remembered.
- **Command line**: `Windmuehle.exe --katze` switches her on (if she is there already, she
  comes to the pointer); `Windmuehle.exe --katze --beenden` switches her off.

She does not depend on what the wallpaper shows: with **„Kein Hintergrund“** (No wallpaper, the
wallpaper entry that draws nothing and leaves the system's own wallpaper visible) she is switched
on, used and switched off in the same places. The program keeps running, only without a window
over the desktop. The cat house wallpaper is the exception: she can only live in its room while
that wallpaper is shown.

Without a running wallpaper (`--katze` on its own) she runs by herself and has her own
notification area icon, a cat's head in her coat color, with „Mit Windows starten“ (Start with
Windows) in its menu. A wallpaper that starts later takes her in.

On first launch, she gets a name and a distinct personality: temperament, curiosity,
playfulness, affection, boldness, talkativeness, how quickly she forgives, and her favorite
toy, along with her proportions and coat pattern. All of this comes from a random seed
(`samen` in `katze.ini`). Select „Eine andere Katze …“ (A different cat …) in the menu to get a new cat.

## What she does

Most of the time she stays where she is: she sits, loafs, looks around, washes or sleeps.
Walking is the exception, and after each trip she stays put for a while.

Each second, she weighs what she wants most (utility AI). Her choices are shaped by needs
that change slowly through the day (energy, desire to play, desire for attention), her
personality, time of day, and what is happening on screen:

- doze and sleep, preferably on the taskbar, at the edge, or on a window that has been still
  for a while; she gets sleepier in the evening,
- take a long deep sleep of many minutes: she sits, lies down and shuts her eyes, then
  breathes slowly under drifting "z"s, flicks an ear or twitches a paw, and now and then
  purrs or snores softly (silent with sound off). A call, a toy, a treat, the pointer moving
  over her or a window pushed onto her wakes her, gradually: ears first, then eyes, then up,
- groom, stretch, yawn, and look around,
- small touches: nod off while sitting and jerk awake, wiggle her haunches before a pounce at the
  pointer, tap a paw impatiently when ignored, and scoot along the floor when she needs a wash,
- explore the screen, jump onto new windows, and change monitors,
- watch you type from a safe distance,
- chase and race around when she has excess energy,
- invite you to play, but only during breaks and at most every few hours,
- greet you when you return after a while,
- sulk when offended.

To avoid repetition, an activity she just performed becomes less appealing for a while, and
each performance varies: paths, pauses, glances, tail and ear movements, blinking, breathing,
and little twitches in her sleep are generated anew from springs, randomness, and her mood.
Walking, trotting, galloping, and stalking each have their own gait, with stride length
matching her speed.

She stays in the background: she never sits over your work, avoids the pointer while you are
working, and cannot be clicked while you type; clicks pass through her. If she is sitting on
a window that moves, she moves with it. If it closes or is minimized, she falls and catches
herself.

She **changes nothing**: no window, icon or file is ever moved, opened or clicked, and she
reads no content. The one thing she may touch is the mouse pointer, which she can nudge now and
then ([the swat](#the-swat), which you can switch off). She only knows *when* a key was last
pressed, never which key.

### Reaching high windows

A window that floats high above everything else used to be out of her reach. She now gets up
there by herself, in one of two ways, chosen by the height, her personality and what is there:

- **The big jump.** For heights up to about two and a half times her normal jump (a shy cat
  manages about one and a half to two times, a bold one the full height). She crouches for a long
  moment with a wiggle of her rear, launches, flies stretched out, catches the window's top edge
  with her front paws and scrambles up. Now and then she misses: she dangles for a moment, drops
  back down and leaves it alone for a minute and a half before she tries again.
- **The growing tree.** For a window that is too high even for that, and that has stayed still for
  at least a minute, a small tree sprouts on the ground beside it (an oak, a pine or a beanstalk).
  It takes about five minutes to grow to the window's height. Only when it is fully grown does it
  count as a way up: she climbs the trunk, sits on the branch near the window's top edge and
  jumps across. At most two trees stand at a time. While one grows she sometimes sniffs the
  sprout or sits beneath it and looks up. A tree fades away after a few seconds when its window is
  moved or closed, when nobody used it for a quarter of an hour, or a couple of minutes after she
  used it. A bold cat prefers the big jump where both would do; a shy one prefers the tree.

The trees are only pictures: they are drawn in the cat's own click-through overlay, never block or
cover a window, an icon or a file, and are not drawn over fullscreen apps and games. Switch them off
with `baeume=aus` (tray: „Bäume wachsen lassen, damit sie hohe Fenster erreicht“, Let trees grow so
she can reach high windows). The big jump stays; without trees a very high window is just out of her
reach. `cargo run --release -p windmill-cat --example film -- out.gif reach:bigjump` (or
`reach:tree`) films both.

### With the things on your screen

Now and then, between all the resting, she does something with what is really there. These are
occasional: of her own accord at most one every several minutes and none while you are busy
working, the ones that need a walk wait while she stays put, and a sleeping cat stays asleep.

**Windows**

- peeks over the edge of the window she is on, her head hanging over the title bar,
- slips off the edge, hangs there, kicks and pulls herself up again,
- slides down the side of a window,
- sharpens her claws on a window frame,
- walks over to the close button and pats at it. She never clicks it, and stops as soon as the
  pointer comes near or a mouse button goes down,
- rides along, lying flat, when you drag the window she is on; drag it fast and she hops off,
  annoyed,
- looks up when a window closes, and ducks when one is maximised.

**Desktop icons** (only those no window covers)

- sniffs one, and sometimes sneezes at it,
- pats one with a paw,
- sits down on one, and now and then dozes off there,
- stalks one and pounces,
- picks a fight with the recycle bin.

Every half minute she asks Windows where the icons are, nothing else: no names, no files, and
nothing is selected or moved. If Windows does not say, or desktop icons are hidden, she ignores
them.

**Elements inside programs** (on by default; can be switched off in the menu, see below)

When you switch on „The cat may walk on elements inside programs“ in her menu, she can also walk
on the tab strip, the address bar, the toolbar and the buttons of a Chromium-based browser (Chrome,
Edge, Brave, Opera, Vivaldi) and of File Explorer. She walks along a strip, makes small hops
between neighbouring buttons, jumps from the toolbar up to the tab strip and drops down to the
page. If an element moves, vanishes or the window is resized she is startled and drops to where
she can stand; if you move the window she rides along. She keeps away from the element you just
clicked or are typing in: it is no place to stand for ten seconds after a click and twenty after
the last key, and if she is on it she walks off.

What is read, and what is not:

- Through Windows' UI Automation, read only, she asks for **four things per element**: its
  rectangle, its kind (tab, tab strip, toolbar, button, text box, header, status bar) and whether
  it is off screen, enabled or a password box. At most 200 elements, nine levels deep, 400 ms.
- She never asks for names, texts, values, addresses or tab titles, never clicks, focuses,
  scrolls or types into anything, and her window stays click-through. Nothing is written to disk,
  sent anywhere or given to the AI; it stays in memory for the moment.
- The page itself is not walked, password boxes and everything inside them are skipped, as are
  disabled and off-screen elements. Private windows (Incognito, InPrivate) are skipped: the
  window title is only checked for those words and never kept. Programs in the exclusion list
  (`programm_ausnahmen`) and all programs other than the browsers and Explorer above are not read.
- Only the one window she is on or next to is looked at, about once a second (every three seconds
  while it does not change), never while she rests or sleeps, with the battery saver on, over
  fullscreen programs, while the screen is locked or she is in her basket. There is no detection
  of screen sharing; nothing read is ever shown, only where she stands.
- If a program shows nothing useful, or anything fails, she walks on its window edge as before.
- A side effect of the system: Chromium browsers switch on their accessibility support as soon as
  any program asks through UI Automation, which can cost the browser a little speed.
- On Linux this is not built yet (it needs AT-SPI); she sees only window edges there.

**The mouse pointer** (while you pause, with the pointer nearby; she already watches it)

- stalks it while it rests, and pounces,
- chases it while it moves slowly,
- rubs against it, purring,
- sits down next to it and waits for attention, and turns her back if none comes,
- swats it.

On Linux she does the same with windows and the pointer, but sees no desktop icons, and she
moves the pointer only in X11 sessions (on Wayland it belongs to the compositor).

### The swat

Sometimes her paw really does move the mouse pointer: when she has had enough (clicked three
times in a few seconds, the pointer drawn in circles over her while she naps, or lying right
there while she is cross with you; a cat in deep sleep sleeps through it), or, rarely, in a
playful mood when it lies within reach. The pointer
goes 40 to 120 pixels (at 100 % scaling), mostly sideways, in one swipe or a few little taps,
and never off its screen. She never clicks and never types. Move the mouse or press a button and
she stops at once.

She only moves it when **all** of this holds. Otherwise she just swipes at the air.

- The setting is on.
- No mouse button is down, or was a moment ago.
- The pointer is at rest, or nearly.
- You have not typed for ten seconds.
- No screen is filled by a fullscreen program, video, game or slideshow, and Windows reports no
  exclusive fullscreen, presentation mode or quiet time.
- It is not a Remote Desktop session.
- Camera, microphone and screen capture are not in use (a call, a recording).
- The pointer is visible and free: not hidden, not confined or held by a program, no menu open,
  no window being moved.
- No screen reader and no mouse keys are on.
- The last time was at least 8 minutes ago, or 30 if you reacted to it. This counts for all
  your cats together.

The first time it happens, a notification says what it was. The switch is **„Katze darf den
Mauszeiger schubsen“** (The cat may push the mouse pointer) in her menu; it is on unless you
turn it off.

**What Windows cannot tell her:** whether your screen is being shared (she only notices
presentation mode and a camera, microphone or screen capture in use, and some sharing tools
show none of these), remote control by tools that do not count as a remote session, the Focus
assist / Do not disturb switch, and a game in a window that neither hides nor confines the
pointer. If any of that matters to you, switch the swat off.

### Personality

Choose it in her menu under Settings → Personality (on Linux also in the wallpaper's tray menu).
It takes effect at once and keeps what she remembers. It applies to companions and visitors
too.

| Personality | `charakter` | Moving per hour | Trips per hour | Asleep, minutes per hour |
|---|---|---|---|---|
| Lazy | `faul` | 7 s | 1 | 37 |
| Calm (default) | `ruhig` | 45 s | 6 | 10 |
| Curious | `neugierig` | 102 s | 13 | 7 |
| Playful | `verspielt` | 100 s | 15 | 7 |
| Lively | `wild` | 119 s | 21 | 6 |
| Random (per cat, from her seed) | `zufall` | 57 s on average | 7 | 9 |

The numbers are averages over simulated hours at the computer on a full HD screen (before
there were personalities, a cat moved 146 s and made 27 trips per hour)
(`cargo run --release -p windmill-cat --example life -- x.gif moves`); playing with her
comes on top.

## Playing with her

When the pointer has rested over her briefly, you can click her:

- **Click** to start a game (usually with the feather wand, sometimes with her favorite toy).
- **Pet**: move the pointer slowly over her without clicking. She purrs, arches her back, or
  rolls over depending on her mood and where you pet her.
- **Pick her up**: drag while holding the mouse button. She dangles and lands when released.
- **„Spielen“** (Play) in the menu: feather wand („Federangel“), laser pointer („Laserpunkt“), or ball. The feather follows the pointer;
  the laser point is the pointer; you can grab and throw the ball, which bounces off windows
  and the taskbar. Typing, clicking elsewhere, or leaving the pointer still for a while ends play.
- **„Leckerli geben“** (Give a treat, four per day) and **„Rufen“** (Call her) in the menu.
- **Send her to her basket** („Ins Körbchen schicken“, Ctrl+Alt+K; Strg+Alt+K in the German
  interface) hides her until you call. This does not count as ignoring her.

Over time she develops preferences, such as liking the laser more than the feather.

## Short gestures

Between longer activities, she can choose from brief, context-sensitive gestures:
scratching with her front paws, scratching an ear, shaking herself, sneezing, licking her
nose, chasing her tail, bunny-kicking, inviting a roll, bunting, tucking into a compact loaf,
basking, peeking, yawning, slow-blinking, batting at a dust mote, flicking her tail, kneading,
a butt wiggle, nodding off, tapping a paw, and scooting. Newer ones: tilting her head at a
pointer that stops near her, leaving the tip of her tongue out (a "blep", mostly after a wash),
a silent meow when she wants attention, the open-mouthed "smelling face" (flehmen) after
sniffing something, shaking a front paw, and sitting neatly with her tail round her paws.
She selects these according to context, such as grooming needs, a nearby ball or pointer, a
narrow spot, the time of day, or something new on screen; each has a long pause before it can
come again, so they stay occasional. They are part of her ordinary behavior and do not require
AI vision.

## Mood

She has **affection** and **offense**, which persist across restarts. Playing, petting, and
accepting invitations make her more attached. If you keep ignoring invitations during breaks,
she first gets annoyed, then offended (turns her back to the pointer, pins her ears, ignores
the first attempt to play), and finally sulks (withdraws and grooms herself pointedly). Play,
petting, and treats make up with her.

Only time when she is visible and someone is at the computer counts. A long workday without a
break does not offend her, and after a vacation she is simply happy to see you. Offense is
expressed only through body language: no messages or reproaches, even with AI. The
**„Empfindlichkeit“** (Sensitivity) setting (never offended, relaxed, normal, diva) is in the menu.

## Sound

Synthesized sounds, with no recordings: meows, chirps, purring, chattering at a target, and a
short “Hmpf”, and since the gestures got their own voices a small sneeze (sniff, held breath,
“tsch”), a hiss when she warns another cat off, and a squeaking yawn. These follow the "also at
other times" switch, so they are silent by default. Sound is on during play; otherwise enable it under „Einstellungen“ → „Töne“ (Settings → Sounds). It comes
from the side where she is and is muted while another program plays audio.

## Performance

She is rendered in a small transparent window fitted around her (`UpdateLayeredWindow`), not
across the whole screen. Pixel art uses just over 1% of one CPU core: 30 frames/s while moving,
12 while sitting, 6 while asleep, and 4 in deep sleep. The rendered furred cat runs at up to 60 frames/s and
uses considerably more. She is invisible and does almost no work in fullscreen, with the
screen locked or off, and during Remote Desktop.

On Linux she works the same way, with the same frame rates: small windows with an alpha channel,
filled through memory shared with the X server, and a process that sleeps until the server, the
session bus or her next frame wakes it. `docs/PLATFORMS.md` has the measurements.

## Settings

Her icon's menu contains the main settings. They are stored in
`%APPDATA%\Windmill\katze.ini` and take effect as soon as the file is saved (use
„Einstellungsdatei öffnen“, Open the settings file, in the menu).

| Key | Values | Meaning |
|---|---|---|
| `name` | text | Her name |
| `groesse` | `0.75`, `1`, `1.35`, `1.8` | small, normal, large, very large |
| `fell` | `0` to `8` | brown tabby, gray tabby, red tabby, black, tuxedo, calico, Siamese, blue-gray, tabby and white |
| `samen` | number | Her personality and appearance |
| `charakter` | `faul`, `ruhig`, `neugierig`, `verspielt`, `wild`, `zufall` | Personality: how much she moves and sleeps; `ruhig` if missing |
| `baeume` | `an`, `aus` | Trees may grow beside windows that are too high for her; `an` if missing |
| `empfindlichkeit` | `aus`, `gelassen`, `normal`, `diva` | How easily she is offended |
| `spieltoene` / `toene` | `an`, `aus` | Sound while playing / at other times too |
| `lautstaerke` | `0` to `1` | Volume |
| `qualitaet` | `sparsam`, `normal`, `hoch` | Frame rate |
| `monitore` | `alle`, `haupt` | Where she may live |
| `aufnahmen` | `zeigen`, `verstecken` | Hide in screenshots and screen shares |
| `tastenkuerzel` | `an`, `aus` | Ctrl+Alt+K (Strg+Alt+K) |
| `zeiger_schubsen` | `an`, `aus` | Whether she may push the mouse pointer a little now and then ([the swat](#the-swat)); `an` if missing |
| `zeiger_erklaert` | `an`, `aus` | Set once the first push has been explained |
| `programm_elemente` | `an`, `aus` | Whether she may walk on elements inside other programs (rectangles and kinds only, see [Elements inside programs](#with-the-things-on-your-screen)); `an` if missing |
| `programm_ausnahmen` | names, comma separated | Programs she never reads, without `.exe` (for example `chrome,explorer`) |
| `ki_…` | | See below |

Other files in the same folder: `katze-gedaechtnis.txt` (mood, needs, preferences),
`katze.log` (log from the last launch), and, only when using AI, `ki.log`, `katze-ki.txt`, and
`katze-schluessel.bin`.

## With AI (optional)

Everything under **„KI (optional)“** (AI (optional)) in the menu is off until enabled. Each level has its own
toggle and shows what it can see and where data goes when enabled. The following applies to
all levels:

- No keyboard input, window titles, or window content is sent (except the level 2 screen crop,
  which never leaves the computer).
- Every request and reply is recorded in `ki.log` (open „Protokoll ansehen (ki.log)“, View the log, in the menu); the
  menu shows the number of requests in the past hour.
- Hard limits: `ki_anfragen_pro_stunde` (default 12) per level; at most 60 chat messages per
  hour. No requests are made in fullscreen, while the screen is locked, after ten minutes of
  inactivity, or while she is hidden.
- AI does not control her directly. It only adjusts the weights of her activities (between
  half and one and a half times as strong, fading after about 15 minutes) and influences the
  mood shown in the menu. Walking, jumping, and physics remain unchanged.

### Level 1: Local mood

Requires [Ollama](https://ollama.com) on your computer and a language model, for example
`ollama pull llama3.2`. About every five minutes, the model receives the day of the week and
time, how long you have been working or on a break, the name of the foreground program (e.g.
`code.exe`, never the window title), and her needs and mood. It replies with a mood word,
activity weights, and occasionally a short thought.

**Thought bubbles** (optional) appear only during breaks, when you are at the computer but
have not typed for a while. The bubble fades as soon as you type again.

### Level 2: Local vision

Requires an Ollama vision model, for example `ollama pull moondream`. Occasionally it sees a
small, reduced crop of the screen around the cat (at most 256 × 256 pixels). If it sees
something that interests a cat (a ball or bird in a video), she looks at it or goes over to
it. The crop stays in memory, is never saved, and is sent only to `127.0.0.1`. Her icon shows
a blue dot while the model is looking.

Both local levels only communicate with this computer: `ki_lokal_adresse` must be `localhost`,
`127.0.0.1`, or `::1`; otherwise they remain inactive.

### Level 3: Talk to her, Claude

Open a chat window („Mit <name> reden …“, Talk to <name> …, in the menu). It requires your own API key from
[console.anthropic.com](https://console.anthropic.com) (paid, billed by usage). Enter it in the
window when you first open it; it is encrypted with DPAPI so only your Windows user can read it.

Only what you type in the window is sent, along with the time, her mood and needs, and a few
notes she remembered from earlier conversations (`katze-ki.txt`). Never screen content or
window titles. She replies briefly and like a cat, in her own personality: she may open up to
you, suggest a game, or lie down, and never reproaches you when offended. A new day starts a
new conversation; her memories persist. „Erinnerungen löschen“ (Delete memories) in the menu clears them all.

### Models

`ki_lokal_modell`, `ki_bild_modell`, and `ki_cloud_modell` default to `auto`:

- locally, she uses the first compatible model installed in Ollama,
- for conversations, she checks the API model list and uses the latest Opus model.

To use a specific or cheaper model, enter its name (Ollama) or its model ID from Anthropic's
documentation instead of `auto`. If the API rejects individual request options, she retries
without them.

## Uninstalling

„Deinstallieren …“ (Uninstall …) in Windmühle also quits the cat, removes her startup entry, and deletes
everything she saved in `%APPDATA%\Windmill`, including the API key.
