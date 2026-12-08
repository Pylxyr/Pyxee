## Installation

Pyxee is for **Windows 10 (22H2) and Windows 11**.

Download **`Pyxee_{VERSION}_x64-setup.exe`** below and run it. Audio is decoded inside Pyxee itself, and yt-dlp is optional and not included (Settings > Updates installs it if you want video, artist and playlist search). The installer downloads the WebView2 runtime if your PC does not have it yet.

**Windows SmartScreen:** the installer is not code-signed yet, so Windows may show "Windows protected your PC". Choose **More info**, then **Run anyway**. To check the file first, compare its SHA-256 with `SHA256SUMS.txt` (`Get-FileHash <file>` in PowerShell).

Logging is off by default, so Pyxee writes no log file. If something misbehaves, tell us what you were playing and what happened.
