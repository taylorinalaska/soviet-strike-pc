#!/bin/bash
# Make the starting states of missions 2 to 5 from the title state, by changing the mission number before the mission loads.
cd "$(dirname "$0")/.."
for k in 1 2 3 4; do
  LOAD=states/title.st SAVE=states/m$((k+1))_fly.st POKE="3500:80074e61.1=$k,3600:80074e61.1=$k,3700:80074e61.1=$k" \
    ./target/release/run.exe . 5600 0 shots/state$k "2850:0,2900:8,2910:0,3100:8,3110:0,3500:8,3510:0,5000:4010,5150:0" | grep -E "^frame 5600|FAULT" &
done; wait
# A memory card with two saved games, made on the save page.
CARD=states/games.mcd LOAD=states/title.st ./target/release/run.exe . 6000 0 shots/statec "2850:0,2900:4000,2908:0,2960:40,2968:0,3020:40,3028:0,3080:40,3088:0,3140:4000,3148:0,3500:4000,3508:0,3960:4000,3968:0,4080:40,4088:0,4140:40,4148:0,4200:10,4208:0,4260:4000,4268:0,4380:40,4388:0,4440:40,4448:0,4500:20,4508:0,4560:10,4568:0,4620:20,4628:0,4680:40,4688:0,4740:80,4748:0,4800:80,4808:0,4860:20,4868:0,4920:20,4928:0,4980:40,4988:0,5040:40,5048:0,5100:4000,5108:0,5660:4000,5668:0,5780:4000,5788:0,6040:1000,6048:0" | grep -E "^frame 6000|FAULT"
