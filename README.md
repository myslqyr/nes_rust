# NES Emulator in Rust

一个用纯 Rust + SDL2 编写的完整任天堂红白机（NES / FC）模拟器，内置可玩的 6502 演示 ROM，也支持加载标准 `.nes`（iNES 1.0）游戏卡带文件。目前新增了NES-OS，随便瞎搞一下。新增nl语言以及能把nl语言编译成可执行nes文件的编译器。

本意是简单测试gemini 4 neon编写代码的能力。代码全部由gemini生成。后续也会看看源码再深入学习一下编写rust项目的方法。

---

## 项目全栈一览

本项目已演进为一套完整的 **8-bit 计算机系统全栈**：

1. **NES 硬件模拟器（Rust + SDL2）** — 详见 [DESIGN.md](./DESIGN.md)
   - 完整实现 6502 CPU、2C02 PPU（Loopy 卷轴 / Sprite 0 Hit）、2A03 APU（44.1 kHz 非线性混音）、手柄及 5 个经典 Mapper（0/1/2/3/4）。
2. **复古电脑外设扩展 & 6502 多任务操作系统（NES-OS）** — 详见 [OS_DESIGN.md](./OS_DESIGN.md)
   - 扩展 `$5000-$5023` MMIO 外设总线（键盘、映射 `rom/` & `disk/` 的虚拟磁盘、动态多槽位硬件控制器）。
   - **NES-OS 本身已完全用自研高级语言 NesLang 重写（`os/nes_os.nl`）**，支持 60Hz VBlank NMI 抢占式多任务调度（`shell`、`clockd`、`counter`、`beeper`），并可在 OS 内启动、挂起（`F12`）、恢复（`fg <n>`）多达 255 个并发 `.nes` 游戏槽位。
3. **自研高级语言 NesLang (`.nl`) & `nesc` 6502 编译器** — 详见 [NESLANG_COMPILER.md](./NESLANG_COMPILER.md)
   - 纯 Rust 从零实现（零 LLVM / cc65 外部依赖），支持 `tile` ASCII 像素画、`palette`、固定地址绑定 `at`、`peek`/`poke`、游戏模式与 `--os` 内核模式，同步输出可读的 6502 汇编（`asm/*.asm`）和标准 `.nes` 卡带（`rom/*.nes`）。
   - 内置用 NesLang 编写的完整可玩贪吃蛇示例（`examples/snake.nl`）。

---

## 目录结构

```
.
├── src/
│   ├── cpu.rs / ppu.rs / apu.rs / joypad.rs   # NES 核心硬件模拟
│   ├── cartridge.rs / mapper.rs               # iNES 1.0 解析与 Mapper 0~4
│   ├── bus.rs / nes.rs                        # 系统总线与 1:3:1 时钟同步
│   ├── peripherals.rs / machine.rs            # 键盘、虚拟磁盘与动态多槽位主板
│   ├── asm6502.rs / font8x8.rs / os_rom.rs    # 内嵌 6502 汇编器、8x8 字库与 OS 加载
│   ├── compiler/                              # NesLang -> 6502 编译器 (lexer/ast/parser/codegen)
│   ├── bin/nesc.rs                            # nesc 编译器命令行入口
│   └── main.rs                                # SDL2 图形/音频/双模输入前端
├── os/
│   └── nes_os.nl                              # 用 NesLang 编写的 NES-OS 操作系统源码
├── examples/
│   └── snake.nl                               # 用 NesLang 编写的贪吃蛇游戏源码
├── asm/                                       # nesc 编译生成的 6502 汇编文件 (*.asm)
├── rom/                                       # 存放可运行的 .nes 游戏卡带 (含 snake.nes)
├── disk/                                      # NES-OS 虚拟磁盘可读写用户目录
├── tests/                                     # CPU / 模拟器 / NES-OS / 编译器自动化测试
├── DESIGN.md                                  # 模拟器核心架构设计文档
├── OS_DESIGN.md                               # 硬件扩展与 NES-OS 操作系统设计文档
└── NESLANG_COMPILER.md                        # NesLang 语言规范与编译器设计文档
```

---

## 运行与编译方法

```bash
# 1. 启动复古电脑（默认进入 NES-OS 绿色终端，输入 help / ls / ps / run snake.nes / run mario.nes）
cargo run --release

# 2. 直接启动某个本地 .nes 游戏（运行中按 F12 可随时挂起并切入 NES-OS）
cargo run --release -- rom/snake.nes
cargo run --release -- rom/mario.nes

# 3. 使用 nesc 编译 NesLang 游戏（默认输出到 asm/<name>.asm 和 rom/<name>.nes）
cargo run --bin nesc -- examples/snake.nl

# 4. 使用 nesc --os 导出 NES-OS 的 6502 汇编与镜像
cargo run --bin nesc -- --os os/nes_os.nl --asm asm/nes_os.asm -o os/nes_os.nes

# 5. 运行全部单元测试与端到端集成测试
cargo test
```

---

## 操作说明

- **OS 终端模式**：直接用键盘打字输入命令（`help`、`ls`、`ps`、`spawn counter`、`run snake.nes`、`fg 1`、`kill s1`、`write`、`cat`、`mem 6100`、`beep`、`clear`、`reboot`）。
- **游戏模式**（进入 `.nes` 游戏后自动切换为手柄映射）：

| 按键 | 键盘映射 |
| --- | --- |
| 方向键 (D-Pad) | 方向键 `↑ ↓ ← →` 或 `W A S D` |
| A 键 | `Z` 或 `J` |
| B 键 | `X` 或 `K` |
| Start | `Enter` |
| Select | `Right Shift` 或 `Space` |
| 挂起游戏并切回 OS | `F12`（回到 OS 后可用 `fg <n>` 继续玩） |
| 重置当前游戏 | `R` |
| 退出程序 | `Esc` |
