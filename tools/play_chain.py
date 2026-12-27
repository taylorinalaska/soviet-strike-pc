"""Play all five campaigns in one sitting with the PC game, each marked as won (`win`, `home`), to the ending and the menus.
python tools/play_chain.py [out dir]; look at the pictures (every 100 frames)."""
import os, subprocess, sys
r = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..')
out = sys.argv[1] if len(sys.argv) > 1 else os.path.join(r, 'shots/chain')
os.makedirs(out, exist_ok=True)
keys, pokes, t = [(0, 0), (2900, 8), (2910, 0), (3100, 8), (3110, 0)], [], 3100
for m in range(5):
    keys += [(t + 1500, 0x10), (t + 1600, 0)]  # lift off
    pokes += [(t + 1800, 'win'), (t + 1850, 'home')]
    if m < 4:
        s = t + 7000  # in the menus again: start the next campaign, then skip its film
        keys += [(s, 8), (s + 10, 0), (s + 300, 8), (s + 310, 0)]
        t = s + 300
end = t + 9000
env = dict(os.environ, POKE=','.join(f'{a}:{b}' for a, b in pokes))
subprocess.run([os.path.join(r, 'target/release/pcrun.exe'), r, str(end), '100', out, ','.join(f'{a}:{b:x}' for a, b in keys)], env=env, check=True)
