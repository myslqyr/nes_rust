use crate::cartridge::Mirroring;

pub trait Mapper {
    fn map_prg_read(&self, addr: u16) -> Option<usize>;
    fn map_prg_write(&mut self, addr: u16, data: u8);
    fn map_chr_read(&self, addr: u16) -> Option<usize>;
    fn map_chr_write(&self, addr: u16) -> Option<usize> {
        self.map_chr_read(addr)
    }
    fn mirroring(&self) -> Mirroring;
    fn notify_scanline(&mut self) {}
    fn irq_pending(&self) -> bool {
        false
    }
    fn clear_irq(&mut self) {}
}

pub fn create_mapper(
    mapper_id: u8,
    prg_banks: usize,
    chr_banks: usize,
    mirroring: Mirroring,
) -> Result<Box<dyn Mapper>, String> {
    match mapper_id {
        0 => Ok(Box::new(Mapper0::new(prg_banks, mirroring))),
        1 => Ok(Box::new(Mapper1::new(prg_banks, chr_banks, mirroring))),
        2 => Ok(Box::new(Mapper2::new(prg_banks, mirroring))),
        3 => Ok(Box::new(Mapper3::new(prg_banks, chr_banks, mirroring))),
        4 => Ok(Box::new(Mapper4::new(prg_banks, chr_banks, mirroring))),
        _ => Err(format!("Unsupported NES Mapper ID: {}", mapper_id)),
    }
}

// ============================================================================
// Mapper 0: NROM (Super Mario Bros., Donkey Kong, Ice Climber, etc.)
// ============================================================================
pub struct Mapper0 {
    prg_banks: usize,
    mirroring: Mirroring,
}

impl Mapper0 {
    pub fn new(prg_banks: usize, mirroring: Mirroring) -> Self {
        Self {
            prg_banks: prg_banks.max(1),
            mirroring,
        }
    }
}

impl Mapper for Mapper0 {
    fn map_prg_read(&self, addr: u16) -> Option<usize> {
        if addr >= 0x8000 {
            let mask = if self.prg_banks > 1 { 0x7FFF } else { 0x3FFF };
            Some((addr & mask) as usize)
        } else {
            None
        }
    }

    fn map_prg_write(&mut self, _addr: u16, _data: u8) {}

    fn map_chr_read(&self, addr: u16) -> Option<usize> {
        if addr <= 0x1FFF {
            Some(addr as usize)
        } else {
            None
        }
    }

    fn mirroring(&self) -> Mirroring {
        self.mirroring
    }
}

// ============================================================================
// Mapper 1: MMC1 / SxROM (The Legend of Zelda, Metroid, Mega Man 2, etc.)
// ============================================================================
pub struct Mapper1 {
    prg_banks: usize,
    chr_banks: usize,
    shift_reg: u8,
    shift_count: u8,
    control: u8,
    chr_bank_0: u8,
    chr_bank_1: u8,
    prg_bank: u8,
    mirroring: Mirroring,
}

impl Mapper1 {
    pub fn new(prg_banks: usize, chr_banks: usize, mirroring: Mirroring) -> Self {
        Self {
            prg_banks: prg_banks.max(1),
            chr_banks: chr_banks.max(1),
            shift_reg: 0,
            shift_count: 0,
            control: 0x0C, // Fix last bank at $C000
            chr_bank_0: 0,
            chr_bank_1: 0,
            prg_bank: 0,
            mirroring,
        }
    }
}

impl Mapper for Mapper1 {
    fn map_prg_read(&self, addr: u16) -> Option<usize> {
        if addr < 0x8000 {
            return None;
        }
        let prg_mode = (self.control >> 2) & 0x03;
        let bank_offset = (addr & 0x3FFF) as usize;
        match prg_mode {
            0 | 1 => {
                // 32KB mode
                let bank = ((self.prg_bank & 0x0E) as usize) % self.prg_banks;
                Some(bank * 0x4000 + (addr & 0x7FFF) as usize)
            }
            2 => {
                // Fix first bank at $8000, switch 16KB bank at $C000
                if addr < 0xC000 {
                    Some(bank_offset)
                } else {
                    let bank = (self.prg_bank & 0x0F) as usize % self.prg_banks;
                    Some(bank * 0x4000 + bank_offset)
                }
            }
            3 => {
                // Switch 16KB bank at $8000, fix last bank at $C000
                if addr < 0xC000 {
                    let bank = (self.prg_bank & 0x0F) as usize % self.prg_banks;
                    Some(bank * 0x4000 + bank_offset)
                } else {
                    let bank = self.prg_banks - 1;
                    Some(bank * 0x4000 + bank_offset)
                }
            }
            _ => unreachable!(),
        }
    }

