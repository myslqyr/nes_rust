use std::collections::HashMap;

#[derive(Clone, Copy)]
enum FixupKind {
    Abs16,
    Rel8,
    Lo8,
    Hi8,
}

struct Fixup {
    pos: usize,
    label: String,
    kind: FixupKind,
}

/// Ergonomic single-pass + fixup 6502 macro assembler for building NES-OS in pure Rust.
pub struct Asm6502 {
    origin: u16,
    buf: Vec<u8>,
    labels: HashMap<String, u16>,
    fixups: Vec<Fixup>,
}

impl Asm6502 {
    pub fn new(origin: u16) -> Self {
        Self {
            origin,
            buf: Vec::with_capacity(4096),
            labels: HashMap::new(),
            fixups: Vec::new(),
        }
    }

    pub fn pc(&self) -> u16 {
        self.origin.wrapping_add(self.buf.len() as u16)
    }

    pub fn label(&mut self, name: &str) {
        let addr = self.pc();
        if self.labels.insert(name.to_string(), addr).is_some() {
            panic!("Duplicate 6502 label: {}", name);
        }
    }

    pub fn label_addr(&self, name: &str) -> u16 {
        *self
            .labels
            .get(name)
            .unwrap_or_else(|| panic!("Undefined 6502 label: {}", name))
    }

    pub fn byte(&mut self, b: u8) {
        self.buf.push(b);
    }

    pub fn bytes(&mut self, slice: &[u8]) {
        self.buf.extend_from_slice(slice);
    }

    pub fn word(&mut self, w: u16) {
        self.buf.push((w & 0xFF) as u8);
        self.buf.push((w >> 8) as u8);
    }

    pub fn word_lbl(&mut self, label: &str) {
        let pos = self.buf.len();
        self.buf.push(0);
        self.buf.push(0);
        self.fixups.push(Fixup {
            pos,
            label: label.to_string(),
            kind: FixupKind::Abs16,
        });
    }

    pub fn ascii_z(&mut self, s: &str) {
        self.buf.extend_from_slice(s.as_bytes());
        self.buf.push(0);
    }

    fn emit_abs(&mut self, op: u8, addr: u16) {
        self.byte(op);
        self.word(addr);
    }

    fn emit_abs_lbl(&mut self, op: u8, label: &str) {
        self.byte(op);
        self.word_lbl(label);
    }

    fn emit_rel_lbl(&mut self, op: u8, label: &str) {
        self.byte(op);
        let pos = self.buf.len();
        self.byte(0);
        self.fixups.push(Fixup {
            pos,
            label: label.to_string(),
            kind: FixupKind::Rel8,
        });
    }

    fn emit_imm_lo(&mut self, op: u8, label: &str) {
        self.byte(op);
        let pos = self.buf.len();
        self.byte(0);
        self.fixups.push(Fixup {
            pos,
            label: label.to_string(),
            kind: FixupKind::Lo8,
        });
    }

    fn emit_imm_hi(&mut self, op: u8, label: &str) {
        self.byte(op);
        let pos = self.buf.len();
        self.byte(0);
        self.fixups.push(Fixup {
            pos,
            label: label.to_string(),
            kind: FixupKind::Hi8,
        });
    }

    // ==================== Instructions ====================
    pub fn lda_imm(&mut self, v: u8) { self.bytes(&[0xA9, v]); }
    pub fn lda_lo(&mut self, lbl: &str) { self.emit_imm_lo(0xA9, lbl); }
    pub fn lda_hi(&mut self, lbl: &str) { self.emit_imm_hi(0xA9, lbl); }
    pub fn lda_zp(&mut self, z: u8) { self.bytes(&[0xA5, z]); }
    pub fn lda_zpx(&mut self, z: u8) { self.bytes(&[0xB5, z]); }
    pub fn lda_abs(&mut self, a: u16) { self.emit_abs(0xAD, a); }
    pub fn lda_abx(&mut self, a: u16) { self.emit_abs(0xBD, a); }
    pub fn lda_abx_lbl(&mut self, lbl: &str) { self.emit_abs_lbl(0xBD, lbl); }
    pub fn lda_aby(&mut self, a: u16) { self.emit_abs(0xB9, a); }
    pub fn lda_izy(&mut self, z: u8) { self.bytes(&[0xB1, z]); }

