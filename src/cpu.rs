/// Memory bus interface used by the 6502 CPU.
pub trait CpuBus {
    fn cpu_read(&mut self, addr: u16) -> u8;
    fn cpu_write(&mut self, addr: u16, data: u8);
}

/// CPU Status Flags (P register)
pub mod flags {
    pub const CARRY: u8 = 1 << 0; // C
    pub const ZERO: u8 = 1 << 1; // Z
    pub const INTERRUPT_DISABLE: u8 = 1 << 2; // I
    pub const DECIMAL: u8 = 1 << 3; // D (ignored in NES 2A03 ALU, but stored in P)
    pub const BREAK: u8 = 1 << 4; // B
    pub const UNUSED: u8 = 1 << 5; // U (always 1 when pushed)
    pub const OVERFLOW: u8 = 1 << 6; // V
    pub const NEGATIVE: u8 = 1 << 7; // N
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AddrMode {
    Imm, // Immediate
    Zp0, // Zero Page
    Zpx, // Zero Page, X
    Zpy, // Zero Page, Y
    Rel, // Relative (branches)
    Abs, // Absolute
    Abx, // Absolute, X
    Aby, // Absolute, Y
    Ind, // Indirect (JMP)
    Izx, // Indexed Indirect (d,X)
    Izy, // Indirect Indexed (d),Y
}

pub struct Cpu {
    pub a: u8,
    pub x: u8,
    pub y: u8,
    pub sp: u8,
    pub pc: u16,
    pub status: u8,
    pub total_cycles: u64,
}

impl Default for Cpu {
    fn default() -> Self {
        Self::new()
    }
}

impl Cpu {
    pub fn new() -> Self {
        Self {
            a: 0,
            x: 0,
            y: 0,
            sp: 0xFD,
            pc: 0,
            status: flags::INTERRUPT_DISABLE | flags::UNUSED,
            total_cycles: 0,
        }
    }

    pub fn reset<B: CpuBus>(&mut self, bus: &mut B) {
        self.a = 0;
        self.x = 0;
        self.y = 0;
        self.sp = 0xFD;
        self.status = flags::INTERRUPT_DISABLE | flags::UNUSED;
        self.pc = self.read_u16(bus, 0xFFFC);
        self.total_cycles = 7;
    }

    /// Trigger a Non-Maskable Interrupt (NMI) — typically from PPU VBlank.
    pub fn nmi<B: CpuBus>(&mut self, bus: &mut B) -> u8 {
        self.push_u16(bus, self.pc);
        self.push(bus, (self.status & !flags::BREAK) | flags::UNUSED);
        self.set_flag(flags::INTERRUPT_DISABLE, true);
        self.pc = self.read_u16(bus, 0xFFFA);
        self.total_cycles += 7;
        7
    }

    /// Trigger a Maskable Interrupt (IRQ) — from APU or Mapper (e.g. MMC3).
    pub fn irq<B: CpuBus>(&mut self, bus: &mut B) -> u8 {
        if self.get_flag(flags::INTERRUPT_DISABLE) {
            return 0;
        }
        self.push_u16(bus, self.pc);
        self.push(bus, (self.status & !flags::BREAK) | flags::UNUSED);
        self.set_flag(flags::INTERRUPT_DISABLE, true);
        self.pc = self.read_u16(bus, 0xFFFE);
        self.total_cycles += 7;
        7
    }

    #[inline]
    fn get_flag(&self, flag: u8) -> bool {
        (self.status & flag) != 0
    }

    #[inline]
    fn set_flag(&mut self, flag: u8, val: bool) {
        if val {
            self.status |= flag;
        } else {
            self.status &= !flag;
        }
    }

    #[inline]
    fn update_zn(&mut self, val: u8) {
        self.set_flag(flags::ZERO, val == 0);
        self.set_flag(flags::NEGATIVE, (val & 0x80) != 0);
    }

    #[inline]
    fn read_u16<B: CpuBus>(&self, bus: &mut B, addr: u16) -> u16 {
        let lo = bus.cpu_read(addr) as u16;
        let hi = bus.cpu_read(addr.wrapping_add(1)) as u16;
        (hi << 8) | lo
    }

    #[inline]
    fn fetch_u8<B: CpuBus>(&mut self, bus: &mut B) -> u8 {
        let val = bus.cpu_read(self.pc);
        self.pc = self.pc.wrapping_add(1);
        val
    }

    #[inline]
    fn fetch_u16<B: CpuBus>(&mut self, bus: &mut B) -> u16 {
        let lo = self.fetch_u8(bus) as u16;
        let hi = self.fetch_u8(bus) as u16;
        (hi << 8) | lo
    }

    #[inline]
    fn push<B: CpuBus>(&mut self, bus: &mut B, val: u8) {
        bus.cpu_write(0x0100 | (self.sp as u16), val);
        self.sp = self.sp.wrapping_sub(1);
    }

    #[inline]
    fn pop<B: CpuBus>(&mut self, bus: &mut B) -> u8 {
        self.sp = self.sp.wrapping_add(1);
        bus.cpu_read(0x0100 | (self.sp as u16))
    }

