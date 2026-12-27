"""Random play, compared call by call with the original: python tools/explore.py <first seed> <how many> [frames]
NATIVE=none plays the original alone, NATIVE=use the port on the reference machine.
Each seed picks a campaign, buttons and jumps to objects. Prints functions that differed, with the seed to repeat it,
and functions that ran and matched here but are not yet in docs/checked.txt."""
import concurrent.futures as cf, os, random, re, subprocess, sys
r = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..')
first, count = int(sys.argv[1]), int(sys.argv[2]); frames = int(sys.argv[3]) if len(sys.argv) > 3 else 2000
def play(seed):
    k = random.Random(seed)
    m = seed % 5 + 1
    begin = 6000 if m == 1 else 5600
    keys, pokes, t = ['0:0'], [], begin + 10
    while t < begin + frames:
        # Fly somewhere, mostly with a weapon; now and then the pause screen, a landing or nothing.
        move = k.choice([0, 0x10, 0x10, 0x20, 0x80, 0x40, 0x30, 0x90])
        fire = k.choice([0, 0x4000, 0x8000, 0x2000, 0x1000, 0x400, 0x800, 0x8000, 0x4000, 0x100, 0x200])
        keys.append(f'{t}:{move | fire:x}'); t += k.randrange(20, 120)
        if k.random() < 0.05: keys += [f'{t}:8', f'{t+8}:0', f'{t+90}:8', f'{t+98}:0']; t += 160
    for f in range(begin + 20, begin + frames, k.randrange(150, 400)):
        kind, use = k.choice([('VEHI', 0), ('TURR', 0), ('BOAT', 0), ('DUDE', 3), ('DUDE', 0), ('CRGO', 1), ('CRGO', 2), ('ZONE', 4), ('ZONE', 5), ('BLDG', 0), ('HELO', 0)])
        pokes.append(f'{f}:goto={kind}/{use}/{k.randrange(40)}')
    if k.random() < 0.3: pokes.append(f'{begin + frames // 2}:win')
    if k.random() < 0.5: pokes += [f'{f}:80083680.2=5dc' for f in range(begin, begin + frames, 100)]  # keeps its armour
    out = f'{r}/shots/explore{os.environ.get("NATIVE", "")}/{seed}'; os.makedirs(out, exist_ok=True)
    env = dict(os.environ, NATIVE=os.environ.get('NATIVE', 'check'), LOAD=f'{r}/states/m{m}_fly.st', POKE=','.join(sorted(pokes, key=lambda p: int(p.split(':')[0]))))
    p = subprocess.run([f'{r}/target/release/run.exe', r, str(begin + frames), '0', out, ','.join(keys)], env=env, capture_output=True, text=True, errors='replace')
    open(out + '.txt', 'w', encoding='utf8').write(p.stdout + p.stderr)
    return seed, p.returncode, p.stdout
known = {int(l, 16) for n in ('checked', 'explored') if os.path.exists(f'{r}/docs/{n}.txt') for l in open(f'{r}/docs/{n}.txt') if l.strip()}
bad, fresh, calls = 0, {}, 0
with cf.ThreadPoolExecutor(int(os.environ.get('JOBS', os.cpu_count()))) as ex:
    for seed, code, text in ex.map(play, range(first, first + count)):
        if code or 'FAULT' in text: print(f'seed {seed}: stopped, code {code}', *[l for l in text.splitlines() if 'FAULT' in l]); bad += 1
        for l in text.splitlines():
            q = re.match(r'([0-9a-f]{8}) (\S+)\s+calls\s+(\d+) skipped\s+(\d+) bad\s+(\d+) ?(.*)', l)
            if not q: continue
            calls += int(q[3])
            if int(q[5]): bad += 1; print(f'seed {seed}: {q[1]} {q[2]} differs {q[5]} of {q[3]}: {q[6][:400]}')
            elif int(q[3]) > int(q[4]) and int(q[1], 16) not in known: fresh[q[1], q[2]] = fresh.get((q[1], q[2]), 0) + int(q[3])
print(f'{count} runs, {calls} calls compared, {bad} problems'); print('new:', *(f'{k[1]}={v}' for k, v in fresh.items()))
# Kept apart from checked.txt, which check.sh writes afresh.
if not bad and fresh and os.environ.get('NATIVE', 'check') == 'check': open(f'{r}/docs/explored.txt', 'a', newline='\n').writelines(k[0] + '\n' for k in fresh)
