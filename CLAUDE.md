# Notes for agents working on this repository

## Language: always English

Write everything new in English: code, comments, commit messages, documentation, issues, pull
requests and review comments. This applies even when the conversation with the owner is in
German.

Exceptions, because changing them would break things that already exist:

- The program's user-facing texts stay bilingual. Every string goes through
  `crate::i18n::tr(german, english)` in `wallpaper/src/i18n.rs`; keep both versions.
- Existing setting keys, file names and command-line switches stay as they are (`wallpaper.ini`,
  `katze.ini` with keys like `groesse` or `ki_lokal`, `--katze`, `--beenden`, `--stunden`, the
  `Windmuehle.exe` name). New keys may follow the German style of the file they belong to.
- Older documents that are still in German (`README.md`, `docs/*.md`) can stay until they are
  translated; edits to them should not mix languages within a section.

## Future plans: GitHub issues labelled `future`

Ideas and plans for later live as GitHub issues with the label `future`. Before larger work, look
there; a matching issue may describe what is wanted and when it is done:

```
gh api "repos/TeaAge/windmill/issues?labels=future&state=open&per_page=100" --jq '.[] | "#\(.number) \(.title)"'
gh api repos/TeaAge/windmill/issues/NUMBER --jq .body
```

- When you implement one, mention it in the commit message (`Closes #N` once it is fully done).
- New ideas that come up and are out of scope: open a new issue with the label `future` (what,
  why, which files, when it is done) instead of leaving a TODO in the code.
- Long plans go into a document under `docs/` that the issue links to.

## Layout

This branch line is the wallpaper engine (Windows only). `main` holds an older layout with the
browser debug view and the C interface.

```
core/       windmill-core       the windmill simulation, styles, sounds (pure Rust, no unsafe)
cat/        windmill-cat        the desktop cat: body, animation, behaviour, mood, toys, voice,
                                software renderer (pure Rust, no dependencies, no unsafe)
wallpaper/  windmill-wallpaper  the Windows program; src/katze/ is the cat's own process
docs/       user documentation and plans (KATZE.md, ZUKUNFT-KATZE.md)
packaging/  winget manifests, signing, release notes
```

## Building and testing

- CI runs on `windows-latest`: `cargo test --workspace --locked` and
  `cargo build --release -p windmill-wallpaper --locked`. Commit `Cargo.lock` with any
  dependency change.
- From Linux, `cargo test --workspace` runs the portable tests (`core`, `cat`, the
  cross-platform parts of `wallpaper`), and
  `cargo check --target x86_64-pc-windows-gnu -p windmill-wallpaper --tests` checks the Windows
  code (`rustup target add x86_64-pc-windows-gnu`).
- `cat/examples/` render the cat offline (`life`, `film`, `poses`) for checking animation
  without Windows.

## Conventions

- No new dependencies. The only external crate is `cros-codecs` (video parsing). Windows APIs
  are declared by hand in `wallpaper/src/win32.rs` (and `wallpaper/src/katze/ffi.rs` for the
  cat).
- `core` and `cat` stay free of I/O, unsafe code and dependencies, so they can be tested
  anywhere.
- Commit messages: a short summary line, then what changed and why.
