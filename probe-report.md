# Pyxee stream client probe

- When: 2026-12-03 11:56 UTC
- Pyxee: 0.8.2
- System: windows x86_64
- Songs: dQw4w9WgXcQ, zFYEYRcjK2g

PASS: the stream opened at its start and in its middle. PARTIAL: it opened for some songs or only at the start. FAIL: no stream.

## Verdicts

| Client | In ladder | Verdict | Passed | Best format | Why not |
|---|---|---|---|---|---|
| VISIONOS | yes | PARTIAL | 1/2 | webm/opus 129 kbps | LOGIN_REQUIRED: Sign in to confirm you’re not a bot |
| IOS | yes | FAIL | 0/2 | - | YouTube's player endpoint failed (HTTP 400) |
| ANDROID | yes | FAIL | 0/2 | - | no playable audio format |
| ANDROID_MUSIC | yes | FAIL | 0/2 | - | LOGIN_REQUIRED: Please sign in |
| IOS_MUSIC | yes | FAIL | 0/2 | - | LOGIN_REQUIRED: Please sign in |
| ANDROID_VR_1_61_48 | yes | PARTIAL | 1/2 | webm/opus 129 kbps | LOGIN_REQUIRED: Sign in to confirm you’re not a bot |
| ANDROID_VR_1_37 | yes | PARTIAL | 1/2 | webm/opus 129 kbps | LOGIN_REQUIRED: Sign in to confirm you’re not a bot |
| ANDROID_VR_1_43_32 | yes | PARTIAL | 1/2 | webm/opus 129 kbps | LOGIN_REQUIRED: Sign in to confirm you’re not a bot |
| ANDROID_CREATOR | yes | FAIL | 0/2 | - | YouTube's player endpoint failed (HTTP 400) |
| ANDROID_TESTSUITE | yes | FAIL | 0/2 | - | UNPLAYABLE: This video is not available |
| ANDROID_UNPLUGGED | yes | FAIL | 0/2 | - | LOGIN_REQUIRED: Please sign in |
| IPADOS | yes | FAIL | 0/2 | - | YouTube's player endpoint failed (HTTP 400) |
| VISIONOS_0_1 | yes | PARTIAL | 1/2 | webm/opus 129 kbps | UNPLAYABLE: Sign in to confirm you’re not a bot |
| WEB | no | FAIL | 0/2 | - | UNPLAYABLE: The page needs to be reloaded. |
| WEB_REMIX | no | FAIL | 0/2 | - | UNPLAYABLE: The page needs to be reloaded. |
| WEB_CREATOR | no | FAIL | 0/2 | - | LOGIN_REQUIRED: Please sign in |
| TVHTML5 | no | FAIL | 0/2 | - | UNPLAYABLE: The page needs to be reloaded. |
| TVHTML5_SIMPLY_EMBEDDED_PLAYER | no | FAIL | 0/2 | - | ERROR: YouTube is no longer supported in this application or device. |

## Recommendation

No client of the ladder passed here. Keep yt-dlp installed: it is what plays songs now.

Loudness: 3 of 5 passing answers carried `loudnessDb`.

## Details

### VISIONOS

| Song | Verdict | Request | Playability | Audio plain/cipher | Pick | Length s | approxDurationMs | Preview | loudnessDb | First byte | Middle | ms |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| dQw4w9WgXcQ | PASS | HTTP 200 | OK | 5/0 | webm/opus 129 kbps | 213 | 213159 | no | - | ok | ok | 409 |
| zFYEYRcjK2g | FAIL | HTTP 200 | LOGIN_REQUIRED: Sign in to confirm you’re not a bot | 0/0 | - | - | - | no | - | - | - | 86 |

### IOS

| Song | Verdict | Request | Playability | Audio plain/cipher | Pick | Length s | approxDurationMs | Preview | loudnessDb | First byte | Middle | ms |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| dQw4w9WgXcQ | FAIL | YouTube's player endpoint failed (HTTP 400) | - | 0/0 | - | - | - | no | - | - | - | 270 |
| zFYEYRcjK2g | FAIL | YouTube's player endpoint failed (HTTP 400) | - | 0/0 | - | - | - | no | - | - | - | 169 |

### ANDROID

