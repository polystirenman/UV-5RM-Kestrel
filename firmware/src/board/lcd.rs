use at32f421_pac as pac;

const CS_BIT: u32 = 1 << 2; // PB2
const RST_BIT: u32 = 1 << 12; // PB12
const DC_BIT: u32 = 1 << 14; // PB14
const BACKLIGHT_BIT: u32 = 1 << 4; // PA4

/// PB2/PB12/PB14 push-pull output, idle high (CS/RESET deasserted). PB13/
/// PB15 = SPI2_SCK/MOSI, AF0.
pub fn init_lcd_control_pins(gpiob: &pac::Gpiob) {
    gpiob.cfgr().modify(|_, w| unsafe {
        w.iomc2()
            .bits(0b01)
            .iomc12()
            .bits(0b01)
            .iomc13()
            .bits(0b10)
            .iomc14()
            .bits(0b01)
            .iomc15()
            .bits(0b10)
    });
    gpiob
        .muxh()
        .modify(|_, w| unsafe { w.muxh13().bits(0).muxh15().bits(0) });
    gpiob.scr().write(|w| unsafe { w.bits(CS_BIT | RST_BIT) });
}

pub fn set_lcd_cs(gpiob: &pac::Gpiob, high: bool) {
    if high {
        gpiob.scr().write(|w| unsafe { w.bits(CS_BIT) });
    } else {
        gpiob.clr().write(|w| unsafe { w.bits(CS_BIT) });
    }
}

pub fn set_lcd_dc(gpiob: &pac::Gpiob, data_mode: bool) {
    if data_mode {
        gpiob.scr().write(|w| unsafe { w.bits(DC_BIT) });
    } else {
        gpiob.clr().write(|w| unsafe { w.bits(DC_BIT) });
    }
}

pub fn set_lcd_reset(gpiob: &pac::Gpiob, high: bool) {
    if high {
        gpiob.scr().write(|w| unsafe { w.bits(RST_BIT) });
    } else {
        gpiob.clr().write(|w| unsafe { w.bits(RST_BIT) });
    }
}

pub fn init_lcd_backlight_pin(gpioa: &pac::Gpioa) {
    gpioa.cfgr().modify(|_, w| unsafe { w.iomc4().bits(0b01) });
}

/// Dimming: TMR14 CH1 drives PA4 through its MUX4 function (the only timer
/// on this pin), 2 MHz count, period 100: 20 kHz, above hearing so it can't
/// whine in the audio. Set up once; the pin only switches to it while dimmed.
pub fn init_backlight_pwm(gpioa: &pac::Gpioa) {
    let tmr = unsafe { &*pac::Tmr14::ptr() };
    tmr.div().write(|w| unsafe { w.div().bits(59) });
    tmr.pr().write(|w| unsafe { w.pr().bits(99) });
    // PWM mode A: high while the count is below C1DT.
    tmr.cm1_output().write(|w| unsafe { w.c1octrl().bits(0b110) });
    tmr.cctrl().write(|w| w.c1en().set_bit());
    tmr.ctrl1().write(|w| w.tmren().set_bit());
    gpioa.muxl().modify(|_, w| unsafe { w.muxl4().bits(4) });
}

/// `duty` 0 is full brightness: a plain output, as before dimming existed;
/// 1-99 is the PWM's high time in percent.
pub fn set_lcd_backlight(gpioa: &pac::Gpioa, on: bool, duty: u16) {
    let pwm = on && duty != 0;
    if pwm {
        let tmr = unsafe { &*pac::Tmr14::ptr() };
        tmr.c1dt().write(|w| unsafe { w.c1dt().bits(duty) });
    }
    gpioa
        .cfgr()
        .modify(|_, w| unsafe { w.iomc4().bits(if pwm { 0b10 } else { 0b01 }) });
    if on {
        gpioa.scr().write(|w| unsafe { w.bits(BACKLIGHT_BIT) });
    } else {
        gpioa.clr().write(|w| unsafe { w.bits(BACKLIGHT_BIT) });
    }
}