    pub fn ldx_imm(&mut self, v: u8) { self.bytes(&[0xA2, v]); }
    pub fn ldx_zp(&mut self, z: u8) { self.bytes(&[0xA6, z]); }
    pub fn ldx_abs(&mut self, a: u16) { self.emit_abs(0xAE, a); }

    pub fn ldy_imm(&mut self, v: u8) { self.bytes(&[0xA0, v]); }
    pub fn ldy_zp(&mut self, z: u8) { self.bytes(&[0xA4, z]); }
    pub fn ldy_abs(&mut self, a: u16) { self.emit_abs(0xAC, a); }

    pub fn sta_zp(&mut self, z: u8) { self.bytes(&[0x85, z]); }
    pub fn sta_zpx(&mut self, z: u8) { self.bytes(&[0x95, z]); }
    pub fn sta_abs(&mut self, a: u16) { self.emit_abs(0x8D, a); }
    pub fn sta_abx(&mut self, a: u16) { self.emit_abs(0x9D, a); }
    pub fn sta_aby(&mut self, a: u16) { self.emit_abs(0x99, a); }
    pub fn sta_izy(&mut self, z: u8) { self.bytes(&[0x91, z]); }

    pub fn stx_zp(&mut self, z: u8) { self.bytes(&[0x86, z]); }
    pub fn stx_abs(&mut self, a: u16) { self.emit_abs(0x8E, a); }

    pub fn sty_zp(&mut self, z: u8) { self.bytes(&[0x84, z]); }
    pub fn sty_abs(&mut self, a: u16) { self.emit_abs(0x8C, a); }

    pub fn tax(&mut self) { self.byte(0xAA); }
    pub fn tay(&mut self) { self.byte(0xA8); }
    pub fn txa(&mut self) { self.byte(0x8A); }
    pub fn tya(&mut self) { self.byte(0x98); }
    pub fn tsx(&mut self) { self.byte(0xBA); }
    pub fn txs(&mut self) { self.byte(0x9A); }

    pub fn pha(&mut self) { self.byte(0x48); }
    pub fn pla(&mut self) { self.byte(0x68); }
    pub fn php(&mut self) { self.byte(0x08); }
    pub fn plp(&mut self) { self.byte(0x28); }

    pub fn and_imm(&mut self, v: u8) { self.bytes(&[0x29, v]); }
    pub fn and_zp(&mut self, z: u8) { self.bytes(&[0x25, z]); }
    pub fn ora_imm(&mut self, v: u8) { self.bytes(&[0x09, v]); }
    pub fn ora_zp(&mut self, z: u8) { self.bytes(&[0x05, z]); }
    pub fn eor_imm(&mut self, v: u8) { self.bytes(&[0x49, v]); }
    pub fn eor_zp(&mut self, z: u8) { self.bytes(&[0x45, z]); }
    pub fn bit_abs(&mut self, a: u16) { self.emit_abs(0x2C, a); }

    pub fn adc_imm(&mut self, v: u8) { self.bytes(&[0x69, v]); }
    pub fn adc_zp(&mut self, z: u8) { self.bytes(&[0x65, z]); }
    pub fn sbc_imm(&mut self, v: u8) { self.bytes(&[0xE9, v]); }
    pub fn sbc_zp(&mut self, z: u8) { self.bytes(&[0xE5, z]); }

