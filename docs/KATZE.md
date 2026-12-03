# The cat on the desktop

![A few of her poses](katze.png)

A small cat lives on the screen. She walks over the taskbar and over the title bars of windows,
climbs up window edges, sleeps on windows that have been still for a long time, and moves
between monitors. You can play with her, pet her and give her treats, and she remembers how she
is treated. If you want, she gets an AI (section "With AI"); without AI she is just as lively.

The plan she grew out of is in [ZUKUNFT-KATZE.md](ZUKUNFT-KATZE.md).

## Looks: pixel art

She wears the pixel art of the [Pet Cats Pack](https://luizmelo.itch.io/pet-cat-pack) by
LuizMelo (CC0, `cat/assets/petcats`): six cats with strips for walking, running, sitting,
lying down, sleeping, grooming, scratching, stretching and meowing. Her behaviour stays her own
and picks the fitting strip each time; scaling up is done without smoothing. Every coat in the
menu is one of the six cats with slightly shifted colours. `aussehen=fell` in `katze.ini`
brings back the drawn cat with fur.

## Visits

Every 25 to 70 minutes a different cat from the pack comes by for a few minutes, with a
character of its own, and then disappears again. She is shy: clicks go through her.
`besuch=aus` in `katze.ini` switches this off.

## The cat house

Among the wallpapers there is the **cat house** (Katzenhaus): a pixel room with a window (sky by
time of day, dark with lamp light at night), a scratching post and three small houses. Two to
four of the six cats are about, walking, sleeping, grooming and jumping onto the scratching
post; every now and then one goes home through a door and another comes out. A click on a cat
makes her meow, a click on the floor calls the nearest awake cat.

## Starting and quitting

The cat is a process of her own, of the same `Windmuehle.exe`, and runs independently of the
wallpaper, so also without it:

- **Settings window** of the windmill, tab **System**: "Cat on the desktop".
- **Menu of the windmill** in the tray: "Cat on the desktop".
- **Command line**: `Windmuehle.exe --katze` starts her (if she is already running, she comes
  to the mouse pointer), `Windmuehle.exe --katze --beenden` sends her away.

She has her own icon in the tray, a cat's head in her coat colour. A click on it (or a right
click on her) opens her menu. It also has "Start with Windows" and "Quit". When quitting, she
saves what she has remembered.

On first start she gets a name and a character of her own: temperament, curiosity, playfulness,
how cuddly and how brave she is, how talkative, how quickly she forgives, which toy she likes,
plus her proportions and the pattern of her fur. Everything comes from one random number
(`samen` in `katze.ini`). "A different cat …" in the menu fetches a new one.

## What she does

Every second she weighs what she wants most right now (utility AI). Behind it are needs that
change slowly over the day (energy, wish to play, wish for attention), her character, the time
of day and what happens on the screen:

- dozing and sleeping, preferably on the taskbar, at the edge or on a window that has not been
  moved for a long time; in the evening she gets more tired,
- grooming, stretching, yawning, looking around,
- exploring the screen, jumping onto new windows, changing monitor,
- watching you type, from a safe distance,
- hunting and racing around when she has too much energy,
- inviting you to play, but only in pauses and at most every few hours,
- greeting you when you come back after a while,
- sulking when she is offended,
- chasing her own tail (then a dizzy sit), rolling onto her back to squirm and kick, a sudden
  fright and a sideways hop (then she washes as if nothing had happened), shaking her head or
  body, sneezing or licking her nose, and standing up on her hind legs to look around. The
  playful and energetic spin, the relaxed and affectionate roll, the timid spook, the curious
  stand up; each performance has its own length, side and intensity.

So that nothing repeats, an activity she has just done becomes less attractive for a while, and
every execution is different: paths, pauses, glances, tail and ear movements, blinking,
breathing and small twitches in her dreams are created anew every time from springs, chance and
her mood. Walking, trotting, galloping and stalking have gaits of their own, whose stride
length fits the speed.

She stays in the background: she never puts herself above your work, avoids the mouse pointer
while you are working, and cannot be clicked while you are typing; clicks then go through her.
If she stands on a window that is moved, she rides along. If it is closed or minimised, she
falls and catches herself.

She **changes nothing**: she does not move windows, does not click anything and does not read
any content. About the keyboard she only knows *when* a key was last pressed, never which one.

## Playing with her

When the mouse pointer rests briefly over her, you can click her:

- **Clicking** starts a game (usually with the feather wand, sometimes with her favourite toy).
- **Petting**: move the pointer slowly over her without clicking. She purrs, arches her back or
  rolls over, depending on her mood and the spot.
