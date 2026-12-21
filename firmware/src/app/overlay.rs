use core::mem::MaybeUninit;

use bf5rh_abi::{
    Api, AppEntryFn, AppEvent, AppResult, ListRow, PackageHeader, ARENA_MAX,
    ARENA_SIZE, BUILD_HASH, HANDOFF_SIZE, MAGIC,
};
use cortex_m::peripheral::{SCB, SYST};
use crate::ui::font::{FONT_5X8, FONT_6X10, FONT_9X18, FONT_FREQ};
use embedded_graphics::pixelcolor::{raw::RawU16, Rgb565};
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::Rectangle;

use super::convert::{
    modulation_from_raw, power_from_raw, power_to_raw, subaudio_from_code,
    subaudio_from_index, subaudio_index, subaudio_to_code,
};
use super::{App, ChVfoMode, Mode};
use crate::device::keypad::KeyEvent;
use crate::device::radio::SubAudio;
use crate::drivers::st7735::{St7735, HEIGHT, WIDTH};
use crate::flash_map::addr;
use crate::ui::{draw_list as draw_list_widget, Cache, ListSource};

pub(crate) const SLOT_COUNT: u8 = addr::OVERLAY_SLOT_COUNT;

/// 8-byte alignment
/// a segment's `.bss` starts wherever the arena does, and an app doing `f64`
/// maths puts doubles there. A bare `[u8; N]` has alignment 1, so without this
/// the arena would drift a byte at a time as the firmware's own `.bss` changes.
#[repr(C, align(8))]
struct Arena([u8; ARENA_SIZE]);

#[link_section = ".uninit.OVERLAY_ARENA"]
static mut ARENA: MaybeUninit<Arena> = MaybeUninit::uninit();

unsafe extern "C" {
    /// start of the stack region; the arena must end exactly here
    static __sheap: u32;
}

/// Stack that must still be free below SP once an oversized segment has taken
/// its extension. The loader's own callees (the NOR read) live in it, and so
/// does the whole compute call the segment makes from `Enter`.
const OVERSIZE_HEADROOM: usize = 1024;

const CANARY: u32 = 0x5A43_414E;
const CANARY_WORDS: usize = 4;

/// Bytes an oversized segment took above [`ARENA_SIZE`]; 0 when the resident
/// segment fits the plain arena.
static mut ARENA_EXT: usize = 0;

/// `Fault` codes the loader raises for itself; kept far from the line numbers
/// an app passes to `app_fault`.
const FAULT_OVERSIZE_RESIDENT: u32 = 0xE000_0001;
const FAULT_OVERSIZE_CONTINUE: u32 = 0xE000_0002;
const FAULT_STACK_CANARY: u32 = 0xE000_0003;

static mut NEEDS_FULL_CLEAR: bool = false;

/// context available in [`call`]
struct Ctx {
    app: *mut App<'static>,
    syst: *mut SYST,

    /// null ptr in non Draw event
    lcd: *mut St7735<'static>,
}

static mut CTX: Option<Ctx> = None;
static mut LOADED_ENTRY: Option<AppEntryFn> = None;

fn ctx() -> &'static mut Ctx {
    unsafe {
        (*core::ptr::addr_of_mut!(CTX))
            .as_mut()
            .expect("overlay api called with no active dispatch")
    }
}

fn app_ref() -> &'static mut App<'static> {
    unsafe { &mut *ctx().app }
}