    #[inline]
    fn push_u16<B: CpuBus>(&mut self, bus: &mut B, val: u16) {
        self.push(bus, (val >> 8) as u8);
        self.push(bus, (val & 0xFF) as u8);
    }

    #[inline]
    fn pop_u16<B: CpuBus>(&mut self, bus: &mut B) -> u16 {
        let lo = self.pop(bus) as u16;
        let hi = self.pop(bus) as u16;
        (hi << 8) | lo
    }

    /// Resolve operand address and return `(address, page_crossed)`.
    fn resolve_addr<B: CpuBus>(&mut self, bus: &mut B, mode: AddrMode) -> (u16, bool) {
        match mode {
            AddrMode::Imm => {
                let addr = self.pc;
                self.pc = self.pc.wrapping_add(1);
                (addr, false)
            }
            AddrMode::Zp0 => (self.fetch_u8(bus) as u16, false),
            AddrMode::Zpx => (self.fetch_u8(bus).wrapping_add(self.x) as u16, false),
            AddrMode::Zpy => (self.fetch_u8(bus).wrapping_add(self.y) as u16, false),
            AddrMode::Rel => {
                let offset = self.fetch_u8(bus) as i8 as i16 as u16;
                let target = self.pc.wrapping_add(offset);
                let crossed = (self.pc & 0xFF00) != (target & 0xFF00);
                (target, crossed)
            }
            AddrMode::Abs => (self.fetch_u16(bus), false),
            AddrMode::Abx => {
                let base = self.fetch_u16(bus);
                let addr = base.wrapping_add(self.x as u16);
                (addr, (base & 0xFF00) != (addr & 0xFF00))
            }
            AddrMode::Aby => {
                let base = self.fetch_u16(bus);
                let addr = base.wrapping_add(self.y as u16);
                (addr, (base & 0xFF00) != (addr & 0xFF00))
            }
            AddrMode::Ind => {
                let ptr = self.fetch_u16(bus);
                // 6502 hardware bug: if ptr is $xxFF, high byte wraps to $xx00
                let lo = bus.cpu_read(ptr) as u16;
                let hi_addr = if (ptr & 0x00FF) == 0x00FF {
                    ptr & 0xFF00
                } else {
                    ptr.wrapping_add(1)
                };
                let hi = bus.cpu_read(hi_addr) as u16;
                ((hi << 8) | lo, false)
            }
            AddrMode::Izx => {
                let zp = self.fetch_u8(bus).wrapping_add(self.x);
                let lo = bus.cpu_read(zp as u16) as u16;
                let hi = bus.cpu_read(zp.wrapping_add(1) as u16) as u16;
                ((hi << 8) | lo, false)
            }
            AddrMode::Izy => {
                let zp = self.fetch_u8(bus);
                let lo = bus.cpu_read(zp as u16) as u16;
                let hi = bus.cpu_read(zp.wrapping_add(1) as u16) as u16;
                let base = (hi << 8) | lo;
                let addr = base.wrapping_add(self.y as u16);
                (addr, (base & 0xFF00) != (addr & 0xFF00))
            }
        }
    }

    fn adc(&mut self, val: u8) {
        let carry = if self.get_flag(flags::CARRY) { 1u16 } else { 0 };
        let sum = (self.a as u16) + (val as u16) + carry;
        let res = (sum & 0xFF) as u8;
        self.set_flag(flags::CARRY, sum > 0xFF);
        self.set_flag(
            flags::OVERFLOW,
            ((!(self.a ^ val) & (self.a ^ res)) & 0x80) != 0,
        );
        self.a = res;
        self.update_zn(self.a);
    }

    fn sbc(&mut self, val: u8) {
        self.adc(!val);
    }

    fn compare(&mut self, reg: u8, val: u8) {
        let diff = reg.wrapping_sub(val);
        self.set_flag(flags::CARRY, reg >= val);
        self.update_zn(diff);
    }

    fn branch<B: CpuBus>(&mut self, bus: &mut B, cond: bool) -> u8 {
        let (target, crossed) = self.resolve_addr(bus, AddrMode::Rel);
        if cond {
            self.pc = target;
            if crossed {
                4
            } else {
                3
            }
        } else {
            2
        }
    }

