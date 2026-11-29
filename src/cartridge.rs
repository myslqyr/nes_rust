use crate::mapper::{create_mapper, Mapper};
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mirroring {
    Horizontal,
    Vertical,
    FourScreen,
    SingleScreenLower,
    SingleScreenUpper,
}

pub struct Cartridge {
    pub prg_rom: Vec<u8>,
    pub chr_rom: Vec<u8>,
    pub prg_ram: Vec<u8>,
    pub chr_is_ram: bool,
    pub mapper_id: u8,
    pub mapper: Box<dyn Mapper>,
}

impl Cartridge {
    /// Load a cartridge from a `.nes` (iNES 1.0) file on disk.
    pub fn from_file<P: AsRef<Path>>(path: P) -> Result<Self, String> {
        let data = fs::read(path.as_ref())
            .map_err(|e| format!("Failed to read ROM file {:?}: {}", path.as_ref(), e))?;
        Self::from_bytes(&data)
    }

    /// Parse raw iNES 1.0 bytes into a Cartridge.
    pub fn from_bytes(raw: &[u8]) -> Result<Self, String> {
        if raw.len() < 16 {
            return Err("File is too small to be a valid iNES ROM".to_string());
        }
        if &raw[0..4] != b"NES\x1A" {
            return Err("Invalid iNES header magic (expected 'NES\\x1A')".to_string());
        }

        let prg_banks = raw[4] as usize; // 16 KB units
        let chr_banks = raw[5] as usize; // 8 KB units
        let flags6 = raw[6];
        let flags7 = raw[7];

        let has_trainer = (flags6 & 0x04) != 0;
        let four_screen = (flags6 & 0x08) != 0;
        let vertical_mirroring = (flags6 & 0x01) != 0;

        let mirroring = if four_screen {
            Mirroring::FourScreen
        } else if vertical_mirroring {
            Mirroring::Vertical
        } else {
            Mirroring::Horizontal
        };

        // Ignore dirty iNES 1.0 headers where bytes 12..15 contain ASCII junk ("DiskDude!")
        let ines2 = (flags7 & 0x0C) == 0x08;
        let mapper_high = if !ines2 && raw[12..16].iter().any(|&b| b != 0) {
            0
        } else {
            flags7 & 0xF0
        };
        let mapper_id = mapper_high | (flags6 >> 4);

        let prg_rom_size = prg_banks * 16 * 1024;
        let chr_rom_size = chr_banks * 8 * 1024;

        let prg_start = 16 + if has_trainer { 512 } else { 0 };
        let chr_start = prg_start + prg_rom_size;
        let expected_end = chr_start + chr_rom_size;

        if raw.len() < expected_end {
            return Err(format!(
                "ROM file truncated: expected at least {} bytes, got {}",
                expected_end,
                raw.len()
            ));
        }

        let prg_rom = raw[prg_start..chr_start].to_vec();
        let (chr_rom, chr_is_ram) = if chr_banks == 0 {
            (vec![0u8; 8 * 1024], true)
        } else {
            (raw[chr_start..expected_end].to_vec(), false)
        };

        let mapper = create_mapper(mapper_id, prg_banks, chr_banks.max(1), mirroring)?;

        Ok(Self {
            prg_rom,
            chr_rom,
            prg_ram: vec![0u8; 8 * 1024],
            chr_is_ram,
            mapper_id,
            mapper,
        })
    }

    pub fn cpu_read(&self, addr: u16) -> u8 {
        match addr {
            0x6000..=0x7FFF => {
                let offset = (addr - 0x6000) as usize % self.prg_ram.len();
                self.prg_ram[offset]
            }
            0x8000..=0xFFFF => {
                if let Some(mapped) = self.mapper.map_prg_read(addr) {
                    self.prg_rom[mapped % self.prg_rom.len()]
                } else {
                    0
                }
            }
            _ => 0,
        }
    }

    pub fn cpu_write(&mut self, addr: u16, data: u8) {
        match addr {
            0x6000..=0x7FFF => {
                let offset = (addr - 0x6000) as usize % self.prg_ram.len();
                self.prg_ram[offset] = data;
            }
            0x8000..=0xFFFF => {
                self.mapper.map_prg_write(addr, data);
            }
            _ => {}
        }
    }

    pub fn ppu_read(&self, addr: u16) -> u8 {
        if let Some(mapped) = self.mapper.map_chr_read(addr) {
            self.chr_rom[mapped % self.chr_rom.len()]
        } else {
            0
        }
    }

    pub fn ppu_write(&mut self, addr: u16, data: u8) {
        if self.chr_is_ram {
            if let Some(mapped) = self.mapper.map_chr_write(addr) {
                let idx = mapped % self.chr_rom.len();
                self.chr_rom[idx] = data;
            }
        }
    }

    pub fn mirroring(&self) -> Mirroring {
        self.mapper.mirroring()
    }

    pub fn notify_scanline(&mut self) {
        self.mapper.notify_scanline();
    }

    pub fn irq_pending(&self) -> bool {
        self.mapper.irq_pending()
    }

    pub fn clear_irq(&mut self) {
        self.mapper.clear_irq();
    }
}
