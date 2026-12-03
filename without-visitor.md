# Pyxee stream client probe

- When: 2026-12-03 12:17 UTC
- Pyxee: 0.8.2
- System: windows x86_64
- Songs: dQw4w9WgXcQ, zFYEYRcjK2g, kJQP7kiw5Fk
- Visitor id: at the start off; at the end off

PASS: the stream opened at its start and in its middle. PARTIAL: it opened for some songs or only at the start. FAIL: no stream.

## Verdicts

| Client | In ladder | Verdict | Passed | Best format | Why not |
|---|---|---|---|---|---|
| VISIONOS | yes | PARTIAL | 1/3 | webm/opus 129 kbps | LOGIN_REQUIRED: Sign in to confirm you’re not a bot |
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
| VISIONOS_0_1 | yes | PARTIAL | 1/3 | webm/opus 129 kbps | UNPLAYABLE: Sign in to confirm you’re not a bot |
| WEB | no | FAIL | 0/3 | - | UNPLAYABLE: The page needs to be reloaded. |
| WEB_REMIX | no | FAIL | 0/3 | - | UNPLAYABLE: The page needs to be reloaded. |
| WEB_CREATOR | no | FAIL | 0/3 | - | LOGIN_REQUIRED: Please sign in |
| TVHTML5 | no | FAIL | 0/3 | - | UNPLAYABLE: The page needs to be reloaded. |
| TVHTML5_SIMPLY_EMBEDDED_PLAYER | no | FAIL | 0/3 | - | ERROR: YouTube is no longer supported in this application or device. |

## Songs

| Song | Clients that passed | Asked to prove it is not a bot |
|---|---|---|
| dQw4w9WgXcQ | 5/18 | 0/18 |
| zFYEYRcjK2g | 0/18 | 6/18 |
| kJQP7kiw5Fk | 0/18 | 6/18 |

A song every client was asked to prove it is not a bot for is a question about the song, the network or the visitor id, not about the clients.

## Recommendation

Clients of the ladder that opened a stream for at least one song, in the order Pyxee tries them:

```
PYXEE_STREAM_CLIENTS=VISIONOS,ANDROID_VR_1_61_48,ANDROID_VR_1_37,ANDROID_VR_1_43_32,VISIONOS_0_1
```

Loudness: 3 of 5 passing answers carried `loudnessDb`.

## Details

### VISIONOS

| Song | Verdict | Request | Playability | Audio plain/cipher | Streaming data | Pick | Length s | approxDurationMs | Preview | loudnessDb | First byte | Middle | ms |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| dQw4w9WgXcQ | PASS | HTTP 200 | OK | 5/0 | adaptive 27, muxed 0, SABR, HLS | webm/opus 129 kbps | 213 | 213159 | no | - | ok | ok | 271 |
| zFYEYRcjK2g | FAIL | HTTP 200 | LOGIN_REQUIRED: Sign in to confirm you’re not a bot | 0/0 | none | - | - | - | no | - | - | - | 966 |
| kJQP7kiw5Fk | FAIL | HTTP 200 | LOGIN_REQUIRED: Sign in to confirm you’re not a bot | 0/0 | none | - | - | - | no | - | - | - | 88 |

### IOS

| Song | Verdict | Request | Playability | Audio plain/cipher | Streaming data | Pick | Length s | approxDurationMs | Preview | loudnessDb | First byte | Middle | ms |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| dQw4w9WgXcQ | FAIL | HTTP 400: Precondition check failed. | - | 0/0 | - | - | - | - | no | - | - | - | 57 |
| zFYEYRcjK2g | FAIL | HTTP 400: Precondition check failed. | - | 0/0 | - | - | - | - | no | - | - | - | 71 |
| kJQP7kiw5Fk | FAIL | HTTP 400: Precondition check failed. | - | 0/0 | - | - | - | - | no | - | - | - | 74 |

### ANDROID

