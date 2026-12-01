use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};

/// Keyboard MMIO ($5000-$5001)
#[derive(Default)]
pub struct Keyboard {
    queue: VecDeque<u8>,
    pub ctrl_held: bool,
    pub shift_held: bool,
}

impl Keyboard {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push_char(&mut self, ch: u8) {
        if self.queue.len() < 128 {
            self.queue.push_back(ch);
        }
    }

    pub fn push_str(&mut self, s: &str) {
        for b in s.bytes() {
            self.push_char(b);
        }
    }

    pub fn read_status(&self) -> u8 {
        let mut s = 0u8;
        if !self.queue.is_empty() {
            s |= 0x01;
        }
        if self.ctrl_held {
            s |= 0x02;
        }
        if self.shift_held {
            s |= 0x04;
        }
        s
    }

    pub fn read_data(&mut self) -> u8 {
        self.queue.pop_front().unwrap_or(0)
    }

    pub fn clear(&mut self) {
        self.queue.clear();
    }
}

/// Virtual Disk MMIO ($5010-$5015)
/// Maps host `./rom/` (read-only .nes games) and `./disk/` (read/write user files).
pub struct VirtualDisk {
    pub rom_dir: PathBuf,
    pub disk_dir: PathBuf,
    pub status: u8, // 0=OK, 1=NotFound, 2=EOF, 3=Error
    pub arg_buf: Vec<u8>,
    pub read_buf: Vec<u8>,
    pub read_pos: usize,
    pub write_buf: Vec<u8>,
}

impl Default for VirtualDisk {
    fn default() -> Self {
        Self::new(PathBuf::from("rom"), PathBuf::from("disk"))
    }
}

impl VirtualDisk {
    pub fn new(rom_dir: PathBuf, disk_dir: PathBuf) -> Self {
        Self {
            rom_dir,
            disk_dir,
            status: 0,
            arg_buf: Vec::with_capacity(64),
            read_buf: Vec::new(),
            read_pos: 0,
            write_buf: Vec::new(),
        }
    }

    pub fn arg_string(&self) -> String {
        let end = self
            .arg_buf
            .iter()
            .position(|&b| b == 0)
            .unwrap_or(self.arg_buf.len());
        String::from_utf8_lossy(&self.arg_buf[..end])
            .trim()
            .to_string()
    }

    fn sanitize_filename(name: &str) -> Option<String> {
        let trimmed = name.trim();
        if trimmed.is_empty()
            || trimmed.contains("..")
            || trimmed.contains('/')
            || trimmed.contains('\\')
        {
            return None;
        }
        Some(trimmed.to_string())
    }

    pub fn execute_cmd(&mut self, cmd: u8) {
        match cmd {
            // 1 = LIST_DIR
            1 => {
                let mut listing = String::new();
                if let Ok(entries) = fs::read_dir(&self.rom_dir) {
                    let mut names: Vec<String> = entries
                        .flatten()
                        .filter_map(|e| {
                            let p = e.path();
                            if p.is_file() {
                                e.file_name().into_string().ok()
                            } else {
                                None
                            }
                        })
                        .collect();
                    names.sort();
                    for n in names {
                        listing.push_str(&format!("[ROM] {}\n", n));
                    }
                }
                if let Ok(entries) = fs::read_dir(&self.disk_dir) {
                    let mut names: Vec<String> = entries
                        .flatten()
                        .filter_map(|e| {
                            let p = e.path();
                            if p.is_file() {
                                e.file_name().into_string().ok()
                            } else {
                                None
                            }
                        })
                        .collect();
                    names.sort();
                    for n in names {
                        listing.push_str(&format!("[DSK] {}\n", n));
                    }
                }
                if listing.is_empty() {
                    listing.push_str("(empty)\n");
                }
                self.read_buf = listing.into_bytes();
                self.read_pos = 0;
                self.status = 0;
            }
            // 2 = OPEN_READ (checks disk/ first, then rom/)
            2 => {
                let Some(fname) = Self::sanitize_filename(&self.arg_string()) else {
                    self.status = 3;
                    return;
                };
                let disk_path = self.disk_dir.join(&fname);
                let rom_path = self.rom_dir.join(&fname);
                let target = if disk_path.is_file() {
                    Some(disk_path)
                } else if rom_path.is_file() {
                    Some(rom_path)
                } else {
                    None
                };

                if let Some(path) = target {
                    match fs::read(&path) {
                        Ok(mut bytes) => {
                            if bytes.len() > 2048 {
                                bytes.truncate(2048);
                            }
                            self.read_buf = bytes;
                            self.read_pos = 0;
                            self.status = 0;
                        }
                        Err(_) => self.status = 3,
                    }
                } else {
                    self.read_buf.clear();
                    self.read_pos = 0;
                    self.status = 1; // NotFound
                }
            }
            // 3 = WRITE_FILE (writes write_buf to disk/<fname>)
            3 => {
                let Some(fname) = Self::sanitize_filename(&self.arg_string()) else {
                    self.status = 3;
                    return;
                };
                if let Err(_) = fs::create_dir_all(&self.disk_dir) {
                    self.status = 3;
                    return;
                }
                let path = self.disk_dir.join(&fname);
                match fs::write(&path, &self.write_buf) {
                    Ok(_) => {
                        self.write_buf.clear();
                        self.status = 0;
                    }
                    Err(_) => self.status = 3,
                }
            }
            // 4 = DELETE_FILE (deletes disk/<fname>)
            4 => {
                let Some(fname) = Self::sanitize_filename(&self.arg_string()) else {
                    self.status = 3;
                    return;
                };
                let path = self.disk_dir.join(&fname);
                if path.is_file() && fs::remove_file(&path).is_ok() {
                    self.status = 0;
                } else {
                    self.status = 1;
                }
            }
            _ => self.status = 3,
        }
    }

