#!/bin/bash
# Play the scripts of check.sh with the PC game itself (no console code at all) from a cold start: bash tools/play_all.sh [out dir].
# Afterwards look for "panicked"; pictures every 100 frames are in the out dir.
cd "$(dirname "$0")/.."; out=${1:-shots/all}; mkdir -p $out
# Loading takes no time here, so one Start less than on the reference machine.
begin="0:0,2900:8,2910:0,3100:8,3110:0,5330:10,5500:0"
one() { # name, state it was written for, last frame, buttons, situations
  local keys="${4#0:0,}" pokes="$5"
  case $2 in
    title.st) keys="0:0,$keys" ;;
    m[2-5]_*) keys="$begin,$keys"; local n=$((${2:1:1} - 1)); pokes="2950:80074e61.1=$n,3050:80074e61.1=$n,3150:80074e61.1=$n,3250:80074e61.1=$n,$pokes" ;;
    *) keys="$begin,$keys" ;;
  esac
  POKE="$pokes" timeout 900 ./target/release/pcrun.exe . $3 100 $out/$1 "$keys" > $out/$1.txt 2>&1 || echo "$1 stopped: $(grep -A1 panicked $out/$1.txt | tail -1)"
}
while read -r line; do
  eval "one ${line#run }" &
  while [ $(jobs -r | wc -l) -ge ${JOBS:-8} ]; do sleep 0.2; done
done < <(grep "^run " tools/check.sh | grep -v "^run start " | sed 's/ &$//')
wait
grep -l "^frame .* in .*prims" $out/*.txt | wc -l | sed 's/$/ stretches played to the end/'
