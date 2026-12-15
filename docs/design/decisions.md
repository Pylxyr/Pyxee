# Decisions

## 2026-12-15 · Checkout

The original checkout is on android-native and its Git metadata is read-only here. A separate checkout at the verified public main 901dfa3 keeps the branch stack independent of the owner's work. CI restores and saves each static build separately so later job failures cannot discard it.