| Song | Verdict | Request | Playability | Audio plain/cipher | Pick | Length s | approxDurationMs | Preview | loudnessDb | First byte | Middle | ms |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| dQw4w9WgXcQ | FAIL | HTTP 200 | OK | 0/0 | - | 213 | 213159 | no | 1.0 | - | - | 185 |
| zFYEYRcjK2g | FAIL | HTTP 200 | OK | 0/0 | - | 239 | 238661 | no | 3.9 | - | - | 111 |

### ANDROID_MUSIC

| Song | Verdict | Request | Playability | Audio plain/cipher | Pick | Length s | approxDurationMs | Preview | loudnessDb | First byte | Middle | ms |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| dQw4w9WgXcQ | FAIL | HTTP 200 | LOGIN_REQUIRED: Please sign in | 0/0 | - | - | - | no | - | - | - | 215 |
| zFYEYRcjK2g | FAIL | HTTP 200 | LOGIN_REQUIRED: Please sign in | 0/0 | - | - | - | no | - | - | - | 92 |

### IOS_MUSIC

| Song | Verdict | Request | Playability | Audio plain/cipher | Pick | Length s | approxDurationMs | Preview | loudnessDb | First byte | Middle | ms |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| dQw4w9WgXcQ | FAIL | HTTP 200 | LOGIN_REQUIRED: Please sign in | 0/0 | - | - | - | no | - | - | - | 78 |
| zFYEYRcjK2g | FAIL | HTTP 200 | LOGIN_REQUIRED: Please sign in | 0/0 | - | - | - | no | - | - | - | 82 |

### ANDROID_VR_1_61_48

| Song | Verdict | Request | Playability | Audio plain/cipher | Pick | Length s | approxDurationMs | Preview | loudnessDb | First byte | Middle | ms |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| dQw4w9WgXcQ | PASS | HTTP 200 | OK | 4/0 | webm/opus 129 kbps | 213 | 213159 | no | 1.0 | ok | ok | 225 |
| zFYEYRcjK2g | FAIL | HTTP 200 | LOGIN_REQUIRED: Sign in to confirm you’re not a bot | 0/0 | - | - | - | no | - | - | - | 102 |

### ANDROID_VR_1_37

| Song | Verdict | Request | Playability | Audio plain/cipher | Pick | Length s | approxDurationMs | Preview | loudnessDb | First byte | Middle | ms |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| dQw4w9WgXcQ | PASS | HTTP 200 | OK | 4/0 | webm/opus 129 kbps | 213 | 213159 | no | 1.0 | ok | ok | 240 |
| zFYEYRcjK2g | FAIL | HTTP 200 | LOGIN_REQUIRED: Sign in to confirm you’re not a bot | 0/0 | - | - | - | no | - | - | - | 92 |

### ANDROID_VR_1_43_32

| Song | Verdict | Request | Playability | Audio plain/cipher | Pick | Length s | approxDurationMs | Preview | loudnessDb | First byte | Middle | ms |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| dQw4w9WgXcQ | PASS | HTTP 200 | OK | 4/0 | webm/opus 129 kbps | 213 | 213159 | no | 1.0 | ok | ok | 416 |
| zFYEYRcjK2g | FAIL | HTTP 200 | LOGIN_REQUIRED: Sign in to confirm you’re not a bot | 0/0 | - | - | - | no | - | - | - | 89 |

### ANDROID_CREATOR

| Song | Verdict | Request | Playability | Audio plain/cipher | Pick | Length s | approxDurationMs | Preview | loudnessDb | First byte | Middle | ms |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| dQw4w9WgXcQ | FAIL | YouTube's player endpoint failed (HTTP 400) | - | 0/0 | - | - | - | no | - | - | - | 53 |
| zFYEYRcjK2g | FAIL | YouTube's player endpoint failed (HTTP 400) | - | 0/0 | - | - | - | no | - | - | - | 170 |

### ANDROID_TESTSUITE

| Song | Verdict | Request | Playability | Audio plain/cipher | Pick | Length s | approxDurationMs | Preview | loudnessDb | First byte | Middle | ms |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| dQw4w9WgXcQ | FAIL | HTTP 200 | UNPLAYABLE: This video is not available | 0/0 | - | 213 | - | no | - | - | - | 257 |
| zFYEYRcjK2g | FAIL | HTTP 200 | UNPLAYABLE: This video is not available | 0/0 | - | 239 | - | no | - | - | - | 132 |

### ANDROID_UNPLUGGED