    pub fn resolve_rom_path(&self, name: &str) -> Option<PathBuf> {
        let fname = Self::sanitize_filename(name)?;
        let candidate = self.rom_dir.join(&fname);
        if candidate.is_file() {
            return Some(candidate);
        }
        let with_ext = self.rom_dir.join(format!("{}.nes", fname));
        if with_ext.is_file() {
            return Some(with_ext);
        }
        let raw = Path::new(name);
        if raw.is_file() {
            return Some(raw.to_path_buf());
        }
        None
    }

    pub fn read_byte(&mut self) -> u8 {
        if self.read_pos < self.read_buf.len() {
            let b = self.read_buf[self.read_pos];
            self.read_pos += 1;
            b
        } else {
            self.status = 2; // EOF
            0
        }
    }

    pub fn remaining(&self) -> u16 {
        self.read_buf.len().saturating_sub(self.read_pos) as u16
    }
}

/// Pending hypervisor command sent from 6502 OS to the Rust virtual motherboard (`Machine`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlotRequest {
    LaunchRom(String),
    ResumeSlot(usize),
    KillSlot(usize),
}

/// Hardware Slot Controller MMIO ($5020-$5023)
#[derive(Default)]
pub struct SlotController {
    pub target_slot: u8,
    pub last_result: u8, // 0=OK, 1=NotFound/Err, 2=SlotsFull
    pub info_buf: Vec<u8>,
    pub info_pos: usize,
    pub pending_request: Option<SlotRequest>,
}

impl SlotController {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_info(&mut self, text: &str) {
        self.info_buf = text.as_bytes().to_vec();
        self.info_pos = 0;
    }

    pub fn read_info_byte(&mut self) -> u8 {
        if self.info_pos < self.info_buf.len() {
            let b = self.info_buf[self.info_pos];
            self.info_pos += 1;
            b
        } else {
            0
        }
    }
}

/// Unified container for all retro-computer MMIO peripherals ($5000-$502F).
#[derive(Default)]
pub struct Peripherals {
    pub keyboard: Keyboard,
    pub disk: VirtualDisk,
    pub slot_ctl: SlotController,
}

impl Peripherals {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cpu_read(&mut self, addr: u16) -> u8 {
        match addr {
            // Keyboard
            0x5000 => self.keyboard.read_status(),
            0x5001 => self.keyboard.read_data(),

            // Virtual Disk
            0x5010 => self.disk.status,
            0x5013 => self.disk.read_byte(),
            0x5014 => (self.disk.remaining() & 0xFF) as u8,
            0x5015 => (self.disk.remaining() >> 8) as u8,

            // Slot Controller
            0x5022 => self.slot_ctl.last_result,
            0x5023 => self.slot_ctl.read_info_byte(),
            _ => 0,
        }
    }

    pub fn cpu_write(&mut self, addr: u16, data: u8) {
        match addr {
            // Keyboard
            0x5000 => self.keyboard.clear(),

            // Virtual Disk
            0x5010 => self.disk.execute_cmd(data),
            0x5011 => {
                self.disk.arg_buf.clear();
                self.disk.write_buf.clear();
                self.disk.status = 0;
            }
            0x5012 => {
                if self.disk.arg_buf.len() < 64 {
                    self.disk.arg_buf.push(data);
                }
            }
            0x5013 => {
                if self.disk.write_buf.len() < 4096 {
                    self.disk.write_buf.push(data);
                }
            }

            // Slot Controller
            0x5020 => match data {
                1 => {
                    // LAUNCH_ROM using filename in disk.arg_buf
                    let name = self.disk.arg_string();
                    self.slot_ctl.pending_request = Some(SlotRequest::LaunchRom(name));
                }
                2 => {
                    // RESUME_SLOT
                    let slot = self.slot_ctl.target_slot as usize;
                    self.slot_ctl.pending_request = Some(SlotRequest::ResumeSlot(slot));
                }
                3 => {
                    // KILL_SLOT
                    let slot = self.slot_ctl.target_slot as usize;
                    self.slot_ctl.pending_request = Some(SlotRequest::KillSlot(slot));
                }
                4 => {
                    // QUERY_SLOTS: rewind info_pos so OS can read the latest slot listing
                    self.slot_ctl.info_pos = 0;
                }
                _ => {}
            },
            0x5021 => self.slot_ctl.target_slot = data,
            _ => {}
        }
    }
}
