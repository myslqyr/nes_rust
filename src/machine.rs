use crate::cartridge::Cartridge;
use crate::nes::Nes;
use crate::peripherals::SlotRequest;
use std::path::{Path, PathBuf};

pub struct GameSlot {
    pub name: String,
    pub nes: Nes,
}

/// Multi-slot Retro-NES Computer motherboard.
/// - Slot 0: Resident 6502 NES-OS with Keyboard, VirtualDisk, and SlotController MMIO.
/// - Slots 1..=N: Dynamically allocated hardware NES instances running `.nes` games
///   (can be launched, suspended via F12, resumed via `fg <n>`, or killed via `kill s<n>`).
pub struct Machine {
    pub os: Nes,
    pub game_slots: Vec<Option<GameSlot>>,
    /// 0 = OS active, 1..=N = game slot active
    pub active_slot: usize,
}

impl Machine {
    pub fn new(os_cart: Cartridge) -> Self {
        let mut m = Self {
            os: Nes::new(os_cart),
            game_slots: Vec::new(),
            active_slot: 0,
        };
        m.refresh_slot_info();
        m
    }

    pub fn set_disk_dirs(&mut self, rom_dir: PathBuf, disk_dir: PathBuf) {
        self.os.bus.peripherals.disk.rom_dir = rom_dir;
        self.os.bus.peripherals.disk.disk_dir = disk_dir;
    }

    pub fn is_os_active(&self) -> bool {
        self.active_slot == 0
    }

    fn get_slot(&self, slot_num: usize) -> Option<&GameSlot> {
        if slot_num == 0 {
            return None;
        }
        self.game_slots.get(slot_num - 1).and_then(|s| s.as_ref())
    }

    fn get_slot_mut(&mut self, slot_num: usize) -> Option<&mut GameSlot> {
        if slot_num == 0 {
            return None;
        }
        self.game_slots
            .get_mut(slot_num - 1)
            .and_then(|s| s.as_mut())
    }

    pub fn active_title(&self) -> String {
        if self.active_slot == 0 {
            "NES-OS v0.1 (Retro Computer)".to_string()
        } else if let Some(slot) = self.get_slot(self.active_slot) {
            format!(
                "Slot {} — {} (F12: Return to OS)",
                self.active_slot, slot.name
            )
        } else {
            "NES-OS v0.1".to_string()
        }
    }

    /// Launch a `.nes` file into the first free slot (or allocate a new slot) and switch focus to it.
    pub fn launch_rom_path<P: AsRef<Path>>(&mut self, path: P) -> Result<usize, String> {
        let path_ref = path.as_ref();
        let cart = Cartridge::from_file(path_ref)?;
        let display_name = path_ref
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| path_ref.to_string_lossy().to_string());

        let new_slot = GameSlot {
            name: display_name,
            nes: Nes::new(cart),
        };

        let slot_idx = if let Some(free_idx) = self.game_slots.iter().position(|s| s.is_none()) {
            self.game_slots[free_idx] = Some(new_slot);
            free_idx
        } else {
            // Keep slot numbers within u8 range (1..=255) for 8-bit MMIO addressing
            if self.game_slots.len() >= 255 {
                return Err("Maximum of 255 concurrent game slots reached".to_string());
            }
            self.game_slots.push(Some(new_slot));
            self.game_slots.len() - 1
        };

