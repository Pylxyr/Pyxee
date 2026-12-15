# Getting started

1. Start Pyxee and use the search box to find a song, video, artist or playlist.
2. Add what you find to your queue and let it play.
3. Open **Settings** (at the bottom of the sidebar, or the gear icon at the top right of a narrow window) to change how Pyxee looks and behaves.

Home puts the featured record next to recent songs when space allows. Use **See all** for history. In **Library → Liked songs**, filter by song, artist or album. Selecting a filtered row plays the matches. **Play all** still plays every like. The **Playlist** action on the top search result opens the playlist picker directly.

Use **Queue → Now playing** to return to the current song. Open the cover for **Up next**, **Lyrics** and **About**. Choose **Focus lyrics** for a larger reading view.

| Where in Settings | What you find there |
|---|---|
| **Appearance** | Themes, colour taken from the album art, and the interface size. |
| **Layout** | Corners, surfaces, panels and the home page. |
| **Playback** | Output device (**Automatic** plays on earphones, earbuds or a headset whenever one is connected, pauses when they are disconnected and plays on when they are back; otherwise the system default), crossfade, **Automix** (a gapless join, a beat-matched mix or an outro mix chosen for each pair of songs; off by default), **Even out the volume** and its loudness target, the equalizer, tempo and pitch, and **SponsorBlock** (skip the parts of a video that are not the song; off by default). |
| **Windows** (called **System** on Linux) | Keep playing in the tray, keep the window on top of other windows (also in the tray menu), start with your computer, song-change notifications, tray controls and the sleep timer. |
| **Connections** | **Discord** and **Last.fm**. |
| **Updates** | Check for Pyxee updates or install the optional yt-dlp and playback helper tools. |
| **Diagnostics** | See hourly player requests, refusals, retries and cooldowns. Log folder controls appear when logging is on. |

**Library** -> **Offline** keeps the songs you play on this PC, so they play again without the network. It is **off until you pick a size** (from 64 MB up to 4 GB); the songs played longest ago are removed first when it is full.

Discord, Last.fm and SponsorBlock are optional and **off until you switch them on**. Discord and Last.fm only work in builds that include the matching application ID or key, which the official releases do. See [What leaves your computer](privacy.md).

Your library, queue and the yt-dlp you installed (if any) are kept in Pyxee's data folder: see [Where Pyxee keeps its files](data-folder.md).

## Updates

**Install playback helper** downloads the optional rustypipe-botguard tool. Enable **Allow the playback helper for this session** separately if you trust it. Pyxee tries ordinary playback first. The switch resets on quit. [Privacy and external programs](privacy.md#optional-desktop-playback-helper) explains what the helper receives.

- **Windows:** open **Settings** -> **Updates**. Pyxee checks for a newer version and installs it for you (a portable copy downloads the new zip instead). If you turn on **Check for updates on startup** (off by default), it also looks for a newer version by itself when it starts, and only tells you if there is one.
- **Linux:** Pyxee does not replace itself. The update steps are in [Pyxee on Linux](linux.md#updating). **Updates** still tells you when a newer version is out.
- **Both:** **Updates** also installs and updates yt-dlp, which is optional and not included with Pyxee. Without it Pyxee plays and searches music; with it Pyxee has a fallback for when YouTube does not answer directly (a song's audio, or a search). **Use yt-dlp** is off by default: Pyxee never starts a yt-dlp it finds (an old copy next to the app, one in the data folder, one on your PATH) until you turn it on there.

Back to the [README](../README.md).
