use nes_emulator::compiler::{compile_with_mode, CompileMode};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn print_usage() {
    eprintln!("nesc — NesLang to MOS 6502 / iNES Compiler");
    eprintln!("Usage:");
    eprintln!("  nesc [--os] <input.nl> [-o <out.nes>] [--asm <out.asm>]");
    eprintln!();
    eprintln!("Options:");
    eprintln!("  --os       Compile in NES-OS microkernel mode (60Hz preemptive NMI)");
    eprintln!();
    eprintln!("Defaults:");
    eprintln!("  ROM output : rom/<name>.nes");
    eprintln!("  ASM output : asm/<name>.asm");
}

fn main() -> Result<(), String> {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        print_usage();
        return Err("Missing input .nl file".to_string());
    }

    let mut input_path: Option<PathBuf> = None;
    let mut nes_out: Option<PathBuf> = None;
    let mut asm_out: Option<PathBuf> = None;
    let mut mode = CompileMode::Game;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => {
                print_usage();
                return Ok(());
            }
            "--os" => {
                mode = CompileMode::Os;
            }
            "-o" | "--out" => {
                i += 1;
                let p = args
                    .get(i)
                    .ok_or_else(|| "Missing path after -o/--out".to_string())?;
                nes_out = Some(PathBuf::from(p));
            }
            "--asm" => {
                i += 1;
                let p = args
                    .get(i)
                    .ok_or_else(|| "Missing path after --asm".to_string())?;
                asm_out = Some(PathBuf::from(p));
            }
            other => {
                if input_path.is_none() {
                    input_path = Some(PathBuf::from(other));
                } else {
                    return Err(format!("Unexpected argument: {}", other));
                }
            }
        }
        i += 1;
    }

    let input = input_path.ok_or_else(|| "Missing input .nl file".to_string())?;
    let stem = input
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("out");

    let nes_path = nes_out.unwrap_or_else(|| Path::new("rom").join(format!("{}.nes", stem)));
    let asm_path = asm_out.unwrap_or_else(|| Path::new("asm").join(format!("{}.asm", stem)));

    let src = fs::read_to_string(&input)
        .map_err(|e| format!("Failed to read {:?}: {}", input, e))?;

    let compiled = compile_with_mode(&src, mode)?;

    if let Some(parent) = asm_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create dir {:?}: {}", parent, e))?;
        }
    }
    if let Some(parent) = nes_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create dir {:?}: {}", parent, e))?;
        }
    }

    fs::write(&asm_path, &compiled.asm_text)
        .map_err(|e| format!("Failed to write {:?}: {}", asm_path, e))?;
    fs::write(&nes_path, &compiled.nes_bytes)
        .map_err(|e| format!("Failed to write {:?}: {}", nes_path, e))?;

    let mode_str = match mode {
        CompileMode::Game => "Game",
        CompileMode::Os => "NES-OS",
    };
    println!("Compiled {:?} ({} mode) successfully!", input, mode_str);
    println!("  6502 ASM -> {:?}", asm_path);
    println!(
        "  NES ROM  -> {:?} ({} bytes)",
        nes_path,
        compiled.nes_bytes.len()
    );
    Ok(())
}
