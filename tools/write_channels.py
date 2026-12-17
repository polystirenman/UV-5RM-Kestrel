"""write_channels.py PORT RECORDS.bin -- write a full channel table.

Every 128-channel sector gets at least one write, so the radio erases it:
slots left 0xFF in RECORDS.bin end up empty."""
import os, sys
src = open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "cps_tool.py")).read(); exec(src[:src.index("def do_logo")])
WRITE = 0x57
recs = open(sys.argv[2], "rb").read()
n = len(recs) // 32
cps = Cps(sys.argv[1]); done = 0
for sector in range((n + 127) // 128):
    idx = [i for i in range(sector * 128, min(n, sector * 128 + 128)) if recs[i*32] != 0xFF]
    for i in idx or [sector * 128]:  # an all-0xFF write still erases the sector
        cps.send(WRITE, i * 32, recs[i*32:i*32+32]); done += 1
cps.end()
print(f"wrote {done} records")
