# Request measurements

`cargo test -p pyxee-sources loopback_player` replays the old pair of POSTs and the new gate and shared cache over loopback. Counts are direct player POSTs across the scenario. The fixture treats main responses as missing loudness to exercise the extra lookup. Two passes deliberately ask the resolver twice. A prefetch already consumed by the engine without a second resolve had no duplicate to save.

| Scenario | Old | New |
| --- | ---: | ---: |
| Play one cold track, leveling off | 2 | 1 |
| Play and skip to another cold track, off | 4 | 2 |
| Prefetch then request the same ID, leveling on | 4 | 2 |
| Keep 50 distinct tracks, off | 100 | 50 |
| Keep 50, leveling on, cold volume cache | 100 | 100 |
| Keep 50, leveling on, known volumes | 100 | 50 |

A separate runtime worker test keeps 50 tracks then checks that a second pass resolves none. These fixtures exclude discovery, the visitor bootstrap, media requests, retries and external processes. They do not predict a service quota. The diagnostics count gate admissions, refusals and ladder retries over the last hour of the running session.

`cargo test -p pyxee-audio --features allow-insecure-http --test connection_reuse` counts a one-byte probe and 16 ranges before, a probe and five ranges after for 8 MiB. Three new streams share one connection. Readiness, seek and held prefetch tests use synthetic media. No real output-device time to first audible sample was measured.
