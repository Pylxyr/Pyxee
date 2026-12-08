# Releasing

## One click

1. On GitHub: **Actions -> Cut release -> Run workflow**. Leave the branch on `main`.
2. Pick **patch**, **minor** or **major** (or type an exact version such as `0.2.0` or `0.2.0-rc1`; a `-` makes it a pre-release) and run it. On a release candidate, the pick that matches it releases it: `0.6.0-rc4` becomes `0.6.0` with **minor** or **patch**, `0.5.1-rc1` becomes `0.5.1` with **patch**. A bigger pick bumps from its base (`0.5.1-rc1` + **minor** is `0.6.0`, `0.6.0-rc4` + **major** is `1.0.0`). Type an exact version such as `0.6.0-rc5` for the next candidate.

That is all. The workflow then:

1. works out the next version;
2. runs two things side by side: the full CI on `main` (UI check/tests/build, `cargo fmt`, clippy, tests, generated bindings, the release scripts' own tests, `cargo deny`), and the Windows build of `main` with the new version written into every file that carries it. The build makes the minimal static FFmpeg libraries the audio decoder links (cached; there is no ffmpeg program, audio is decoded in-app), the UI, the installer and the portable zip (which packs the program the installer build made, not a second build of it), then **installs the installer silently and checks that no ffmpeg program or libav DLL slipped in, that the FFmpeg LGPL text is installed, that no yt-dlp is in it, and that the installed program is byte for byte the `Pyxee.exe` in the portable zip**;
3. only when both pass: commits `Release X.Y.Z` on `main` and pushes the commit and the tag `vX.Y.Z` in one atomic push. The commit must hold exactly the files the build used (their git tree is compared), and if `main` moved in the meantime the push is refused. If CI or the build fails, nothing is bumped or tagged;
4. writes the release notes (below), creates the release as a draft, uploads the installers, `SHA256SUMS.txt`, the third-party notices and the FFmpeg LGPL text, then publishes it. A signed build-provenance attestation is added when the repository allows it.

Side by side, a release takes about as long as the Windows build alone, instead of CI plus the build plus a second build of the program for the zip.

The first release ever (no `v*.*.*` tag yet) publishes the version already in the files as it is.

Every version, pre-releases (`-rc1`...) included, gets the NSIS installer (`Pyxee_<version>_x64-setup.exe`) and the portable zip. There is no MSI.

## Release notes

`scripts/release_notes.py` writes the "What's changed" section. It tries, in order:

| Layer | When it is used |
|---|---|
| **AI summary** of the real diff, in plain user-facing language | a key is configured (below), otherwise GitHub Models with the built-in token |
| Commit messages grouped into Added / Fixed / Changed / Removed (`WP4:` style labels are dropped) | no AI service answered |
| What the code shows for vague messages ("Update main.rs"): new app commands, new settings, new screens, new public items, files per area | commits that say nothing |

Nothing needs configuring: GitHub Models is free and uses the workflow's own token. For better notes add one of these in **Settings -> Secrets and variables -> Actions**:

| Name | Kind | Meaning |
|---|---|---|
| `ANTHROPIC_API_KEY` | secret | use Claude (default model `claude-sonnet-5-5`) |
| `AI_API_KEY` + `AI_BASE_URL` + `AI_MODEL` | secret + 2 variables | any OpenAI-compatible service (Gemini, Groq...) |
| `RELEASE_NOTES_MODEL` | variable | override the model for whichever service is used |
| `AI_MAX_OUTPUT_TOKENS` | variable | most tokens the model may write (default 3000, at most 16000). A model that thinks first (Gemini 2.5 and the like) spends part of it thinking, so a big diff can use it all before the first word; the script then asks once more with 4 times as much, and this sets where it starts |
| `AI_MAX_INPUT_CHARS` | variable | most characters of diff sent to the `AI_*` service (default 24000) |

Preview the notes for any two tags on your own machine: `python scripts/release_notes.py --tag v0.2.0 --prev v0.1.0 --repo Pylxyr/Pyxee` (add `--ai` with a key in the environment).

## Dry run

**Actions -> Release -> Run workflow**, enter a version. It checks, builds and tests the installer and uploads it as a workflow artifact, and publishes nothing. The version must already be in the files (`python scripts/bump_version.py 0.2.0` first, on a branch).

## If a release fails

The run summary says what to do. Short version: a flaky step (network, runner) -> **Re-run failed jobs**, which is safe to repeat. A failed check or build leaves nothing behind: fix it on `main` and cut the release again. Only a failure after tagging (publishing) leaves a tag: fix it on `main`, `git push --delete origin vX.Y.Z`, and cut the release again.

## Repository settings it relies on

- **Settings -> Actions -> General -> Workflow permissions**: *Read and write*, or the bot cannot push the version commit and tag.
- If `main` is protected, allow the `github-actions[bot]` to push to it (or use a rules bypass for it). Make the **`ci-ok`** check the required one: it fails if any CI job failed.
- Optional: Dependabot opens weekly update PRs for GitHub Actions, Cargo and npm (`.github/dependabot.yml`); action versions are pinned to commit SHAs, so they only change through those PRs.

## Versions by hand

`python scripts/bump_version.py 0.2.0` sets every file (`Cargo.toml`, `Cargo.lock`, `ui/package.json`, its lockfile, `tauri.conf.json`, and for a final release the `pkgver` of `packaging/arch/PKGBUILD`, which the Arch package builds its release tag from, and the installer's name in `README.md`'s install line; a pre-release leaves both alone). The release notes' installation section (`.github/release-notes-header.md`) says `{VERSION}`, which the release fills in; `--check v0.2.0` verifies them; `--next minor` prints the next version. CI runs the check on every push so the files cannot drift apart.

## Portable build
`cargo xtask portable` (Windows) builds the program without an installer and writes `target/portable/Pyxee_<version>_x64-portable.zip`. The zip holds one folder: `Pyxee.exe`, `THIRD_PARTY_NOTICES.txt`, `FFmpeg-LGPL-2.1.txt`, `README.txt` and `portable.txt`. `portable.txt` next to the program is what turns portable mode on: the library, settings, logs and the web view's own files live in `data\` beside `Pyxee.exe` (nothing in the user's profile, no Roaming-to-Local move); deleting `portable.txt` gives the normal per-user folder. The zip never contains a `data` folder, an ffmpeg program or a libav DLL (libav is linked in statically); the packer refuses to finish if one slips in, and `scripts\check-windows.cmd -Installer` opens the finished zip again to prove it. It needs the WebView2 runtime (part of Windows 11 and current Windows 10), which the installer would otherwise download.