fn syst_ref() -> &'static mut SYST {
    unsafe { &mut *ctx().syst }
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &byte in data {
        crc ^= byte as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

enum LoadError {
    BadMagic,
    BadHash,
    BadSegment,
    TooBig,
    BadCrc,

    /// oversized segment refused: SP was already too low, or the arena does
    /// not actually butt up against the stack
    NoStack,
}

fn load_err_code(e: &LoadError) -> u8 {
    match e {
        LoadError::BadMagic => 1,
        LoadError::BadHash => 2,
        LoadError::BadSegment => 3,
        LoadError::TooBig => 4,
        LoadError::BadCrc => 5,
        LoadError::NoStack => 6,
    }
}

/// Last segment-load failure, shown by the launcher so a silent refusal is not
/// mistaken for a hang. 0 = none.
static mut LAST_LOAD_ERR: u8 = 0;

pub(crate) fn take_load_err() -> u8 {
    let v = unsafe { LAST_LOAD_ERR };
    unsafe { LAST_LOAD_ERR = 0 };
    v
}

fn arena_ptr() -> *mut u8 {
    unsafe { (*core::ptr::addr_of_mut!(ARENA)).as_mut_ptr() as *mut u8 }
}

/// Compile-time proof that the arena can hold a `f64` at offset 0.
const _: () = assert!(core::mem::align_of::<Arena>() >= 8);

fn sp_now() -> usize {
    let sp: usize;
    unsafe {
        core::arch::asm!(
            "mov {}, sp",
            out(reg) sp,
            options(nomem, nostack, preserves_flags)
        );
    }
    sp
}

/// First word above an oversized segment's top, rounded up to 4.
fn canary_at(ext: usize) -> *mut u32 {
    let top = arena_ptr() as usize + ARENA_SIZE + ext;
    ((top + 3) & !3) as *mut u32
}

fn write_canary(ext: usize) {
    let p = canary_at(ext);
    for i in 0..CANARY_WORDS {
        unsafe { p.add(i).write_volatile(CANARY) };
    }
}

fn canary_intact(ext: usize) -> bool {
    let p = canary_at(ext);
    (0..CANARY_WORDS).all(|i| unsafe { p.add(i).read_volatile() } == CANARY)
}

fn peek_header(app: &mut App, slot: u8) -> PackageHeader {
    let mut hdr_buf = [0u8; PackageHeader::SIZE];
    app.storage_mut()
        .norflash
        .read_bytes(addr::overlay_slot_addr(slot), &mut hdr_buf);
    PackageHeader::from_bytes(&hdr_buf)
}

/// The header of the app in `slot`, if there is one this firmware can run.
#[inline(never)]
fn app_header(app: &mut App, slot: u8) -> Option<PackageHeader> {
    let hdr = peek_header(app, slot);
    (hdr.magic == MAGIC && hdr.build_hash == BUILD_HASH && hdr.segment(0).is_some()).then_some(hdr)
}

pub(crate) fn slot_valid(app: &mut App, slot: u8) -> bool {
    app_header(app, slot).is_some()
}

/// The apps the `#` 7 and Text shortcuts open, in whatever slot they are:
/// the first 8 bytes of the name in the app's header.
pub(crate) const SPECTRUM: u64 = u64::from_le_bytes(*b"Spectrum");
pub(crate) const SCANNER: u64 = u64::from_le_bytes(*b"Scanner\0");

#[inline(never)]
pub(crate) fn is_app(app: &mut App, slot: u8, name: u64) -> bool {
    app_header(app, slot).is_some_and(|h| {
        let n = &h.name;
        u64::from_le_bytes([n[0], n[1], n[2], n[3], n[4], n[5], n[6], n[7]]) == name
    })
}

/// Opens the app called `name`; nothing if it isn't installed.
#[inline(never)]
pub(crate) fn open_app(app: &mut App, syst: &mut SYST, name: u64) {
    if let Some(slot) = (0..SLOT_COUNT).find(|&slot| is_app(app, slot, name)) {
        enter(app, syst, slot);
    }
}

pub(crate) fn slot_name(app: &mut App, slot: u8, w: &mut dyn crate::ui::Out) {
    let Some(hdr) = app_header(app, slot) else {
        let _ = w.write_str("Empty");
        return;
    };
    let end = hdr.name.iter().position(|&b| b == 0).unwrap_or(hdr.name.len());
    let _ = w.write_str(crate::ui::ascii_str(&hdr.name[..end]));
}

/// Load segment `seg` of the package in `slot` into the arena. Every segment
/// links against the same arena address, so this overwrites whatever segment
/// was resident.
fn load_segment(
    app: &mut App,
    slot: u8,
    seg: u8,
) -> Result<AppEntryFn, LoadError> {
    let base = addr::overlay_slot_addr(slot);
    let hdr = peek_header(app, slot);

    if hdr.magic != MAGIC {
        return Err(LoadError::BadMagic);
    }
    if hdr.build_hash != BUILD_HASH {
        return Err(LoadError::BadHash);
    }
    let seg = *hdr.segment(seg).ok_or(LoadError::BadSegment)?;

    let image_len = seg.image_len as usize;
    let bss_len = seg.bss_len as usize;
    let total = image_len.saturating_add(bss_len);
    if total > ARENA_MAX
        || seg.offset + seg.image_len > addr::OVERLAY_SLOT_SIZE
    {
        return Err(LoadError::TooBig);
    }

    let arena_ptr = arena_ptr();
    let ext = total.saturating_sub(ARENA_SIZE);

    // The extension is the bottom of the stack, so admit it only after proving
    // the stack is not there yet, and leave a canary to catch it if
    // it comes down anyway. Refusing is the whole point: an oversized segment
    // that is loaded without the room does not fail visibly, it randomly
    // corrupts whatever frame it lands on.
    unsafe { ARENA_EXT = 0 };
    if ext > 0 {
        if arena_ptr as usize + ARENA_SIZE != &raw const __sheap as usize {
            return Err(LoadError::NoStack);
        }
        let guard = canary_at(ext) as usize + CANARY_WORDS * 4;
        if sp_now() < guard + OVERSIZE_HEADROOM {
            return Err(LoadError::NoStack);
        }
        write_canary(ext);
    }

    let image =
        unsafe { core::slice::from_raw_parts_mut(arena_ptr, image_len) };
    app.storage_mut()
        .norflash
        .read_bytes(base + seg.offset, image);

    if crc32(image) != seg.crc32 {
        return Err(LoadError::BadCrc);
    }

    if bss_len > 0 {
        unsafe { core::ptr::write_bytes(arena_ptr.add(image_len), 0, bss_len) };
    }

    // The NOR read and the bss clear both ran with the stack right above the
    // extension, so check before trusting it.
    if ext > 0 {
        if !canary_intact(ext) {
            return Err(LoadError::NoStack);
        }
        unsafe { ARENA_EXT = ext };
    }

    cortex_m::asm::dsb();
    cortex_m::asm::isb();

    // Thumb function pointer LSB must set 1。
    let entry_addr = (arena_ptr as u32 + seg.entry_off) | 1;
    let entry: AppEntryFn = unsafe {
        core::mem::transmute::<*const (), AppEntryFn>(entry_addr as *const ())
    };
    Ok(entry)
}

fn call(
    app: &mut App,
    syst: &mut SYST,
    lcd: *mut St7735<'static>,
    ev: AppEvent,
) -> AppResult {
    let entry = match unsafe { LOADED_ENTRY } {
        Some(e) => e,
        None => return AppResult::Fault(0),
    };
    // An oversized segment aliases the stack, so the main loop must never run
    // while it is resident. `enter_call` enforces that it chains straight out
    // of `Enter`; this is the backstop if it somehow did not.
    if unsafe { ARENA_EXT } > 0 && !matches!(ev, AppEvent::Enter) {
        return AppResult::Fault(FAULT_OVERSIZE_RESIDENT);
    }
    unsafe {
        CTX = Some(Ctx {
            app: app as *mut App<'_> as *mut App<'static>,
            syst: syst as *mut SYST,
            lcd,
        });
    }
    let result = entry(&API, ev);
    unsafe {
        CTX = None;
    }
    result
}

/// `Enter` for a freshly loaded segment, plus the two checks that make a
/// stack-aliasing extension safe: the canary above the extension has to
/// survive, and an oversized segment has to be gone by the time this returns.
fn enter_call(app: &mut App, syst: &mut SYST) -> AppResult {
    let result = call(app, syst, core::ptr::null_mut(), AppEvent::Enter);
    let ext = unsafe { ARENA_EXT };
    if ext == 0 {
        return result;
    }
    if !canary_intact(ext) {
        return AppResult::Fault(FAULT_STACK_CANARY);
    }
    match result {
        AppResult::Continue => AppResult::Fault(FAULT_OVERSIZE_CONTINUE),
        other => other,
    }
}

/// A segment switch re-enters the loader from inside a dispatch, so bound the
/// hops: a segment that chains straight out of its own `Enter` would otherwise
/// spin forever.
const MAX_CHAIN_HOPS: u8 = 4;

/// An app that owned the radio (a satellite tracker parks it on a Doppler-
/// corrected satellite frequency) must not leave it there, and must not leave
/// it keyed, so put the master VFO back on air unconditionally.
fn leave_app(app: &mut App, syst: &mut SYST) {
    unsafe {
        LOADED_ENTRY = None;
        HANDOFF_LEN = 0;
        ARENA_EXT = 0;
    }
    app.mode = Mode::AppMenu;
    unsafe {
        APP_TX_ENABLED = false;
        APP_HOLDS_RX = false;
        APP_BACKLIGHT_HOLD = false;
    }
    if app.is_transmitting() {
        app.set_ptt(syst, false);
    }
    // An app that returns Exit gets no Leave event, so undo what apps set
    // here: a fixed AGC (SPECTRUM, SEARCH) would otherwise stay until power
    // off.
    app.radio_mut().set_agc_fix(syst, None);
    app.sync_watching_to_master(syst);
    app.reset_key_idle();
    // An app that just tuned the VFO (save_master_vfo) lands on the main
    // screen, not the app list.
    if unsafe { core::ptr::replace(core::ptr::addr_of_mut!(EXIT_HOME), false) } {
        app.mode = Mode::Standby;
    }
}

static mut EXIT_HOME: bool = false;

fn handle_result(app: &mut App, syst: &mut SYST, result: AppResult) {
    let mut result = result;
    let mut hops = 0u8;
    loop {
        let seg = match result {
            AppResult::Continue => return,
            AppResult::Exit | AppResult::Fault(_) => {
                leave_app(app, syst);
                return;
            }
            AppResult::Chain(seg) => seg,
        };

        hops += 1;
        let slot = match app.mode {
            Mode::External(slot) if hops <= MAX_CHAIN_HOPS => slot,
            _ => {
                leave_app(app, syst);
                return;
            }
        };

        if app_holds_rx() {
            app.radio_mut().stop_for_app(syst);
        }

        match load_segment(app, slot, seg) {
            Ok(entry) => unsafe {
                LOADED_ENTRY = Some(entry);
                NEEDS_FULL_CLEAR = true;
                LIST_CACHE = None;
                // Per segment, not per app: the tracking segment may key the
                // transmitter, the editor it chains back to may not.
                APP_TX_ENABLED = false;
                APP_HOLDS_RX = false;
                APP_BACKLIGHT_HOLD = false;
            },
            Err(e) => {
                unsafe { LAST_LOAD_ERR = load_err_code(&e) };
                leave_app(app, syst);
                return;
            }
        }
        // deliberately keeps HANDOFF: that is how segments talk to each other
        result = enter_call(app, syst);
    }
}

pub(crate) fn enter(app: &mut App, syst: &mut SYST, slot: u8) {
    match load_segment(app, slot, 0) {
        Ok(entry) => {
            unsafe {
                LOADED_ENTRY = Some(entry);
                NEEDS_FULL_CLEAR = true;
                EXIT_HOME = false;

                LIST_CACHE = None;
                HANDOFF_LEN = 0;
                APP_TX_ENABLED = false;
                APP_HOLDS_RX = false;
                APP_BACKLIGHT_HOLD = false;
            }
            app.mode = Mode::External(slot);

            // stop standby
            app.radio_mut().stop_for_app(syst);
            let result = enter_call(app, syst);
            handle_result(app, syst, result);
        }
        Err(e) => {
            unsafe { LAST_LOAD_ERR = load_err_code(&e) };
        }
    }
}

/// Straight back to the main radio screen, skipping the app menu.
pub(crate) fn close_to_radio(app: &mut App, syst: &mut SYST) {
    let _ = call(app, syst, core::ptr::null_mut(), AppEvent::Leave);
    leave_app(app, syst);
    app.mode = Mode::Standby;
}

pub(crate) fn dispatch_key(app: &mut App, syst: &mut SYST, ev: KeyEvent) {
    let event = AppEvent::Key {
        id: ev.key as u8,
        kind: ev.kind as u8,
    };
    let result = call(app, syst, core::ptr::null_mut(), event);
    handle_result(app, syst, result);
}

pub(crate) fn tick(app: &mut App, syst: &mut SYST, dt_100us: u32) {
    let result = call(
        app,
        syst,
        core::ptr::null_mut(),
        AppEvent::Tick { dt_100us },
    );
    handle_result(app, syst, result);
}

pub(crate) fn draw(lcd: &mut St7735<'_>, app: &mut App, syst: &mut SYST) {
    let needs_clear =
        unsafe { core::ptr::read(core::ptr::addr_of!(NEEDS_FULL_CLEAR)) };
    if needs_clear {
        unsafe { NEEDS_FULL_CLEAR = false };
        lcd.fill_solid(&Rectangle::new(Point::zero(), Size::new(WIDTH as u32, HEIGHT as u32)), Rgb565::BLACK)
            .ok();
    }

    let lcd_ptr = lcd as *mut St7735<'_> as *mut St7735<'static>;
    let result = call(app, syst, lcd_ptr, AppEvent::Draw);
    handle_result(app, syst, result);
}

// --------
// API
// --------

#[inline(never)]
extern "C" fn api_uptime_100us() -> u32 {
    crate::hal::uptime::now32()
}

#[inline(never)]
extern "C" fn api_delay_ms(ms: u32) {
    crate::hal::delay::ms(syst_ref(), ms);
}

#[inline(never)]
extern "C" fn api_fill_rect(x: i16, y: i16, w: u16, h: u16, rgb565: u16) {
    let lcd_ptr = ctx().lcd;
    if lcd_ptr.is_null() {
        return;
    }
    let lcd = unsafe { &mut *lcd_ptr };
    let color = Rgb565::from(RawU16::new(rgb565));
    lcd.fill_solid(
        &Rectangle::new(Point::new(x as i32, y as i32), Size::new(w as u32, h as u32)),
        color,
    )
    .ok();
}

#[inline(never)]
extern "C" fn api_blit(x: i16, y: i16, w: u16, h: u16, px: *const u16) {
    let lcd_ptr = ctx().lcd;
    if lcd_ptr.is_null() || px.is_null() {
        return;
    }
    let lcd = unsafe { &mut *lcd_ptr };
    let n = w as usize * h as usize;
    let pixels = unsafe { core::slice::from_raw_parts(px, n) };
    let area = Rectangle::new(
        Point::new(x as i32, y as i32),
        Size::new(w as u32, h as u32),
    );
    lcd.fill_contiguous(
        &area,
        pixels.iter().map(|&raw| Rgb565::from(RawU16::new(raw))),
    )
    .ok();
}

#[inline(never)]
/// Stubbed to make flash room: only `hello` and the satellite tracker, not
/// installed, draw lines.
extern "C" fn api_draw_line(_x0: i16, _y0: i16, _x1: i16, _y1: i16, _rgb565: u16) {}

#[inline(never)]
/// Stubbed to make flash room: only `hello` and the satellite tracker, not
/// installed, draw circles.
extern "C" fn api_draw_circle(
    _x: i16,
    _y: i16,
    _r: u16,
    _rgb565: u16,
    _filled: bool,
) {
}

fn draw_text_with_font(
    lcd: &mut St7735<'_>,
    s: &str,
    x: i16,
    y: i16,
    font: &crate::ui::font::MonoFont,
    fg: Rgb565,
    bg: Rgb565,
) -> u16 {
    crate::ui::font::draw(lcd, s.as_bytes(), font, x as i32, y as i32, fg, Some(bg)) as u16
}

#[inline(never)]
extern "C" fn api_draw_text(
    x: i16,
    y: i16,
    text: *const u8,
    len: u16,
    fg: u16,
    bg: u16,
    font: u8,
) -> u16 {
    let lcd_ptr = ctx().lcd;
    if lcd_ptr.is_null() || text.is_null() {
        return x as u16;
    }
    let lcd = unsafe { &mut *lcd_ptr };
    let bytes = unsafe { core::slice::from_raw_parts(text, len as usize) };
    let s = crate::ui::ascii_str(bytes);
    let fg = Rgb565::from(RawU16::new(fg));
    let bg = Rgb565::from(RawU16::new(bg));
    match font {
        // 3: the tall frequency digits ('-' .. '9' only).
        3 => draw_text_with_font(lcd, s, x, y, &FONT_FREQ, fg, bg),
        2 => draw_text_with_font(lcd, s, x, y, &FONT_9X18, fg, bg),
        1 => draw_text_with_font(lcd, s, x, y, &FONT_6X10, fg, bg),
        _ => draw_text_with_font(lcd, s, x, y, &FONT_5X8, fg, bg),
    }
}

#[inline(never)]
extern "C" fn api_set_rx_freq(hz: u32) {
    app_ref().radio_mut().set_frequency(hz);
}

#[inline(never)]
extern "C" fn api_set_tx_freq(hz: u32) {
    app_ref().radio_mut().set_tx_frequency(hz);
}

#[inline(never)]
extern "C" fn api_set_ptt(on: bool) {
    let (app, syst) = (app_ref(), syst_ref());
    app.set_ptt(syst, on);
}

#[inline(never)]
extern "C" fn api_read_rssi() -> u16 {
    let (app, syst) = (app_ref(), syst_ref());
    app.radio_mut().rssi(syst)
}

#[inline(never)]
extern "C" fn api_set_modulation(mode: u8) {
    app_ref()
        .radio_mut()
        .set_modulation(modulation_from_raw(mode));
}

#[inline(never)]
extern "C" fn api_set_power(level: u8) {
    app_ref().radio_mut().set_power(power_from_raw(level));
}

#[inline(never)]
extern "C" fn api_set_subaudio_tx(code: u16) {
    app_ref()
        .radio_mut()
        .set_subaudio_tx(subaudio_from_code(code));
}

#[inline(never)]
extern "C" fn api_set_subaudio_rx(code: u16) {
    app_ref()
        .radio_mut()
        .set_subaudio_rx(subaudio_from_code(code));
}

#[inline(never)]
// Stubbed for flash room: no installed app uses it (SEARCH, QT SCAN and
// APRS were removed). The table entry stays, so the ABI is unchanged.
extern "C" fn api_tone_on(_hz_div10: u16) {}

#[inline(never)]
/// Repurposed (no app used it, the ABI is unchanged): two short local
/// beeps, never transmitted. APRS RX calls it for a received message; the
/// caller turns its speaker back on after.
// Stubbed for flash room: no installed app uses it (SEARCH, QT SCAN and
// APRS were removed). The table entry stays, so the ABI is unchanged.
extern "C" fn api_tone_off() {}

#[inline(never)]
extern "C" fn api_set_speaker(on: bool) {
    app_ref().radio_mut().set_speaker(on);
}

#[inline(never)]
/// Stubbed to make flash room: no installed app calls it.
// Stubbed for flash room: no installed app uses it (SEARCH, QT SCAN and
// APRS were removed). The table entry stays, so the ABI is unchanged.
extern "C" fn api_read_mic_level() -> u8 {
    0
}

static mut FM_PARKED: bool = false;

#[inline(never)]
extern "C" fn api_fm_tune_khz(freq_khz: u32) {
    let (app, syst) = (app_ref(), syst_ref());
    if unsafe { !FM_PARKED } {
        app.radio_mut().park_for_fm(syst);
        unsafe { FM_PARKED = true };
    }
    app.fm_radio_mut().tune_khz(syst, freq_khz);
}

#[inline(never)]
extern "C" fn api_fm_seek(up: bool) {
    let (app, syst) = (app_ref(), syst_ref());
    app.fm_radio_mut().seek(syst, up);
}

#[inline(never)]
extern "C" fn api_fm_status() -> u32 {
    let (app, syst) = (app_ref(), syst_ref());
    let (complete, seek_failed, is_station, rssi) =
        app.fm_radio_mut().status(syst);
    (complete as u32)
        | ((seek_failed as u32) << 1)
        | ((is_station as u32) << 2)
        | ((rssi as u32) << 8)
}

#[inline(never)]
extern "C" fn api_fm_tuned_freq_khz() -> u32 {
    let (app, syst) = (app_ref(), syst_ref());
    app.fm_radio_mut().tuned_frequency_khz(syst)
}

#[inline(never)]
extern "C" fn api_fm_power_off() {
    let (app, syst) = (app_ref(), syst_ref());
    app.fm_radio_mut().power_off(syst);
    app.sync_watching_to_master(syst);
    app.reset_key_idle();
    unsafe { FM_PARKED = false };
}

#[inline(never)]
extern "C" fn api_fm_channels_load(buf: *mut u8, len: u16) -> bool {
    const N: usize = crate::flash_map::FM_CHANNEL_COUNT * 2;
    if buf.is_null() || (len as usize) < N {
        return false;
    }
    let storage = app_ref().storage_mut();
    let channels = storage.load_fm_channels().unwrap_or(
        [crate::flash_map::FM_CHANNEL_EMPTY;
            crate::flash_map::FM_CHANNEL_COUNT],
    );
    let slice = unsafe { core::slice::from_raw_parts_mut(buf, N) };
    for (pair, v) in slice.as_chunks_mut::<2>().0.iter_mut().zip(channels.iter()) {
        pair.copy_from_slice(&v.to_le_bytes());
    }
    true
}

#[inline(never)]
extern "C" fn api_fm_channels_save(buf: *const u8, len: u16) -> bool {
    const N: usize = crate::flash_map::FM_CHANNEL_COUNT * 2;
    if buf.is_null() || (len as usize) < N {
        return false;
    }
    let slice = unsafe { core::slice::from_raw_parts(buf, N) };
    let mut channels = [crate::flash_map::FM_CHANNEL_EMPTY;
        crate::flash_map::FM_CHANNEL_COUNT];
    for (slot, pair) in channels.iter_mut().zip(slice.chunks_exact(2)) {
        *slot = u16::from_le_bytes([pair[0], pair[1]]);
    }
    app_ref().storage_mut().save_fm_channels(&channels);
    true
}

#[inline(never)]
extern "C" fn api_nor_read(addr: u32, buf: *mut u8, len: u32) -> bool {
    if buf.is_null() {
        return false;
    }
    let slice = unsafe { core::slice::from_raw_parts_mut(buf, len as usize) };
    app_ref().storage_mut().norflash.read_bytes(addr, slice);
    true
}

#[inline(never)]
extern "C" fn api_nor_write(addr: u32, buf: *const u8, len: u32) -> bool {
    if buf.is_null() || !app_area(addr, len) {
        return false;
    }
    let slice = unsafe { core::slice::from_raw_parts(buf, len as usize) };
    app_ref().storage_mut().norflash.write_bytes(addr, slice);
    true
}

#[inline(never)]
/// Apps may only change NOR from the app slots to the end of the 2 MB
/// chip. Past the end the chip's address wraps to 0, onto the channels and
/// the calibration (0xF000): refused too.
fn app_area(addr: u32, len: u32) -> bool {
    const NOR_END: u32 = 0x20_0000;
    addr >= self::addr::OVERLAY_APP_ADDR && addr < NOR_END && len <= NOR_END - addr
}

extern "C" fn api_nor_erase_sector(addr: u32) -> bool {
    if !app_area(addr, crate::drivers::norflash::SECTOR_SIZE) {
        return false;
    }
    app_ref().storage_mut().norflash.erase_sector(addr);
    true
}

#[inline(never)]
extern "C" fn api_fmt_u32(v: u32, out: *mut u8) -> u16 {
    use crate::ui::Out;
    if out.is_null() {
        return 0;
    }
    let mut buf: crate::ui::TextBuf<10> = crate::ui::TextBuf::new();
    let _ = buf.u(v);
    let s = buf.as_str().as_bytes();
    unsafe { core::ptr::copy_nonoverlapping(s.as_ptr(), out, s.len()) };
    s.len() as u16
}

#[inline(never)]
extern "C" fn api_fmt_freq(hz: u32, out: *mut u8) -> u16 {
    use crate::ui::Out;
    if out.is_null() {
        return 0;
    }
    let mhz = hz / 1_000_000;
    let frac = (hz % 1_000_000) / 10;
    let mut buf: crate::ui::TextBuf<16> = crate::ui::TextBuf::new();
    let _ = (buf.u(mhz), buf.write_str("."), buf.z(frac, 5));
    let s = buf.as_str().as_bytes();
    unsafe { core::ptr::copy_nonoverlapping(s.as_ptr(), out, s.len()) };
    s.len() as u16
}

#[inline(never)]
extern "C" fn api_chan_read(num: u16, out: *mut u8, out_len: u16) -> bool {
    if out.is_null() || (out_len as u32) < addr::CHAN_SIZE {
        return false;
    }
    let storage = app_ref().storage_mut();
    if storage.is_channel_empty(num) {
        return false;
    }
    let bytes = storage.read_channel(num).to_bytes();
    unsafe { core::ptr::copy_nonoverlapping(bytes.as_ptr(), out, bytes.len()) };
    true
}

#[inline(never)]
extern "C" fn api_settings_get(id: u16) -> u32 {
    let app = app_ref();
    let s = &app.settings;
    match id {
        0 => s.sql_level as u32,
        1 => s.tot_level as u32,
        2 => s.vox_switch as u32,
        3 => s.vox_level as u32,
        4 => s.beeps_switch as u32,
        5 => s.obs_lat as u32,
        6 => s.obs_lon as u32,
        7 => app.chip_id() as u32,
        8 => {
            let side = &app.sides[app.master_index()];
            if matches!(side.vfo_chan, ChVfoMode::Channel) {
                side.channel_num as u32 + 1
            } else {
                0
            }
        }
        // The custom range while one is on, else 0: the spectrum sweeps it.
        9 | 10 if super::modes::is_custom(app.chan_mode) => {
            let (lo, hi) = app.range_hz();
            if id == 9 {
                lo
            } else {
                hi
            }
        }
        // The local time offset from UTC, seconds (two's complement).
        11 => app.tz_secs() as u32,
        // The A and B receive frequencies (Hz), e.g. to sweep between them.
        12 | 13 => app.sides[(id - 12) as usize].rx_freq_hz,
        _ => 0,
    }
}

/// Stubbed to make flash room: only the satellite apps, not installed, use the clock.
extern "C" fn api_utc_get() -> u32 {
    app_ref().utc()
}

extern "C" fn api_utc_set(secs: u32) {
    app_ref().set_utc(secs);
}

static mut LIST_CACHE: Option<Cache> = None;

struct BufferListSource<'a> {
    rows: &'a [ListRow],
    window_start: usize,
    total: usize,
}

