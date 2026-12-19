# Pyxee maintainer notes (`dev` branch)

This branch holds the documentation written for the maintainer alone. `main` keeps only what a user or advanced user
needs to install, run, update, troubleshoot and trust Pyxee (README, SECURITY, licences and notices, and the short pages
in `docs/`).

## Why an orphan branch

`dev` shares no history with `main` (it was started with `git worktree add --orphan`), for three reasons:

- **Nothing leaks back by accident.** A `git merge dev` into `main` fails with "refusing to merge unrelated histories";
  only a deliberate `--allow-unrelated-histories` would bring these files over, and `main`'s CI fails if any of the
  moved paths reappear there (`scripts/check_docs.py`).
- **It survives a deleted clone.** It lives on `origin`; `git worktree add ../Pyxee-dev dev` brings it back next to a
  fresh clone, so it can be edited without switching branches.
- **Same paths.** Files keep the paths they had on `main` (`docs/engine.md`, `crates/app/installer/README.md`), so
  old commits, code comments (written as `dev:docs/engine.md`) and the files here line up.

The files were copied from `main` at 7e0c059 (Release 0.9.4 + one commit). Their earlier history stays in `main`'s
history (`git log -- docs/engine.md` on `main`); nothing was rewritten.

## Index

| File | What it is |
|---|---|
| [ANDROID_PORT.md](ANDROID_PORT.md) | The native Android app: checklist of every part of the work, and its status |
| [docs/android/](docs/android/) | Android decisions: toolkit bake-off, architecture, versions, design study, feature ranking, measurements |
| [docs/design/](docs/design/) | The desktop redesign: plan, decisions, requests, before and after screenshots |
| [docs/development.md](docs/development.md) | Building, running, testing, the environment variables of developer builds |
| [docs/releasing.md](docs/releasing.md) | Cutting a release, signing, the update list |
| [docs/core.md](docs/core.md) | The playback core's contract |
| [docs/engine.md](docs/engine.md) | Engine and sources (YouTube clients, libav build, retry) |
| [docs/library.md](docs/library.md) | The library database |
| [docs/shell.md](docs/shell.md) | Windows shell integration (tray, SMTC, flyout); partly stale |
| [docs/ui.md](docs/ui.md) | The desktop interface |
| [docs/performance.md](docs/performance.md), [docs/measuring.md](docs/measuring.md) | Desktop performance and how it is measured |
| [docs/icon.md](docs/icon.md) | The logo and icon pipeline; stale |
| [docs/android-tauri.md](docs/android-tauri.md) | The first Android build (Tauri 2 mobile, 0.9.4), replaced by the native app |
| `docs/screenshots/*.webp` | The generated desktop screenshot set (`scripts/shots/capture.mjs --shots`) |
| `crates/app/installer/README.md` | How `installer.nsi` differs from Tauri's template |
| `crates/app/binaries/README.md` | What `cargo xtask tools` puts in that folder |