    /// Execute a single 6502 instruction and return the number of CPU cycles consumed.
    pub fn step<B: CpuBus>(&mut self, bus: &mut B) -> u8 {
        let opcode = self.fetch_u8(bus);
        let cycles = match opcode {
            // ======================== Load / Store ========================
            // LDA
            0xA9 => self.op_lda(bus, AddrMode::Imm, 2, false),
            0xA5 => self.op_lda(bus, AddrMode::Zp0, 3, false),
            0xB5 => self.op_lda(bus, AddrMode::Zpx, 4, false),
            0xAD => self.op_lda(bus, AddrMode::Abs, 4, false),
            0xBD => self.op_lda(bus, AddrMode::Abx, 4, true),
            0xB9 => self.op_lda(bus, AddrMode::Aby, 4, true),
            0xA1 => self.op_lda(bus, AddrMode::Izx, 6, false),
            0xB1 => self.op_lda(bus, AddrMode::Izy, 5, true),

            // LDX
            0xA2 => self.op_ldx(bus, AddrMode::Imm, 2, false),
            0xA6 => self.op_ldx(bus, AddrMode::Zp0, 3, false),
            0xB6 => self.op_ldx(bus, AddrMode::Zpy, 4, false),
            0xAE => self.op_ldx(bus, AddrMode::Abs, 4, false),
            0xBE => self.op_ldx(bus, AddrMode::Aby, 4, true),

            // LDY
            0xA0 => self.op_ldy(bus, AddrMode::Imm, 2, false),
            0xA4 => self.op_ldy(bus, AddrMode::Zp0, 3, false),
            0xB4 => self.op_ldy(bus, AddrMode::Zpx, 4, false),
            0xAC => self.op_ldy(bus, AddrMode::Abs, 4, false),
            0xBC => self.op_ldy(bus, AddrMode::Abx, 4, true),

            // STA
            0x85 => self.op_sta(bus, AddrMode::Zp0, 3),
            0x95 => self.op_sta(bus, AddrMode::Zpx, 4),
            0x8D => self.op_sta(bus, AddrMode::Abs, 4),
            0x9D => self.op_sta(bus, AddrMode::Abx, 5),
            0x99 => self.op_sta(bus, AddrMode::Aby, 5),
            0x81 => self.op_sta(bus, AddrMode::Izx, 6),
            0x91 => self.op_sta(bus, AddrMode::Izy, 6),

            // STX
            0x86 => self.op_stx(bus, AddrMode::Zp0, 3),
            0x96 => self.op_stx(bus, AddrMode::Zpy, 4),
            0x8E => self.op_stx(bus, AddrMode::Abs, 4),

            // STY
            0x84 => self.op_sty(bus, AddrMode::Zp0, 3),
            0x94 => self.op_sty(bus, AddrMode::Zpx, 4),
            0x8C => self.op_sty(bus, AddrMode::Abs, 4),

            // ======================== Register Transfers ========================
            0xAA => {
                // TAX
                self.x = self.a;
                self.update_zn(self.x);
                2
            }
            0xA8 => {
                // TAY
                self.y = self.a;
                self.update_zn(self.y);
                2
            }
            0x8A => {
                // TXA
                self.a = self.x;
                self.update_zn(self.a);
                2
            }
            0x98 => {
                // TYA
                self.a = self.y;
                self.update_zn(self.a);
                2
            }
            0xBA => {
                // TSX
                self.x = self.sp;
                self.update_zn(self.x);
                2
            }
            0x9A => {
                // TXS
                self.sp = self.x;
                2
            }

            // ======================== Stack Operations ========================
            0x48 => {
                // PHA
                self.push(bus, self.a);
                3
            }
            0x08 => {
                // PHP
                self.push(bus, self.status | flags::BREAK | flags::UNUSED);
                3
            }
            0x68 => {
                // PLA
                self.a = self.pop(bus);
                self.update_zn(self.a);
                4
            }
            0x28 => {
                // PLP
                self.status = (self.pop(bus) & !flags::BREAK) | flags::UNUSED;
                4
            }

            // ======================== Logical ========================
            // AND
            0x29 => self.op_and(bus, AddrMode::Imm, 2, false),
            0x25 => self.op_and(bus, AddrMode::Zp0, 3, false),
            0x35 => self.op_and(bus, AddrMode::Zpx, 4, false),
            0x2D => self.op_and(bus, AddrMode::Abs, 4, false),
            0x3D => self.op_and(bus, AddrMode::Abx, 4, true),
            0x39 => self.op_and(bus, AddrMode::Aby, 4, true),
            0x21 => self.op_and(bus, AddrMode::Izx, 6, false),
            0x31 => self.op_and(bus, AddrMode::Izy, 5, true),

            // EOR
            0x49 => self.op_eor(bus, AddrMode::Imm, 2, false),
            0x45 => self.op_eor(bus, AddrMode::Zp0, 3, false),
            0x55 => self.op_eor(bus, AddrMode::Zpx, 4, false),
            0x4D => self.op_eor(bus, AddrMode::Abs, 4, false),
            0x5D => self.op_eor(bus, AddrMode::Abx, 4, true),
            0x59 => self.op_eor(bus, AddrMode::Aby, 4, true),
            0x41 => self.op_eor(bus, AddrMode::Izx, 6, false),
            0x51 => self.op_eor(bus, AddrMode::Izy, 5, true),

            // ORA
            0x09 => self.op_ora(bus, AddrMode::Imm, 2, false),
            0x05 => self.op_ora(bus, AddrMode::Zp0, 3, false),
            0x15 => self.op_ora(bus, AddrMode::Zpx, 4, false),
            0x0D => self.op_ora(bus, AddrMode::Abs, 4, false),
            0x1D => self.op_ora(bus, AddrMode::Abx, 4, true),
            0x19 => self.op_ora(bus, AddrMode::Aby, 4, true),
            0x01 => self.op_ora(bus, AddrMode::Izx, 6, false),
            0x11 => self.op_ora(bus, AddrMode::Izy, 5, true),

            // BIT
            0x24 => self.op_bit(bus, AddrMode::Zp0, 3),
            0x2C => self.op_bit(bus, AddrMode::Abs, 4),

            // ======================== Arithmetic ========================
            // ADC
            0x69 => self.op_adc(bus, AddrMode::Imm, 2, false),
            0x65 => self.op_adc(bus, AddrMode::Zp0, 3, false),
            0x75 => self.op_adc(bus, AddrMode::Zpx, 4, false),
            0x6D => self.op_adc(bus, AddrMode::Abs, 4, false),
            0x7D => self.op_adc(bus, AddrMode::Abx, 4, true),
            0x79 => self.op_adc(bus, AddrMode::Aby, 4, true),
            0x61 => self.op_adc(bus, AddrMode::Izx, 6, false),
            0x71 => self.op_adc(bus, AddrMode::Izy, 5, true),

            // SBC
            0xE9 | 0xEB => self.op_sbc(bus, AddrMode::Imm, 2, false),
            0xE5 => self.op_sbc(bus, AddrMode::Zp0, 3, false),
            0xF5 => self.op_sbc(bus, AddrMode::Zpx, 4, false),
            0xED => self.op_sbc(bus, AddrMode::Abs, 4, false),
            0xFD => self.op_sbc(bus, AddrMode::Abx, 4, true),
            0xF9 => self.op_sbc(bus, AddrMode::Aby, 4, true),
            0xE1 => self.op_sbc(bus, AddrMode::Izx, 6, false),
            0xF1 => self.op_sbc(bus, AddrMode::Izy, 5, true),

            // CMP
            0xC9 => self.op_cmp(bus, AddrMode::Imm, 2, false),
            0xC5 => self.op_cmp(bus, AddrMode::Zp0, 3, false),
            0xD5 => self.op_cmp(bus, AddrMode::Zpx, 4, false),
            0xCD => self.op_cmp(bus, AddrMode::Abs, 4, false),
            0xDD => self.op_cmp(bus, AddrMode::Abx, 4, true),
            0xD9 => self.op_cmp(bus, AddrMode::Aby, 4, true),
            0xC1 => self.op_cmp(bus, AddrMode::Izx, 6, false),
            0xD1 => self.op_cmp(bus, AddrMode::Izy, 5, true),

            // CPX
            0xE0 => self.op_cpx(bus, AddrMode::Imm, 2),
            0xE4 => self.op_cpx(bus, AddrMode::Zp0, 3),
            0xEC => self.op_cpx(bus, AddrMode::Abs, 4),

            // CPY
            0xC0 => self.op_cpy(bus, AddrMode::Imm, 2),
            0xC4 => self.op_cpy(bus, AddrMode::Zp0, 3),
            0xCC => self.op_cpy(bus, AddrMode::Abs, 4),

            // ======================== Increments / Decrements ========================
            // INC
            0xE6 => self.op_inc(bus, AddrMode::Zp0, 5),
            0xF6 => self.op_inc(bus, AddrMode::Zpx, 6),
            0xEE => self.op_inc(bus, AddrMode::Abs, 6),
            0xFE => self.op_inc(bus, AddrMode::Abx, 7),

            // DEC
            0xC6 => self.op_dec(bus, AddrMode::Zp0, 5),
            0xD6 => self.op_dec(bus, AddrMode::Zpx, 6),
            0xCE => self.op_dec(bus, AddrMode::Abs, 6),
            0xDE => self.op_dec(bus, AddrMode::Abx, 7),

            0xE8 => {
                // INX
                self.x = self.x.wrapping_add(1);
                self.update_zn(self.x);
                2
            }
            0xC8 => {
                // INY
                self.y = self.y.wrapping_add(1);
                self.update_zn(self.y);
                2
            }
            0xCA => {
                // DEX
                self.x = self.x.wrapping_sub(1);
                self.update_zn(self.x);
                2
            }
            0x88 => {
                // DEY
                self.y = self.y.wrapping_sub(1);
                self.update_zn(self.y);
                2
            }

            // ======================== Shifts & Rotates ========================
            // ASL
            0x0A => {
                self.set_flag(flags::CARRY, (self.a & 0x80) != 0);
                self.a <<= 1;
                self.update_zn(self.a);
                2
            }
            0x06 => self.op_asl(bus, AddrMode::Zp0, 5),
            0x16 => self.op_asl(bus, AddrMode::Zpx, 6),
            0x0E => self.op_asl(bus, AddrMode::Abs, 6),
            0x1E => self.op_asl(bus, AddrMode::Abx, 7),

            // LSR
            0x4A => {
                self.set_flag(flags::CARRY, (self.a & 0x01) != 0);
                self.a >>= 1;
                self.update_zn(self.a);
                2
            }
            0x46 => self.op_lsr(bus, AddrMode::Zp0, 5),
            0x56 => self.op_lsr(bus, AddrMode::Zpx, 6),
            0x4E => self.op_lsr(bus, AddrMode::Abs, 6),
            0x5E => self.op_lsr(bus, AddrMode::Abx, 7),

            // ROL
            0x2A => {
                let old_c = if self.get_flag(flags::CARRY) { 1 } else { 0 };
                self.set_flag(flags::CARRY, (self.a & 0x80) != 0);
                self.a = (self.a << 1) | old_c;
                self.update_zn(self.a);
                2
            }
            0x26 => self.op_rol(bus, AddrMode::Zp0, 5),
            0x36 => self.op_rol(bus, AddrMode::Zpx, 6),
            0x2E => self.op_rol(bus, AddrMode::Abs, 6),
            0x3E => self.op_rol(bus, AddrMode::Abx, 7),

            // ROR
            0x6A => {
                let old_c = if self.get_flag(flags::CARRY) { 0x80 } else { 0 };
                self.set_flag(flags::CARRY, (self.a & 0x01) != 0);
                self.a = (self.a >> 1) | old_c;
                self.update_zn(self.a);
                2
            }
            0x66 => self.op_ror(bus, AddrMode::Zp0, 5),
            0x76 => self.op_ror(bus, AddrMode::Zpx, 6),
            0x6E => self.op_ror(bus, AddrMode::Abs, 6),
            0x7E => self.op_ror(bus, AddrMode::Abx, 7),

            // ======================== Jumps & Calls ========================
            0x4C => {
                // JMP Absolute
                let (addr, _) = self.resolve_addr(bus, AddrMode::Abs);
                self.pc = addr;
                3
            }
            0x6C => {
                // JMP Indirect
                let (addr, _) = self.resolve_addr(bus, AddrMode::Ind);
                self.pc = addr;
                5
            }
            0x20 => {
                // JSR
                let (addr, _) = self.resolve_addr(bus, AddrMode::Abs);
                self.push_u16(bus, self.pc.wrapping_sub(1));
                self.pc = addr;
                6
            }
            0x60 => {
                // RTS
                self.pc = self.pop_u16(bus).wrapping_add(1);
                6
            }
            0x40 => {
                // RTI
                self.status = (self.pop(bus) & !flags::BREAK) | flags::UNUSED;
                self.pc = self.pop_u16(bus);
                6
            }

            // ======================== Branches ========================
            0x90 => self.branch(bus, !self.get_flag(flags::CARRY)), // BCC
            0xB0 => self.branch(bus, self.get_flag(flags::CARRY)),  // BCS
            0xF0 => self.branch(bus, self.get_flag(flags::ZERO)),   // BEQ
            0x30 => self.branch(bus, self.get_flag(flags::NEGATIVE)), // BMI
            0xD0 => self.branch(bus, !self.get_flag(flags::ZERO)),  // BNE
            0x10 => self.branch(bus, !self.get_flag(flags::NEGATIVE)), // BPL
            0x50 => self.branch(bus, !self.get_flag(flags::OVERFLOW)), // BVC
            0x70 => self.branch(bus, self.get_flag(flags::OVERFLOW)), // BVS

            // ======================== Status Flags ========================
            0x18 => {
                self.set_flag(flags::CARRY, false);
                2
            }
            0xD8 => {
                self.set_flag(flags::DECIMAL, false);
                2
            }
            0x58 => {
                self.set_flag(flags::INTERRUPT_DISABLE, false);
                2
            }
            0xB8 => {
                self.set_flag(flags::OVERFLOW, false);
                2
            }
            0x38 => {
                self.set_flag(flags::CARRY, true);
                2
            }
            0xF8 => {
                self.set_flag(flags::DECIMAL, true);
                2
            }
            0x78 => {
                self.set_flag(flags::INTERRUPT_DISABLE, true);
                2
            }

            // ======================== System ========================
            0x00 => {
                // BRK
                self.pc = self.pc.wrapping_add(1);
                self.push_u16(bus, self.pc);
                self.push(bus, self.status | flags::BREAK | flags::UNUSED);
                self.set_flag(flags::INTERRUPT_DISABLE, true);
                self.pc = self.read_u16(bus, 0xFFFE);
                7
            }
            0xEA => 2, // NOP

            // ======================== Common Unofficial Opcodes ========================
            // Unofficial 1-byte NOPs
            0x1A | 0x3A | 0x5A | 0x7A | 0xDA | 0xFA => 2,
            // Unofficial 2-byte immediate NOPs (SKB)
            0x80 | 0x82 | 0x89 | 0xC2 | 0xE2 => {
                let _ = self.fetch_u8(bus);
                2
            }
            // Unofficial Zero-page NOPs
            0x04 | 0x44 | 0x64 => {
                let _ = self.resolve_addr(bus, AddrMode::Zp0);
                3
            }
            // Unofficial Zero-page,X NOPs
            0x14 | 0x34 | 0x54 | 0x74 | 0xD4 | 0xF4 => {
                let _ = self.resolve_addr(bus, AddrMode::Zpx);
                4
            }
            // Unofficial Absolute NOP
            0x0C => {
                let _ = self.resolve_addr(bus, AddrMode::Abs);
                4
            }
            // Unofficial Absolute,X NOPs
            0x1C | 0x3C | 0x5C | 0x7C | 0xDC | 0xFC => {
                let (_, crossed) = self.resolve_addr(bus, AddrMode::Abx);
                4 + if crossed { 1 } else { 0 }
            }
            // LAX (LDA + LDX)
            0xA7 => self.op_lax(bus, AddrMode::Zp0, 3, false),
            0xB7 => self.op_lax(bus, AddrMode::Zpy, 4, false),
            0xAF => self.op_lax(bus, AddrMode::Abs, 4, false),
            0xBF => self.op_lax(bus, AddrMode::Aby, 4, true),
            0xA3 => self.op_lax(bus, AddrMode::Izx, 6, false),
            0xB3 => self.op_lax(bus, AddrMode::Izy, 5, true),

            // SAX (Store A & X)
            0x87 => self.op_sax(bus, AddrMode::Zp0, 3),
            0x97 => self.op_sax(bus, AddrMode::Zpy, 4),
            0x8F => self.op_sax(bus, AddrMode::Abs, 4),
            0x83 => self.op_sax(bus, AddrMode::Izx, 6),

            // DCP (DEC + CMP)
            0xC7 => self.op_dcp(bus, AddrMode::Zp0, 5),
            0xD7 => self.op_dcp(bus, AddrMode::Zpx, 6),
            0xCF => self.op_dcp(bus, AddrMode::Abs, 6),
            0xDF => self.op_dcp(bus, AddrMode::Abx, 7),
            0xDB => self.op_dcp(bus, AddrMode::Aby, 7),
            0xC3 => self.op_dcp(bus, AddrMode::Izx, 8),
            0xD3 => self.op_dcp(bus, AddrMode::Izy, 8),

            // ISB / ISC (INC + SBC)
            0xE7 => self.op_isb(bus, AddrMode::Zp0, 5),
            0xF7 => self.op_isb(bus, AddrMode::Zpx, 6),
            0xEF => self.op_isb(bus, AddrMode::Abs, 6),
            0xFF => self.op_isb(bus, AddrMode::Abx, 7),
            0xFB => self.op_isb(bus, AddrMode::Aby, 7),
            0xE3 => self.op_isb(bus, AddrMode::Izx, 8),
            0xF3 => self.op_isb(bus, AddrMode::Izy, 8),

            // SLO (ASL + ORA)
            0x07 => self.op_slo(bus, AddrMode::Zp0, 5),
            0x17 => self.op_slo(bus, AddrMode::Zpx, 6),
            0x0F => self.op_slo(bus, AddrMode::Abs, 6),
            0x1F => self.op_slo(bus, AddrMode::Abx, 7),
            0x1B => self.op_slo(bus, AddrMode::Aby, 7),
            0x03 => self.op_slo(bus, AddrMode::Izx, 8),
            0x13 => self.op_slo(bus, AddrMode::Izy, 8),

            // RLA (ROL + AND)
            0x27 => self.op_rla(bus, AddrMode::Zp0, 5),
            0x37 => self.op_rla(bus, AddrMode::Zpx, 6),
            0x2F => self.op_rla(bus, AddrMode::Abs, 6),
            0x3F => self.op_rla(bus, AddrMode::Abx, 7),
            0x3B => self.op_rla(bus, AddrMode::Aby, 7),
            0x23 => self.op_rla(bus, AddrMode::Izx, 8),
            0x33 => self.op_rla(bus, AddrMode::Izy, 8),

            // SRE (LSR + EOR)
            0x47 => self.op_sre(bus, AddrMode::Zp0, 5),
            0x57 => self.op_sre(bus, AddrMode::Zpx, 6),
            0x4F => self.op_sre(bus, AddrMode::Abs, 6),
            0x5F => self.op_sre(bus, AddrMode::Abx, 7),
            0x5B => self.op_sre(bus, AddrMode::Aby, 7),
            0x43 => self.op_sre(bus, AddrMode::Izx, 8),
            0x53 => self.op_sre(bus, AddrMode::Izy, 8),

            // RRA (ROR + ADC)
            0x67 => self.op_rra(bus, AddrMode::Zp0, 5),
            0x77 => self.op_rra(bus, AddrMode::Zpx, 6),
            0x6F => self.op_rra(bus, AddrMode::Abs, 6),
            0x7F => self.op_rra(bus, AddrMode::Abx, 7),
            0x7B => self.op_rra(bus, AddrMode::Aby, 7),
            0x63 => self.op_rra(bus, AddrMode::Izx, 8),
            0x73 => self.op_rra(bus, AddrMode::Izy, 8),

            // Any other rare undocumented opcode: treat as 2-cycle NOP
            _ => 2,
        };

        self.total_cycles += cycles as u64;
        cycles
    }

