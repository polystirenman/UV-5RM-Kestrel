"""Runs the real firmware image (and the real apps) in an ARM emulator and
saves what it draws on the 160x128 display as PNG files.

The emulated board: the AT32F421 core (Unicorn, Cortex-M4), the SPI NOR
memory chip (a byte array: blank, or demo data the caller writes), the ST7735
display (a framebuffer fed from SPI2), the RF chip's 3-wire register bus (a
register file; the caller sets the signal it reports), the keypad matrix (keys
pressed by a script on a virtual clock) and the timers (TMR14 and SysTick,
advanced whenever the firmware reads them).

Nothing here talks to a real radio.

  from screen_emu import Radio
  r = Radio("image.bin")          # firmware image (raw, runs at 0x08001000)
  r.install_app(3, "spectrum.app")
  r.run_ms(1500)                  # boot
  r.press("MENU")
  r.save_png("out.png")
"""
import struct
import zlib

from unicorn import Uc, UcError, UC_ARCH_ARM, UC_MODE_THUMB, UC_MODE_MCLASS, UC_HOOK_CODE
from unicorn.arm_const import UC_ARM_REG_PC, UC_ARM_REG_SP, UC_CPU_ARM_CORTEX_M4

FLASH_BASE, IMAGE_BASE, RAM_BASE = 0x0800_0000, 0x0800_1000, 0x2000_0000
NOR_SIZE = 0x40_0000
SLOT_BASE, SLOT_SIZE = 0x14_C000, 0x8000


def slot_addr(slot):
    first, base = (0, SLOT_BASE) if slot < 9 else (9, 0x1B_0000) if slot < 16 else (16, 0x1_0000)
    return base + (slot - first) * SLOT_SIZE


W, H = 160, 128

# Keypad: (phase, column). Phase 0 = no column driven (keys wired straight to
# ground), phases 1-4 drive PB8..PB11 low. Columns are read on PB3..PB6.
KEYS = {
    "AB": (0, 0), "VM": (0, 1), "BAND": (0, 2), "SIDE1": (0, 3),
    "1": (1, 0), "2": (1, 1), "3": (1, 2), "*": (1, 3),
    "4": (2, 0), "5": (2, 1), "6": (2, 2), "0": (2, 3),
    "7": (3, 0), "8": (3, 1), "9": (3, 2), "#": (3, 3),
    "UP": (4, 0), "DOWN": (4, 1), "MENU": (4, 2), "EXIT": (4, 3),
    "SIDE2": None,  # PA15, active low
}


class PanicReset(Exception):
    pass


class Nor:
    """JEDEC SPI NOR: read 03, program 02, erase 20 / C7, status 05."""

    def __init__(self, data=None):
        self.mem = bytearray(data) if data else bytearray(b"\xff" * NOR_SIZE)
        self.cs_low = False
        self.buf = []

    def select(self, low):
        if low and not self.cs_low:
            self.buf = []
        if not low and self.cs_low:
            self._finish()
        self.cs_low = low

    def _addr(self):
        b = self.buf
        return (b[1] << 16) | (b[2] << 8) | b[3]

    def transfer(self, byte):
        if not self.cs_low:
            return 0xFF
        self.buf.append(byte)
        n, cmd = len(self.buf), self.buf[0]
        if cmd == 0x03 and n > 4:
            return self.mem[(self._addr() + n - 5) % NOR_SIZE]
        if cmd == 0x05 and n > 1:
            return 0x00  # never busy
        return 0xFF

    def _finish(self):
        b = self.buf
        if not b:
            return
        if b[0] == 0x02 and len(b) > 4:
            a = self._addr()
            for i, v in enumerate(b[4:]):
                p = (a & ~0xFF) | ((a + i) & 0xFF)  # wraps inside the page
                self.mem[p] &= v
        elif b[0] == 0x20 and len(b) >= 4:
            a = self._addr() & ~0xFFF
            self.mem[a:a + 0x1000] = b"\xff" * 0x1000
        elif b[0] == 0xC7:
            self.mem[:] = b"\xff" * NOR_SIZE


