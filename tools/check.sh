#!/bin/bash
# Compare native code with the original in several stretches of play, all at once.
# Prints functions that ever differed, and totals. Usage: bash tools/check.sh
cd "$(dirname "$0")/.."; out=shots/check; mkdir -p $out
run() { POKE="$5" LOAD=states/$2 NATIVE=check timeout 500 ./target/release/run.exe . $3 0 $out/$1 "$4" > $out/$1.txt 2>&1 || echo "$1 did not finish"; }
run start m1_start.st 5400 "4250:0,5200:10,5400:8010" &
run fly   m1_fly.st   7200 "6000:8000,6200:8020,6400:8010,6600:2000,6700:8080,6900:1010,7000:4020" &
run fight m1_fly.st   7200 "6000:4000,6100:2020,6300:8010,6500:4080,6700:0010,6900:c000,7050:0" &
run crash m1_fly.st   7200 "6000:0,6900:8010" "6010:80083786.2=1" &
run last  m1_fly.st   7400 "6000:0" "6010:*8007e6ec.1=0,6011:80083786.2=1" &
run crate m1_fly.st   7400 "6000:0,7100:10" "6010:goto=CRGO/1/26,6500:goto=ZONE/4" &
run lift  m1_fly.st   7800 "6000:0,7600:10" "6010:goto=DUDE/3/49,6900:goto=ZONE/4" &
run raid  m1_fly.st   7800 "6000:0,6020:8000,6080:2000,6140:4000,6200:8080,6300:2000,6330:0,6400:4000,6500:8000,6700:2020,6900:4000,7100:8000,7300:2000,7500:4010" "6010:goto=VEHI/0/20,6300:goto=TURR/0/30,6600:goto=STAT/0/60,6900:goto=VEHI/0/60,7200:goto=TURR/0/70,7500:goto=STAT/0/200" &
run raid2 m1_fly.st   7800 "6000:4000,6100:2000,6200:8000,6300:4000,6400:2000,6500:8000,6600:4000,6700:2000,6800:8000,6900:4000,7000:2000,7100:8000,7200:4000,7300:2000,7400:8000,7600:4000" "6010:goto=STAT/0/100,6300:goto=BRDG/0/20,6600:goto=VEHI/0/90,6900:goto=STAT/0/150,7200:goto=TURR/0/10,7500:goto=STAT/0/260" &
run title title.st    4300 "2850:0,2900:8,2910:0,3100:8,3110:0,3500:8,3510:0" &
wait
grep -h FAULT $out/*.txt
python -I - $out <<'P'
import re,sys,glob
t={}
for f in glob.glob(sys.argv[1]+'/*.txt'):
    for l in open(f,errors='replace'):
        m=re.match(r'([0-9a-f]{8}) (\S+)\s+calls\s+(\d+) skipped\s+(\d+) bad\s+(\d+) ?(.*)',l)
        if m:
            e=t.setdefault((m[1],m[2]),[0,0,0,'']); 
            for k in range(3): e[k]+=int(m[3+k])
            e[3]=e[3] or m[6]
for k,v in sorted(t.items()):
    if v[2]: print(*k,'calls',v[0],'skipped',v[1],'BAD',v[2],v[3][:700])
print('never compared:',' '.join(k[1]+'@'+k[0] for k,v in sorted(t.items()) if v[0]==v[1]))
print('compared fewer than 50 times:',' '.join('%s@%s=%d'%(k[1],k[0],v[0]-v[1]) for k,v in sorted(t.items()) if 0<v[0]-v[1]<50))
ok=[k for k,v in t.items() if v[0]>v[1] and not v[2]]
open('docs/checked.txt','w').write('\n'.join(sorted(k[0] for k in ok))+'\n')
print(len(ok),'of',len(t),'functions compared and matching;',sum(v[0]-v[1] for v in t.values()),'calls compared')
P