- **Picking up**: drag with the button held down. She dangles and lands when you let go.
- **Play** in the menu: feather wand, laser dot or ball. The feather hangs on the pointer, the
  laser dot is the pointer, the ball can be grabbed and thrown; it bounces off windows and the
  taskbar. Typing, a click elsewhere or a while without movement ends the game.
- **Give a treat** (four a day) and **Call her** in the menu.
- **Send her to her basket** (Ctrl+Alt+K) hides her until you call her. This does not count as
  ignoring.

Over time she develops preferences, for example laser over feather.

The drawn cat (`aussehen=fell`) shows all of these; the pixel-art look has fewer pictures, so there
the shake, the tail chase and the lookout use the nearest strips of the pack.
`cargo run --release -p windmill-cat --example antics -- out.png` renders a contact sheet of them.

## Mood

She has **affection** and **offence** (Kränkung) that survive a restart. Playing, petting and
accepted invitations make her more attached. Whoever ignores her invitations in pauses for a
long time has a cat that is first a little out of sorts, then offended (back to the pointer,
ears flat, the first attempt to play is ignored) and finally sulks (withdraws and grooms
demonstratively). Playing, petting and treats make her make up again.

Only time in which she is visible and someone is at the computer is counted. A long working day
without a break does not offend her, and after a holiday she is simply happy. Being offended is
always only body language: no messages, no reproaches, not even with AI. The **sensitivity**
(never offended, relaxed, normal, diva) is in the menu.

## Sound

Synthesised sounds, without recordings: meowing, trilling, purring, the chattering at the sight
of a target and a short "hmpf". While playing, sound is on; otherwise only if you switch it on
under Settings → Sounds. It comes from the side she is on and is silent while another program is
playing sound.

## Performance

She is drawn into a small transparent window exactly around the cat (`UpdateLayeredWindow`),
not over the whole screen. In pixel art she needs a good 1 % of one core: 30 frames/s while
moving, 12 sitting, 6 asleep. The drawn cat with fur runs at up to 60 frames/s and needs
clearly more. In full screen, with the screen locked or switched off and in remote desktop she
is invisible and calculates almost nothing.

## Settings