class Lcd:
    """ST7735 as the firmware drives it (MADCTL 0x60, landscape): CASET = x,
    RASET = y, pixels row-major, RGB565 high byte first."""

    def __init__(self):
        self.fb = [0] * (W * H)
        self.cmd = None
        self.params = []
        self.x0 = self.x1 = self.y0 = self.y1 = self.x = self.y = 0
        self.hi = None

    def command(self, c):
        self.cmd, self.params, self.hi = c, [], None
        if c == 0x2C:
            self.x, self.y = self.x0, self.y0

    def data(self, d):
        c = self.cmd
        if c in (0x2A, 0x2B):
            self.params.append(d)
            if len(self.params) == 4:
                p = self.params
                lo, hi = (p[0] << 8) | p[1], (p[2] << 8) | p[3]
                if c == 0x2A:
                    self.x0, self.x1 = lo, hi
                else:
                    self.y0, self.y1 = lo, hi
        elif c == 0x2C:
            if self.hi is None:
                self.hi = d
                return
            px, self.hi = (self.hi << 8) | d, None
            if 0 <= self.x < W and 0 <= self.y < H:
                self.fb[self.y * W + self.x] = px
            self.x += 1
            if self.x > self.x1:
                self.x = self.x0
                self.y += 1


class Rf:
    """The RF chip's register file behind the 3-wire bus (SCN PC13, SCK PA2,
    SDA PA3). The caller sets the signal it reports."""

    def __init__(self):
        self.regs = {}
        self.active = False
        self.phase = None
        self.shift = self.nbits = self.addr = 0
        self.rdata = self.ridx = 0
        self.out = 1
        self.rssi_dbm = -128
        self.noise = 70
        self.sq_open = False
        self.tone_match = False
        self.signals = []     # [(Hz, half-width Hz, dBm[, period s, on s, phase s])]
        self.now_s = 0.0
        self.reads = 0

    def read(self, a):
        if a == 0x00:
            return 0x4829
        if a == 0x67:
            return max(0, min(0x1FF, int((self.dbm() + 160) * 2)))
        if a == 0x65:
            return self.noise & 0x7F
        if a == 0x0C:
            v = 0x0002 if self.sq_open or (self.signals and self.dbm() > -112) else 0
            if self.tone_match:
                v |= 0x0400
            return v
        return self.regs.get(a, 0)

    def dbm(self):
        if not self.signals:
            return self.rssi_dbm
        f = self.freq_hz()
        self.reads += 1
        # Noise floor with a little deterministic jitter.
        best = -127 + ((f // 1000 * 7919 + self.reads * 104729) % 7) - 3
        for sig in self.signals:
            hz, half, level = sig[:3]
            if len(sig) > 3 and (self.now_s + sig[5]) % sig[3] >= sig[4]:
                continue                       # off the air just now
            d = abs(f - hz)
            if d <= half:
                best = max(best, level)
            elif d < half * 4:
                best = max(best, level - 30 * (d - half) / (half * 3))
        return best

    def freq_hz(self):
        """The frequency programmed in REG_38/39 (10 Hz units)."""
        return ((self.regs.get(0x39, 0) << 16) | self.regs.get(0x38, 0)) * 10

    def scn(self, low):
        if low:
            self.active, self.phase, self.shift, self.nbits = True, "addr", 0, 0
        else:
            self.active, self.phase = False, None

    def sck_rise(self, sda):
        if not self.active:
            return
        if self.phase in ("addr", "w"):
            self.shift = (self.shift << 1) | sda
            self.nbits += 1
            if self.phase == "addr" and self.nbits == 8:
                self.addr = self.shift & 0x7F
                if self.shift & 0x80:
                    self.phase, self.rdata, self.ridx = "r", self.read(self.addr), 0
                else:
                    self.phase, self.shift, self.nbits = "w", 0, 0
            elif self.phase == "w" and self.nbits == 16:
                self.regs[self.addr] = self.shift & 0xFFFF
                self.phase = "done"
        elif self.phase == "r" and self.ridx < 16:
            self.out = (self.rdata >> (15 - self.ridx)) & 1
            self.ridx += 1


class Fm:
    """The FM broadcast chip (RDA5807) on its bit-banged I2C bus (SCL PC15,
    SDA PA3 shared with the RF chip): writes go to registers 02.., reads
    return the status words 0A / 0B. `stations` maps 100 kHz channels above
    76 MHz to RSSI."""

    def __init__(self):
        self.scl = 1
        self.sda = 1
        self.state = None
        self.byte = self.nbits = 0
        self.drive = None          # what the chip pulls SDA to, or None
        self.ack_clock = False
        self.read_mode = False
        self.out = []
        self.k = 0
        self.wregs = []
        self.chan = 240            # 100.0 MHz
        self.stations = {131: 52, 186: 44, 225: 58, 251: 40, 283: 49}

    def _status(self):
        rssi = self.stations.get(self.chan, 12)
        st = self.chan in self.stations
        a = 0x4000 | (0x0400 if st else 0) | (self.chan & 0x3FF)
        b = (rssi << 9) | (0x0100 if st else 0) | 0x0080
        return [a >> 8, a & 0xFF, b >> 8, b & 0xFF, 0, 0, 0, 0]

    def _written(self):
        w = self.wregs
        words = [(w[i] << 8) | w[i + 1] for i in range(0, len(w) - 1, 2)]
        if words and words[0] & 0x0100:          # seek
            up = bool(words[0] & 0x0200)
            order = sorted(self.stations)
            nxt = [c for c in order if (c > self.chan if up else c < self.chan)]
            if nxt:
                self.chan = nxt[0] if up else nxt[-1]
        if len(words) > 1 and words[1] & 0x10:   # tune
            self.chan = words[1] >> 6

    def set_sda(self, v):
        if self.scl and v != self.sda:
            if not v:                            # START
                self.state, self.byte, self.nbits = "addr", 0, 0
                self.ack_clock, self.read_mode, self.wregs = False, False, []
            else:                                # STOP
                if self.state == "w":
                    self._written()
                self.state, self.drive = None, None
        self.sda = v

    def set_scl(self, v):
        rising, falling = v and not self.scl, self.scl and not v
        self.scl = v
        if self.state is None:
            return
        if self.read_mode and not self.ack_clock:
            if falling:
                self.k += 1
                if self.k == 8:
                    self.drive = None            # master's ACK clock
                elif self.k == 9:
                    self.k = 0
                    self.out = self.out[1:] or [0]
                    self.drive = (self.out[0] >> 7) & 1
                else:
                    self.drive = (self.out[0] >> (7 - self.k)) & 1
            return
        if rising and not self.ack_clock:
            self.byte = (self.byte << 1) | self.sda
            self.nbits += 1
        elif falling and self.nbits == 8 and not self.ack_clock:
            self.ack_clock, self.drive = True, 0
            if self.state == "addr":
                self.read_mode = bool(self.byte & 1)
                self.state = "r" if self.read_mode else "w"
                if self.read_mode:
                    self.out, self.k = self._status(), 0
            else:
                self.wregs.append(self.byte)
        elif falling and self.ack_clock:
            self.ack_clock, self.byte, self.nbits = False, 0, 0
            self.drive = (self.out[0] >> 7) & 1 if self.read_mode else None


class Radio:
    def __init__(self, image_path, nor=None, battery_adc=2900):
        self.image = open(image_path, "rb").read()
        self.nor = Nor(nor)
        self.lcd = Lcd()
        self.rf = Rf()
        self.fm = Fm()
        self.battery_adc = battery_adc
        self.t_us = 0.0
        self.key = None
        self.want_snap, self.snap_fb = False, None
        self.regs = {}
        self.odt = {p: 0 for p in "ABCDEF"}
        self.nor_rx, self.nor_rx_full = 0xFF, False
        self.syst_csr = self.syst_rvr = 0
        self.uc = uc = Uc(UC_ARCH_ARM, UC_MODE_THUMB | UC_MODE_MCLASS)
        uc.ctl_set_cpu_model(UC_CPU_ARM_CORTEX_M4)
        uc.mem_map(FLASH_BASE, 0x10000)
        uc.mem_write(IMAGE_BASE, self.image)
        uc.mem_map(RAM_BASE, 0x8000)
        for base, size in ((0x4000_0000, 0x3_0000), (0x4800_0000, 0x2000), (0xE004_2000, 0x1000)):
            uc.mmio_map(base, size, self._reader(base), None, self._writer(base), None)
        uc.mmio_map(0xE000_E000, 0x1000,
                    lambda _uc, off, size, _d: self._scs_read(off), None,
                    lambda _uc, off, size, value, _d: self._scs_write(off, value), None)
        # WFE / WFI (idle until the next timer tick) stop Unicorn: step over
        # them and let the virtual clock run on instead.
        for a in range(0, len(self.image) - 1, 2):
            if self.image[a:a + 2] in (b"\x20\xbf", b"\x30\xbf"):
                self.hook_idle(IMAGE_BASE + a)
        self.reset()

    def hook_idle(self, addr):
        def skip(uc, a, size, _d):
            self.t_us += 100
            if self.want_snap:                   # idle: no draw half done
                self.snap_fb, self.want_snap = list(self.lcd.fb), False
            uc.reg_write(UC_ARM_REG_PC, (a + 2) | 1)
        self.uc.hook_add(UC_HOOK_CODE, skip, begin=addr, end=addr)

    def reset(self):
        sp, pc = struct.unpack("<II", self.image[:8])
        self.uc.reg_write(UC_ARM_REG_SP, sp)
        self.pc = pc

    # --- apps and data -------------------------------------------------------

    def install_app(self, slot, path):
        data = open(path, "rb").read()
        assert data[:4] == b"OVL1" and len(data) <= SLOT_SIZE, path
        base = slot_addr(slot)
        self.nor.mem[base:base + SLOT_SIZE] = data.ljust(SLOT_SIZE, b"\xff")

    def write_nor(self, addr, data):
        self.nor.mem[addr:addr + len(data)] = data

    # --- running and keys ----------------------------------------------------

    def run_ms(self, ms):
        end = self.t_us + ms * 1000
        while self.t_us < end:
            self.rf.now_s = self.t_us / 1e6
            try:
                self.uc.emu_start(self.pc | 1, 0xFFFF_FFFF, count=100_000)
            except UcError as e:
                pc = self.uc.reg_read(UC_ARM_REG_PC)
                raise RuntimeError(f"emulation stopped at pc={pc:#010x}: {e}") from None
            self.pc = self.uc.reg_read(UC_ARM_REG_PC)

    def press(self, key, ms=150, after_ms=400):
        assert key in KEYS, key
        self.key = key
        self.run_ms(ms)
        self.key = None
        self.run_ms(after_ms)

    def hold(self, key, ms=1300, after_ms=400):
        self.press(key, ms, after_ms)

    def keys(self, seq, after_ms=300):
        for k in seq:
            self.press(k, after_ms=after_ms)

    # --- output --------------------------------------------------------------

    def snap(self):
        """The screen as of the next idle moment (a whole draw, not half)."""
        self.want_snap, self.snap_fb = True, None
        end = self.t_us + 300_000
        while self.snap_fb is None and self.t_us < end:
            self.run_ms(1)
        if self.snap_fb is not None:
            return self.snap_fb
        # The firmware doesn't idle while the speaker is on: the screen once
        # it holds still.
        self.want_snap, last = False, None
        for _ in range(50):
            now = list(self.lcd.fb)
            if now == last:
                break
            last = now
            self.run_ms(5)
        return now

    def rgb(self, fb=None):
        out = bytearray()
        for px in fb if fb is not None else self.snap():
            r, g, b = (px >> 11) & 0x1F, (px >> 5) & 0x3F, px & 0x1F
            out += bytes(((r << 3) | (r >> 2), (g << 2) | (g >> 4), (b << 3) | (b >> 2)))
        return out

    def save_png(self, path, scale=3):
        rgb = self.rgb()
        rows = []
        for y in range(H):
            line = bytearray()
            for x in range(W):
                line += rgb[(y * W + x) * 3:(y * W + x) * 3 + 3] * scale
            rows.extend([b"\x00" + bytes(line)] * scale)
        raw = b"".join(rows)

        def chunk(t, d):
            c = struct.pack(">I", len(d)) + t + d
            return c + struct.pack(">I", zlib.crc32(t + d) & 0xFFFFFFFF)

        png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", W * scale, H * scale, 8, 2, 0, 0, 0))
        png += chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b"")
        open(path, "wb").write(png)

    # --- peripherals ---------------------------------------------------------

    def _reader(self, base):
        return lambda _uc, off, size, _d: self._read(base + off)

    def _writer(self, base):
        return lambda _uc, off, size, value, _d: self._write(base + off, value)

    def _gpio_idt(self, port):
        v = self.odt[port]
        if port == "A":
            v |= (1 << 10) | (1 << 15)           # PTT, side key 2 released
            if self.key == "PTT":
                v &= ~(1 << 10)
            if self.key == "SIDE2":
                v &= ~(1 << 15)
            if self.rf.phase == "r":
                v = (v & ~(1 << 3)) | (self.rf.out << 3)
            elif self.fm.drive is not None:
                v = (v & ~(1 << 3)) | (self.fm.drive << 3)
        elif port == "B":
            v &= ~1                              # power key not pressed
            v |= 0x78                            # key rows idle high
            k = KEYS.get(self.key) if self.key else None
            if k:
                phase, col = k
                if phase == 0 or not (self.odt["B"] >> (7 + phase)) & 1:
                    v &= ~(1 << (3 + col))
        return v

    def _set_odt(self, port, new):
        old, self.odt[port] = self.odt[port], new
        ch = old ^ new
        if not ch:
            return
        if port == "C":
            if ch & (1 << 13):
                self.rf.scn(not (new >> 13) & 1)
            if ch & (1 << 15):
                self.fm.set_scl((new >> 15) & 1)
        elif port == "A":
            if ch & (1 << 3):
                self.fm.set_sda((new >> 3) & 1)
            if ch & (1 << 8):
                self.nor.select(not (new >> 8) & 1)
            if ch & (1 << 2) and (new >> 2) & 1:
                self.rf.sck_rise((new >> 3) & 1)

    def _read(self, addr):
        if 0x4800_0000 <= addr < 0x4800_2000:
            port, r = "ABCDEF"[(addr - 0x4800_0000) >> 10], addr & 0x3FF
            if r == 0x10:
                return self._gpio_idt(port)
            if r == 0x14:
                return self.odt[port]
            return self.regs.get(addr, 0)
        if addr == 0x4002_1000:                  # CRM CTRL: clocks stable
            v = self.regs.get(addr, 0) | (1 << 1)
            if v & (1 << 16):
                v |= 1 << 17
            return v | (1 << 25) if v & (1 << 24) else v & ~(1 << 25)
        if addr == 0x4002_1004:                  # CRM CFG: switched as selected
            v = self.regs.get(addr, 0)
            return (v & ~0xC) | ((v & 3) << 2)
        if addr in (0x4000_2024, 0x4000_0424):   # TMR14 / TMR3 counter, 100 us ticks
            self.t_us += 30
            return int(self.t_us / 100) & 0xFFFF
        if addr == 0x4001_2400:                  # ADC STS: conversion done
            return 0x12
        if addr == 0x4001_2408:                  # ADC CTRL2: calibration done
            return self.regs.get(addr, 0) & ~0x0040_000C
        if addr == 0x4001_244C:                  # ADC data
            ch = self.regs.get(0x4001_2434, 0) & 0x1F
            return self.battery_adc if ch == 1 else 0x40
        if addr == 0x4001_3008:                  # SPI1 STS
            return 0x02 | (1 if self.nor_rx_full else 0)
        if addr == 0x4001_300C:                  # SPI1 DT
            self.nor_rx_full = False
            return self.nor_rx
        if addr == 0x4000_3808:                  # SPI2 STS: never busy
            return 0x02
        if addr == 0x4001_3800:                  # USART1 STS: TX empty and done
            return 0xC0
        return self.regs.get(addr, 0)

    def _write(self, addr, value):
        if 0x4800_0000 <= addr < 0x4800_2000:
            port, r = "ABCDEF"[(addr - 0x4800_0000) >> 10], addr & 0x3FF
            if r == 0x14:
                self._set_odt(port, value & 0xFFFF)
            elif r == 0x18:
                o = (self.odt[port] | (value & 0xFFFF)) & ~(value >> 16)
                self._set_odt(port, o & 0xFFFF)
            elif r == 0x28:
                self._set_odt(port, self.odt[port] & ~value & 0xFFFF)
            else:
                self.regs[addr] = value
            return
        if addr == 0x4001_300C:                  # SPI1 DT -> NOR
            self.nor_rx = self.nor.transfer(value & 0xFF)
            self.nor_rx_full = True
            return
        if addr == 0x4000_380C:                  # SPI2 DT -> display
            if not (self.odt["B"] >> 2) & 1:     # CS low
                if (self.odt["B"] >> 14) & 1:
                    self.lcd.data(value & 0xFF)
                else:
                    self.lcd.command(value & 0xFF)
            return
        self.regs[addr] = value

    def _scs_read(self, off):
        if off == 0x010:                         # SysTick CSR
            v = self.syst_csr
            if v & 1:
                self.t_us += (self.syst_rvr + 1) / 120.0
                v |= 1 << 16                     # COUNTFLAG: wrapped
            return v
        if off == 0x014:
            return self.syst_rvr
        return self.regs.get(0xE000_E000 + off, 0)

    def _scs_write(self, off, value):
        if off == 0x010:
            self.syst_csr = value & 0x7
        elif off == 0x014:
            self.syst_rvr = value & 0xFF_FFFF
        elif off == 0xD0C and (value >> 16) == 0x05FA and value & 4:
            raise PanicReset("the firmware asked for a reset (a panic)")
        else:
            self.regs[0xE000_E000 + off] = value