impl<'a> BufferListSource<'a> {
    fn window_row(&self, index: usize) -> Option<&'a ListRow> {
        if index < self.window_start {
            return None;
        }
        self.rows.get(index - self.window_start)
    }
}

impl<'a> ListSource for BufferListSource<'a> {
    fn row_count(&mut self) -> usize {
        self.total
    }


    fn label(&mut self, index: usize, w: &mut dyn crate::ui::Out) {
        if let Some(row) = self.window_row(index) {
            let end = row
                .label
                .iter()
                .position(|&b| b == 0)
                .unwrap_or(row.label.len());
            let _ = w.write_str(crate::ui::ascii_str(&row.label[..end]));
        }
    }

    fn value(&mut self, index: usize, w: &mut dyn crate::ui::Out) -> bool {
        if let Some(row) = self.window_row(index) {
            if row.has_value {
                let end = row
                    .value
                    .iter()
                    .position(|&b| b == 0)
                    .unwrap_or(row.value.len());
                let _ = w.write_str(crate::ui::ascii_str(&row.value[..end]));
                return true;
            }
        }
        false
    }

    fn cursor(&mut self, index: usize) -> Option<usize> {
        match self.window_row(index) {
            Some(row) if row.cursor >= 0 => Some(row.cursor as usize),
            _ => None,
        }
    }
}