The release workflow builds the zip after the installers with `PYXEE_APP_BUILT=1`, so it packs the program the installer build has just made (and signed, with a certificate) instead of building it again; it then unpacks it, checks the marker and that no `yt-dlp.exe` is in it, and attaches it to the release; it is covered by `SHA256SUMS.txt` like the installers. A portable copy never runs an installer: Settings > Updates tells it to download the new zip and unpack it over the folder (`data\` is not in the zip, so it stays). yt-dlp, if the user installs it, goes into `data\tools`.

## Notices
`crates/app/licenses/` holds the licence texts and notices that ship with the app (the FFmpeg LGPL text and the notices); the release uploads them next to the installers. They are plain committed files: nothing generates or checks them, so update them by hand when the FFmpeg version changes.

## yt-dlp is not bundled
Installers and the portable zip do not include yt-dlp, and the release workflow downloads nothing from yt-dlp's repository: Pyxee plays and searches music without it. Users who want it as a fallback install it from Settings > Updates, which downloads the newest release from yt-dlp's own repository onto their machine (checked against its `SHA2-256SUMS`). Even a yt-dlp that an older installer left next to the app is not started unless the user turns on Settings > Updates > Use yt-dlp (off by default). Pyxee's own licence notices therefore only cover FFmpeg and the compiled-in packages. `cargo xtask tools` still downloads a yt-dlp into `crates/app/binaries` for running a debug build from the source tree; no release step calls it. CI still checks the app's yt-dlp format selector against the real yt-dlp, because it is used whenever someone installs it. To bundle yt-dlp again, revert the commit that removed it (it touched `tauri.bundle.conf.json`, `xtask`, `release.yml` and the licence files).

## Code signing
Signing is wired in and **off until a certificate exists**. Nothing is faked: without a certificate the build is unsigned and says so (and the release notes say "not code-signed"). It is configured with environment variables, so no secret is ever in the repository, in a Tauri config or on a printed command line:

| Variable | Meaning |
|---|---|
| `PYXEE_SIGN_CERT_FILE` + `PYXEE_SIGN_CERT_PASSWORD` | a `.pfx` code-signing certificate and its password |
| `PYXEE_SIGN_THUMBPRINT` | or the SHA-1 thumbprint of a certificate already in the Windows certificate store (hardware token, EV) |
| `PYXEE_SIGN_TIMESTAMP_URL` | RFC 3161 timestamp server (default `http://timestamp.digicert.com`), so signatures outlive the certificate |
| `PYXEE_SIGNTOOL` | path to `signtool.exe` (default: newest Windows SDK, then PATH) |
| `PYXEE_REQUIRE_SIGNING=1` | a build without a certificate is an error |

With a certificate configured, `cargo xtask installer` and `cargo xtask portable` sign everything Tauri produces (the program, the uninstaller, the NSIS installer, through `bundle.windows.signCommand` calling `cargo xtask sign-file`) and `Pyxee.exe` in the zip, then check each file with `Get-AuthenticodeSignature` and fail unless it is `Valid`. To sign releases from GitHub Actions add the repository secrets `WINDOWS_CERT_PFX_BASE64` (the `.pfx`, base64) and `WINDOWS_CERT_PASSWORD`; the workflow then sets the variables above, requires signing, and the release notes drop the "not code-signed" line. **Blocked on the operator**: a code-signing certificate (an OV or EV certificate from a CA, or Azure Trusted Signing through `PYXEE_SIGNTOOL`). Also still to confirm on a Windows machine with a certificate: that the installed Tauri CLI accepts the `{cmd, args}` form of `signCommand` used here.

**What the in-app updater does with signing.** The installer is always checked against `SHA256SUMS.txt` from the same release. In addition, when the running Pyxee has a valid Authenticode signature, the downloaded installer must also be validly signed with the same signer subject (the certificate's distinguished name, compared ignoring case and spacing) before it is run; otherwise it is deleted and the update is refused. A running copy that is unsigned keeps the checksum-only check, so people on today's unsigned releases can still update. The consequence for you: once releases are signed, keep the same certificate subject across renewals, or users on the old signed version will be refused the next installer. (`pyxee_shell::update::check_publisher`; signatures are read with Windows PowerShell's `Get-AuthenticodeSignature`.)

## Discord Rich Presence ID
Releases are built with the Discord application ID baked in, so users set nothing. The ID ships inside the exe, so it cannot be truly secret, but it is kept out of logs, the UI and the docs: it is a repository **secret** (Settings > Secrets and variables > Actions > **Secrets** > `PYXEE_DISCORD_CLIENT_ID`), so Actions masks it in public logs. The release workflow passes it to the build; unset or empty builds with presence off, as do forks. Users cannot override it at run time. Never store the application's client secret or any bot token anywhere; Pyxee does not use them.

Last.fm scrobbling works the same way: releases are built with the Last.fm API account's key and shared secret baked in. Both are repository **secrets** (`PYXEE_LASTFM_API_KEY` and `PYXEE_LASTFM_API_SECRET`, same place as above), passed by `cut-release.yml` to `release.yml` and on to the build. Unset or empty builds with scrobbling unavailable, as do forks. Each user signs in to their own Last.fm account in the browser; only their session key is saved, in the Windows Credential Manager (older versions kept it in `shell.json`; it is moved there the first time it is seen).

## In-app updates
Settings > Updates asks `api.github.com/repos/Pylxyr/Pyxee/releases` for the newest release when the button is pressed, and once at start only when "Check for updates on startup" is on (`pyxee.checkUpdatesAtStart` in `ui-prefs.json`, off by default; `App.svelte` reads `prefs.checkUpdatesAtStart` before `updates.checkAtStartup`) (drafts never count; pre-releases count only when the running build is one or when Settings > Updates > "Include pre-releases" is on, which is `checkPrereleases` in `shell.json`, off by default). "Download and install" fetches the `-setup.exe`, checks it against the release's `SHA256SUMS.txt` (written by the workflow above), starts it with `/UPDATE /P /R` and quits Pyxee. Those three are the installer's own switches: update mode (no reinstall page, **no uninstall of the old version**: the files are replaced in place, shortcuts and data stay), passive mode (a progress bar, no questions) and relaunch (Pyxee starts again by itself when the files are in place). The installer is kept in `%TEMP%\pyxee-update` while it runs and removed at the next start. A copy of Pyxee that is signed also refuses to update when it cannot read its own signature (Windows could not be asked), since it could not then compare the publisher; the release page has the installer. The checksum list is published with the installer in the same release, so it proves the download is intact, not that the release itself is trustworthy: that is what the publisher check (once signing is on) and the build attestation are for. A release without an installer and checksum list is reported with its page instead. The installers are unsigned until a certificate is configured (see Code signing), so SmartScreen may still ask. The decisions are in `pyxee_shell::update` (unit tested); the network and process calls are in `crates/app/src/updater.rs`.

yt-dlp is updated separately: its published `SHA2-256SUMS` is compared with the copy in use, a newer one is downloaded, verified, test-run (`--version`) and only then renamed over `<data folder>\tools\yt-dlp.exe`, which `YtDlpSource` prefers over the installed copy (so no restart). If any step fails the working copy is untouched; no backup copy is kept. `PYXEE_YTDLP` pins a copy and disables the updater. A Linux or macOS build is deliberately not part of this.


## Signing the update list

The in-app updater downloads the installer and `SHA256SUMS.txt` from the same release, so the checksum alone only proves the download is intact, not who published it. To close that gap the release also carries `SHA256SUMS.txt.sig`, an Ed25519 signature of that exact file, and a program built with the public key installs nothing whose list does not verify.

One-time setup:

1. `cargo xtask update-keygen` prints a seed and a public key. Keep the seed secret.
2. Store the seed as the repository **secret** `PYXEE_UPDATE_SIGNING_SEED` and the public key as the repository **variable** `PYXEE_UPDATE_PUBLIC_KEY`.
3. The next release is built with the key (the `build` job reads the variable) and signs its list (the `release` job reads the secret). A release that sets the variable but not the secret fails instead of publishing something users could not update to.

Rules: the first release that carries the key cannot be installed by older programs through a signed check (they have none), and every release after it must be signed, so keep the seed safe. Losing it means users must install a new program by hand once. Builds without the variable (local builds) keep the checksum-only check and log a warning. This is independent of the Windows code-signing certificate, which still protects the installer on the machine.