| Song | Verdict | Request | Playability | Audio plain/cipher | Streaming data | Pick | Length s | approxDurationMs | Preview | loudnessDb | First byte | Middle | ms |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| dQw4w9WgXcQ | FAIL | HTTP 200 | OK | 0/0 | adaptive 29, muxed 1, SABR | - | 213 | 213159 | no | 1.0 | - | - | 138 |
| zFYEYRcjK2g | FAIL | HTTP 200 | OK | 0/0 | adaptive 24, muxed 1, SABR | - | 239 | 238661 | no | 3.9 | - | - | 98 |
| kJQP7kiw5Fk | FAIL | HTTP 200 | OK | 0/0 | adaptive 27, muxed 1, SABR | - | 282 | 281611 | no | 5.7 | - | - | 122 |

### ANDROID_MUSIC

| Song | Verdict | Request | Playability | Audio plain/cipher | Streaming data | Pick | Length s | approxDurationMs | Preview | loudnessDb | First byte | Middle | ms |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| dQw4w9WgXcQ | FAIL | HTTP 200 | LOGIN_REQUIRED: Please sign in | 0/0 | none | - | - | - | no | - | - | - | 206 |
| zFYEYRcjK2g | FAIL | HTTP 200 | LOGIN_REQUIRED: Please sign in | 0/0 | none | - | - | - | no | - | - | - | 135 |
| kJQP7kiw5Fk | FAIL | HTTP 200 | LOGIN_REQUIRED: Please sign in | 0/0 | none | - | - | - | no | - | - | - | 104 |

### IOS_MUSIC

| Song | Verdict | Request | Playability | Audio plain/cipher | Streaming data | Pick | Length s | approxDurationMs | Preview | loudnessDb | First byte | Middle | ms |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| dQw4w9WgXcQ | FAIL | HTTP 200 | LOGIN_REQUIRED: Please sign in | 0/0 | none | - | - | - | no | - | - | - | 106 |
| zFYEYRcjK2g | FAIL | HTTP 200 | LOGIN_REQUIRED: Please sign in | 0/0 | none | - | - | - | no | - | - | - | 112 |
| kJQP7kiw5Fk | FAIL | HTTP 200 | LOGIN_REQUIRED: Please sign in | 0/0 | none | - | - | - | no | - | - | - | 106 |

### ANDROID_VR_1_61_48

| Song | Verdict | Request | Playability | Audio plain/cipher | Streaming data | Pick | Length s | approxDurationMs | Preview | loudnessDb | First byte | Middle | ms |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| dQw4w9WgXcQ | PASS | HTTP 200 | OK | 4/0 | adaptive 26, muxed 1, SABR | webm/opus 129 kbps | 213 | 213159 | no | 1.0 | ok | ok | 167 |
| zFYEYRcjK2g | FAIL | HTTP 200 | LOGIN_REQUIRED: Sign in to confirm you’re not a bot | 0/0 | none | - | - | - | no | - | - | - | 79 |
| kJQP7kiw5Fk | FAIL | HTTP 200 | LOGIN_REQUIRED: Sign in to confirm you’re not a bot | 0/0 | none | - | - | - | no | - | - | - | 86 |

### ANDROID_VR_1_37

| Song | Verdict | Request | Playability | Audio plain/cipher | Streaming data | Pick | Length s | approxDurationMs | Preview | loudnessDb | First byte | Middle | ms |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| dQw4w9WgXcQ | PASS | HTTP 200 | OK | 4/0 | adaptive 18, muxed 1 | webm/opus 129 kbps | 213 | 213159 | no | 1.0 | ok | ok | 164 |
| zFYEYRcjK2g | FAIL | HTTP 200 | LOGIN_REQUIRED: Sign in to confirm you’re not a bot | 0/0 | none | - | - | - | no | - | - | - | 96 |
| kJQP7kiw5Fk | FAIL | HTTP 200 | LOGIN_REQUIRED: Sign in to confirm you’re not a bot | 0/0 | none | - | - | - | no | - | - | - | 91 |

### ANDROID_VR_1_43_32

