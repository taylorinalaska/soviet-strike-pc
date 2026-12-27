#!/bin/bash
# Make the starting states of missions 2 to 5 from the title state, by changing the mission number before the mission loads.
cd "$(dirname "$0")/.."
for k in 1 2 3 4; do
  LOAD=states/title.st SAVE=states/m$((k+1))_fly.st POKE="3500:80074e61.1=$k,3600:80074e61.1=$k,3700:80074e61.1=$k" \
    ./target/release/run.exe . 5600 0 shots/state$k "2850:0,2900:8,2910:0,3100:8,3110:0,3500:8,3510:0,5000:4010,5150:0" | grep -E "^frame 5600|FAULT" &
done; wait
