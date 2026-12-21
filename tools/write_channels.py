"""write_channels.py PORT RECORDS.bin -- write a full channel table.

Every 128-channel sector gets at least one write, so the radio erases it:
slots left 0xFF in RECORDS.bin end up empty. The last 16 slots hold the names
of the band groups, not channels: if they're blank in RECORDS.bin, the radio
keeps its own."""
import os, sys
src = open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "cps_tool.py")).read(); exec(src[:src.index("def do_logo")])
READ, WRITE = 0x52, 0x57
RECORD, BAND_SLOTS = 32, range(1000, 1016)
recs = bytearray(open(sys.argv[2], "rb").read())
n = len(recs) // 32
cps = Cps(sys.argv[1]); done = 0
if n > 896:  # the sector the band groups are in gets erased
    recs = recs.ljust(BAND_SLOTS.stop * RECORD, b"\xff"); n = len(recs) // RECORD
    for i in BAND_SLOTS:
        if recs[i*32] == 0xFF:
            band = cps.send(READ, i * 32)[2]
            assert len(band) == RECORD, "couldn't read the band groups; nothing was written"
            recs[i*32:i*32+32] = band
for sector in range((n + 127) // 128):
    idx = [i for i in range(sector * 128, min(n, sector * 128 + 128)) if recs[i*32] != 0xFF]
    for i in idx or [sector * 128]:  # an all-0xFF write still erases the sector
        cps.send(WRITE, i * 32, bytes(recs[i*32:i*32+32])); done += 1
cps.end()
print(f"wrote {done} records")
