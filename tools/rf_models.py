"""Models of two RF chip blocks the emulator (screen_emu.py) doesn't have, for
the Messages and Freq copy screenshots: the FSK modem (frames sent are
recorded, frames fed in are read by the app as it polls) and the frequency
counter. Demo data only."""


def crc16(b):
    c = 0xFFFF
    for x in b:
        c ^= x << 8
        for _ in range(8):
            c = ((c << 1) ^ 0x1021) & 0xFFFF if c & 0x8000 else (c << 1) & 0xFFFF
    return c

def packet(typ, pid, frm, to, payload=b""):
    p = bytearray(94)
    p[0:5] = b"GGM2\x02"; p[5] = typ
    p[7] = pid & 0xFF; p[8] = pid >> 8; p[9] = 1; p[10] = 1
    p[11:11 + len(frm)] = frm; p[19:19 + len(to)] = to
    p[27] = len(payload); p[28:28 + len(payload)] = payload
    c = crc16(p[:92]); p[92] = c & 0xFF; p[93] = c >> 8
    return bytes(p)

def frame(p):
    w = [0xABCD] + [p[2 * i] | p[2 * i + 1] << 8 for i in range(47)]
    return w + [crc16(p), 0xDCBA]

def unframe(w):
    if len(w) != 50 or w[0] != 0xABCD or w[49] != 0xDCBA:
        return None
    p = bytearray()
    for x in w[1:48]:
        p += bytes([x & 0xFF, x >> 8])
    if crc16(p[:92]) != (p[92] | p[93] << 8) or w[48] != crc16(p):
        return ("BADCRC", bytes(p))
    n = p[27]
    return dict(type=p[5], id=p[7] | p[8] << 8, frm=bytes(p[11:19]).rstrip(b"\0"),
                to=bytes(p[19:27]).rstrip(b"\0"), payload=bytes(p[28:28 + n]))

class Regs(dict):
    def __init__(self, rf):
        super().__init__()
        self.txfifo, self.tx, self.cur, self.txirq = [], [], [], False
        self.armed = False
        self.tx_regs = []      # (0x59 values seen around each TX)
        orig = rf.read
        def read(a):
            if a == 0x0C:
                return orig(a) | (1 if (self.txirq or self.cur) else 0)
            if a == 0x02:
                if self.txirq:
                    self.txirq = False
                    return 0x8000
                if self.cur:
                    return 1 << 12 if len(self.cur) > 2 else 1 << 13
                return 0
            if a == 0x5F:
                return self.cur.pop(0) if self.cur else 0
            if a == 0x0B:
                return 0
            return orig(a)
        rf.read = read
        rf.regs = self

    def __setitem__(self, a, v):
        super().__setitem__(a, v)
        if a == 0x59:
            if v & 0x8000:
                self.txfifo = []
            if v & 0x4000:
                self.cur = []
            if v & 0x0800:
                self.tx.append(list(self.txfifo))
                self.tx_regs.append((dict(self), v))
                self.txirq = True
            self.armed = bool(v & 0x1000)
        elif a == 0x5F:
            self.txfifo.append(v)

    def inject(self, words):
        assert self.armed, "modem not listening"
        self.cur = list(words)

def crc_x(b):
    c = 0
    for x in b:
        c ^= x << 8
        for _ in range(8):
            c = ((c << 1) ^ 0x1021) & 0xFFFF if c & 0x8000 else (c << 1) & 0xFFFF
    return c


def patch_settings(nor, fn):
    """The settings record (wear-levelled at 0x9000): read, changed by fn,
    written back as the only record."""
    base, hs, L = 0x9000, 16, 168
    slot = L + 2
    maxs = min((4096 - hs) // slot, hs * 8)
    bm = nor[base:base + (maxs + 7) // 8]
    idx = next(i * 8 + ((b & -b).bit_length() - 1) for i, b in enumerate(bm) if b)
    a = base + hs + idx * slot
    p = bytearray(nor[a:a + L])
    assert crc_x(p) == (nor[a + L] | nor[a + L + 1] << 8), "no settings record"
    fn(p)
    nor[base:base + 4096] = b"\xff" * 4096
    nor[base + hs:base + hs + L] = p
    c = crc_x(p)
    nor[base + hs + L] = c & 0xFF
    nor[base + hs + L + 1] = c >> 8


def counter(rf, hz, tone_reg=1803):
    """The frequency counter (REG_32 bit 0 on; REG_0D/0E in 10 Hz units)
    reads `hz` while the receiver is on the same band (VHF / UHF), noise on
    the other; the tone decoder reads `tone_reg` (REG_68) once tuned there."""
    orig = rf.read
    jitter = [0, 3, -2, 1, -1, 2]
    n = [0]

    def read(a):
        f = rf.freq_hz()
        if a in (0x0D, 0x0E):
            if not rf.regs.get(0x32, 0) & 1:
                return 0x8000 if a == 0x0D else 0
            n[0] += 1
            if (f > 300_000_000) == (hz > 300_000_000):
                v = hz // 10 + jitter[n[0] % len(jitter)]
            else:
                v = 1_000_000 + (n[0] * 7_654_321) % 50_000_000
            return (v >> 16) & 0x7FF if a == 0x0D else v & 0xFFFF
        if a == 0x69:
            return 0x8000
        if a == 0x68:
            return tone_reg if abs(f - hz) < 5000 else 0x8000
        return orig(a)
    rf.read = read
