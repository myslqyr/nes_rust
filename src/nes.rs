use crate::bus::Bus;
use crate::cartridge::Cartridge;
use crate::cpu::Cpu;

/// Top-level NES console integrating the 6502 CPU and the system Bus (PPU, APU, Cartridge, Joypads).
pub struct Nes {
    pub cpu: Cpu,
    pub bus: Bus,
}

impl Nes {
    pub fn new(cart: Cartridge) -> Self {
        let mut bus = Bus::new(cart);
        let mut cpu = Cpu::new();
        cpu.reset(&mut bus);
        Self { cpu, bus }
    }

    pub fn reset(&mut self) {
        self.bus.reset();
        self.cpu.reset(&mut self.bus);
    }

    /// Advance the console by a single CPU instruction (or DMA stall / interrupt).
    pub fn step(&mut self) -> u8 {
        // 1. Handle pending OAM DMA stall cycles
        if self.bus.dma_stall_cycles > 0 {
            let chunk = self.bus.dma_stall_cycles.min(16) as u8;
            self.bus.dma_stall_cycles -= chunk as u16;
            self.bus.tick_components(chunk);
            self.cpu.total_cycles += chunk as u64;
            return chunk;
        }

        // 2. Check for NMI from PPU VBlank
        if self.bus.ppu.nmi_requested {
            self.bus.ppu.nmi_requested = false;
            let cycles = self.cpu.nmi(&mut self.bus);
            self.bus.tick_components(cycles);
            return cycles;
        }

        // 3. Check for IRQ from Mapper (MMC3) or APU Frame Counter
        if self.bus.cart.irq_pending() || self.bus.apu.frame_irq {
            let cycles = self.cpu.irq(&mut self.bus);
            if cycles > 0 {
                self.bus.cart.clear_irq();
                self.bus.tick_components(cycles);
                return cycles;
            }
        }

        // 4. Execute one CPU instruction and tick PPU (3x) + APU (1x)
        let cycles = self.cpu.step(&mut self.bus);
        self.bus.tick_components(cycles);
        cycles
    }

    /// Run until the PPU completes one full 256x240 video frame (~29,780 CPU cycles).
    pub fn step_frame(&mut self) {
        self.bus.ppu.frame_complete = false;
        // Safety cap prevents infinite loops on malformed ROMs
        let mut safety_cycles: u32 = 0;
        while !self.bus.ppu.frame_complete && safety_cycles < 100_000 {
            safety_cycles += self.step() as u32;
        }
    }

    pub fn framebuffer(&self) -> &[u8] {
        &self.bus.ppu.framebuffer
    }

    pub fn drain_audio_samples(&mut self) -> Vec<f32> {
        self.bus.apu.drain_samples()
    }
}
