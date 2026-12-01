use crate::apu::Apu;
use crate::cartridge::Cartridge;
use crate::cpu::CpuBus;
use crate::joypad::Joypad;
use crate::peripherals::Peripherals;
use crate::ppu::Ppu;

pub struct Bus {
    pub ram: [u8; 2048],
    pub ppu: Ppu,
    pub apu: Apu,
    pub cart: Cartridge,
    pub joypad1: Joypad,
    pub joypad2: Joypad,
    pub peripherals: Peripherals,
    pub dma_stall_cycles: u16,
}

impl Bus {
    pub fn new(cart: Cartridge) -> Self {
        Self {
            ram: [0; 2048],
            ppu: Ppu::new(),
            apu: Apu::new(),
            cart,
            joypad1: Joypad::new(),
            joypad2: Joypad::new(),
            peripherals: Peripherals::new(),
            dma_stall_cycles: 0,
        }
    }

    pub fn reset(&mut self) {
        self.ppu.reset();
        self.apu.reset();
        self.dma_stall_cycles = 0;
    }

    /// Perform OAM DMA transfer ($4014): copies 256 bytes from page `page << 8` into PPU OAM.
    fn perform_oam_dma(&mut self, page: u8) {
        let base = (page as u16) << 8;
        for i in 0..256u16 {
            let val = self.cpu_read(base | i);
            let dst = self.ppu.oam_addr.wrapping_add(i as u8) as usize;
            self.ppu.oam[dst] = val;
        }
        // OAM DMA stalls CPU for 513 (or 514 on odd cycle) cycles
        self.dma_stall_cycles = 513;
    }

    /// Tick PPU (3 dots per CPU cycle) and APU (1 cycle per CPU cycle).
    pub fn tick_components(&mut self, cpu_cycles: u8) {
        for _ in 0..cpu_cycles {
            self.apu.tick();
            self.ppu.tick(&mut self.cart);
            self.ppu.tick(&mut self.cart);
            self.ppu.tick(&mut self.cart);
        }
    }
}

impl CpuBus for Bus {
    fn cpu_read(&mut self, addr: u16) -> u8 {
        match addr {
            0x0000..=0x1FFF => self.ram[(addr & 0x07FF) as usize],
            0x2000..=0x3FFF => self.ppu.cpu_read(addr & 0x0007, &self.cart),
            0x4015 => self.apu.cpu_read(addr),
            0x4016 => self.joypad1.read(),
            0x4017 => self.joypad2.read(),
            0x5000..=0x502F => self.peripherals.cpu_read(addr),
            0x4020..=0xFFFF => self.cart.cpu_read(addr),
            _ => 0,
        }
    }

    fn cpu_write(&mut self, addr: u16, data: u8) {
        match addr {
            0x0000..=0x1FFF => self.ram[(addr & 0x07FF) as usize] = data,
            0x2000..=0x3FFF => self.ppu.cpu_write(addr & 0x0007, data, &mut self.cart),
            0x4000..=0x4013 | 0x4015 | 0x4017 => self.apu.cpu_write(addr, data),
            0x4014 => self.perform_oam_dma(data),
            0x4016 => {
                self.joypad1.write(data);
                self.joypad2.write(data);
            }
            0x5000..=0x502F => self.peripherals.cpu_write(addr, data),
            0x4020..=0xFFFF => self.cart.cpu_write(addr, data),
            _ => {}
        }
    }
}