    // ======================== Opcode Helpers ========================
    fn op_lda<B: CpuBus>(&mut self, bus: &mut B, mode: AddrMode, base: u8, page_pen: bool) -> u8 {
        let (addr, crossed) = self.resolve_addr(bus, mode);
        self.a = bus.cpu_read(addr);
        self.update_zn(self.a);
        base + if page_pen && crossed { 1 } else { 0 }
    }

    fn op_ldx<B: CpuBus>(&mut self, bus: &mut B, mode: AddrMode, base: u8, page_pen: bool) -> u8 {
        let (addr, crossed) = self.resolve_addr(bus, mode);
        self.x = bus.cpu_read(addr);
        self.update_zn(self.x);
        base + if page_pen && crossed { 1 } else { 0 }
    }

    fn op_ldy<B: CpuBus>(&mut self, bus: &mut B, mode: AddrMode, base: u8, page_pen: bool) -> u8 {
        let (addr, crossed) = self.resolve_addr(bus, mode);
        self.y = bus.cpu_read(addr);
        self.update_zn(self.y);
        base + if page_pen && crossed { 1 } else { 0 }
    }

    fn op_sta<B: CpuBus>(&mut self, bus: &mut B, mode: AddrMode, base: u8) -> u8 {
        let (addr, _) = self.resolve_addr(bus, mode);
        bus.cpu_write(addr, self.a);
        base
    }