| Song | Verdict | Request | Playability | Audio plain/cipher | Streaming data | Pick | Length s | approxDurationMs | Preview | loudnessDb | First byte | Middle | ms |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| dQw4w9WgXcQ | PASS | HTTP 200 | OK | 4/0 | adaptive 18, muxed 1 | webm/opus 129 kbps | 213 | 213159 | no | 1.0 | ok | ok | 219 |
| zFYEYRcjK2g | FAIL | HTTP 200 | LOGIN_REQUIRED: Sign in to confirm you’re not a bot | 0/0 | none | - | - | - | no | - | - | - | 94 |
| kJQP7kiw5Fk | FAIL | HTTP 200 | LOGIN_REQUIRED: Sign in to confirm you’re not a bot | 0/0 | none | - | - | - | no | - | - | - | 88 |

### ANDROID_CREATOR

| Song | Verdict | Request | Playability | Audio plain/cipher | Streaming data | Pick | Length s | approxDurationMs | Preview | loudnessDb | First byte | Middle | ms |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| dQw4w9WgXcQ | FAIL | HTTP 400: Precondition check failed. | - | 0/0 | - | - | - | - | no | - | - | - | 54 |
| zFYEYRcjK2g | FAIL | HTTP 400: Precondition check failed. | - | 0/0 | - | - | - | - | no | - | - | - | 124 |
| kJQP7kiw5Fk | FAIL | HTTP 400: Precondition check failed. | - | 0/0 | - | - | - | - | no | - | - | - | 87 |

### ANDROID_TESTSUITE

| Song | Verdict | Request | Playability | Audio plain/cipher | Streaming data | Pick | Length s | approxDurationMs | Preview | loudnessDb | First byte | Middle | ms |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| dQw4w9WgXcQ | FAIL | HTTP 200 | UNPLAYABLE: This video is not available | 0/0 | none | - | 213 | - | no | - | - | - | 105 |
| zFYEYRcjK2g | FAIL | HTTP 200 | UNPLAYABLE: This video is not available | 0/0 | none | - | 239 | - | no | - | - | - | 101 |
| kJQP7kiw5Fk | FAIL | HTTP 200 | UNPLAYABLE: This video is not available | 0/0 | none | - | 282 | - | no | - | - | - | 87 |

### ANDROID_UNPLUGGED

| Song | Verdict | Request | Playability | Audio plain/cipher | Streaming data | Pick | Length s | approxDurationMs | Preview | loudnessDb | First byte | Middle | ms |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| dQw4w9WgXcQ | FAIL | HTTP 200 | LOGIN_REQUIRED: Please sign in | 0/0 | none | - | - | - | no | - | - | - | 89 |
| zFYEYRcjK2g | FAIL | HTTP 200 | LOGIN_REQUIRED: Please sign in | 0/0 | none | - | - | - | no | - | - | - | 83 |
| kJQP7kiw5Fk | FAIL | HTTP 200 | LOGIN_REQUIRED: Please sign in | 0/0 | none | - | - | - | no | - | - | - | 79 |

### IPADOS

| Song | Verdict | Request | Playability | Audio plain/cipher | Streaming data | Pick | Length s | approxDurationMs | Preview | loudnessDb | First byte | Middle | ms |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| dQw4w9WgXcQ | FAIL | HTTP 400: Precondition check failed. | - | 0/0 | - | - | - | - | no | - | - | - | 61 |
| zFYEYRcjK2g | FAIL | HTTP 400: Precondition check failed. | - | 0/0 | - | - | - | - | no | - | - | - | 59 |
| kJQP7kiw5Fk | FAIL | HTTP 400: Precondition check failed. | - | 0/0 | - | - | - | - | no | - | - | - | 57 |

### VISIONOS_0_1

| Song | Verdict | Request | Playability | Audio plain/cipher | Streaming data | Pick | Length s | approxDurationMs | Preview | loudnessDb | First byte | Middle | ms |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| dQw4w9WgXcQ | PASS | HTTP 200 | OK | 5/0 | adaptive 19, muxed 0, SABR, HLS | webm/opus 129 kbps | 213 | 213159 | no | - | ok | ok | 139 |
| zFYEYRcjK2g | FAIL | HTTP 200 | UNPLAYABLE: Sign in to confirm you’re not a bot | 0/0 | none | - | 239 | - | no | - | - | - | 85 |
| kJQP7kiw5Fk | FAIL | HTTP 200 | UNPLAYABLE: Sign in to confirm you’re not a bot | 0/0 | none | - | 282 | - | no | - | - | - | 81 |