The menu on her icon has all the important settings. They are in
`%APPDATA%\Windmill\katze.ini` and are picked up as soon as the file is saved ("Open the
settings file" in the menu).

| Key | Values | Meaning |
|---|---|---|
| `name` | text | her name |
| `groesse` | `0.75`, `1`, `1.35`, `1.8` | small, normal, large, very large |
| `fell` | `0` to `8` | tabby brown, tabby grey, red tabby, black, tuxedo, tricolour, Siamese, grey-blue, tabby with white |
| `samen` | number | her character and looks |
| `empfindlichkeit` | `aus`, `gelassen`, `normal`, `diva` | how quickly she is offended (off, relaxed, normal, diva) |
| `spieltoene` / `toene` | `an`, `aus` | sound while playing / at other times too |
| `lautstaerke` | `0` to `1` | volume |
| `qualitaet` | `sparsam`, `normal`, `hoch` | frame rate |
| `monitore` | `alle`, `haupt` | where she may live (all monitors, main monitor only) |
| `aufnahmen` | `zeigen`, `verstecken` | hide from screenshots and screen sharing |
| `tastenkuerzel` | `an`, `aus` | Ctrl+Alt+K |
| `ki_…` | | see below |

The look (light or dark) is not a `katze.ini` setting: it is `design` in `wallpaper.ini`, shared
with the wallpaper (Settings → Theme in her menu, or the settings window). By default she follows
Windows' light/dark setting live; it applies to her menu, chat window and thought bubble.

Further files in the same folder: `katze-gedaechtnis.txt` (mood, needs, preferences),
`katze.log` (log of the last start) and, only with AI, `ki.log`, `katze-ki.txt` and
`katze-schluessel.bin`.

## With AI (optional)

Everything under the menu item **AI (optional)** is off until you switch it on. Every stage has
its own switch and shows, when switched on, what it sees and where it goes. For all of them:

- No keyboard input, no window titles, no window contents (except the screen crop of stage 2,
  which does not leave the computer).
- Every request and every answer is in `ki.log` ("View the log" in the menu); the menu shows the
  number of requests in the last hour.
- Hard limit: `ki_anfragen_pro_stunde` (default 12) per stage, conversations at most 60 per hour.
  In full screen, with the screen locked, when nobody has done anything for ten minutes, and while
  she is hidden, nothing is asked.
- The AI does not move her itself. It only shifts the weights of her activities (between half
  and one and a half times as strong, which fades again in about 15 minutes) and colours the
  mood that is shown in the menu. Walking, jumping and physics stay as they are.

### Stage 1: mood, local

Needs [Ollama](https://ollama.com) on your own computer and a language model, for example
`ollama pull llama3.2`. About every five minutes the model gets: day of the week and time, how
long you have been working or taking a break, the name of the program in the foreground (such as
`code.exe`, never the window title) and her needs and mood. It answers with a mood word, weights
for her activities and now and then a short thought.

**Thought bubbles** (can be switched off) appear only in pauses, that is when you are at the
computer but have not typed for a while. As soon as you type again, the bubble fades.

### Stage 2: looking, local

Needs an image model in Ollama, for example `ollama pull moondream`. Now and then it sees a small,
scaled-down crop of the screen around the cat (at most 256 × 256 pixels). If there is something
there that excites a cat (a ball or bird in a video), she looks at it or goes there. The crop
stays in memory, is never saved and is only sent to `127.0.0.1`. While the model is looking, her
icon carries a blue dot.

Both local stages only talk to this computer: `ki_lokal_adresse` must be `localhost`,
`127.0.0.1` or `::1`, otherwise they stay silent.

### Stage 3: talking to her, Claude

A conversation window ("Talk to … " in the menu). It needs an API key of your own from
[console.anthropic.com](https://console.anthropic.com) (paid, billed by use). You paste it into
the window on first opening; it is stored encrypted with DPAPI, so that only your Windows user
can read it.

Only what you write in the window is sent, plus the time, her mood and needs and a few notes she
has kept from earlier conversations (`katze-ki.txt`). Never screen contents or window titles.
She answers briefly and like a cat, as the personality she has, can get up and come to you,
suggest a game or lie down, and makes no reproaches even when offended. A new day starts a new
conversation; what she has remembered stays. "Delete memories" in the menu forgets everything.

### Models

`ki_lokal_modell`, `ki_bild_modell` and `ki_cloud_modell` are set to `auto`:

- locally she takes the first suitable model that Ollama has installed,
- for conversations she asks the API's model list and takes the newest Opus model.

If you want a specific or cheaper model, enter its name (Ollama) or its model ID from the
Anthropic documentation instead of `auto`. If the API rejects individual options of the request,
she tries again without them.

## Removing

"Uninstall …" of the windmill also quits the cat, deletes her autostart entry and, with the
folder `%APPDATA%\Windmill`, everything she has saved, including the API key.

## Several animals (groundwork, not in the program yet)

The `windmill-cat` crate can hold several animals in one world (`cat/src/group.rs`): every
animal is a whole cat with her own body, mood, needs, character and memory. Each one is told
every frame what the others are doing (position, what they do, asleep or not, and what they
show towards whom), remembers how well she knows each of them (familiarity grows with seeing
them around, affinity with good meetings, and both are saved in her memory file as
`bindung_<id>=…` lines) and has a first set of meetings, chosen by her mood, her character and
that bond, never as a fixed sequence: noticing the other, walking over, touching noses (the other
answers in kind), looking the other way, and a hiss followed by backing off when someone
unwelcome comes close. The Windows program still runs one cat per process; the host side of this
(one process for several animals, menus, settings) is future work.
`cargo run --release -p windmill-cat --example meet -- out [strangers|friends|grumpy|day]`
shows two cats meeting (a GIF and a contact sheet as PNG, or a text timeline for `day`).

## A cat-themed wallpaper (groundwork, not in the program yet)

The `windmill-cat` crate also knows what to do in a cat-themed wallpaper, described to it as plain
data (`cat/src/scene.rs`, `SceneMap`): cat houses (entrance, door, inside), scratching posts,
ledges (platforms and the levels of a tree, which join the windows and the taskbar as surfaces
she can jump between), sleeping spots and resident animals. With a map she goes into a house,
rests or sleeps inside, peeks out and comes out; scratches the post; climbs the tree and sits or
sleeps up there; greets the residents like any other animal; and when a map appears she is
happy (looks, chirps, hops) and runs to her favourite spot. Her favourite house is remembered
(`haus_<id>=<visits>` in her memory file). While she is in a house only what shows in the door
may be drawn (`SceneMap::hide_inside`). Building the wallpaper scene itself, getting the map to
the cat's process and the layering on the screen are not done yet.
`cargo run --release -p windmill-cat --example home -- out [show|day|gone]` shows her in a made-up
scene (a GIF and a contact sheet as PNG, or a text timeline for `day`).