    fn op_stx<B: CpuBus>(&mut self, bus: &mut B, mode: AddrMode, base: u8) -> u8 {
        let (addr, _) = self.resolve_addr(bus, mode);
        bus.cpu_write(addr, self.x);
        base
    }

    fn op_sty<B: CpuBus>(&mut self, bus: &mut B, mode: AddrMode, base: u8) -> u8 {
        let (addr, _) = self.resolve_addr(bus, mode);
        bus.cpu_write(addr, self.y);
        base
    }

    fn op_and<B: CpuBus>(&mut self, bus: &mut B, mode: AddrMode, base: u8, page_pen: bool) -> u8 {
        let (addr, crossed) = self.resolve_addr(bus, mode);
        self.a &= bus.cpu_read(addr);
        self.update_zn(self.a);
        base + if page_pen && crossed { 1 } else { 0 }
    }

    fn op_eor<B: CpuBus>(&mut self, bus: &mut B, mode: AddrMode, base: u8, page_pen: bool) -> u8 {
        let (addr, crossed) = self.resolve_addr(bus, mode);
        self.a ^= bus.cpu_read(addr);
        self.update_zn(self.a);
        base + if page_pen && crossed { 1 } else { 0 }
    }

    fn op_ora<B: CpuBus>(&mut self, bus: &mut B, mode: AddrMode, base: u8, page_pen: bool) -> u8 {
        let (addr, crossed) = self.resolve_addr(bus, mode);
        self.a |= bus.cpu_read(addr);
        self.update_zn(self.a);
        base + if page_pen && crossed { 1 } else { 0 }
    }