        let slot_num = slot_idx + 1;
        self.active_slot = slot_num;
        self.refresh_slot_info();
        Ok(slot_num)
    }

    /// Suspend the currently running game (preserving full CPU/PPU/APU/RAM state) and return to OS.
    pub fn suspend_to_os(&mut self) -> bool {
        if self.active_slot != 0 {
            self.active_slot = 0;
            self.refresh_slot_info();
            true
        } else {
            false
        }
    }

    pub fn reset_active(&mut self) {
        if self.active_slot == 0 {
            self.os.reset();
        } else if let Some(slot) = self.get_slot_mut(self.active_slot) {
            slot.nes.reset();
        }
    }

    pub fn active_nes(&self) -> &Nes {
        if let Some(slot) = self.get_slot(self.active_slot) {
            &slot.nes
        } else {
            &self.os
        }
    }

    pub fn active_nes_mut(&mut self) -> &mut Nes {
        let slot_num = self.active_slot;
        if slot_num >= 1
            && self
                .game_slots
                .get(slot_num - 1)
                .and_then(|s| s.as_ref())
                .is_some()
        {
            &mut self.game_slots[slot_num - 1].as_mut().unwrap().nes
        } else {
            &mut self.os
        }
    }

    pub fn framebuffer(&self) -> &[u8] {
        self.active_nes().framebuffer()
    }

    pub fn drain_audio_samples(&mut self) -> Vec<f32> {
        self.active_nes_mut().drain_audio_samples()
    }

    /// Refresh the text listing exposed via SlotController ($5023) for the OS `ps` command.
    pub fn refresh_slot_info(&mut self) {
        let mut out = String::new();
        for (i, slot) in self.game_slots.iter().enumerate() {
            if let Some(gs) = slot {
                let state = if self.active_slot == i + 1 {
                    "RUN "
                } else {
                    "SUSP"
                };
                // Keep each line <= 31 chars for 32-column NES terminal
                let short_name: String = gs.name.chars().take(16).collect();
                out.push_str(&format!("S{:<3} {:<16} {}\n", i + 1, short_name, state));
            }
        }
        if out.is_empty() {
            out.push_str("(no game slots)\n");
        }
        self.os.bus.peripherals.slot_ctl.set_info(&out);
    }

    fn handle_slot_request(&mut self, req: SlotRequest) {
        match req {
            SlotRequest::LaunchRom(name) => {
                if let Some(path) = self.os.bus.peripherals.disk.resolve_rom_path(&name) {
                    match self.launch_rom_path(&path) {
                        Ok(slot_num) => {
                            self.os.bus.peripherals.slot_ctl.last_result = 0;
                            self.os.bus.peripherals.slot_ctl.target_slot = slot_num as u8;
                        }
                        Err(_) => {
                            self.os.bus.peripherals.slot_ctl.last_result = 2; // Full or invalid
                        }
                    }
                } else {
                    self.os.bus.peripherals.slot_ctl.last_result = 1; // NotFound
                }
            }
            SlotRequest::ResumeSlot(slot_num) => {
                if self.get_slot(slot_num).is_some() {
                    self.active_slot = slot_num;
                    self.os.bus.peripherals.slot_ctl.last_result = 0;
                    self.refresh_slot_info();
                } else {
                    self.os.bus.peripherals.slot_ctl.last_result = 1;
                }
            }
            SlotRequest::KillSlot(slot_num) => {
                if slot_num >= 1
                    && slot_num <= self.game_slots.len()
                    && self.game_slots[slot_num - 1].is_some()
                {
                    self.game_slots[slot_num - 1] = None;
                    while matches!(self.game_slots.last(), Some(None)) {
                        self.game_slots.pop();
                    }
                    if self.active_slot == slot_num {
                        self.active_slot = 0;
                    }
                    self.os.bus.peripherals.slot_ctl.last_result = 0;
                    self.refresh_slot_info();
                } else {
                    self.os.bus.peripherals.slot_ctl.last_result = 1;
                }
            }
        }
    }

    /// Advance the currently active slot by one full video frame.
    pub fn step_frame(&mut self) {
        if self.active_slot == 0 {
            self.os.bus.ppu.frame_complete = false;
            let mut safety_cycles: u32 = 0;
            while !self.os.bus.ppu.frame_complete && safety_cycles < 100_000 {
                safety_cycles += self.os.step() as u32;
                if let Some(req) = self.os.bus.peripherals.slot_ctl.pending_request.take() {
                    self.handle_slot_request(req);
                    if self.active_slot != 0 {
                        break;
                    }
                }
            }
        } else if let Some(slot) = self.get_slot_mut(self.active_slot) {
            slot.nes.step_frame();
        } else {
            self.active_slot = 0;
        }
    }
}
