# What leaves your computer

Pyxee plays music from the internet, so it has to talk to a few services. This is what it sends and why. There is nothing to sign up for, and Pyxee never signs in to YouTube.

### Always, so that music can be found and played

| Service | Information transmitted | Purpose |
|---|---|---|
| **YouTube / Google** | What you search for, requests for the audio of the songs you play (made with an anonymous visitor id that YouTube hands out and Pyxee keeps in memory for a few hours), and requests for thumbnails and cover art. | Finding music, playing it, and showing artwork. |
| **lrclib.net** | The song title, artist and duration of the song whose lyrics you are viewing. | Looking up lyrics. This happens when the lyrics panel is open for the playing song. |
| **GitHub** | A request for the list of Pyxee releases, which includes the Pyxee version you run. | Checking for a newer version of Pyxee. This happens when you press **Check for updates** in **Settings** -> **Updates**, and when Pyxee starts only if you turned on **Check for updates on startup** (off by default). |

Like any request on the internet, each of these also sees your IP address. yt-dlp is optional and not included, and is not used unless you turn on Settings > Updates > Use yt-dlp; if you do, it is a separate program that Pyxee runs when it needs it, and it makes its own connections to YouTube. When you press **Check yt-dlp**, install it or choose to install an update, Pyxee also contacts GitHub to get yt-dlp or a new Pyxee installer.

### Only if you turn them on

| Service | Information transmitted | Purpose |
|---|---|---|
| **Last.fm** | The artist, title and length of the song playing now, and of the songs you have listened to, with the time you listened. | Scrobbling to your Last.fm account. **Opt-in:** off until you switch it on, and nothing is sent while it is off. The first time, your browser opens so you can allow Pyxee on Last.fm. Pyxee never sees your Last.fm password. **Settings > Connections > Clear Last.fm data** signs out: it forgets the saved sign-in and deletes the scrobbles still waiting to be sent, and turns scrobbling off. On Windows the saved sign-in is in the Windows Credential Manager, for a portable copy too; uninstalling with "Delete app data" ticked removes it as well. |
| **Discord** | The title and artist of the song playing now, how far into it you are and how long it is, and the web address of its cover picture (which includes the YouTube video id; songs from your own folders send no picture). | Discord Rich Presence ("Listening to Pyxee"). **Off by default** (since version 0.6.0): nothing is shared with Discord unless you turn it on. When on, Pyxee hands the song to the Discord app running on your computer, which shows it on your profile. |

| **Spotify** (accounts.spotify.com, api.spotify.com) | The client id of the Spotify app **you** made, the sign-in in your browser, and requests for the names and songs of your playlists and Liked Songs. | Importing your own playlists (**Library** -> **Playlists** -> **From Spotify**). **Opt-in:** nothing is sent until you paste a client id in **Settings** -> **Connections** and press **Connect**. Pyxee never sees your Spotify password, and plays nothing from Spotify: each imported song is looked up on YouTube Music like a song list (one search per song, at most 500), and only that playlist's songs are read. On Windows the sign-in is kept in the Windows Credential Manager (elsewhere only until Pyxee quits); **Disconnect** forgets it. |
| **Deezer** (api.deezer.com, link.deezer.com) | The number of the public Deezer playlist whose link you pasted (or the short share link itself), and your IP address. No account, no key and nothing about you. | Importing that playlist (**Library** -> **Playlists** -> **From a link**). **Only when you ask:** nothing is sent to Deezer until you paste a Deezer link there and press **Import**. Its songs are then found on YouTube Music like any search. A YouTube or YouTube Music link goes to YouTube Music, as everything else in Pyxee does. |
| **SponsorBlock** (sponsor.ajay.app, or a server you name) | The first four characters of a hash of the video id of each YouTube song that starts playing (never the id itself), the categories you chose, and your IP address. | Stepping over the parts of a video that are not the song. **Opt-in:** **Settings** -> **Playback**, off by default; nothing is sent while it is off. Songs from your own folders send nothing. |
| **YouTube / Google** (youtube.com, googlevideo.com): music video | The video id of the YouTube song playing now, a request to YouTube's player for that video's streams (with the anonymous visitor id above), and then requests for the video picture itself, at the size you chose (up to 4K). | Showing the song's music video, muted, behind **Now Playing**. **Opt-in:** **Settings** -> **Layout** -> **Video behind Now Playing** -> **Music video from YouTube**, off by default. Nothing is asked while Now Playing is closed, the window is hidden or minimised, or the music is paused; songs from your own folders send nothing. A video file of your own sends nothing at all. |

### Good to know

- Search suggestions while you type are **off** in normal builds, so what you type is only sent when you run a search.
- This section covers what Pyxee itself does. What YouTube, Google, lrclib.net, GitHub, SponsorBlock, Spotify, Deezer, Last.fm and Discord do with the information they receive is up to them and their own policies.
- While **Even out the volume** is on, Pyxee measures how loud each song is on your computer, from the audio it has already loaded, and keeps the result there. Nothing is sent anywhere for it.
- Songs kept for playing offline (**Library** -> **Offline**, off by default) are stored only on your computer. Keeping them sends nothing extra: they are what Pyxee had already downloaded to play them.
- When a song cannot be played because the connection dropped or YouTube asked Pyxee to slow down, Pyxee asks YouTube for the same song again by itself, after 2, 4, 8, 16, then every 30 seconds, for at most about eleven minutes. These are the same requests that playing it makes; pausing stops them.
- **Explore** -> **Charts** and the **Mix** and **Radio** buttons ask YouTube Music for its charts (with the country you pick, or none to let YouTube pick) and for its stations, like the rest of Explore. The country you picked is kept with the page's other settings.
- On Windows, the installer may also download Microsoft's WebView2 runtime if your PC does not have it.
- Pasting a YouTube or YouTube Music link into the search box looks up that one song (or lists the songs of that playlist) the way playing it would. Only the video's id is taken from the link: the rest of it (tracking parameters, the time to start at) is dropped and never sent, and a link is never sent as a search suggestion.
- **Settings** -> **Playback** -> **Output device** lists the audio devices your PC has. Which one you pick is saved in Pyxee's settings on your computer and goes nowhere.
- **Export** (on a playlist) and **Import playlist** (in **Library** -> **Playlists**) use a `.json` file in a place you choose in the system's own dialog, and send nothing. An exported file holds the YouTube id, title, artist and length of each song, and no songs from your own folders (so no file paths are handed out). An imported Pyxee file is not trusted: it is size-limited and every entry is checked, and only plain YouTube songs are taken. Importing a song list (`.csv`, `.m3u`, `.txt`) sends one YouTube Music songs search per listed song (the artist and title words, at most 500 of them) and nothing else.

Back to the [README](../README.md). Pyxee's own files on your computer are described in [Where Pyxee keeps its files](data-folder.md).
