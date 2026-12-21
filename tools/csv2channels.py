"""Turn a channel CSV, from CHIRP or another program, into this firmware's 32-byte channel records.

csv2channels.py FILE.csv OUT.bin  -> 1016 records (0xFF = empty) + report

Columns are found by name, in any order. Location N goes to radio channel N; without numbers the channels
are numbered as listed. A channel whose transmit side isn't clear is loaded as receive only, or TX locked,
and reported. Airband channels (108 to 137 MHz) are always TX locked. Same rules as web/index.html: change both together."""
import csv, io, math, re, sys, unicodedata

DCS = ("023,025,026,031,032,036,043,047,051,053,054,065,071,072,073,074,114,115,116,122,125,131,132,134,143,145,152,"
       "155,156,162,165,172,174,205,212,223,225,226,243,244,245,246,251,252,255,261,263,265,266,271,274,306,311,315,"
       "325,331,332,343,346,351,356,364,365,371,411,412,413,423,431,432,445,446,452,454,455,462,464,465,466,503,506,"
       "516,523,526,532,546,565,606,612,624,627,631,632,645,654,662,664,703,712,723,731,732,734,743,754").split(",")
SLOTS, RECORD = 1016, 32

# Names each column goes by, lower case with letters and digits only.
COLUMNS = {
    "Location": "location channel channelnumber channelno ch number no memory mem slot",
    "Name": "name channelname label alias callsign call",
    "Frequency": "frequency freq rxfrequency rxfreq receivefrequency receivefreq receive rx output outputfrequency "
                 "outputfreq frequencymhz rxmhz receivemhz rxfrequencymhz",
    "TxFreq": "txfrequency txfreq transmitfrequency transmitfreq transmit tx input inputfrequency inputfreq txmhz "
              "transmitmhz txfrequencymhz",
    "Duplex": "duplex offsetdirection direction shift shiftdirection dup",
    "Offset": "offset offsetfrequency offsetfreq shiftfrequency offsetmhz",
    "Tone": "tone tonemode ctcss", "rToneFreq": "rtonefreq", "cToneFreq": "ctonefreq",
    "DtcsCode": "dtcscode dcscode dcs", "DtcsPolarity": "dtcspolarity", "RxDtcsCode": "rxdtcscode",
    "CrossMode": "crossmode",
    "TxTone": "txtone encode toneencode ctcssencode txctcss txctcssdcs ctcssdcsencode uplinktone toneout",
    "RxTone": "rxtone decode tonedecode ctcssdecode rxctcss rxctcssdcs ctcssdcsdecode downlinktone tonein",
    "Mode": "mode operatingmode modulation", "Bandwidth": "bandwidth bw channelwidth wn widenarrow",
    "Skip": "skip scanskip", "Scan": "scan scanadd scanlist", "Power": "power txpower powerlevel",
    "Comment": "comment comments note notes",
    "TxLock": "txlock lock locked txlocked transmitlock rxonly receiveonly txinhibit txdisable txdisabled txoff notx "
              "txforbid txprohibit",
    "TxAllowed": "txallowed txallow txenable txenabled txpermit txon transmitallowed transmitenabled cantransmit",
}
UNUSED_CHIRP = ("tstep", "urcall", "rpt1call", "rpt2call", "dvcode")
NAN = math.nan


def match(pattern, text):
    return re.fullmatch(pattern, text or "", re.I)


def is_yes(s):
    return bool(match("y|yes|on|true|1|x|locked|lock|enabled?|✓", s))


def is_no(s):
    return bool(match("n|no|off|false|0|unlocked|disabled?|-", s))


def whole(v):
    return v if math.isnan(v) else math.floor(v + 0.5)


def num(s):
    """Accepts 145.5, 145,5 and "145.500 MHz"; NaN for anything else."""
    t = re.sub(r"\s", "", re.sub(r"\s*(mhz|khz|hz)$", "", (s or "").strip(), flags=re.I))
    return float(t.replace(",", ".")) if match(r"[+-]?[0-9]*[.,]?[0-9]+|[+-]?[0-9]+[.,]", t) else NAN


def hertz(s):
    """MHz, or kHz or Hz when the number can only be that. The ranges don't overlap for this radio."""
    v = num(s)
    return whole(v if v >= 16e6 else v * 1e3 if v >= 16000 else v * 1e6)