    fn map_prg_write(&mut self, addr: u16, data: u8) {
        if addr < 0x8000 {
            return;
        }
        if (data & 0x80) != 0 {
            self.shift_reg = 0;
            self.shift_count = 0;
            self.control |= 0x0C;
            return;
        }
        self.shift_reg >>= 1;
        self.shift_reg |= (data & 0x01) << 4;
        self.shift_count += 1;

        if self.shift_count == 5 {
            let val = self.shift_reg & 0x1F;
            match (addr >> 13) & 0x03 {
                0 => {
                    self.control = val;
                    self.mirroring = match val & 0x03 {
                        0 => Mirroring::SingleScreenLower,
                        1 => Mirroring::SingleScreenUpper,
                        2 => Mirroring::Vertical,
                        3 => Mirroring::Horizontal,
                        _ => unreachable!(),
                    };
                }
                1 => self.chr_bank_0 = val,
                2 => self.chr_bank_1 = val,
                3 => self.prg_bank = val & 0x0F,
                _ => unreachable!(),
            }
            self.shift_reg = 0;
            self.shift_count = 0;
        }
    }

    fn map_chr_read(&self, addr: u16) -> Option<usize> {
        if addr > 0x1FFF {
            return None;
        }
        let chr_mode = (self.control >> 4) & 0x01;
        let num_4k_banks = (self.chr_banks * 2).max(2);
        if chr_mode == 0 {
            // 8KB mode
            let bank = ((self.chr_bank_0 & 0x1E) as usize) % num_4k_banks;
            Some(bank * 0x1000 + addr as usize)
        } else {
            // 4KB mode
            if addr < 0x1000 {
                let bank = (self.chr_bank_0 as usize) % num_4k_banks;
                Some(bank * 0x1000 + (addr & 0x0FFF) as usize)
            } else {
                let bank = (self.chr_bank_1 as usize) % num_4k_banks;
                Some(bank * 0x1000 + (addr & 0x0FFF) as usize)
            }
        }
    }

    fn mirroring(&self) -> Mirroring {
        self.mirroring
    }
}

// ============================================================================
// Mapper 2: UxROM (Contra, Castlevania, Mega Man, DuckTales, etc.)
// ============================================================================
pub struct Mapper2 {
    prg_banks: usize,
    prg_bank_select: usize,
    mirroring: Mirroring,
}

impl Mapper2 {
    pub fn new(prg_banks: usize, mirroring: Mirroring) -> Self {
        Self {
            prg_banks: prg_banks.max(1),
            prg_bank_select: 0,
            mirroring,
        }
    }
}

impl Mapper for Mapper2 {
    fn map_prg_read(&self, addr: u16) -> Option<usize> {
        match addr {
            0x8000..=0xBFFF => Some(self.prg_bank_select * 0x4000 + (addr & 0x3FFF) as usize),
            0xC000..=0xFFFF => Some((self.prg_banks - 1) * 0x4000 + (addr & 0x3FFF) as usize),
            _ => None,
        }
    }

    fn map_prg_write(&mut self, addr: u16, data: u8) {
        if addr >= 0x8000 {
            self.prg_bank_select = (data as usize) % self.prg_banks;
        }
    }

    fn map_chr_read(&self, addr: u16) -> Option<usize> {
        if addr <= 0x1FFF {
            Some(addr as usize)
        } else {
            None
        }
    }

    fn mirroring(&self) -> Mirroring {
        self.mirroring
    }
}

// ============================================================================
// Mapper 3: CNROM (Adventure Island, Solomon's Key, Arkanoid, etc.)
// ============================================================================
pub struct Mapper3 {
    prg_banks: usize,
    chr_banks: usize,
    chr_bank_select: usize,
    mirroring: Mirroring,
}

impl Mapper3 {
    pub fn new(prg_banks: usize, chr_banks: usize, mirroring: Mirroring) -> Self {
        Self {
            prg_banks: prg_banks.max(1),
            chr_banks: chr_banks.max(1),
            chr_bank_select: 0,
            mirroring,
        }
    }
}

impl Mapper for Mapper3 {
    fn map_prg_read(&self, addr: u16) -> Option<usize> {
        if addr >= 0x8000 {
            let mask = if self.prg_banks > 1 { 0x7FFF } else { 0x3FFF };
            Some((addr & mask) as usize)
        } else {
            None
        }
    }

    fn map_prg_write(&mut self, addr: u16, data: u8) {
        if addr >= 0x8000 {
            self.chr_bank_select = (data as usize) % self.chr_banks;
        }
    }

    fn map_chr_read(&self, addr: u16) -> Option<usize> {
        if addr <= 0x1FFF {
            Some(self.chr_bank_select * 0x2000 + addr as usize)
        } else {
            None
        }
    }

    fn mirroring(&self) -> Mirroring {
        self.mirroring
    }
}

