"""Takes the README screenshots: boots the release firmware with demo data in
the emulator (screen_emu.py) and saves each screen as a PNG.

  screenshots.py FIRMWARE.BF APPS_DIR OUT_DIR [SATS.txt [SCENE ...]]

APPS_DIR holds 0-settings.app ... 23-snake.app. SATS.txt is a satellite
list (firmware/tools/satpack/sats.txt format); without it the Satellite
screens are skipped. Building its table needs Rust (cargo). SCENE names
(main_single, spectrum, ...) take only those; `readme` and `manual` take the
pictures of README.md or of docs/MANUAL.md. See Scenes.ALL.

All data is made up: demo channels, demo signals, and a public demo position
(the Greenwich observatory). Nothing is read from a radio.
"""
import csv
import datetime
import io
import os
import subprocess
import sys
import tempfile

import rf_models
import screen_emu as emu

HERE = os.path.dirname(os.path.abspath(__file__))
SLOTS = {"settings": 0, "channels": 1, "locator": 2, "spectrum": 3, "bandsweep": 4,
         "rangecheck": 5, "satellite": 6, "scanner": 7, "fm": 8, "freqcopy": 9,
         "foxhunt": 10, "rptfind": 11, "bandscan": 12, "actlog": 13, "messages": 14,
         "sigchart": 15, "pmr446": 16, "cwtrain": 17, "tonecall": 18, "calc": 19,
         "radiocalc": 20, "timer": 21, "guide": 22, "snake": 23}

# Demo channels: (name, MHz, duplex, offset MHz, tone Hz, mode)
CHANNELS = [
    ("Calling", 145.500, "", 0, "", "FM"),
    ("Repeater", 145.600, "-", 0.6, "88.5", "FM"),
    ("70cm call", 433.500, "", 0, "", "FM"),
    ("PMR 1", 446.00625, "", 0, "", "NFM"),
    ("PMR 2", 446.01875, "", 0, "", "NFM"),
    ("Airband", 118.100, "", 0, "", "AM"),
    ("Marine 16", 156.800, "", 0, "", "FM"),
    ("ISS voice", 145.800, "", 0, "", "FM"),
    ("UHF rpt", 439.050, "-", 7.6, "88.5", "FM"),
    ("Simplex", 145.550, "", 0, "", "FM"),
]

# Demo signals: (Hz, half width Hz, dBm)
SIGNALS = [
    (144_800_000, 6_000, -86), (145_212_500, 5_000, -99), (145_350_000, 6_000, -92),
    (145_500_000, 6_000, -78), (145_600_000, 6_000, -68), (145_800_000, 6_000, -88),
    (146_050_000, 6_000, -95), (151_625_000, 6_000, -90), (156_800_000, 6_000, -76),
    (160_650_000, 6_000, -97), (433_500_000, 6_000, -80), (439_500_000, 6_000, -88),
]

# For the spectrum's waterfall: the same band with traffic that comes and goes.
TRAFFIC = [
    (144_800_000, 6_000, -86, 7, 1.2, 0), (145_212_500, 5_000, -99, 19, 9, 4),
    (145_350_000, 6_000, -92, 17, 7, 6), (145_500_000, 6_000, -78, 11, 6, 0),
    (145_600_000, 6_000, -68, 23, 14, 2), (145_800_000, 6_000, -88, 13, 4, 8),
    (146_050_000, 6_000, -95, 29, 10, 15), (145_975_000, 6_000, -97, 31, 6, 20),
]


def decrypt_bf(path):
    """The firmware image inside a .BF file (wrap_bf.py's cipher)."""
    src = open(os.path.join(HERE, "wrap_bf.py")).read()
    env = {}
    exec(src[:src.index("image_path, out_path")], env)
    raw = open(path, "rb").read()
    n = int.from_bytes(raw[1:5], "big")
    return env["crypt"](raw[16:16 + n])


def channel_records():
    rows = io.StringIO()
    w = csv.writer(rows)
    w.writerow(["Location", "Name", "Frequency", "Duplex", "Offset", "Tone", "rToneFreq",
                "cToneFreq", "DtcsCode", "DtcsPolarity", "Mode", "TStep", "Skip", "Power", "Comment"])
    for i, (name, mhz, dup, off, tone, mode) in enumerate(CHANNELS, 1):
        w.writerow([i, name, f"{mhz:.6f}", dup, f"{off:.6f}", "Tone" if tone else "",
                    tone or "88.5", "88.5", "023", "NN", mode, "12.50", "", "High", ""])
    with tempfile.TemporaryDirectory() as t:
        src, out = os.path.join(t, "demo.csv"), os.path.join(t, "demo.bin")
        open(src, "w").write(rows.getvalue())
        subprocess.run([sys.executable, os.path.join(HERE, "csv2channels.py"), src, out],
                       check=True, capture_output=True)
        return open(out, "rb").read()