### WEB

| Song | Verdict | Request | Playability | Audio plain/cipher | Streaming data | Pick | Length s | approxDurationMs | Preview | loudnessDb | First byte | Middle | ms |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| dQw4w9WgXcQ | FAIL | HTTP 200 | UNPLAYABLE: The page needs to be reloaded. | 0/0 | none | - | 213 | - | no | - | - | - | 85 |
| zFYEYRcjK2g | FAIL | HTTP 200 | UNPLAYABLE: The page needs to be reloaded. | 0/0 | none | - | 239 | - | no | - | - | - | 82 |
| kJQP7kiw5Fk | FAIL | HTTP 200 | UNPLAYABLE: The page needs to be reloaded. | 0/0 | none | - | 282 | - | no | - | - | - | 81 |

### WEB_REMIX

| Song | Verdict | Request | Playability | Audio plain/cipher | Streaming data | Pick | Length s | approxDurationMs | Preview | loudnessDb | First byte | Middle | ms |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| dQw4w9WgXcQ | FAIL | HTTP 200 | UNPLAYABLE: The page needs to be reloaded. | 0/0 | none | - | 213 | - | no | - | - | - | 140 |
| zFYEYRcjK2g | FAIL | HTTP 200 | UNPLAYABLE: The page needs to be reloaded. | 0/0 | none | - | 239 | - | no | - | - | - | 88 |
| kJQP7kiw5Fk | FAIL | HTTP 200 | UNPLAYABLE: The page needs to be reloaded. | 0/0 | none | - | 282 | - | no | - | - | - | 92 |

### WEB_CREATOR

| Song | Verdict | Request | Playability | Audio plain/cipher | Streaming data | Pick | Length s | approxDurationMs | Preview | loudnessDb | First byte | Middle | ms |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| dQw4w9WgXcQ | FAIL | HTTP 200 | LOGIN_REQUIRED: Please sign in | 0/0 | none | - | - | - | no | - | - | - | 68 |
| zFYEYRcjK2g | FAIL | HTTP 200 | LOGIN_REQUIRED: Please sign in | 0/0 | none | - | - | - | no | - | - | - | 64 |
| kJQP7kiw5Fk | FAIL | HTTP 200 | LOGIN_REQUIRED: Please sign in | 0/0 | none | - | - | - | no | - | - | - | 100 |

### TVHTML5

| Song | Verdict | Request | Playability | Audio plain/cipher | Streaming data | Pick | Length s | approxDurationMs | Preview | loudnessDb | First byte | Middle | ms |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| dQw4w9WgXcQ | FAIL | HTTP 200 | UNPLAYABLE: The page needs to be reloaded. | 0/0 | none | - | 213 | - | no | - | - | - | 87 |
| zFYEYRcjK2g | FAIL | HTTP 200 | LOGIN_REQUIRED: Sign in to confirm you’re not a bot | 0/0 | none | - | - | - | no | - | - | - | 87 |
| kJQP7kiw5Fk | FAIL | HTTP 200 | LOGIN_REQUIRED: Sign in to confirm you’re not a bot | 0/0 | none | - | - | - | no | - | - | - | 97 |

### TVHTML5_SIMPLY_EMBEDDED_PLAYER

| Song | Verdict | Request | Playability | Audio plain/cipher | Streaming data | Pick | Length s | approxDurationMs | Preview | loudnessDb | First byte | Middle | ms |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| dQw4w9WgXcQ | FAIL | HTTP 200 | ERROR: YouTube is no longer supported in this application or device. | 0/0 | none | - | - | - | no | - | - | - | 728 |
| zFYEYRcjK2g | FAIL | HTTP 200 | ERROR: YouTube is no longer supported in this application or device. | 0/0 | none | - | - | - | no | - | - | - | 54 |
| kJQP7kiw5Fk | FAIL | HTTP 200 | ERROR: YouTube is no longer supported in this application or device. | 0/0 | none | - | - | - | no | - | - | - | 1134 |

No stream address, cookie or IP address is in this report.