#[inline(never)]
extern "C" fn api_chan_write(num: u16, buf: *const u8, len: u16) -> bool {
    if buf.is_null()
        || num > super::MAX_CHANNEL_NUM
        || (len as u32) < addr::CHAN_SIZE
    {
        return false;
    }
    let bytes =
        unsafe { core::slice::from_raw_parts(buf, addr::CHAN_SIZE as usize) };
    let mut arr = [0u8; addr::CHAN_SIZE as usize];
    arr.copy_from_slice(bytes);
    let channel = crate::flash_map::Channel::from_bytes(&arr);
    let app = app_ref();
    app.storage_mut().write_channel_rmw(num, &channel);
    app.refresh_channel_display(num);
    true
}

#[inline(never)]
extern "C" fn api_get_master_freq() -> u32 {
    app_ref().master_freq_hz()
}

#[inline(never)]
extern "C" fn api_draw_list(
    title: *const u8,
    title_len: u16,
    rows: *const ListRow,
    row_count: u16,
    window_start: u16,
    selected: u16,
    total: u16,
    show_arrows: bool,
) {
    let lcd_ptr = ctx().lcd;
    if lcd_ptr.is_null() {
        return;
    }
    let lcd = unsafe { &mut *lcd_ptr };

    // trunk to first 0
    let title_str = if title.is_null() {
        ""
    } else {
        let bytes =
            unsafe { core::slice::from_raw_parts(title, title_len as usize) };
        let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
        crate::ui::ascii_str(&bytes[..end])
    };
    let rows_slice = if rows.is_null() {
        &[][..]
    } else {
        unsafe { core::slice::from_raw_parts(rows, row_count as usize) }
    };
    let mut source = BufferListSource {
        rows: rows_slice,
        window_start: window_start as usize,
        total: total as usize,
    };
    let cache = unsafe {
        let ptr = core::ptr::addr_of_mut!(LIST_CACHE);
        if (*ptr).is_none() {
            *ptr = Some(Cache::new());
        }
        (*ptr).as_mut().expect("list cache")
    };
    draw_list_widget(
        lcd,
        title_str,
        &mut source,
        selected as usize,
        show_arrows,
        cache,
    );
}