    pub fn cmp_imm(&mut self, v: u8) { self.bytes(&[0xC9, v]); }
    pub fn cmp_zp(&mut self, z: u8) { self.bytes(&[0xC5, z]); }
    pub fn cmp_abs(&mut self, a: u16) { self.emit_abs(0xCD, a); }
    pub fn cmp_abx(&mut self, a: u16) { self.emit_abs(0xDD, a); }
    pub fn cpx_imm(&mut self, v: u8) { self.bytes(&[0xE0, v]); }
    pub fn cpy_imm(&mut self, v: u8) { self.bytes(&[0xC0, v]); }

    pub fn inc_zp(&mut self, z: u8) { self.bytes(&[0xE6, z]); }
    pub fn inc_abs(&mut self, a: u16) { self.emit_abs(0xEE, a); }
    pub fn inc_abx(&mut self, a: u16) { self.emit_abs(0xFE, a); }
    pub fn dec_zp(&mut self, z: u8) { self.bytes(&[0xC6, z]); }
    pub fn inx(&mut self) { self.byte(0xE8); }
    pub fn iny(&mut self) { self.byte(0xC8); }
    pub fn dex(&mut self) { self.byte(0xCA); }
    pub fn dey(&mut self) { self.byte(0x88); }

    pub fn asl_a(&mut self) { self.byte(0x0A); }
    pub fn lsr_a(&mut self) { self.byte(0x4A); }
    pub fn rol_a(&mut self) { self.byte(0x2A); }
    pub fn ror_a(&mut self) { self.byte(0x6A); }

    pub fn clc(&mut self) { self.byte(0x18); }
    pub fn sec(&mut self) { self.byte(0x38); }
    pub fn sei(&mut self) { self.byte(0x78); }
    pub fn cli(&mut self) { self.byte(0x58); }
    pub fn cld(&mut self) { self.byte(0xD8); }
    pub fn nop(&mut self) { self.byte(0xEA); }

    pub fn jmp(&mut self, lbl: &str) { self.emit_abs_lbl(0x4C, lbl); }
    pub fn jsr(&mut self, lbl: &str) { self.emit_abs_lbl(0x20, lbl); }
    pub fn rts(&mut self) { self.byte(0x60); }
    pub fn rti(&mut self) { self.byte(0x40); }

    pub fn bcc(&mut self, lbl: &str) { self.emit_rel_lbl(0x90, lbl); }
    pub fn bcs(&mut self, lbl: &str) { self.emit_rel_lbl(0xB0, lbl); }
    pub fn beq(&mut self, lbl: &str) { self.emit_rel_lbl(0xF0, lbl); }
    pub fn bne(&mut self, lbl: &str) { self.emit_rel_lbl(0xD0, lbl); }
    pub fn bmi(&mut self, lbl: &str) { self.emit_rel_lbl(0x30, lbl); }
    pub fn bpl(&mut self, lbl: &str) { self.emit_rel_lbl(0x10, lbl); }

    /// Resolve all label references and return the assembled machine code bytes.
    pub fn finish(&mut self) -> Vec<u8> {
        for f in &self.fixups {
            let target = *self
                .labels
                .get(&f.label)
                .unwrap_or_else(|| panic!("Undefined 6502 label: {}", f.label));
            match f.kind {
                FixupKind::Abs16 => {
                    self.buf[f.pos] = (target & 0xFF) as u8;
                    self.buf[f.pos + 1] = (target >> 8) as u8;
                }
                FixupKind::Rel8 => {
                    let next_pc = self.origin.wrapping_add((f.pos + 1) as u16);
                    let delta = (target as i32) - (next_pc as i32);
                    if !(-128..=127).contains(&delta) {
                        panic!(
                            "6502 branch out of range to '{}' (delta={})",
                            f.label, delta
                        );
                    }
                    self.buf[f.pos] = delta as i8 as u8;
                }
                FixupKind::Lo8 => self.buf[f.pos] = (target & 0xFF) as u8,
                FixupKind::Hi8 => self.buf[f.pos] = (target >> 8) as u8,
            }
        }
        self.buf.clone()
    }
}
