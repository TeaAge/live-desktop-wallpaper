# Notes for agents working on this repository

## Language: always English

Write everything new in English: replies to the owner, code, comments, commit messages,
documentation, issues, pull requests and review comments. This applies even when the owner
writes in German. Never answer in German.

Exceptions, because changing them would break things that already exist:

- User-facing program texts that exist in German and English stay bilingual; keep both
  versions.
- Existing setting keys, file names and command-line switches stay as they are (for example
  `wallpaper.ini`, `katze.ini` with keys like `groesse`, `--katze`, `Windmuehle.exe`).
- Older documents and commit history that are in German can stay until they are translated;
  edits to them should not mix languages within a section.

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
gh api "repos/TeaAge/windmill/issues?labels=future&state=open&per_page=100" --jq '.[] | "#\(.number) \(.title)"'
gh api repos/TeaAge/windmill/issues/NUMBER --jq .body
```

- When you implement one, mention it in the commit message (`Closes #N` once it is fully done).
- New ideas that come up and are out of scope: open a new issue with the label `future` (what,
  why, which files, when it is done) instead of leaving a TODO in the code.
- Long plans go into a document under `docs/` that the issue links to.

## Branches

`main` holds the portable windmill core with the browser debug view, the C interface and the
old machine-code version. The Windows wallpaper engine and the desktop cat live on other
branches (`v1.2` and the branches based on it); they have their own `CLAUDE.md` with their
layout and build commands. Check which branch an issue is about before starting.

## Layout of `main`

```
core/          windmill-core  the windmill simulation, sounds and styles (pure Rust, no
                              dependencies, no unsafe, no I/O)
ffi/           windmill-ffi   C ABI (cdylib) for the wasm view and native hosts; windmill.h
web/           browser debug view (Canvas 2D + WebAudio); the wasm is embedded in
               web/windmill_wasm.js, rebuilt by build_web.ps1
tools/         run-wasi-tests.mjs runs the core tests under Node
maschinencode/ the earlier version in hand-written x86-64 machine code
docs/styles/   style screenshots used by the README
```

## Building and testing

- `cargo test -p windmill-core` (needs a native linker).
- Without one: `cargo test -p windmill-core --release --target wasm32-wasip1 --no-run`, then
  `node tools/run-wasi-tests.mjs <path printed by the previous command>`.
- After changing Rust code used by the web view, rebuild it with `build_web.ps1` and commit
  `web/windmill_wasm.js`.

## Conventions

- `core` stays free of dependencies, I/O and unsafe code, so every surface can use it.
- Commit messages: a short summary line, then what changed and why.