def in_range(hz):
    return 16e6 <= hz <= 560e6 or 740e6 <= hz < 1000e6


def in_airband(hz):
    """Listen only: a channel that receives or transmits here is always TX locked."""
    return hz is not None and 108e6 <= hz < 137e6


def decode(data):
    if data[:2] == b"\xff\xfe":
        return data[2:].decode("utf-16-le", "replace")
    if data[:2] == b"PK":
        raise ValueError("this is a spreadsheet. Save it as CSV first")
    try:
        return data.decode("utf-8-sig")
    except UnicodeDecodeError:
        return data.decode("cp1252", "replace")


def read_rows(text):
    """-> (rows as dicts of the columns found, headings not used, columns found)"""
    text = re.sub(r"^sep=.\r?\n", "", text.removeprefix("\ufeff"), flags=re.I)
    first = next((l for l in re.split(r"\r?\n", text) if l.strip()), "")
    sep = max(",;\t", key=first.count)
    lines = [r for r in csv.reader(io.StringIO(text, newline=""), delimiter=sep) if any(c.strip() for c in r)]
    if not lines:
        raise ValueError("the file is empty")
    heads = [h.strip() for h in lines[0]]
    plain = ["number" if h == "#" else re.sub("[^a-z0-9]", "", h.lower()) for h in heads]
    at = {}
    for key, names in COLUMNS.items():
        for n in names.split():
            if n in plain and plain.index(n) not in at.values():
                at[key] = plain.index(n)
                break
    if "Frequency" not in at:
        raise ValueError("the first line has no frequency column. It has to name the columns, as in a CHIRP export")
    rows = [{k: r[i].strip() if i < len(r) else "" for k, i in at.items()} for r in lines[1:]]
    unused = [h for i, h in enumerate(heads) if h and i not in at.values() and plain[i] not in UNUSED_CHIRP]
    return rows, unused, at


def tone_code(s):
    """Record value of "88.5", "88,5 Hz" or "D023N". 0: none. None: not understood."""
    t = (s or "").strip()
    if not t or match("none|off|no|csq|0|0[.,]0|-+", t):
        return 0
    d = match(r"D(?:CS|TCS)?[\s-]*([0-9]{1,3})\s*([NRI])?", t)
    if d:
        code = d[1].lstrip("0").zfill(3)
        return DCS.index(code) + 1 + (105 if (d[2] or "").upper() in ("R", "I") else 0) if code in DCS else None
    hz = num(t)
    return whole(hz * 10) if 60 <= hz <= 260 else None


def row_tones(x, say):
    """-> transmit tone, receive tone"""
    def need(v, what):
        t = tone_code(v)
        if not t:
            say(f"{what} is missing or not usable, none set")
        return t or 0

    def listed(v, what):
        t = tone_code(v)
        if t is None:
            say(f'{what} "{v}" isn\'t one the radio has, none set')
        return t or 0

    pol = x["DtcsPolarity"].upper() if match("[NR]{2}", x.get("DtcsPolarity")) else "NN"

    def dcs(code, p, what):
        return need(f'D{code or "?"}{p}', what)

    if "TxTone" in x or "RxTone" in x:
        return listed(x.get("TxTone"), "transmit tone"), listed(x.get("RxTone"), "receive tone")
    mode = x.get("Tone", "")
    m, code = mode.lower(), x.get("DtcsCode")
    if m in ("", "none", "off", "no", "-"):
        return 0, 0
    if m == "tone":
        return need(x.get("rToneFreq"), "transmit tone"), 0
    if m == "tsql":
        t = need(x.get("cToneFreq"), "tone")
        return t, t
    if m in ("dtcs", "dcs"):
        return dcs(code, pol[0], "DCS code"), dcs(code, pol[1], "DCS code")
    if m == "cross":
        sides = x.get("CrossMode", "").split("->")
        if len(sides) < 2:
            say("cross tone mode without its two sides, no tone set")
            return 0, 0
        t, r = sides[:2]
        return (need(x.get("rToneFreq"), "transmit tone") if t == "Tone" else dcs(code, pol[0], "DCS code") if t == "DTCS" else 0,
                need(x.get("cToneFreq"), "receive tone") if r == "Tone"
                else dcs(x.get("RxDtcsCode") or code, pol[1], "receive DCS code") if r == "DTCS" else 0)
    t = tone_code(mode)  # a repeater list: the tone itself
    if t:
        return t, 0
    say(f'tone "{mode}" isn\'t supported, no tone set')
    return 0, 0


