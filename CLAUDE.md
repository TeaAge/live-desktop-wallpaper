# Notes for agents working on this repository

## Language: always English

Write everything new in English: replies to the owner, code, comments, commit messages,
documentation, issues, pull requests and review comments. This applies even when the owner
writes in German. Never answer in German.

Exceptions, because changing them would break things that already exist:

- The program's user-facing texts stay bilingual. Every string goes through
  `crate::i18n::tr(german, english)` in `wallpaper/src/i18n.rs`; keep both versions.
- Existing setting keys, file names and command-line switches stay as they are (`wallpaper.ini`,
  `katze.ini` with keys like `groesse` or `ki_lokal`, `--katze`, `--beenden`, `--stunden`, the
  `Windmuehle.exe` name). New keys may follow the German style of the file they belong to.
- Older documents that are still in German (`README.md`, `docs/*.md`) can stay until they are
  translated; edits to them should not mix languages within a section.

## Writing style: use ASD-STE100 everywhere

Write all text in ASD-STE100 (Simplified Technical English). This rule applies to:

- replies to the owner (also when the owner writes in German)
- GitHub issues, pull requests and review comments
- commit messages
- documents, notes and explanations in the repository (`README.md`, `docs/`, and so on)
- code comments

Rules:

- Use short sentences. Write one instruction in each sentence.
- Use the approved words of ASD-STE100 and use each word in its approved meaning.
- Use the active voice and the simple tenses.
- Do not use idioms or slang.
- Keep code, file names, commands and setting keys as they are.

The exceptions of the "Language" section stay valid: user-facing program texts stay bilingual,
and older German documents stay until someone translates them. When you translate or change
them, use ASD-STE100.

## Future plans: GitHub issues labelled `future`

Ideas and plans for later live as GitHub issues with the label `future`. Before larger work, look
there; a matching issue may describe what is wanted and when it is done:

```
gh api "repos/TeaAge/live-desktop-wallpaper/issues?labels=future&state=open&per_page=100" --jq '.[] | "#\(.number) \(.title)"'
gh api repos/TeaAge/live-desktop-wallpaper/issues/NUMBER --jq .body
```

- When you implement one, mention it in the commit message (`Closes #N` once it is fully done).
- New ideas that come up and are out of scope: open a new issue with the label `future` (what,
  why, which files, when it is done) instead of leaving a TODO in the code.
- Long plans go into a document under `docs/` that the issue links to.

## Branches and parallel work

Work has been done twice before because sessions did not know about each other's branches
(`claude/cat-work-1` and `v1.2` both built dark mode, the same cat behaviours and two designs for
several cats). To avoid that:

- **One integration branch:** the current development branch (now `v1.2`). Work for an issue
  happens on a short-lived branch cut from it (`issue-NN-short-name`) and is merged back with
  `git merge --no-ff` as soon as it is finished and the checks below pass. `main` only receives
  releases, and only on the owner's request.
- **Look before you start:** list the remote branches (`git ls-remote --heads origin`) and read the
  issue's comments. If a branch or comment already covers the issue, build on it (merge or port
  it) instead of starting again. Ask the owner when two designs compete.
- **Say where the work is:** every issue comment about progress names the branch and whether it
  is merged into the integration branch. Unfinished work stays on its branch and is mentioned in
  the issue, so the next session finds it.
- **Parallel sessions** each take different issues and, where possible, different files.
- **Clean up:** delete a work branch once it is merged. Never delete or rewrite a branch that is
  not merged, or someone else's, without the owner's OK.

## Changelog: every change is written down

`CHANGELOG.md` records every change in detail. Every agent that changes, improves, fixes or adds
something writes an entry there, in the same branch as the work and before it is merged:

- Put it at the top of **Unreleased**, under a `### YYYY-MM-DD` heading for today (create the
  heading if it is not there yet; newest day first).
- Start with a bold title, then name the issues (`#N`), the work branch and the commits. Say what
  changed and why, which files, and add any measurements, how it was tested and what is still
  open. Follow the style of the entries already there.
- A follow-up to work that is not released yet may extend its entry instead of adding a new one.
- A release moves the Unreleased entries under `## X.Y.Z (released YYYY-MM-DD)`.
- On a merge conflict in this file, keep both entries, newest first.
- No model names in the changelog.

A change without its changelog entry is not finished; do not merge it.

## Layout

