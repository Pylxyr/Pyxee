Pyxee is licensed under **GPL-3.0-only**. The source archive for this tag includes the build scripts. See [licensing and relinking](https://github.com/Pylxyr/Pyxee/blob/main/docs/licensing.md).

## Installation

Pyxee is for **Windows 10 (22H2) and Windows 11**.
<!-- android -->
This release also has the **Android** app, for phones with Android 8.0 or later.
<!-- /android -->

### Windows

Download **`Pyxee_{VERSION}_x64-setup.exe`** below and run it. Audio is decoded inside Pyxee itself, and yt-dlp is optional and not included (Settings > Updates installs it as a fallback for when YouTube does not answer Pyxee directly). The installer downloads the WebView2 runtime if your PC does not have it yet.

**Windows SmartScreen:** the installer is not code-signed yet, so Windows may show "Windows protected your PC". Choose **More info**, then **Run anyway**. To check the file first, compare its SHA-256 with `SHA256SUMS.txt` (`Get-FileHash <file>` in PowerShell).

<!-- android -->
### Android

Not sure which to take? Download **`Pyxee-{VERSION}-universal.apk`**: it runs on every phone. If you know your phone's processor, the smaller one made for it is enough: **`Pyxee-{VERSION}-arm64-v8a.apk`** for nearly every phone from the last ten years, **`Pyxee-{VERSION}-armeabi-v7a.apk`** for older 32-bit phones.

Open the downloaded file on the phone and allow your browser or file manager to install apps when Android asks (once). Pyxee is not in the Play Store. A newer APK installs over an older one and keeps your likes, playlists and history.
<!-- /android -->

Logging is off by default, so Pyxee writes no log file. If something misbehaves, tell us what you were playing and what happened.
