# Pyxee stream client probe

- When: 2026-12-03 12:16 UTC
- Pyxee: 0.8.2
- System: windows x86_64
- Songs: dQw4w9WgXcQ, zFYEYRcjK2g, kJQP7kiw5Fk
- Visitor id: at the start used; at the end used

PASS: the stream opened at its start and in its middle. PARTIAL: it opened for some songs or only at the start. FAIL: no stream.

## Verdicts

| Client | In ladder | Verdict | Passed | Best format | Why not |
|---|---|---|---|---|---|
| VISIONOS | yes | PASS | 3/3 | webm/opus 129 kbps |  |
| IOS | no | FAIL | 0/3 | - | HTTP 400: Precondition check failed. |
| ANDROID | no | FAIL | 0/3 | - | no playable audio format |
| ANDROID_MUSIC | no | FAIL | 0/3 | - | LOGIN_REQUIRED: Please sign in |
| IOS_MUSIC | no | FAIL | 0/3 | - | LOGIN_REQUIRED: Please sign in |
| ANDROID_VR_1_61_48 | yes | PARTIAL | 1/3 | webm/opus 129 kbps | LOGIN_REQUIRED: Sign in to confirm you’re not a bot |
| ANDROID_VR_1_37 | yes | PARTIAL | 1/3 | webm/opus 129 kbps | LOGIN_REQUIRED: Sign in to confirm you’re not a bot |
| ANDROID_VR_1_43_32 | yes | PARTIAL | 1/3 | webm/opus 129 kbps | LOGIN_REQUIRED: Sign in to confirm you’re not a bot |
| ANDROID_CREATOR | no | FAIL | 0/3 | - | HTTP 400: Precondition check failed. |
| ANDROID_TESTSUITE | no | FAIL | 0/3 | - | UNPLAYABLE: This video is not available |
| ANDROID_UNPLUGGED | no | FAIL | 0/3 | - | LOGIN_REQUIRED: Please sign in |
| IPADOS | no | FAIL | 0/3 | - | HTTP 400: Precondition check failed. |
| VISIONOS_0_1 | yes | PASS | 3/3 | webm/opus 129 kbps |  |
| WEB | no | FAIL | 0/3 | - | UNPLAYABLE: The page needs to be reloaded. |
| WEB_REMIX | no | FAIL | 0/3 | - | UNPLAYABLE: The page needs to be reloaded. |
| WEB_CREATOR | no | FAIL | 0/3 | - | LOGIN_REQUIRED: Please sign in |
| TVHTML5 | no | FAIL | 0/3 | - | UNPLAYABLE: The page needs to be reloaded. |
| TVHTML5_SIMPLY_EMBEDDED_PLAYER | no | FAIL | 0/3 | - | ERROR: YouTube is no longer supported in this application or device. |

## Songs

| Song | Clients that passed | Asked to prove it is not a bot |
|---|---|---|
| dQw4w9WgXcQ | 5/18 | 0/18 |
| zFYEYRcjK2g | 2/18 | 3/18 |
| kJQP7kiw5Fk | 2/18 | 3/18 |

A song every client was asked to prove it is not a bot for is a question about the song, the network or the visitor id, not about the clients.

## Recommendation

Clients of the ladder that opened a stream for at least one song, in the order Pyxee tries them:

```
PYXEE_STREAM_CLIENTS=VISIONOS,ANDROID_VR_1_61_48,ANDROID_VR_1_37,ANDROID_VR_1_43_32,VISIONOS_0_1
```

Loudness: 3 of 9 passing answers carried `loudnessDb`.

## Details

### VISIONOS

| Song | Verdict | Request | Playability | Audio plain/cipher | Streaming data | Pick | Length s | approxDurationMs | Preview | loudnessDb | First byte | Middle | ms |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| dQw4w9WgXcQ | PASS | HTTP 200 | OK | 5/0 | adaptive 27, muxed 0, SABR, HLS | webm/opus 129 kbps | 213 | 213159 | no | - | ok | ok | 205 |
| zFYEYRcjK2g | PASS | HTTP 200 | OK | 5/0 | adaptive 23, muxed 0, SABR, HLS | webm/opus 135 kbps | 239 | 238661 | no | - | ok | ok | 266 |
| kJQP7kiw5Fk | PASS | HTTP 200 | OK | 5/0 | adaptive 25, muxed 0, SABR, HLS | webm/opus 131 kbps | 282 | 281611 | no | - | ok | ok | 190 |

