#!/bin/bash
# scroll.sh <package> <activity> <label>: memory after load, then a frame-timeline trace of a fast cover-grid scroll.
set -u
export MSYS_NO_PATHCONV=1
A="$LOCALAPPDATA/Android/Sdk/platform-tools/adb.exe -s emulator-5554"
P=$1; ACT=$2; L=$3; OUT=$(dirname "$0")/$L; mkdir -p $OUT
mem() { $A shell dumpsys meminfo $P | tr -d '\r' | grep -E "Java Heap:|Native Heap:|Graphics:|TOTAL PSS" > $OUT/mem-$1.txt; }
$A shell pm clear $P >/dev/null; [ -n "${SPEED:-}" ] && $A shell cmd package compile -m speed -f $P >/dev/null; $A shell am start -W -n $P/$ACT >/dev/null; sleep 10
mem home
$A shell input tap 865 2262; sleep 5
sed "s/com.example.myapp/$P/; s/duration_ms: 10000/duration_ms: 14000/" $(dirname "$0")/app_jank.pftxt \
  | $A shell perfetto --txt -c - -o /data/misc/perfetto-traces/$L.pftrace --background >/dev/null
sleep 2
for i in $(seq 1 8); do $A shell input swipe 540 1900 540 500 120; sleep 0.4; done
for i in $(seq 1 8); do $A shell input swipe 540 500 540 1900 120; sleep 0.4; done
sleep 7
$A pull /data/misc/perfetto-traces/$L.pftrace $OUT/scroll.pftrace >/dev/null && $A shell rm /data/misc/perfetto-traces/$L.pftrace
mem grid
$A exec-out screencap -p > $OUT/grid.png
