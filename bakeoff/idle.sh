#!/bin/bash
# idle.sh <package> <activity> <label>: CPU the app uses per minute while playing, with Now Playing open and then with
# the app in the background. Reads only the app's own /proc/<pid>/stat.
set -u
export MSYS_NO_PATHCONV=1
A="$LOCALAPPDATA/Android/Sdk/platform-tools/adb.exe -s adb-972c7fe-sn5yah._adb-tls-connect._tcp"
P=$1; ACT=$2; L=$3; OUT=$(dirname "$0")/phone-$L; mkdir -p $OUT
ticks() { $A shell "cat /proc/\$(pidof $P)/stat" | tr -d '\r' | awk '{print $14+$15}'; }

# The launch flag plays the first song shelf and opens Now Playing.
$A shell am force-stop $P; $A shell am start -W -n $P/$ACT -e tab nowplaying >/dev/null; sleep 20
hz=$($A shell getconf CLK_TCK | tr -d '\r')
t0=$(ticks); sleep 60; t1=$(ticks)
echo "$L foreground, Now Playing open: $(( (t1 - t0) * 1000 / hz )) ms CPU per minute" | tee $OUT/idle.txt
$A shell input keyevent KEYCODE_HOME; sleep 10
t0=$(ticks); sleep 60; t1=$(ticks)
echo "$L background, playing: $(( (t1 - t0) * 1000 / hz )) ms CPU per minute" | tee -a $OUT/idle.txt
$A shell am force-stop $P