#[inline(never)]
extern "C" fn api_subaudio_index_of_code(code: u16) -> i32 {
    subaudio_index(subaudio_from_code(code))
}

#[inline(never)]
extern "C" fn api_subaudio_code_of_index(v: i32) -> u16 {
    subaudio_to_code(subaudio_from_index(v))
}

#[inline(never)]
extern "C" fn api_subaudio_format(v: i32, out: *mut u8, cap: u16) -> u16 {
    use crate::ui::Out;
    if out.is_null() || cap == 0 {
        return 0;
    }
    let sub = subaudio_from_index(v);
    let mut buf: crate::ui::TextBuf<16> = crate::ui::TextBuf::new();
    match sub {
        crate::device::radio::SubAudio::None => {
            let _ = buf.write_str("OFF");
        }
        crate::device::radio::SubAudio::Ctcss(hz) => {
            let _ = (buf.u(hz as u32 / 10), buf.write_str("."), buf.u(hz as u32 % 10), buf.write_str("Hz"));
        }
        crate::device::radio::SubAudio::Dcs { code, inverted } => {
            let _ = (buf.write_str("D"), buf.num(code as u32, 3, b'0', 8));
            let _ = buf.write_str(if inverted { "I" } else { "N" });
        }
    }
    let s = buf.as_str().as_bytes();
    let n = s.len().min(cap as usize);
    unsafe { core::ptr::copy_nonoverlapping(s.as_ptr(), out, n) };
    n as u16
}