def row_tx(x, hz, say):
    """Transmit frequency in Hz, or None for receive only."""
    def no(why):
        say(f"{why}: receive only")

    def shift(s):  # 0.6, 600 (kHz) or 600000 (Hz)
        v = num(s)
        return whole(v if abs(v) >= 1e5 else v * 1e3 if abs(v) >= 100 else v * 1e6)

    listed, given, offset = None, x.get("TxFreq"), x.get("Offset", "")
    if match("off|none|rx|rx ?only|no", given):
        return None
    if given:
        listed = hertz(given)
        if not in_range(listed):
            return no(f'transmit frequency "{given}" isn\'t usable')
    dup = re.sub(r"^dup(?=[+-])", "", x["Duplex"].lower()) if "Duplex" in x else None
    if dup is None or (dup == "" and listed is not None):
        if listed is not None:
            return listed
        if given is not None:
            return no("no transmit frequency")
        o = shift(offset)
        if offset[:1] not in ("+", "-") or not o or math.isnan(o):
            return no("the file doesn't say where to transmit")
        tx = hz + o  # a signed offset says it all
    elif match("|0|s|none|simplex|no", dup):
        tx = hz
    elif match("off|rx|rx ?only|receive ?only", dup):
        return None
    elif dup == "split":
        tx = hertz(offset)
    elif match(r"\+|plus|pos|positive|up|-|−|minus|neg|negative|down", dup):
        o, v, sign = abs(shift(offset)), abs(num(offset)), 1 if dup[0] in "+pu" else -1
        if not o or math.isnan(o):
            return no("the repeater offset is missing")
        if 100 <= v < 1e5:
            if in_range(hz + sign * v * 1e6):
                return no(f'offset "{offset}" could be MHz or kHz')
            say(f'offset "{offset}" read as kHz')
        tx = hz + sign * o
    else:
        return no(f'duplex "{x["Duplex"]}" isn\'t understood')
    if not in_range(tx):
        return no("the transmit frequency isn't usable")
    if listed is not None and listed != tx:
        return no("its two transmit columns disagree")
    return tx


def row_power(x, say):
    """0 high, 1 low, 2 medium"""
    p = x.get("Power", "")
    if not p or match("l|lo|low|min", p):
        return 1
    if match("h|hi|high|max|turbo", p):
        return 0
    if match("m|med|mid|medium|middle", p):
        return 2
    m = match(r"([0-9.,]+)\s*(m?)w?", p)
    watts = num(m[1]) / (1000 if m[2] else 1) if m else NAN
    if math.isnan(watts):
        say(f'power "{p}" isn\'t understood, set to low')
        return 1
    return 0 if watts >= 5 else 2 if watts >= 2 else 1


def bcd(hz):
    s = "%08d" % whole(hz / 10)  # 10 Hz units, 8 BCD digits, little-endian bytes
    return bytes(int(s[i:i + 2], 16) for i in (6, 4, 2, 0))