def sat_table(sats_txt):
    push = os.path.join(HERE, "..", "firmware", "tools", "push_sat.py")
    with tempfile.TemporaryDirectory() as t:
        out = os.path.join(t, "sats.bin")
        subprocess.run([sys.executable, push, sats_txt, "NONE", "--build-only", out],
                       check=True, capture_output=True)
        return open(out, "rb").read()


def sat_date(sats_txt):
    """Two days after the newest TLE epoch, as DDMMYY."""
    newest = None
    for line in open(sats_txt):
        parts = line.strip().split("|")
        if len(parts) >= 7:
            ep = parts[5][18:32]
            d = datetime.date(2000 + int(ep[:2]), 1, 1) + datetime.timedelta(days=float(ep[2:]) - 1)
            newest = max(newest, d) if newest else d
    return (newest + datetime.timedelta(days=2)).strftime("%d%m%y")


class Scenes:
    def __init__(self, image, apps_dir, sats_txt):
        self.image = image
        self.sats_txt = sats_txt
        self.sats = None
        r = emu.Radio(image)
        r.write_nor(0x0000, channel_records())
        for name in sorted(os.listdir(apps_dir)):
            if name.endswith(".app"):
                r.install_app(int(name.split("-")[0]), os.path.join(apps_dir, name))
        self.sats = sat_table(sats_txt) if sats_txt else None
        r.run_ms(2500)
        # Demo position, typed in as a user would: Settings, System, Lat / Lon.
        self.open_app(r, "settings")
        r.press("7", after_ms=500)
        for item, digits in (("2", "5147790"), ("3", "0000000")):
            r.press(item, after_ms=300)
            r.press("MENU", after_ms=300)
            r.press("MENU", after_ms=400)
            r.keys(digits, after_ms=150)
            r.press("MENU", after_ms=500)
        r.hold("EXIT", after_ms=1500)
        self.nor = bytes(r.nor.mem)

    def boot(self):
        r = emu.Radio(self.image, nor=self.nor)
        if self.sats:
            r.write_nor(0x194000, self.sats)
        r.run_ms(2500)
        return r

    @staticmethod
    def open_app(r, name):
        r.press("MENU", after_ms=400)
        for _ in range(SLOTS[name]):
            r.press("DOWN", after_ms=150)
        r.press("MENU", after_ms=1500)

    # --- main screen -------------------------------------------------------

    def main_single(self, r):
        r.rf.signals = SIGNALS
        r.run_ms(1500)

    def main_dual(self, r):
        r.press("UP", after_ms=500)          # channel 2, the repeater
        r.hold("7", after_ms=1500)           # dual watch on
        r.run_ms(3000)                       # let the toast go
        r.rf.signals = SIGNALS
        r.run_ms(1500)

    def squelch(self, r):
        r.rf.signals = SIGNALS
        r.run_ms(800)
        r.hold("0", after_ms=1500)

    def theme(self, r):
        for _ in range(4):                   # # 4 four times: amber
            r.press("#", after_ms=200)
            r.press("4", after_ms=300)
        r.run_ms(3000)
        r.rf.signals = SIGNALS
        r.run_ms(1500)

    def app_list(self, r):
        r.press("MENU", after_ms=800)

    # --- apps --------------------------------------------------------------

    def settings(self, r):
        self.open_app(r, "settings")
        r.press("2", after_ms=300)
        r.press("MENU", after_ms=300)
        r.press("MENU", after_ms=800)

    def channels(self, r):
        self.open_app(r, "channels")
        r.press("DOWN", after_ms=600)

    def locator(self, r):
        self.open_app(r, "locator")
        r.press("MENU", after_ms=800)        # edit TO
        r.press("#", after_ms=400)           # as latitude / longitude
        r.keys("417148" "0727272", after_ms=120)
        r.press("DOWN", after_ms=400)        # west
        r.press("MENU", after_ms=1500)

    def spectrum(self, r):
        r.rf.signals = TRAFFIC
        self.open_app(r, "spectrum")
        r.run_ms(70000)                      # fills the waterfall

    def bandsweep(self, r):
        r.rf.signals = SIGNALS
        self.open_app(r, "bandsweep")
        r.run_ms(25000)

    def rangecheck(self, r):
        self.open_app(r, "rangecheck")
        r.run_ms(1000)

    def satellite(self, r):
        self.open_app(r, "satellite")
        r.keys(sat_date(self.sats_txt), after_ms=150)
        r.press("MENU", after_ms=400)
        r.keys("142600", after_ms=150)       # during a pass
        r.press("MENU", after_ms=12000)

    def satellite_track(self, r):
        self.satellite(r)
        r.press("MENU", after_ms=6000)

    def scanner(self, r):
        r.rf.signals = SIGNALS
        self.open_app(r, "scanner")
        r.press("MENU", after_ms=200)
        held = 0
        for _ in range(150):                 # until it stops on a signal
            r.run_ms(200)
            f = r.rf.freq_hz()
            held = held + 1 if any(abs(f - hz) <= w for hz, w, _ in SIGNALS) else 0
            if held >= 6:
                break

    def fm(self, r):
        self.open_app(r, "fm")
        r.keys("1011", after_ms=200)
        r.run_ms(2500)

    # --- for docs/MANUAL.md ------------------------------------------------

    def tiles(self, r):
        r.hold("MENU", after_ms=600)         # quick settings tiles

    def band_menu(self, r):
        r.press("BAND", after_ms=600)

    def range_input(self, r):
        r.press("BAND", after_ms=500)
        r.press("2", after_ms=500)           # Custom
        r.keys("144000", after_ms=120)
        r.press("MENU", after_ms=300)
        r.keys("146", after_ms=120)
        r.run_ms(300)

    def scan(self, r):
        r.rf.signals = SIGNALS
        r.hold("#", after_ms=200)
        r.run_ms(1500)

    def shortcuts(self, r):
        r.press("#", after_ms=300)

    def freq_entry(self, r):
        r.press("VM", after_ms=500)
        r.keys("1452", after_ms=150)
        r.run_ms(200)

    def vfo(self, r):
        r.rf.signals = SIGNALS
        r.press("VM", after_ms=500)
        r.keys("145600", after_ms=150)
        r.run_ms(1500)

    def history(self, r):
        r.rf.signals = SIGNALS
        r.press("VM", after_ms=500)
        for f in ("433500", "156800", "145500", "145600"):
            r.keys(f, after_ms=150)
            r.run_ms(1500)
        r.press("#", after_ms=200)
        r.press("6", after_ms=600)

    def dtmf(self, r):
        r.press("*", after_ms=300)
        r.keys("5551234", after_ms=150)

    def toast(self, r):
        r.hold("1", after_ms=300)            # step

    def tone_search(self, r):
        # The emulated RF chip has no sub-tone decoder: report 88.5 Hz
        # (REG_68 1803, no DCS in REG_69) while a signal is on the air.
        read = r.rf.read
        r.rf.read = lambda a: (0x8000 if a == 0x69 else
                               (1803 if r.rf.signals else 0x8000) if a == 0x68 else read(a))
        r.rf.signals = [(145_500_000, 8000, -70)]
        r.press("#", after_ms=150)
        r.press("8", after_ms=1200)

    def settings_groups(self, r):
        self.open_app(r, "settings")

    def _group(self, r, n):
        self.open_app(r, "settings")
        r.press(str(n), after_ms=700)

    def settings_channel(self, r): self._group(r, 1)
    def settings_audio(self, r): self._group(r, 3)
    def settings_display(self, r): self._group(r, 4)
    def settings_keys(self, r): self._group(r, 5)
    def settings_ani(self, r): self._group(r, 6)
    def settings_system(self, r): self._group(r, 7)

    def channel_edit(self, r):
        self.open_app(r, "channels")
        r.press("DOWN", after_ms=300)
        r.press("MENU", after_ms=700)

    def locator_edit(self, r):
        self.locator(r)
        r.press("MENU", after_ms=800)

    def spectrum_setup(self, r):
        self.open_app(r, "spectrum")
        r.run_ms(1500)
        r.press("MENU", after_ms=1500)

    def spectrum_peaks(self, r):
        r.rf.signals = SIGNALS
        self.open_app(r, "spectrum")
        r.run_ms(6000)
        r.press("7", after_ms=1500)

    def bandsweep_setup(self, r):
        self.open_app(r, "bandsweep")
        r.run_ms(2000)
        r.press("5", after_ms=1500)

    def bandsweep_hits(self, r):
        self.bandsweep(r)
        r.press("7", after_ms=1500)

    def _rc_page(self, r, n):
        self.open_app(r, "rangecheck")
        for _ in range(n):
            r.press("DOWN", after_ms=400)
        r.run_ms(500)

    def rangecheck_graph(self, r): self._rc_page(r, 1)
    def rangecheck_stats(self, r): self._rc_page(r, 2)
    def rangecheck_setup(self, r): self._rc_page(r, 3)

    def satellite_utc(self, r):
        self.open_app(r, "satellite")
        r.keys(sat_date(self.sats_txt), after_ms=150)
        r.keys("1426", after_ms=150)

    def scanner_setup(self, r):
        self.open_app(r, "scanner")
        r.press("0", after_ms=1500)

    def scanner_hits(self, r):
        r.rf.signals = TRAFFIC
        self.open_app(r, "scanner")
        r.press("MENU", after_ms=200)
        r.run_ms(45000)
        r.press("7", after_ms=1500)

    # --- apps 10-16 ---------------------------------------------------------

    def freq_copy(self, r):
        # Another radio close by on 446.00625 MHz with an 88.5 Hz tone.
        r.rf.signals = [(446_006_250, 6_000, -40)]
        rf_models.counter(r.rf, 446_006_250)
        self.open_app(r, "freqcopy")
        r.run_ms(5000)

    def fox_hunt(self, r):
        r.rf.signals = [(446_006_250, 6_000, -74)]
        self.open_app(r, "foxhunt")
        r.press("5", after_ms=300)
        r.keys("44600625", after_ms=120)
        r.run_ms(3000)

    def repeater_finder(self, r):
        # The demo repeater (channel 2): output 145.600, input 145.000 with
        # 88.5 Hz, both busy while someone talks through it.
        r.press("VM", after_ms=600)
        r.keys("145600", after_ms=120)
        r.run_ms(1000)
        r.rf.signals = [(145_600_000, 6_000, -70), (145_000_000, 6_000, -96)]
        read = r.rf.read
        r.rf.read = lambda a: (0x8000 if a == 0x69 else
                               (1803 if abs(r.rf.freq_hz() - 145_000_000) < 5000 else 0x8000)
                               if a == 0x68 else read(a))
        self.open_app(r, "rptfind")
        r.run_ms(6000)

    def band_scan(self, r):
        r.rf.signals = [(446_031_250, 2_500, -82), (446_106_250, 2_500, -95)]
        self.open_app(r, "bandscan")
        r.press("MENU", after_ms=6000)        # PMR446

    def activity_log(self, r):
        r.rf.signals = TRAFFIC
        self.open_app(r, "actlog")
        r.press("#", after_ms=60000)          # log the memory channels a minute
        r.press("*", after_ms=1500)           # the log

    def messages(self, r):
        nor = bytearray(r.nor.mem)
        rf_models.patch_settings(nor, lambda p: p.__setitem__(slice(40, 48), b"N0CALL\0\0"))
        r = emu.Radio(self.image, nor=bytes(nor))
        r.run_ms(2500)
        m = rf_models.Regs(r.rf)
        self.open_app(r, "messages")
        r.run_ms(1000)
        for frm, text in ((b"TEST", b"Net tonight 20:00 on 433.500"),
                          (b"DEMO", b"Copy, see you there. 73")):
            r.rf.signals = [(r.rf.freq_hz(), 6_000, -84)]
            m.inject(rf_models.frame(rf_models.packet(1, len(text), frm, b"ALL", text)))
            r.run_ms(700)
            r.rf.signals = []
            r.run_ms(4000)
        return r

    def signal_chart(self, r):
        # A station on the main screen's frequency, 2 s on air in every 7.
        r.rf.signals = [(145_500_000, 6_000, -72, 7, 2, 0)]
        self.open_app(r, "sigchart")
        r.press("DOWN", after_ms=300)         # 0.5 s per column
        r.run_ms(45000)

    # --- apps 17-24 ---------------------------------------------------------

    def pmr446(self, r):
        # Channel 8 with an 88.5 Hz tone.
        read = r.rf.read
        r.rf.read = lambda a: (0x8000 if a == 0x69 else
                               (1803 if r.rf.signals else 0x8000) if a == 0x68 else read(a))
        self.open_app(r, "pmr446")
        for ch, dbm in ((3, -96), (12, -104), (8, -80)):
            r.press("*", after_ms=100)        # scan, then stop there
            r.rf.signals = [(446_006_250 + 12_500 * (ch - 1), 3_000, dbm)]
            r.run_ms(3500)
            r.press("*", after_ms=200)
        r.run_ms(2000)

    def cw_trainer(self, r):
        self.open_app(r, "cwtrain")
        r.press("MENU", after_ms=9000)        # a group
        r.press("*", after_ms=500)            # what it was

    def tone_call(self, r):
        self.open_app(r, "tonecall")
        r.press("MENU", after_ms=400)         # fill in call 1
        r.keys("12345", after_ms=150)
        r.press("MENU", after_ms=400)
        r.press("DOWN", after_ms=200)
        r.press("MENU", after_ms=400)         # call 2, CCIR-1
        r.press("*", after_ms=150)
        r.press("*", after_ms=150)
        r.keys("10020", after_ms=150)
        r.press("MENU", after_ms=3500)

    def calculator(self, r):
        self.open_app(r, "calc")
        for key in ("1", "2", "*", "5", "UP", "7", "*", "5", "AB", "2", "MENU",
                    "2", "0", "0", "UP", "1", "0", "BAND", "MENU",
                    "3", "0", "0", "VM", "1", "4", "5", "*", "5"):
            r.press(key, after_ms=150)

    def radio_calc(self, r):
        self.open_app(r, "radiocalc")

    def timer(self, r):
        self.open_app(r, "timer")
        r.press("MENU", after_ms=62000)
        r.press("#", after_ms=9000)
        r.press("#", after_ms=4000)

    def radio_guide(self, r):
        self.open_app(r, "guide")

    def snake(self, r):
        self.open_app(r, "snake")
        r.press("MENU", after_ms=20)

        def cells(colour):                    # 26 x 16 of them, 6 pixels each
            return [c for c in range(416)
                    if r.lcd.fb[(15 + c // 26 * 6) * 160 + 4 + c % 26 * 6] == colour]

        way, eaten, last = 0, 0, None         # 0 right, 1 down, 2 left, 3 up
        for _ in range(1500):
            head, food, body = cells(0xFFFF), cells(0xF8A0), cells(0x05A0)
            if len(head) == len(food) == 1:
                eaten += last not in (None, food[0])
                last = food[0]
                if eaten == 8:
                    break
                (y, x), (v, u) = divmod(head[0], 26), divmod(food[0], 26)
                free = [d for d, a, b in ((0, x + 1, y), (1, x, y + 1), (2, x - 1, y), (3, x, y - 1))
                        if 0 <= a < 26 and 0 <= b < 16 and b * 26 + a not in body and d != (way + 2) % 4]
                want = [d for d, w in ((0, u > x), (2, u < x), (1, v > y), (3, v < y)) if w and d in free]
                turn = (want + [way] * (way in free) + free + [way])[0]
                if turn != way:
                    way = turn
                    r.press("6842"[way], ms=40, after_ms=20)
            r.run_ms(20)
        r.press("MENU", after_ms=200)         # pause: the picture needs a still screen

    def fm_list(self, r):
        self.open_app(r, "fm")
        r.hold("MENU", after_ms=3000)        # auto store
        r.press("*", after_ms=800)

    README = ["main_single", "main_dual", "squelch", "theme", "app_list", "settings", "channels",
              "locator", "spectrum", "bandsweep", "rangecheck", "satellite", "satellite_track",
              "scanner", "fm"]
    MANUAL = ["tiles", "band_menu", "range_input", "scan", "shortcuts", "freq_entry", "vfo",
              "history", "dtmf", "toast", "tone_search", "settings_groups", "settings_channel", "settings_audio",
              "settings_display", "settings_keys", "settings_ani", "settings_system",
              "channel_edit", "locator_edit", "spectrum_setup", "spectrum_peaks",
              "bandsweep_setup", "bandsweep_hits", "rangecheck_graph", "rangecheck_stats",
              "rangecheck_setup", "satellite_utc", "scanner_setup", "scanner_hits", "fm_list"]
    APPS = ["freq_copy", "fox_hunt", "repeater_finder", "band_scan", "activity_log",
            "messages", "signal_chart", "pmr446", "cw_trainer", "tone_call", "calculator",
            "radio_calc", "timer", "radio_guide", "snake"]
    ALL = README + MANUAL + APPS


def main():
    bf, apps_dir, out = sys.argv[1:4]
    sats = sys.argv[4] if len(sys.argv) > 4 else None
    only = sys.argv[5:] if len(sys.argv) > 5 else None
    os.makedirs(out, exist_ok=True)
    with tempfile.TemporaryDirectory() as t:
        image = os.path.join(t, "image.bin")
        open(image, "wb").write(decrypt_bf(bf))
        sc = Scenes(image, apps_dir, sats)
        groups = {"readme": Scenes.README, "manual": Scenes.MANUAL, "apps": Scenes.APPS}
        names = [n for g in only for n in groups.get(g, [g])] if only else Scenes.ALL
        for name in names:
            if name.startswith("satellite") and not sats:
                continue
            r = sc.boot()
            r = getattr(sc, name)(r) or r
            path = os.path.join(out, name.replace("_", "-") + ".png")
            r.save_png(path)
            print("wrote", path)


if __name__ == "__main__":
    main()