### IOS

| Song | Verdict | Request | Playability | Audio plain/cipher | Streaming data | Pick | Length s | approxDurationMs | Preview | loudnessDb | First byte | Middle | ms |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| dQw4w9WgXcQ | FAIL | HTTP 400: Precondition check failed. | - | 0/0 | - | - | - | - | no | - | - | - | 58 |
| zFYEYRcjK2g | FAIL | HTTP 400: Precondition check failed. | - | 0/0 | - | - | - | - | no | - | - | - | 66 |
| kJQP7kiw5Fk | FAIL | HTTP 400: Precondition check failed. | - | 0/0 | - | - | - | - | no | - | - | - | 59 |

### ANDROID

| Song | Verdict | Request | Playability | Audio plain/cipher | Streaming data | Pick | Length s | approxDurationMs | Preview | loudnessDb | First byte | Middle | ms |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| dQw4w9WgXcQ | FAIL | HTTP 200 | OK | 0/0 | adaptive 29, muxed 1, SABR | - | 213 | 213159 | no | 1.0 | - | - | 162 |
| zFYEYRcjK2g | FAIL | HTTP 200 | OK | 0/0 | adaptive 24, muxed 1, SABR | - | 239 | 238661 | no | 3.9 | - | - | 112 |
| kJQP7kiw5Fk | FAIL | HTTP 200 | OK | 0/0 | adaptive 27, muxed 1, SABR | - | 282 | 281611 | no | 5.7 | - | - | 126 |

### ANDROID_MUSIC

| Song | Verdict | Request | Playability | Audio plain/cipher | Streaming data | Pick | Length s | approxDurationMs | Preview | loudnessDb | First byte | Middle | ms |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| dQw4w9WgXcQ | FAIL | HTTP 200 | LOGIN_REQUIRED: Please sign in | 0/0 | none | - | - | - | no | - | - | - | 133 |
| zFYEYRcjK2g | FAIL | HTTP 200 | LOGIN_REQUIRED: Please sign in | 0/0 | none | - | - | - | no | - | - | - | 94 |
| kJQP7kiw5Fk | FAIL | HTTP 200 | LOGIN_REQUIRED: Please sign in | 0/0 | none | - | - | - | no | - | - | - | 106 |

### IOS_MUSIC

| Song | Verdict | Request | Playability | Audio plain/cipher | Streaming data | Pick | Length s | approxDurationMs | Preview | loudnessDb | First byte | Middle | ms |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| dQw4w9WgXcQ | FAIL | HTTP 200 | LOGIN_REQUIRED: Please sign in | 0/0 | none | - | - | - | no | - | - | - | 99 |
| zFYEYRcjK2g | FAIL | HTTP 200 | LOGIN_REQUIRED: Please sign in | 0/0 | none | - | - | - | no | - | - | - | 90 |
| kJQP7kiw5Fk | FAIL | HTTP 200 | LOGIN_REQUIRED: Please sign in | 0/0 | none | - | - | - | no | - | - | - | 94 |

### ANDROID_VR_1_61_48

| Song | Verdict | Request | Playability | Audio plain/cipher | Streaming data | Pick | Length s | approxDurationMs | Preview | loudnessDb | First byte | Middle | ms |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| dQw4w9WgXcQ | PASS | HTTP 200 | OK | 4/0 | adaptive 26, muxed 1, SABR | webm/opus 129 kbps | 213 | 213159 | no | 1.0 | ok | ok | 492 |
| zFYEYRcjK2g | FAIL | HTTP 200 | LOGIN_REQUIRED: Sign in to confirm you’re not a bot | 0/0 | none | - | - | - | no | - | - | - | 241 |
| kJQP7kiw5Fk | FAIL | HTTP 200 | LOGIN_REQUIRED: Sign in to confirm you’re not a bot | 0/0 | none | - | - | - | no | - | - | - | 89 |

### ANDROID_VR_1_37

| Song | Verdict | Request | Playability | Audio plain/cipher | Streaming data | Pick | Length s | approxDurationMs | Preview | loudnessDb | First byte | Middle | ms |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| dQw4w9WgXcQ | PASS | HTTP 200 | OK | 4/0 | adaptive 18, muxed 1 | webm/opus 129 kbps | 213 | 213159 | no | 1.0 | ok | ok | 190 |
| zFYEYRcjK2g | FAIL | HTTP 200 | LOGIN_REQUIRED: Sign in to confirm you’re not a bot | 0/0 | none | - | - | - | no | - | - | - | 179 |
| kJQP7kiw5Fk | FAIL | HTTP 200 | LOGIN_REQUIRED: Sign in to confirm you’re not a bot | 0/0 | none | - | - | - | no | - | - | - | 89 |

