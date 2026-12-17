"""Turn a CHIRP CSV into this firmware's 32-byte channel records.

csv2channels.py FILE.csv OUT.bin  -> 1016 records (0xFF = empty) + report
CSV Location N goes to radio channel N (index N-1). Locations past 1000
(VFO slots in some CHIRP layouts) are skipped."""
import csv, sys

DCS = [0o023,0o025,0o026,0o031,0o032,0o036,0o043,0o047,0o051,0o053,0o054,0o065,0o071,0o072,0o073,0o074,0o114,0o115,0o116,0o122,0o125,0o131,0o132,0o134,0o143,0o145,0o152,0o155,0o156,0o162,0o165,0o172,0o174,0o205,0o212,0o223,0o225,0o226,0o243,0o244,0o245,0o246,0o251,0o252,0o255,0o261,0o263,0o265,0o266,0o271,0o274,0o306,0o311,0o315,0o325,0o331,0o332,0o343,0o346,0o351,0o356,0o364,0o365,0o371,0o411,0o412,0o413,0o423,0o431,0o432,0o445,0o446,0o452,0o454,0o455,0o462,0o464,0o465,0o466,0o503,0o506,0o516,0o523,0o526,0o532,0o546,0o565,0o606,0o612,0o624,0o627,0o631,0o632,0o645,0o654,0o662,0o664,0o703,0o712,0o723,0o731,0o732,0o734,0o743,0o754]
SLOTS = 1016

def bcd(hz):
    v = round(hz / 10)  # 10 Hz units, 8 BCD digits, little-endian bytes
    s = "%08d" % v
    return bytes(int(s[i:i+2], 16) for i in (6, 4, 2, 0))

def ctcss(f): return round(float(f) * 10)
def dcs(code, pol):
    i = DCS.index(int(code, 8)) + 1
    return i + 105 if pol == "R" else i

def record(x, notes):
    hz = round(float(x["Frequency"]) * 1e6)
    dup, off = x["Duplex"], round(float(x["Offset"]) * 1e6)
    tx = None if dup == "off" else hz + off if dup == "+" else hz - off if dup == "-" else off if dup == "split" else hz
    t, rxc, txc = x["Tone"], 0, 0
    if t == "Tone": txc = ctcss(x["rToneFreq"])
    elif t == "TSQL": rxc = txc = ctcss(x["cToneFreq"])
    elif t == "DTCS":
        rxc = dcs(x["DtcsCode"], x["DtcsPolarity"][1]); txc = dcs(x["DtcsCode"], x["DtcsPolarity"][0])
    elif t: notes.append(f'{x["Location"]} {x["Name"]}: tone mode {t} not supported, none set')
    pw = x["Power"]
    power = 0 if pw in ("5.0W", "8.0W", "10W", "High") else 2 if pw in ("2.0W", "4.0W", "Med") else 1
    flags = (0x40 if x["Mode"] in ("NFM", "NAM") else 0) | (0 if x["Skip"] == "S" else 0x04)
    # Record byte 19: 1 FM, 2 AM, 3 USB; 0xFF follows the band (AM on airband).
    mode = {"FM": 1, "NFM": 1, "AM": 2, "NAM": 2, "USB": 3}.get(x["Mode"], 0xFF)
    if mode == 0xFF:
        notes.append(f'{x["Location"]} {x["Name"]}: mode {x["Mode"]} not supported, follows the band')
    name = x["Name"].encode("ascii", "replace")[:12]
    r = (bcd(hz) + (b"\xff" * 4 if tx is None else bcd(tx)) + rxc.to_bytes(2, "little") + txc.to_bytes(2, "little")
         + bytes([0, 0, power, flags]) + b"\xff" * 3 + bytes([mode]) + name + b"\xff" * (12 - len(name)))
    assert len(r) == 32
    return r

rows = list(csv.DictReader(open(sys.argv[1])))
out = bytearray(b"\xff" * 32 * SLOTS); notes = []; n = 0; skipped = []
for x in rows:
    loc = int(x["Location"])
    hz = float(x["Frequency"]) * 1e6
    if loc < 1 or loc > 1000: skipped.append(f'{loc} {x["Name"]} (VFO slot, not a channel)'); continue
    if not (16e6 <= hz <= 560e6 or 740e6 <= hz <= 1120e6): skipped.append(f'{loc} {x["Name"]} out of radio range'); continue
    out[(loc-1)*32:loc*32] = record(x, notes); n += 1
open(sys.argv[2], "wb").write(out)
print(f"{n} channels written to records; skipped {len(skipped)}")
for s in skipped: print("  skip", s)
print(f"{len(notes)} notes"); [print("  ", s) for s in notes]