// Firmware-owned, so it outlives the arena across a segment switch.
static mut APP_HANDOFF: [u8; HANDOFF_SIZE] = [0; HANDOFF_SIZE];
static mut HANDOFF_LEN: u16 = 0;

#[inline(never)]
extern "C" fn api_handoff_write(buf: *const u8, len: u16) -> bool {
    if buf.is_null() || len as usize > HANDOFF_SIZE {
        return false;
    }
    unsafe {
        core::ptr::copy_nonoverlapping(
            buf,
            core::ptr::addr_of_mut!(APP_HANDOFF) as *mut u8,
            len as usize,
        );
        HANDOFF_LEN = len;
    }
    true
}

#[inline(never)]
extern "C" fn api_handoff_read(buf: *mut u8, len: u16) -> u16 {
    if buf.is_null() {
        return 0;
    }
    let n = unsafe { HANDOFF_LEN }.min(len) as usize;
    unsafe {
        core::ptr::copy_nonoverlapping(
            core::ptr::addr_of!(APP_HANDOFF) as *const u8,
            buf,
            n,
        );
    }
    n as u16
}

#[inline(never)]
extern "C" fn api_set_bandwidth(wide: bool) {
    app_ref().radio_mut().set_wide_bandwidth(wide);
}

#[inline(never)]
extern "C" fn api_set_sql_level(level: u8) {
    let (app, syst) = (app_ref(), syst_ref());
    app.radio_mut().set_sql_level(syst, level);
}

#[inline(never)]
/// Stubbed to make flash room: no installed app calls it.
extern "C" fn api_set_monitor(_on: bool) {}

#[inline(never)]
extern "C" fn api_enter_rx() {
    let (app, syst) = (app_ref(), syst_ref());
    unsafe { APP_HOLDS_RX = true };
    app.radio_mut().enter_rx(syst);
}

#[inline(never)]
extern "C" fn api_retune_rx(hz: u32, wide: bool) {
    let (app, syst) = (app_ref(), syst_ref());
    app.radio_mut().retune_rx(syst, hz, wide);
}

#[inline(never)]
/// Stubbed to make flash room: no installed app reads the RF gain stages.
extern "C" fn api_read_rf_gains(_out: *mut u16) -> bool {
    false
}

#[inline(never)]
/// Stubbed to make flash room: no installed app adjusts the RF gain stages.
extern "C" fn api_adjust_rf_gain(_menu: u8, _up: bool) {}

/// Opt-in TX permission for the loaded app; see `Api::set_tx_enabled`.
static mut APP_TX_ENABLED: bool = false;

pub(super) fn tx_enabled() -> bool {
    unsafe { core::ptr::read(core::ptr::addr_of!(APP_TX_ENABLED)) }
}

#[inline(never)]
extern "C" fn api_set_tx_enabled(on: bool) {
    unsafe { APP_TX_ENABLED = on };
}

static mut APP_HOLDS_RX: bool = false;
static mut APP_BACKLIGHT_HOLD: bool = false;

pub(crate) fn app_holds_rx() -> bool {
    unsafe { core::ptr::read(core::ptr::addr_of!(APP_HOLDS_RX)) }
}

pub(crate) fn backlight_hold() -> bool {
    unsafe { core::ptr::read(core::ptr::addr_of!(APP_BACKLIGHT_HOLD)) }
}

#[inline(never)]
extern "C" fn api_set_backlight_hold(on: bool) {
    unsafe { APP_BACKLIGHT_HOLD = on };
}

#[inline(never)]
extern "C" fn api_tx_state() -> u32 {
    let app = app_ref();
    (app.is_transmitting() as u32) | ((app.tx_prohibited() as u32) << 1)
}

