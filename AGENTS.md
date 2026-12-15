# Pyxee

Use `rg`, never `grep`. Tests must never contact the real network. Live probes require both an ignored test and explicit environment opt-in.

## CI

- UI in `ui/` — `npm ci`, `npm run check`, `npm test`, `npm run build`, `npm audit --omit=dev`.
- Windows and Linux — `cargo xtask ffmpeg` (MSYS2 make, nasm, diffutils and pkgconf on Windows), `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --locked`. Check generated bindings for changes.
- Run `python -m unittest discover -s scripts/tests`, `python scripts/bump_version.py --check v<VERSION>` with the current version, `python scripts/check_docs.py`, `python scripts/check_tauri_free.py`, `cargo deny --locked check advisories licenses sources`.

## Pull requests

Use small commits with plain messages and no attribution trailers on separate `codex/` branches. Stack dependent PRs. Describe changes, evidence and outstanding checks. Never push main, force push or rewrite history.

## Pushing from this machine

Rung 5 on 2026-12-15. Public reads worked but Windows denied Credential Manager, elevation was unavailable, neither token variable was set and gh had no usable login. Keep local branches and hand off `git push -u origin codex/<name>` in the checkout that owns them.