### ANDROID_VR_1_43_32

| Song | Verdict | Request | Playability | Audio plain/cipher | Streaming data | Pick | Length s | approxDurationMs | Preview | loudnessDb | First byte | Middle | ms |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| dQw4w9WgXcQ | PASS | HTTP 200 | OK | 4/0 | adaptive 18, muxed 1 | webm/opus 129 kbps | 213 | 213159 | no | 1.0 | ok | ok | 161 |
| zFYEYRcjK2g | FAIL | HTTP 200 | LOGIN_REQUIRED: Sign in to confirm you’re not a bot | 0/0 | none | - | - | - | no | - | - | - | 83 |
| kJQP7kiw5Fk | FAIL | HTTP 200 | LOGIN_REQUIRED: Sign in to confirm you’re not a bot | 0/0 | none | - | - | - | no | - | - | - | 108 |

### ANDROID_CREATOR

| Song | Verdict | Request | Playability | Audio plain/cipher | Streaming data | Pick | Length s | approxDurationMs | Preview | loudnessDb | First byte | Middle | ms |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| dQw4w9WgXcQ | FAIL | HTTP 400: Precondition check failed. | - | 0/0 | - | - | - | - | no | - | - | - | 54 |
| zFYEYRcjK2g | FAIL | HTTP 400: Precondition check failed. | - | 0/0 | - | - | - | - | no | - | - | - | 57 |
| kJQP7kiw5Fk | FAIL | HTTP 400: Precondition check failed. | - | 0/0 | - | - | - | - | no | - | - | - | 56 |

### ANDROID_TESTSUITE

| Song | Verdict | Request | Playability | Audio plain/cipher | Streaming data | Pick | Length s | approxDurationMs | Preview | loudnessDb | First byte | Middle | ms |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| dQw4w9WgXcQ | FAIL | HTTP 200 | UNPLAYABLE: This video is not available | 0/0 | none | - | 213 | - | no | - | - | - | 366 |
| zFYEYRcjK2g | FAIL | HTTP 200 | UNPLAYABLE: This video is not available | 0/0 | none | - | 239 | - | no | - | - | - | 89 |
| kJQP7kiw5Fk | FAIL | HTTP 200 | UNPLAYABLE: This video is not available | 0/0 | none | - | 282 | - | no | - | - | - | 85 |

### ANDROID_UNPLUGGED

| Song | Verdict | Request | Playability | Audio plain/cipher | Streaming data | Pick | Length s | approxDurationMs | Preview | loudnessDb | First byte | Middle | ms |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| dQw4w9WgXcQ | FAIL | HTTP 200 | LOGIN_REQUIRED: Please sign in | 0/0 | none | - | - | - | no | - | - | - | 89 |
| zFYEYRcjK2g | FAIL | HTTP 200 | LOGIN_REQUIRED: Please sign in | 0/0 | none | - | - | - | no | - | - | - | 93 |
| kJQP7kiw5Fk | FAIL | HTTP 200 | LOGIN_REQUIRED: Please sign in | 0/0 | none | - | - | - | no | - | - | - | 94 |

### IPADOS

| Song | Verdict | Request | Playability | Audio plain/cipher | Streaming data | Pick | Length s | approxDurationMs | Preview | loudnessDb | First byte | Middle | ms |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| dQw4w9WgXcQ | FAIL | HTTP 400: Precondition check failed. | - | 0/0 | - | - | - | - | no | - | - | - | 55 |
| zFYEYRcjK2g | FAIL | HTTP 400: Precondition check failed. | - | 0/0 | - | - | - | - | no | - | - | - | 51 |
| kJQP7kiw5Fk | FAIL | HTTP 400: Precondition check failed. | - | 0/0 | - | - | - | - | no | - | - | - | 47 |

### VISIONOS_0_1