#[inline(never)]
extern "C" fn api_app_fault(line: u32) -> ! {
    let _ = line;
    SCB::sys_reset();
}

#[inline(never)]
// Stubbed for flash room: no installed app uses it (SEARCH, QT SCAN and
// APRS were removed). The table entry stays, so the ABI is unchanged.
extern "C" fn api_get_master_wide() -> bool {
    true
}

#[inline(never)]
// Stubbed for flash room: no installed app uses it (RANGE CHECK reads the
// squelch bit through the register gateway). The ABI is unchanged.
extern "C" fn api_squelch_open() -> bool {
    false
}

#[inline(never)]
extern "C" fn api_set_subaudio_scan_filter(on: bool) {
    let (app, syst) = (app_ref(), syst_ref());
    app.radio_mut().set_subaudio_scan_filter(syst, on);
}

#[inline(never)]
extern "C" fn api_detect_subaudio() -> i32 {
    let (app, syst) = (app_ref(), syst_ref());
    match super::side_ops::heard_tone(app, syst) {
        Ok(SubAudio::None) => -1,
        Ok(sub) => subaudio_index(sub),
        Err(()) => -2,
    }
}

#[inline(never)]
// Stubbed for flash room: no installed app uses it (SEARCH, QT SCAN and
// APRS were removed). The table entry stays, so the ABI is unchanged.
extern "C" fn api_save_master_subaudio(_code: u16, _also_tx: bool) {}

#[inline(never)]
// Stubbed for flash room: no installed app uses it (SEARCH, QT SCAN and
// APRS were removed). The table entry stays, so the ABI is unchanged.
extern "C" fn api_freq_scan_enable() {}

#[inline(never)]
// Stubbed for flash room: no installed app uses it (SEARCH, QT SCAN and
// APRS were removed). The table entry stays, so the ABI is unchanged.
extern "C" fn api_freq_scan_disable() {}

#[inline(never)]
// Stubbed for flash room: no installed app uses it (SEARCH, QT SCAN and
// APRS were removed). The table entry stays, so the ABI is unchanged.
extern "C" fn api_check_freq_scan() -> u32 {
    u32::MAX
}

#[inline(never)]
// Repurposed (the frequency-counter apps that used it are gone; the table
// entry, so the ABI, is unchanged): raw RF-chip register access for RANGE
// CHECK's FSK modem. `w` = register << 16 | value, bit 31 set to write;
// returns the register when reading.
extern "C" fn api_correct_measured_freq_word(w: u32) -> u32 {
    let (app, syst) = (app_ref(), syst_ref());
    app.radio_mut().fd6818.reg_io(syst, w) as u32
}

#[inline(never)]
// Stubbed for flash room: no installed app uses it (SEARCH, QT SCAN and
// APRS were removed). The table entry stays, so the ABI is unchanged.
extern "C" fn api_tune_search_candidate(_freq_hz: u32, _uhf_path: bool) {}

#[inline(never)]
extern "C" fn api_save_master_vfo(freq_hz: u32, subaudio_code: u16) {
    let app = app_ref();
    let sub = subaudio_from_code(subaudio_code);
    let m = app.master_index();
    let s = &mut app.sides[m];
    s.vfo_chan = ChVfoMode::Vfo;
    s.rx_freq_hz = freq_hz;
    s.cfg.subaudio_rx = sub;
    s.cfg.subaudio_tx = sub;
    s.refresh_cfg_freqs();
    app.save_vfo();
    unsafe { EXIT_HOME = true };
}

const SETTINGS_BYTES: usize = crate::flash_map::SETTINGS_BYTES;

#[inline(never)]
extern "C" fn api_settings_read(buf: *mut u8, len: u16) -> bool {
    if buf.is_null() || (len as usize) < SETTINGS_BYTES {
        return false;
    }
    let bytes = app_ref().settings.to_bytes();
    unsafe { core::ptr::copy_nonoverlapping(bytes.as_ptr(), buf, bytes.len()) };
    true
}

fn settings_from_wire(
    buf: *const u8,
    len: u16,
) -> Option<crate::flash_map::Settings> {
    if buf.is_null() || (len as usize) < SETTINGS_BYTES {
        return None;
    }
    let bytes = unsafe { core::slice::from_raw_parts(buf, SETTINGS_BYTES) };
    let mut arr = [0u8; SETTINGS_BYTES];
    arr.copy_from_slice(bytes);
    Some(crate::flash_map::Settings::from_bytes(&arr))
}

#[inline(never)]
extern "C" fn api_settings_preview(buf: *const u8, len: u16) -> bool {
    let Some(settings) = settings_from_wire(buf, len) else {
        return false;
    };
    let (app, syst) = (app_ref(), syst_ref());
    let night = crate::drivers::st7735::night();
    app.settings = settings;
    app.apply_settings_to_hw(syst);
    // Night red switched from SETTINGS: the app's list repaints in full.
    if crate::drivers::st7735::night() != night {
        unsafe { LIST_CACHE = None };
    }
    true
}

#[inline(never)]
extern "C" fn api_settings_commit(buf: *const u8, len: u16) -> bool {
    if !api_settings_preview(buf, len) {
        return false;
    }
    let app = app_ref();
    let settings = app.settings;
    app.storage_mut().save_settings(&settings);
    true
}

const SIDE_CFG_BYTES: usize = 17;

#[inline(never)]
extern "C" fn api_side_cfg_read(buf: *mut u8, len: u16) -> bool {
    if buf.is_null() || (len as usize) < SIDE_CFG_BYTES {
        return false;
    }
    let app = app_ref();
    let s = &app.sides[app.master_index()];
    let mut out = [0u8; SIDE_CFG_BYTES];
    out[0] = s.cfg.wide_band as u8;
    out[1] = power_to_raw(s.cfg.power);
    out[2..4]
        .copy_from_slice(&subaudio_to_code(s.cfg.subaudio_rx).to_le_bytes());
    out[4..6]
        .copy_from_slice(&subaudio_to_code(s.cfg.subaudio_tx).to_le_bytes());
    let (dir, offset) = s.shift_dir_offset();
    out[6] = dir;
    out[7..11].copy_from_slice(&offset.to_le_bytes());
    let ani: i16 = s.ani_target.map_or(-1, |t| t as i16);
    out[11..13].copy_from_slice(&ani.to_le_bytes());
    out[13] = s.freq_step;
    out[14] = s.scramble;
    out[15] = s.busy_lock as u8;
    let (is_channel, num) = (matches!(s.vfo_chan, ChVfoMode::Channel), s.channel_num);
    out[16] = (is_channel && app.storage_mut().read_channel(num).scan_add()) as u8;
    unsafe { core::ptr::copy_nonoverlapping(out.as_ptr(), buf, out.len()) };
    true
}