def record(x, notes):
    """One row -> (channel, record, in airband), or (None, why it is left out, False)."""
    where, given = x["Location"], x["Frequency"]
    label = f'{where} {x.get("Name", "")}'.strip()

    def say(text):
        if f"{label}: {text}" not in notes:
            notes.append(f"{label}: {text}")

    number = re.match("[+-]?[0-9]+", where)
    loc = int(number[0]) if number else 0
    if not 1 <= loc <= 1000:
        return None, f"{label}: location {where} isn't a channel (1 to 1000)", False
    hz = hertz(given)
    if not in_range(hz):
        return None, f"{label}: " + (f"the radio can't tune {given}" if given else "no frequency"), False
    tx = row_tx(x, hz, say)

    lock = bool(re.search(r"\btx[ _-]?lock(ed)?\b", x.get("Comment", ""), re.I | re.A))
    air = in_airband(hz) or in_airband(tx)
    lock = lock or air
    if x.get("TxLock") and not is_no(x["TxLock"]):
        lock = True
        if not is_yes(x["TxLock"]):
            say(f'TX lock "{x["TxLock"]}" isn\'t understood, locked')
    if "TxAllowed" in x and not is_yes(x["TxAllowed"]):
        lock = True
        if not is_no(x["TxAllowed"]):
            say("doesn't say if transmitting is allowed, locked")

    tx_tone, rx_tone = row_tones(x, say)
    raw, width = x.get("Mode", ""), x.get("Bandwidth", "")
    m = raw.upper()
    m = "NFM" if match("NBFM|FMN|FM-?N|N|NARROW", m) else "FM" if match("W|WIDE", m) else m
    narrow = m in ("NFM", "NAM") or bool(match("n|nar|narrow", width)) or num(re.sub("k$", "", width, flags=re.I)) <= 12.5
    # Record byte 19: 1 FM, 2 AM, 3 USB; 0xFF follows the band (AM on airband).
    mode = {"": 1, "FM": 1, "NFM": 1, "AM": 2, "NAM": 2, "USB": 3, "AUTO": 0xFF}.get(m)
    if mode is None:
        say(f"the radio has no {raw} mode: receive only")
        mode, tx = 0xFF, None
    skip = x.get("Skip", "")
    no_scan = bool(match("s|skip", skip)) or is_yes(skip) or is_no(x.get("Scan", ""))
    name = re.sub("[\u0300-\u036f]", "", unicodedata.normalize("NFD", x.get("Name", "")))
    name = "".join(c if " " <= c <= "~" else "?" for c in name)
    if len(name) > 12:
        say("name cut to 12 characters")
    flags = (0x40 if narrow else 0) | (0 if no_scan else 0x04) | (0x80 if lock else 0)
    r = (bcd(hz) + (b"\xff" * 4 if tx is None else bcd(tx)) + rx_tone.to_bytes(2, "little") + tx_tone.to_bytes(2, "little")
         + bytes([0, 0, row_power(x, say), flags]) + b"\xff" * 3 + bytes([mode]) + name[:12].encode().ljust(12, b"\xff"))
    assert len(r) == RECORD
    return loc, r, air


def convert(text):
    """A whole file -> (table, channels used, left out, notes on channels, notes on the file)"""
    rows, unused, columns = read_rows(text)
    table, seen, airband, skipped, notes, about = bytearray(b"\xff" * RECORD * SLOTS), set(), set(), [], [], []
    locs = [int(float(x["Location"])) if match(r"[0-9]+(\.0*)?", x.get("Location")) else None for x in rows]
    if rows and all(n is None for n in locs):
        about.append("The file has no channel numbers, so the channels are numbered in the order they're listed.")
        for i, x in enumerate(rows):
            x["Location"] = str(i + 1)
    elif 0 in locs:
        about.append("The file counts from 0 and the radio from 1, so every channel moves up by one.")
        for n, x in zip(locs, rows):
            if n is not None:
                x["Location"] = str(n + 1)
    for x in rows:
        loc, r, air = record(x, notes)
        if loc is None:
            skipped.append(r)
            continue
        if loc in seen:
            notes.append(f"{loc}: listed twice, the last one is used")
        seen.add(loc)
        (airband.add if air else airband.discard)(loc)
        table[(loc - 1) * RECORD:loc * RECORD] = r
    if airband:
        about.append(f"{len(airband)} airband channel{'s' * (len(airband) != 1)} TX locked (108 to 137 MHz).")
    if "Power" not in columns:
        about.append("There's no power column, so every channel is set to low power.")
    if unused:
        about.append(f'Columns not used: {", ".join(unused)}.')
    return table, seen, skipped, notes, about


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    source, target = sys.argv[1:]
    try:
        with open(source, "rb") as f:
            table, seen, skipped, notes, about = convert(decode(f.read()))
        if not seen:
            raise ValueError("there are no usable channels in it" + "".join(f"\n  {s}" for s in skipped[:10]))
    except (ValueError, csv.Error, OSError) as e:
        sys.exit(f"{source} can't be used: {e}\nNothing was written.")
    with open(target, "wb") as f:
        f.write(table)
    used = [table[(n - 1) * RECORD:n * RECORD] for n in seen]
    print(f"{len(seen)} channels -> {target}: {sum(r[4] == 0xFF for r in used)} receive only, "
          f"{sum(bool(r[15] & 0x80) for r in used)} TX locked")
    for line in about:
        print(line)
    for title, lines in (("Left out", skipped), ("Check these", notes)):
        if lines:
            print(f"{title}:", *lines, sep="\n  ")


if __name__ == "__main__":
    if hasattr(sys.stdout, "reconfigure"):
        sys.stdout.reconfigure(errors="replace")  # names the console can't show mustn't stop the report
    main()