| Song | Verdict | Request | Playability | Audio plain/cipher | Streaming data | Pick | Length s | approxDurationMs | Preview | loudnessDb | First byte | Middle | ms |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| dQw4w9WgXcQ | PASS | HTTP 200 | OK | 5/0 | adaptive 19, muxed 0, SABR, HLS | webm/opus 129 kbps | 213 | 213159 | no | - | ok | ok | 139 |
| zFYEYRcjK2g | PASS | HTTP 200 | OK | 5/0 | adaptive 17, muxed 0, SABR, HLS | webm/opus 135 kbps | 239 | 238661 | no | - | ok | ok | 3482 |
| kJQP7kiw5Fk | PASS | HTTP 200 | OK | 5/0 | adaptive 18, muxed 0, SABR, HLS | webm/opus 131 kbps | 282 | 281611 | no | - | ok | ok | 193 |

### WEB

| Song | Verdict | Request | Playability | Audio plain/cipher | Streaming data | Pick | Length s | approxDurationMs | Preview | loudnessDb | First byte | Middle | ms |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| dQw4w9WgXcQ | FAIL | HTTP 200 | UNPLAYABLE: The page needs to be reloaded. | 0/0 | none | - | 213 | - | no | - | - | - | 85 |
| zFYEYRcjK2g | FAIL | HTTP 200 | UNPLAYABLE: The page needs to be reloaded. | 0/0 | none | - | 239 | - | no | - | - | - | 105 |
| kJQP7kiw5Fk | FAIL | HTTP 200 | UNPLAYABLE: The page needs to be reloaded. | 0/0 | none | - | 282 | - | no | - | - | - | 107 |

### WEB_REMIX

| Song | Verdict | Request | Playability | Audio plain/cipher | Streaming data | Pick | Length s | approxDurationMs | Preview | loudnessDb | First byte | Middle | ms |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| dQw4w9WgXcQ | FAIL | HTTP 200 | UNPLAYABLE: The page needs to be reloaded. | 0/0 | none | - | 213 | - | no | - | - | - | 313 |
| zFYEYRcjK2g | FAIL | HTTP 200 | UNPLAYABLE: The page needs to be reloaded. | 0/0 | none | - | 239 | - | no | - | - | - | 84 |
| kJQP7kiw5Fk | FAIL | HTTP 200 | UNPLAYABLE: The page needs to be reloaded. | 0/0 | none | - | 282 | - | no | - | - | - | 88 |

### WEB_CREATOR

| Song | Verdict | Request | Playability | Audio plain/cipher | Streaming data | Pick | Length s | approxDurationMs | Preview | loudnessDb | First byte | Middle | ms |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| dQw4w9WgXcQ | FAIL | HTTP 200 | LOGIN_REQUIRED: Please sign in | 0/0 | none | - | - | - | no | - | - | - | 81 |
| zFYEYRcjK2g | FAIL | HTTP 200 | LOGIN_REQUIRED: Please sign in | 0/0 | none | - | - | - | no | - | - | - | 65 |
| kJQP7kiw5Fk | FAIL | HTTP 200 | LOGIN_REQUIRED: Please sign in | 0/0 | none | - | - | - | no | - | - | - | 79 |

### TVHTML5

| Song | Verdict | Request | Playability | Audio plain/cipher | Streaming data | Pick | Length s | approxDurationMs | Preview | loudnessDb | First byte | Middle | ms |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| dQw4w9WgXcQ | FAIL | HTTP 200 | UNPLAYABLE: The page needs to be reloaded. | 0/0 | none | - | 213 | - | no | - | - | - | 96 |
| zFYEYRcjK2g | FAIL | HTTP 200 | UNPLAYABLE: The page needs to be reloaded. | 0/0 | none | - | 239 | - | no | - | - | - | 106 |
| kJQP7kiw5Fk | FAIL | HTTP 200 | UNPLAYABLE: The page needs to be reloaded. | 0/0 | none | - | 282 | - | no | - | - | - | 101 |

### TVHTML5_SIMPLY_EMBEDDED_PLAYER

| Song | Verdict | Request | Playability | Audio plain/cipher | Streaming data | Pick | Length s | approxDurationMs | Preview | loudnessDb | First byte | Middle | ms |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| dQw4w9WgXcQ | FAIL | HTTP 200 | ERROR: YouTube is no longer supported in this application or device. | 0/0 | none | - | - | - | no | - | - | - | 63 |
| zFYEYRcjK2g | FAIL | HTTP 200 | ERROR: YouTube is no longer supported in this application or device. | 0/0 | none | - | - | - | no | - | - | - | 61 |
| kJQP7kiw5Fk | FAIL | HTTP 200 | ERROR: YouTube is no longer supported in this application or device. | 0/0 | none | - | - | - | no | - | - | - | 56 |

No stream address, cookie or IP address is in this report.