| Song | Verdict | Request | Playability | Audio plain/cipher | Pick | Length s | approxDurationMs | Preview | loudnessDb | First byte | Middle | ms |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| dQw4w9WgXcQ | FAIL | HTTP 200 | LOGIN_REQUIRED: Please sign in | 0/0 | - | - | - | no | - | - | - | 130 |
| zFYEYRcjK2g | FAIL | HTTP 200 | LOGIN_REQUIRED: Please sign in | 0/0 | - | - | - | no | - | - | - | 118 |

### IPADOS

| Song | Verdict | Request | Playability | Audio plain/cipher | Pick | Length s | approxDurationMs | Preview | loudnessDb | First byte | Middle | ms |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| dQw4w9WgXcQ | FAIL | YouTube's player endpoint failed (HTTP 400) | - | 0/0 | - | - | - | no | - | - | - | 94 |
| zFYEYRcjK2g | FAIL | YouTube's player endpoint failed (HTTP 400) | - | 0/0 | - | - | - | no | - | - | - | 226 |

### VISIONOS_0_1

| Song | Verdict | Request | Playability | Audio plain/cipher | Pick | Length s | approxDurationMs | Preview | loudnessDb | First byte | Middle | ms |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| dQw4w9WgXcQ | PASS | HTTP 200 | OK | 5/0 | webm/opus 129 kbps | 213 | 213159 | no | - | ok | ok | 401 |
| zFYEYRcjK2g | FAIL | HTTP 200 | UNPLAYABLE: Sign in to confirm you’re not a bot | 0/0 | - | 239 | - | no | - | - | - | 75 |

### WEB

| Song | Verdict | Request | Playability | Audio plain/cipher | Pick | Length s | approxDurationMs | Preview | loudnessDb | First byte | Middle | ms |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| dQw4w9WgXcQ | FAIL | HTTP 200 | UNPLAYABLE: The page needs to be reloaded. | 0/0 | - | 213 | - | no | - | - | - | 94 |
| zFYEYRcjK2g | FAIL | HTTP 200 | UNPLAYABLE: The page needs to be reloaded. | 0/0 | - | 239 | - | no | - | - | - | 75 |

### WEB_REMIX

| Song | Verdict | Request | Playability | Audio plain/cipher | Pick | Length s | approxDurationMs | Preview | loudnessDb | First byte | Middle | ms |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| dQw4w9WgXcQ | FAIL | HTTP 200 | UNPLAYABLE: The page needs to be reloaded. | 0/0 | - | 213 | - | no | - | - | - | 158 |
| zFYEYRcjK2g | FAIL | HTTP 200 | UNPLAYABLE: The page needs to be reloaded. | 0/0 | - | 239 | - | no | - | - | - | 102 |

### WEB_CREATOR

| Song | Verdict | Request | Playability | Audio plain/cipher | Pick | Length s | approxDurationMs | Preview | loudnessDb | First byte | Middle | ms |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| dQw4w9WgXcQ | FAIL | HTTP 200 | LOGIN_REQUIRED: Please sign in | 0/0 | - | - | - | no | - | - | - | 66 |
| zFYEYRcjK2g | FAIL | HTTP 200 | LOGIN_REQUIRED: Please sign in | 0/0 | - | - | - | no | - | - | - | 87 |

### TVHTML5

| Song | Verdict | Request | Playability | Audio plain/cipher | Pick | Length s | approxDurationMs | Preview | loudnessDb | First byte | Middle | ms |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| dQw4w9WgXcQ | FAIL | HTTP 200 | UNPLAYABLE: The page needs to be reloaded. | 0/0 | - | 213 | - | no | - | - | - | 80 |
| zFYEYRcjK2g | FAIL | HTTP 200 | LOGIN_REQUIRED: Sign in to confirm you’re not a bot | 0/0 | - | - | - | no | - | - | - | 90 |

### TVHTML5_SIMPLY_EMBEDDED_PLAYER

| Song | Verdict | Request | Playability | Audio plain/cipher | Pick | Length s | approxDurationMs | Preview | loudnessDb | First byte | Middle | ms |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| dQw4w9WgXcQ | FAIL | HTTP 200 | ERROR: YouTube is no longer supported in this application or device. | 0/0 | - | - | - | no | - | - | - | 65 |
| zFYEYRcjK2g | FAIL | HTTP 200 | ERROR: YouTube is no longer supported in this application or device. | 0/0 | - | - | - | no | - | - | - | 99 |

No stream address, cookie or IP address is in this report.