This branch line is the wallpaper engine (Windows; Linux support is being built, issue #9). `main` holds an older layout with the
browser debug view and the C interface.

```
core/       windmill-core       the windmill simulation, styles, sounds (pure Rust, no unsafe)
cat/        windmill-cat        the desktop cat: body, animation, behaviour, mood, toys, voice,
                                software renderer (pure Rust, no dependencies, no unsafe)
wallpaper/  windmill-wallpaper  the program; src/katze/ is the cat's own process, src/linux/ the
                                Linux wallpaper and the X11, D-Bus and sound parts the cat uses there
docs/       user documentation and plans (KATZE.md, ZUKUNFT-KATZE.md, PLATFORMS.md)
packaging/  winget manifests, signing, release notes
CHANGELOG.md                    every change in detail (see "Changelog" above)
```

## Building and testing

- CI runs on `windows-latest` (`cargo test --workspace --locked`, release build) and on
  `ubuntu-latest` (the same tests, plus `cargo check` for the Windows target). Commit
  `Cargo.lock` with any dependency change.
- From Linux, `cargo test --workspace` runs the portable tests (`core`, `cat`, the
  cross-platform parts of `wallpaper`), and
  `cargo check --target x86_64-pc-windows-gnu --workspace --all-targets` checks the Windows
  code (`rustup target add x86_64-pc-windows-gnu`). Merge nothing that fails this or adds
  warnings.
- `cat/examples/` render the cat offline (`life`, `film`, `poses`) for checking animation
  without Windows.

## Conventions

- Dependencies (decided by the owner, December 2026):
  - **Windows: no new dependencies.** The only external crate is `cros-codecs` (video parsing).
    Windows APIs are declared by hand in `wallpaper/src/win32.rs` (and
    `wallpaper/src/katze/windows/ffi.rs` for the cat). Only in a case where a crate is clearly the much
    better choice, propose it to the owner and wait for the answer before adding it.
  - **Linux: crates are allowed** (for example `x11rb`, `wayland-client`, audio or GL bindings).
    Prefer small, well-maintained ones. Declare them only for Linux, under
    `[target.'cfg(target_os = "linux")'.dependencies]` in `wallpaper/Cargo.toml`, so the
    Windows build and its dependency tree stay exactly as they are.
- `core` and `cat` stay free of I/O, unsafe code and dependencies on every platform, so they can
  be tested anywhere.
- Commit messages: a short summary line, then what changed and why.
- Commit identity (owner's decision, December 2026): agents commit as `Claude <noreply@anthropic.com>` (not as the owner) and end the message with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`. Earlier commits under the owner's name stay as they are.
- **One cat on every system: shared code first.** The cat's host (`wallpaper/src/katze/host.rs`
  and its neighbours `ki.rs`, `bubble.rs`, `dragon.rs`, `slide.rs`, `config.rs`) and her menu
  (`wallpaper/src/menu.rs`, a menu as data) are shared by Windows and Linux. They reach the
  system only through `sys`: `katze/windows/` or `katze/linux/`, which offer the same names with
  the same signatures (no traits, no dynamic dispatch). A new feature of the cat goes into the
  shared files, so it appears on both systems at once. A platform module only grows when a
  feature needs a new kind of system call; then add it to both (the other system's build
  tells you what is missing: `cargo check --target x86_64-pc-windows-gnu` from Linux, `cargo
  build` on Linux). What one system cannot do is a constant there (`CAN_HIDE_FROM_CAPTURE`,
  `chat::AVAILABLE`, `house::AVAILABLE`) that the shared code asks, not a `cfg` in the shared
  files. The wallpaper itself is not shared this way yet; `docs/PLATFORMS.md` has the plan.
- Linux (issue #9): `wallpaper/src/linux/` holds the X11 backend (the windmill wallpaper with a software rasterizer, autostart, the tray as a StatusNotifierItem in `sni.rs`, sound in `pulse.rs`), and the cat's system layer is `wallpaper/src/katze/linux/`. Its X11 tests start a private `Xvfb` and skip when it is not installed.
  The built-in simulations `wallpaper/src/scenes/sims.rs`, `parkour.rs` and `dvd.rs` are compiled on Linux as they are, against the shim in `wallpaper/src/linux/shared/` (it stands in for `crate::gpu`, `crate::scene` and `crate::scenes`, which `main.rs` imports there). When you change those files, use only the renderer calls the shim offers (`gpu.batch`, `texture`, `update`, `quad`, `ctx.target/now/scale/mouse`) or extend the shim; `cargo test` on Linux (CI) tells you. The OpenGL tests run on Mesa's software renderer in a private Xvfb, and CI sets `WINDMILL_REQUIRE_GL` so they cannot be skipped there.
