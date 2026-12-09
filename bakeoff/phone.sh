#!/bin/bash
# phone.sh <package> <activity> <label>: on the phone, only for the given (test) package.
set -u
export MSYS_NO_PATHCONV=1
A="$LOCALAPPDATA/Android/Sdk/platform-tools/adb.exe -s adb-972c7fe-sn5yah._adb-tls-connect._tcp"
P=$1; ACT=$2; L=$3; OUT=$(dirname "$0")/phone-$L; mkdir -p $OUT
mem() { $A shell dumpsys meminfo $P | tr -d '\r' | grep -E "Java Heap:|Native Heap:|Graphics:|TOTAL PSS" > $OUT/mem-$1.txt; }
# Cold start x10 (first one after clearing data, so every run starts from the same empty state).
$A shell pm clear $P >/dev/null
: > $OUT/start.txt
for i in $(seq 1 10); do
  $A shell am force-stop $P; sleep 1
  $A shell am start -W -n $P/$ACT | tr -d '\r' | awk '/TotalTime/{print $2}' >> $OUT/start.txt
  sleep 4
done
$A shell am force-stop $P; $A shell am start -W -n $P/$ACT >/dev/null; sleep 10
mem home
# Grid, opened by the launch flag; then a frame trace of 16 fast flings.
$A shell am force-stop $P; $A shell am start -W -n $P/$ACT -e tab grid >/dev/null; sleep 8
sed "s/com.example.myapp/$P/; s/duration_ms: 10000/duration_ms: 16000/; /atrace_categories: \"wm\"/d; /atrace_categories: \"am\"/d" \
  $(dirname "$0")/app_jank.pftxt | $A shell perfetto --txt -c - -o /data/misc/perfetto-traces/$L.pftrace --background >/dev/null
sleep 2
for i in $(seq 1 8); do $A shell input swipe 720 2500 720 800 120; sleep 0.4; done
for i in $(seq 1 8); do $A shell input swipe 720 800 720 2500 120; sleep 0.4; done
sleep 9
$A pull /data/misc/perfetto-traces/$L.pftrace $OUT/scroll.pftrace >/dev/null; $A shell rm -f /data/misc/perfetto-traces/$L.pftrace
mem grid
# The grid, without the status bar.
$A exec-out screencap -p > $OUT/grid-full.png
py -c "from PIL import Image; i=Image.open(r'$OUT/grid-full.png'); i.crop((0,220,i.width,i.height)).save(r'$OUT/grid.png')"; rm -f $OUT/grid-full.png
echo "$L start ms: $(sort -n $OUT/start.txt | tr '\n' ' ')"
