use crate::drivers::norflash::{NorFlash, SECTOR_SIZE};

pub(crate) fn crc16_xmodem(data: &[u8]) -> u16 {
    let mut crc: u16 = 0;
    for &byte in data {
        crc ^= (byte as u16) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 {
                (crc << 1) ^ 0x1021
            } else {
                crc << 1
            };
        }
    }
    crc
}

const CLEAR_MASK: [u8; 8] = [0xFE, 0xFC, 0xF8, 0xF0, 0xE0, 0xC0, 0x80, 0x00];

const MAX_SCAN_BYTES: usize = 32;

pub struct WearLeveledRegion<const PAYLOAD_LEN: usize> {
    base_addr: u32,
    header_size: u32,
}

/// The largest payload any region uses (settings, 168 bytes).
const MAX_PAYLOAD: usize = 168;

impl<const PAYLOAD_LEN: usize> WearLeveledRegion<PAYLOAD_LEN> {
    pub const fn new(base_addr: u32, header_size: u32) -> Self {
        WearLeveledRegion {
            base_addr,
            header_size,
        }
    }

    fn raw(&self) -> Raw {
        Raw {
            base_addr: self.base_addr,
            header_size: self.header_size,
            len: PAYLOAD_LEN as u32,
        }
    }

    pub fn load(&self, flash: &mut NorFlash) -> Option<[u8; PAYLOAD_LEN]> {
        let mut buf = [0u8; PAYLOAD_LEN];
        self.raw().load(flash, &mut buf).then_some(buf)
    }

    pub fn save(&self, flash: &mut NorFlash, payload: &[u8; PAYLOAD_LEN]) {
        self.raw().save(flash, payload);
    }
}

/// The region's logic, compiled once for every payload size (it was one
/// copy per size): a header bitmap, then slots of payload + CRC-16.
struct Raw {
    base_addr: u32,
    header_size: u32,
    len: u32,
}

impl Raw {
    fn slot_size(&self) -> u32 {
        self.len + 2
    }

    fn max_slots(&self) -> u32 {
        let by_space = (SECTOR_SIZE - self.header_size) / self.slot_size();
        let by_header_bits = self.header_size * 8;
        by_space.min(by_header_bits)
    }

    fn slot_addr(&self, index: u32) -> u32 {
        self.base_addr + self.header_size + index * self.slot_size()
    }

    fn find_free_slot(&self, flash: &mut NorFlash) -> u32 {
        let scan_len = (self.max_slots() as usize).div_ceil(8);
        debug_assert!(scan_len <= MAX_SCAN_BYTES);

        let mut bitmap = [0u8; MAX_SCAN_BYTES];
        flash.read_bytes(self.base_addr, &mut bitmap[..scan_len]);

        for (i, &byte) in bitmap[..scan_len].iter().enumerate() {
            if byte != 0 {
                return i as u32 * 8 + byte.trailing_zeros();
            }
        }
        u32::MAX
    }

    /// The slot's payload into `buf` (`len` bytes); false on a bad CRC.
    fn read_slot(&self, flash: &mut NorFlash, index: u32, buf: &mut [u8]) -> bool {
        let mut crc_buf = [0u8; 2];
        let addr = self.slot_addr(index);
        flash.read_bytes(addr, buf);
        flash.read_bytes(addr + self.len, &mut crc_buf);
        u16::from_le_bytes(crc_buf) == crc16_xmodem(buf)
    }

    fn write_slot(&self, flash: &mut NorFlash, index: u32, payload: &[u8]) {
        let addr = self.slot_addr(index);
        flash.write_bytes(addr, payload);
        flash.write_bytes(addr + self.len, &crc16_xmodem(payload).to_le_bytes());
    }

    #[inline(never)]
    fn load(&self, flash: &mut NorFlash, buf: &mut [u8]) -> bool {
        let index = self.find_free_slot(flash);
        index < self.max_slots() && self.read_slot(flash, index, buf)
    }

    #[inline(never)]
    fn save(&self, flash: &mut NorFlash, payload: &[u8]) {
        let index = self.find_free_slot(flash);
        let max_slots = self.max_slots();

        let mut cur = [0u8; MAX_PAYLOAD];
        let cur = &mut cur[..payload.len()];
        if index < max_slots && self.read_slot(flash, index, cur) && cur == payload {
            return;
        }

        let has_room =
            matches!(index.checked_add(1), Some(next) if next < max_slots);
        if has_room {
            self.write_slot(flash, index + 1, payload);

            let marker_byte = index / 8;
            let bit = (index % 8) as usize;
            flash.write_bytes(self.base_addr + marker_byte, &[CLEAR_MASK[bit]]);
        } else {
            flash.erase_sector(self.base_addr);
            self.write_slot(flash, 0, payload);
        }
    }
}