#[inline(never)]
extern "C" fn api_side_cfg_write(buf: *const u8, len: u16) -> bool {
    if buf.is_null() || (len as usize) < SIDE_CFG_BYTES {
        return false;
    }
    let raw = unsafe { core::slice::from_raw_parts(buf, SIDE_CFG_BYTES) };
    let wide_band = raw[0] != 0;
    let power = power_from_raw(raw[1]);
    let subaudio_rx = subaudio_from_code(u16::from_le_bytes([raw[2], raw[3]]));
    let subaudio_tx = subaudio_from_code(u16::from_le_bytes([raw[4], raw[5]]));
    let dir = raw[6];
    let offset_hz = u32::from_le_bytes([raw[7], raw[8], raw[9], raw[10]]);
    let ani_raw = i16::from_le_bytes([raw[11], raw[12]]);
    let ani_target = (ani_raw >= 0).then_some(ani_raw as u8);
    // An app built against an older step table must not index past it.
    let freq_step = raw[13].min(super::STEP_LIST_DECI_HZ.len() as u8 - 1);
    let scramble = raw[14].min(8);
    let busy_lock = raw[15] != 0;

    let (app, syst) = (app_ref(), syst_ref());
    let m = app.master_index();
    let s = &mut app.sides[m];
    s.cfg.wide_band = wide_band;
    s.cfg.power = power;
    s.cfg.subaudio_rx = subaudio_rx;
    s.cfg.subaudio_tx = subaudio_tx;
    s.ani_target = ani_target;
    s.freq_step = freq_step;
    s.scramble = scramble;
    s.busy_lock = busy_lock;
    match s.vfo_chan {
        ChVfoMode::Vfo => {
            s.freq_dir = dir;
            s.offset_hz = offset_hz;
        }
        ChVfoMode::Channel => {
            s.tx_freq_hz = match dir {
                1 => s.rx_freq_hz.saturating_add(offset_hz),
                2 => s.rx_freq_hz.saturating_sub(offset_hz),
                _ => s.rx_freq_hz,
            };
        }
    }
    app.commit_side_change(syst);
    true
}

#[inline(never)]
extern "C" fn api_factory_reset() -> ! {
    app_ref().storage_mut().factory_reset();
    SCB::sys_reset();
}

#[inline(never)]
extern "C" fn api_battery_raw12_avg() -> u16 {
    app_ref().battery_raw12_avg()
}

#[inline(never)]
extern "C" fn api_set_holds_rx(on: bool) {
    unsafe { APP_HOLDS_RX = on };
}

#[inline(never)]
extern "C" fn api_set_af_out(on: bool) {
    let (app, syst) = (app_ref(), syst_ref());
    app.radio_mut().app_af_out(syst, on);
}

#[inline(never)]
extern "C" fn api_set_agc_fix(rank: i8) {
    let (app, syst) = (app_ref(), syst_ref());
    // 100 / 101 were data receive on / off for APRS RX, now gone: ignored.
    if rank >= 100 {
        return;
    }
    let rank = if rank < 0 { None } else { Some(rank as u8) };
    app.radio_mut().set_agc_fix(syst, rank);
}

static API: Api = Api {
    uptime_100us: api_uptime_100us,
    delay_ms: api_delay_ms,
    fill_rect: api_fill_rect,
    blit: api_blit,
    draw_text: api_draw_text,
    draw_line: api_draw_line,
    draw_circle: api_draw_circle,
    set_rx_freq: api_set_rx_freq,
    set_tx_freq: api_set_tx_freq,
    set_ptt: api_set_ptt,
    read_rssi: api_read_rssi,
    set_modulation: api_set_modulation,
    set_power: api_set_power,
    set_subaudio_tx: api_set_subaudio_tx,
    set_subaudio_rx: api_set_subaudio_rx,
    fm_tune_khz: api_fm_tune_khz,
    fm_seek: api_fm_seek,
    fm_status: api_fm_status,
    fm_tuned_freq_khz: api_fm_tuned_freq_khz,
    fm_power_off: api_fm_power_off,
    fm_channels_load: api_fm_channels_load,
    fm_channels_save: api_fm_channels_save,
    tone_on: api_tone_on,
    tone_off: api_tone_off,
    set_speaker: api_set_speaker,
    read_mic_level: api_read_mic_level,
    nor_read: api_nor_read,
    nor_write: api_nor_write,
    nor_erase_sector: api_nor_erase_sector,
    fmt_u32: api_fmt_u32,
    fmt_freq: api_fmt_freq,
    chan_read: api_chan_read,
    settings_get: api_settings_get,
    app_fault: api_app_fault,
    chan_write: api_chan_write,
    get_master_freq: api_get_master_freq,
    draw_list: api_draw_list,
    subaudio_index_of_code: api_subaudio_index_of_code,
    subaudio_code_of_index: api_subaudio_code_of_index,
    subaudio_format: api_subaudio_format,
    handoff_write: api_handoff_write,
    handoff_read: api_handoff_read,
    set_bandwidth: api_set_bandwidth,
    set_sql_level: api_set_sql_level,
    set_monitor: api_set_monitor,
    enter_rx: api_enter_rx,
    retune_rx: api_retune_rx,
    read_rf_gains: api_read_rf_gains,
    adjust_rf_gain: api_adjust_rf_gain,
    tx_state: api_tx_state,
    set_tx_enabled: api_set_tx_enabled,
    utc_get: api_utc_get,
    utc_set: api_utc_set,
    set_backlight_hold: api_set_backlight_hold,
    get_master_wide: api_get_master_wide,
    squelch_open: api_squelch_open,
    set_subaudio_scan_filter: api_set_subaudio_scan_filter,
    detect_subaudio: api_detect_subaudio,
    save_master_subaudio: api_save_master_subaudio,
    freq_scan_enable: api_freq_scan_enable,
    freq_scan_disable: api_freq_scan_disable,
    check_freq_scan: api_check_freq_scan,
    correct_measured_freq_word: api_correct_measured_freq_word,
    tune_search_candidate: api_tune_search_candidate,
    save_master_vfo: api_save_master_vfo,
    settings_read: api_settings_read,
    settings_preview: api_settings_preview,
    settings_commit: api_settings_commit,
    side_cfg_read: api_side_cfg_read,
    side_cfg_write: api_side_cfg_write,
    factory_reset: api_factory_reset,
    battery_raw12_avg: api_battery_raw12_avg,
    set_holds_rx: api_set_holds_rx,
    set_af_out: api_set_af_out,
    set_agc_fix: api_set_agc_fix,
};