    fn op_bit<B: CpuBus>(&mut self, bus: &mut B, mode: AddrMode, base: u8) -> u8 {
        let (addr, _) = self.resolve_addr(bus, mode);
        let val = bus.cpu_read(addr);
        self.set_flag(flags::ZERO, (self.a & val) == 0);
        self.set_flag(flags::OVERFLOW, (val & 0x40) != 0);
        self.set_flag(flags::NEGATIVE, (val & 0x80) != 0);
        base
    }

    fn op_adc<B: CpuBus>(&mut self, bus: &mut B, mode: AddrMode, base: u8, page_pen: bool) -> u8 {
        let (addr, crossed) = self.resolve_addr(bus, mode);
        let val = bus.cpu_read(addr);
        self.adc(val);
        base + if page_pen && crossed { 1 } else { 0 }
    }

    fn op_sbc<B: CpuBus>(&mut self, bus: &mut B, mode: AddrMode, base: u8, page_pen: bool) -> u8 {
        let (addr, crossed) = self.resolve_addr(bus, mode);
        let val = bus.cpu_read(addr);
        self.sbc(val);
        base + if page_pen && crossed { 1 } else { 0 }
    }

    fn op_cmp<B: CpuBus>(&mut self, bus: &mut B, mode: AddrMode, base: u8, page_pen: bool) -> u8 {
        let (addr, crossed) = self.resolve_addr(bus, mode);
        let val = bus.cpu_read(addr);
        self.compare(self.a, val);
        base + if page_pen && crossed { 1 } else { 0 }
    }