// ============================================================================
// Mapper 4: MMC3 / TxROM (Super Mario Bros. 3, Mega Man 3-6, Kirby, etc.)
// ============================================================================
pub struct Mapper4 {
    prg_banks_8k: usize,
    chr_banks_1k: usize,
    bank_select: u8,
    registers: [u8; 8],
    mirroring: Mirroring,
    irq_latch: u8,
    irq_counter: u8,
    irq_reload: bool,
    irq_enabled: bool,
    irq_pending: bool,
}

impl Mapper4 {
    pub fn new(prg_banks_16k: usize, chr_banks_8k: usize, mirroring: Mirroring) -> Self {
        Self {
            prg_banks_8k: (prg_banks_16k * 2).max(2),
            chr_banks_1k: (chr_banks_8k * 8).max(8),
            bank_select: 0,
            registers: [0; 8],
            mirroring,
            irq_latch: 0,
            irq_counter: 0,
            irq_reload: false,
            irq_enabled: false,
            irq_pending: false,
        }
    }

    fn prg_bank_for(&self, slot: usize) -> usize {
        let prg_mode = (self.bank_select & 0x40) != 0;
        let last = self.prg_banks_8k - 1;
        let second_last = self.prg_banks_8k.saturating_sub(2);
        let r6 = (self.registers[6] as usize) % self.prg_banks_8k;
        let r7 = (self.registers[7] as usize) % self.prg_banks_8k;

        match (prg_mode, slot) {
            (false, 0) => r6,
            (false, 1) => r7,
            (false, 2) => second_last,
            (false, 3) => last,
            (true, 0) => second_last,
            (true, 1) => r7,
            (true, 2) => r6,
            (true, 3) => last,
            _ => 0,
        }
    }

    fn chr_bank_for(&self, slot_1k: usize) -> usize {
        let chr_inversion = (self.bank_select & 0x80) != 0;
        let r0 = (self.registers[0] & 0xFE) as usize;
        let r1 = (self.registers[1] & 0xFE) as usize;
        let r2 = self.registers[2] as usize;
        let r3 = self.registers[3] as usize;
        let r4 = self.registers[4] as usize;
        let r5 = self.registers[5] as usize;

        let bank = if !chr_inversion {
            match slot_1k {
                0 => r0,
                1 => r0 + 1,
                2 => r1,
                3 => r1 + 1,
                4 => r2,
                5 => r3,
                6 => r4,
                7 => r5,
                _ => 0,
            }
        } else {
            match slot_1k {
                0 => r2,
                1 => r3,
                2 => r4,
                3 => r5,
                4 => r0,
                5 => r0 + 1,
                6 => r1,
                7 => r1 + 1,
                _ => 0,
            }
        };
        bank % self.chr_banks_1k
    }
}

impl Mapper for Mapper4 {
    fn map_prg_read(&self, addr: u16) -> Option<usize> {
        if addr < 0x8000 {
            return None;
        }
        let slot = ((addr - 0x8000) / 0x2000) as usize;
        let bank = self.prg_bank_for(slot);
        Some(bank * 0x2000 + (addr & 0x1FFF) as usize)
    }

    fn map_prg_write(&mut self, addr: u16, data: u8) {
        let even = (addr & 0x0001) == 0;
        match addr {
            0x8000..=0x9FFF => {
                if even {
                    self.bank_select = data;
                } else {
                    let reg = (self.bank_select & 0x07) as usize;
                    self.registers[reg] = data;
                }
            }
            0xA000..=0xBFFF => {
                if even && self.mirroring != Mirroring::FourScreen {
                    self.mirroring = if (data & 0x01) == 0 {
                        Mirroring::Vertical
                    } else {
                        Mirroring::Horizontal
                    };
                }
            }
            0xC000..=0xDFFF => {
                if even {
                    self.irq_latch = data;
                } else {
                    self.irq_reload = true;
                }
            }
            0xE000..=0xFFFF => {
                if even {
                    self.irq_enabled = false;
                    self.irq_pending = false;
                } else {
                    self.irq_enabled = true;
                }
            }
            _ => {}
        }
    }

    fn map_chr_read(&self, addr: u16) -> Option<usize> {
        if addr > 0x1FFF {
            return None;
        }
        let slot = (addr / 0x0400) as usize;
        let bank = self.chr_bank_for(slot);
        Some(bank * 0x0400 + (addr & 0x03FF) as usize)
    }

    fn mirroring(&self) -> Mirroring {
        self.mirroring
    }

    fn notify_scanline(&mut self) {
        if self.irq_counter == 0 || self.irq_reload {
            self.irq_counter = self.irq_latch;
            self.irq_reload = false;
        } else {
            self.irq_counter -= 1;
        }

        if self.irq_counter == 0 && self.irq_enabled {
            self.irq_pending = true;
        }
    }

    fn irq_pending(&self) -> bool {
        self.irq_pending
    }

    fn clear_irq(&mut self) {
        self.irq_pending = false;
    }
}
