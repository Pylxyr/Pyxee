# Licensing

Copyright © 2026 Pylxyr. Pyxee code and documentation are [GPL-3.0-only](../LICENSE). The [historical terms](../LICENSES/MIT-historical.txt) continue to cover earlier releases through v0.9.7. Third-party code, images and fonts retain their own terms. See [credits](credits.md).

Private modifications need no publication. When distributing a modified build, keep notices, identify changes and dates, give recipients the GPL and provide the complete corresponding source under GPL version 3, including the build scripts. Follow section 6 for binary distribution, including installation information where applicable. Contributions require no CLA.

Before porting, check the exact file header and compatibility. Keep the original notices. In the file record the permanent source URL, commit, licence, copyright holder and changes. Add a matching entry in credits and the shipped notices.

## Rebuilding with FFmpeg

Pyxee links unmodified LGPL-2.1-or-later libraries statically. [The build script](../scripts/build-ffmpeg.sh) pins the upstream source and excludes GPL and nonfree options. Use the release tag and [that FFmpeg source](https://github.com/FFmpeg/FFmpeg/tree/b591b1fc0f69af869a2462963b96ef8aeeb456b6). Run `cargo xtask ffmpeg`, then rebuild Pyxee. For a modified build, point `PYXEE_FFMPEG_DIR` at a compatible install prefix with include and lib directories and rebuild the Rust target. Debugging and reverse engineering to replace the library are permitted.

Distributors must provide the matching library source and the application source or relinkable objects, scripts and notices alongside binaries. Verify the exact source, including any changes, before distribution. See [LGPL 2.1 section 6](https://www.gnu.org/licenses/old-licenses/lgpl-2.1.html#section6) and [FFmpeg legal guidance](https://ffmpeg.org/legal.html).