    fn op_cpx<B: CpuBus>(&mut self, bus: &mut B, mode: AddrMode, base: u8) -> u8 {
        let (addr, _) = self.resolve_addr(bus, mode);
        let val = bus.cpu_read(addr);
        self.compare(self.x, val);
        base
    }

    fn op_cpy<B: CpuBus>(&mut self, bus: &mut B, mode: AddrMode, base: u8) -> u8 {
        let (addr, _) = self.resolve_addr(bus, mode);
        let val = bus.cpu_read(addr);
        self.compare(self.y, val);
        base
    }

    fn op_inc<B: CpuBus>(&mut self, bus: &mut B, mode: AddrMode, base: u8) -> u8 {
        let (addr, _) = self.resolve_addr(bus, mode);
        let val = bus.cpu_read(addr).wrapping_add(1);
        bus.cpu_write(addr, val);
        self.update_zn(val);
        base
    }

    fn op_dec<B: CpuBus>(&mut self, bus: &mut B, mode: AddrMode, base: u8) -> u8 {
        let (addr, _) = self.resolve_addr(bus, mode);
        let val = bus.cpu_read(addr).wrapping_sub(1);
        bus.cpu_write(addr, val);
        self.update_zn(val);
        base
    }

    fn op_asl<B: CpuBus>(&mut self, bus: &mut B, mode: AddrMode, base: u8) -> u8 {
        let (addr, _) = self.resolve_addr(bus, mode);
        let mut val = bus.cpu_read(addr);
        self.set_flag(flags::CARRY, (val & 0x80) != 0);
        val <<= 1;
        bus.cpu_write(addr, val);
        self.update_zn(val);
        base
    }

    fn op_lsr<B: CpuBus>(&mut self, bus: &mut B, mode: AddrMode, base: u8) -> u8 {
        let (addr, _) = self.resolve_addr(bus, mode);
        let mut val = bus.cpu_read(addr);
        self.set_flag(flags::CARRY, (val & 0x01) != 0);
        val >>= 1;
        bus.cpu_write(addr, val);
        self.update_zn(val);
        base
    }

    fn op_rol<B: CpuBus>(&mut self, bus: &mut B, mode: AddrMode, base: u8) -> u8 {
        let (addr, _) = self.resolve_addr(bus, mode);
        let val = bus.cpu_read(addr);
        let old_c = if self.get_flag(flags::CARRY) { 1 } else { 0 };
        self.set_flag(flags::CARRY, (val & 0x80) != 0);
        let res = (val << 1) | old_c;
        bus.cpu_write(addr, res);
        self.update_zn(res);
        base
    }

    fn op_ror<B: CpuBus>(&mut self, bus: &mut B, mode: AddrMode, base: u8) -> u8 {
        let (addr, _) = self.resolve_addr(bus, mode);
        let val = bus.cpu_read(addr);
        let old_c = if self.get_flag(flags::CARRY) { 0x80 } else { 0 };
        self.set_flag(flags::CARRY, (val & 0x01) != 0);
        let res = (val >> 1) | old_c;
        bus.cpu_write(addr, res);
        self.update_zn(res);
        base
    }

    // Unofficial helpers
    fn op_lax<B: CpuBus>(&mut self, bus: &mut B, mode: AddrMode, base: u8, page_pen: bool) -> u8 {
        let (addr, crossed) = self.resolve_addr(bus, mode);
        let val = bus.cpu_read(addr);
        self.a = val;
        self.x = val;
        self.update_zn(val);
        base + if page_pen && crossed { 1 } else { 0 }
    }

    fn op_sax<B: CpuBus>(&mut self, bus: &mut B, mode: AddrMode, base: u8) -> u8 {
        let (addr, _) = self.resolve_addr(bus, mode);
        bus.cpu_write(addr, self.a & self.x);
        base
    }

    fn op_dcp<B: CpuBus>(&mut self, bus: &mut B, mode: AddrMode, base: u8) -> u8 {
        let (addr, _) = self.resolve_addr(bus, mode);
        let val = bus.cpu_read(addr).wrapping_sub(1);
        bus.cpu_write(addr, val);
        self.compare(self.a, val);
        base
    }

    fn op_isb<B: CpuBus>(&mut self, bus: &mut B, mode: AddrMode, base: u8) -> u8 {
        let (addr, _) = self.resolve_addr(bus, mode);
        let val = bus.cpu_read(addr).wrapping_add(1);
        bus.cpu_write(addr, val);
        self.sbc(val);
        base
    }

    fn op_slo<B: CpuBus>(&mut self, bus: &mut B, mode: AddrMode, base: u8) -> u8 {
        let (addr, _) = self.resolve_addr(bus, mode);
        let mut val = bus.cpu_read(addr);
        self.set_flag(flags::CARRY, (val & 0x80) != 0);
        val <<= 1;
        bus.cpu_write(addr, val);
        self.a |= val;
        self.update_zn(self.a);
        base
    }

    fn op_rla<B: CpuBus>(&mut self, bus: &mut B, mode: AddrMode, base: u8) -> u8 {
        let (addr, _) = self.resolve_addr(bus, mode);
        let val = bus.cpu_read(addr);
        let old_c = if self.get_flag(flags::CARRY) { 1 } else { 0 };
        self.set_flag(flags::CARRY, (val & 0x80) != 0);
        let res = (val << 1) | old_c;
        bus.cpu_write(addr, res);
        self.a &= res;
        self.update_zn(self.a);
        base
    }

    fn op_sre<B: CpuBus>(&mut self, bus: &mut B, mode: AddrMode, base: u8) -> u8 {
        let (addr, _) = self.resolve_addr(bus, mode);
        let mut val = bus.cpu_read(addr);
        self.set_flag(flags::CARRY, (val & 0x01) != 0);
        val >>= 1;
        bus.cpu_write(addr, val);
        self.a ^= val;
        self.update_zn(self.a);
        base
    }

    fn op_rra<B: CpuBus>(&mut self, bus: &mut B, mode: AddrMode, base: u8) -> u8 {
        let (addr, _) = self.resolve_addr(bus, mode);
        let val = bus.cpu_read(addr);
        let old_c = if self.get_flag(flags::CARRY) { 0x80 } else { 0 };
        self.set_flag(flags::CARRY, (val & 0x01) != 0);
        let res = (val >> 1) | old_c;
        bus.cpu_write(addr, res);
        self.adc(res);
        base
    }
}
