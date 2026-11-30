# NES Emulator (Rust) 架构与设计文档

> **作者 / 设计者**：Gemini（Google DeepMind）  
> **日期**：2026-11-30  
> **说明**：本文档由 Gemini 撰写，系统说明本仓库中 Rust NES 模拟器的整体架构、Rust 所有权建模、硬件时钟同步机制以及各核心模块的设计思路。

---

## 一、总体设计目标与分层

本项目的核心设计原则可以概括为三点：

1. **贴近真实硬件的时钟与总线模型**：遵循 NTSC NES 的硬件架构与时钟比例，而非拼凑式的“伪模拟”。
2. **符合 Rust 所有权规则的模块解耦**：避免循环引用与 `Rc<RefCell<...>>` 带来的运行时开销和心智负担。
3. **模拟核心与交互前端彻底分离**：核心库纯计算、零 GUI 依赖，前端只负责输入输出。

```
+-------------------------------------------------------------------+
|                     交互前端 (src/main.rs)                         |
|          SDL2 窗口渲染 (RGB24) | AudioQueue | 键盘映射              |
+---------------------------------+---------------------------------+
                                  | 仅通过 Nes 公共 API 交互
                                  v
+-------------------------------------------------------------------+
|                     纯 Rust 模拟核心 (src/lib.rs)                  |
|                                                                   |
|   +--------------+      CpuBus Trait      +-------------------+   |
|   |   6502 CPU   | <--------------------> |    Bus (bus.rs)   |   |
|   |   (cpu.rs)   |    临时可变借用 &mut    |  - 2KB 内部 RAM    |   |
|   +--------------+                        |  - 2C02 PPU       |   |
|          ^                                |  - 2A03 APU       |   |
|          |   NMI / IRQ / 时钟驱动          |  - Cartridge      |   |
|   +------+------------------------------->|  - Joypad 1 & 2   |   |
|   |             Nes 主控调度器 (nes.rs)    +-------------------+   |
|   +---------------------------------------------------------------+
+-------------------------------------------------------------------+
```

- **模拟核心（`src/lib.rs`）**：完全不依赖 SDL2 或任何平台相关库，只负责执行指令、渲染 `256×240×3` 的 RGB24 帧缓冲，以及产出 `44.1 kHz` 的 `f32` PCM 音频样本。这使得核心不仅易于编写自动化测试，未来也可以无缝迁移到 WebAssembly、egui 或终端前端。
- **交互前端（`src/main.rs`）**：职责极简，每帧仅完成 4 件事：
  1. 将键盘按下/松开事件映射为手柄按键状态；
  2. 调用 `nes.step_frame()` 推进一帧；
  3. 读取 `nes.framebuffer()` 更新 SDL2 流式纹理并呈现在 3 倍缩放（768×720）窗口中；
  4. 调用 `nes.drain_audio_samples()` 将音频推入 SDL2 音频队列，并按 NTSC 60.0988 FPS 控速。

---

## 二、Rust 所有权建模：集中式总线 + `CpuBus` Trait

在真实 NES 主板上，CPU、PPU、APU、内存和卡带互相连接。如果在 Rust 中直接让各硬件结构体互相持有引用，很快就会遇到借用检查冲突，往往被迫引入 `Rc<RefCell<...>>`。

本项目采用**集中式总线（`Bus`）+ 临时借用 Trait（`CpuBus`）**的设计：

- **`Bus`（`src/bus.rs`）统一拥有所有外设**：`ram`、`ppu`、`apu`、`cart`、`joypad1`、`joypad2` 全部作为字段归 `Bus` 所有，并由 `Bus` 统一完成 `$0000-$FFFF` 地址空间路由与 `$4014` OAM DMA 拷贝。
- **`Cpu`（`src/cpu.rs`）不持有总线**：CPU 定义了极简的 `CpuBus` Trait（仅包含 `cpu_read(&mut self, addr: u16) -> u8` 与 `cpu_write(&mut self, addr: u16, data: u8)`），在每次 `step(&mut bus)`、`reset(&mut bus)`、`nmi(&mut bus)`、`irq(&mut bus)` 时临时借用总线。

这种设计带来两个明显收益：
1. **零运行时借用开销**：所有硬件访问都是普通的结构体字段访问，编译器可以充分内联优化。
2. **极高的可测试性**：在 `tests/emulator_tests.rs` 中，可以直接构造一个仅包含 64KB 数组的 `MockBus` 实现 `CpuBus`，对 CPU 指令和标志位做完全隔离的单元测试。

---

## 三、主控时钟与中断调度（`src/nes.rs`）

NTSC NES 的主时钟分频关系是固定的：
- **1 个 CPU 周期 = 3 个 PPU 点（dot） = 1 个 APU 周期**。

`Nes` 结构体同时拥有 `cpu` 和 `bus`，其 `step()` 方法按固定优先级推进整个主机：

1. **OAM DMA 停顿处理**：当游戏向 `$4014` 写入页地址触发 OAM DMA 时，`Bus` 一次性将 256 字节精灵数据拷入 PPU OAM 并设置 513 周期的停顿计数；`step()` 优先消耗停顿周期并同步推进 PPU 与 APU。
2. **NMI（不可屏蔽中断）**：当 PPU 进入 VBlank（第 241 条扫描线 dot 1）且 `PPUCTRL` 开启 NMI 时，触发 CPU 的 NMI 响应并推进对应周期。
3. **IRQ（可屏蔽中断）**：检查卡带 Mapper（如 MMC3 扫描线计数器）或 APU 帧计数器是否拉高 IRQ，若 CPU 状态寄存器未置位 `I` 标志则响应中断。
4. **指令执行与同步推进**：执行 1 条 6502 指令，获取实际消耗的周期数 `cycles`，再同步推进 `cycles` 次 APU 和 `3 × cycles` 次 PPU。

上层 `step_frame()` 则循环调用 `step()` 直到 PPU 标记 `frame_complete = true`（附带安全周期上限防止异常 ROM 死循环），确保前端每次调用都恰好得到一帧完整画面。

---

## 四、各核心硬件模块的设计细节

### 1. 6502 CPU（`src/cpu.rs`）
- **寻址模式与指令逻辑解耦**：定义 `AddrMode` 枚举，由 `resolve_addr()` 统一计算操作数地址并返回 `(addr, page_crossed)`，便于精确累加跨页惩罚周期。
- **硬件细节还原**：
  - 完整实现全部 151 条官方指令以及常见非官方指令（NOP 变体、LAX、SAX、DCP、ISB、SLO、RLA、SRE、RRA 等）；
  - 还原 6502 经典的 `JMP ($xxFF)` 间接跳转页边界回绕 Bug（高字节从 `$xx00` 而非 `$(xx+1)00` 读取）；
  - 遵循 NES 2A03 特性：状态寄存器保留 `D`（Decimal）标志位存储，但 `ADC`/`SBC` 不启用 BCD 模式。

### 2. 2C02 PPU（`src/ppu.rs`）
放弃简化的“整帧一次性贴图”方案，采用按真实扫描线（0..261）与点（0..340）逐点推进的渲染模型：
- **Loopy 内部寄存器（`v`、`t`、`fine_x`、`w`）**：准确模拟 `$2000`/`$2005`/`$2006` 写入与水平/垂直卷轴递增回绕，使横向与纵向卷轴游戏正确显示。
- **精灵评估与渲染**：在每条可见扫描线 dot 0 预评估 OAM，最多挑选 8 个当前行可见精灵（支持 8×8 与 8×16 模式、水平/垂直翻转、超出 8 个置位 Overflow 标志）。
- **像素优先级与 Sprite 0 Hit**：渲染每个像素时实时合成背景与精灵像素；当非透明背景像素与非透明 0 号精灵重叠时立即置位 `PPUSTATUS` 的 Sprite 0 Hit 标志（例如《超级马力欧兄弟》顶部状态栏固定不动即依赖该机制）。
- **扫描线回调**：在渲染开启且到达 dot 260 时调用 `cart.notify_scanline()`，为 MMC3 提供扫描线计数时钟。

### 3. 2A03 APU（`src/apu.rs`）
- 按硬件通道拆分为 `PulseChannel`（通道 1/2，含占空比、包络、扫描器、长度计数器）、`TriangleChannel`（32 步三角波序列 + 线性计数器）、`NoiseChannel`（15 位 LFSR 伪随机噪声）。
- 实现 4 步 / 5 步帧计数器，按固定周期驱动包络、线性计数器、长度计数器与扫描器。
- 使用 NES 非线性混音近似公式合成最终采样，并按 `1,789,773 / 44,100` 的周期累加器下采样为 `f32` 写入 `sample_buffer`。

### 4. 卡带与多态 Mapper（`src/cartridge.rs` & `src/mapper.rs`）
- `Cartridge` 负责解析 iNES 1.0 头部（含脏头部兼容、Trainer 跳过、CHR RAM 自动分配与 8KB PRG RAM）。
- 通过 `Box<dyn Mapper>` 实现多态分发，目前已内置 5 个最常用 Mapper：
  - **Mapper 0 (NROM)**
  - **Mapper 1 (MMC1 / SxROM)**
  - **Mapper 2 (UxROM)**
  - **Mapper 3 (CNROM)**
  - **Mapper 4 (MMC3 / TxROM，含扫描线 IRQ)**
- 新增 Mapper 只需实现 `Mapper` Trait 并在 `create_mapper()` 注册对应编号，完全不侵入 CPU、PPU 或总线代码。

### 5. 手柄控制器（`src/joypad.rs`）
- 忠实模拟 NES 8 键手柄的锁存（Strobe）与串行移位寄存器：向 `$4016` 写 1 锁存并重置索引，写 0 后每次读取 `$4016`/`$4017` 按 `A → B → Select → Start → Up → Down → Left → Right` 顺序吐出 1 位按键状态。

---

## 五、前端兼容性与自测设计

### 1. Linux Wayland / 渲染驱动兼容（`src/main.rs`）
- 在 Wayland 桌面环境（如 Niri、Sway、Hyprland）下，若用户未手动指定 `SDL_VIDEODRIVER`，程序会自动设置 `SDL_VIDEODRIVER="wayland,x11"`，优先走原生 Wayland 避免 XWayland 窗口异常退出，同时保留 X11 回退。
- 渲染器按 `硬件加速 + VSync` → `硬件加速` → `软件渲染` 三级自动降级，音频设备不可用时优雅静音降级，保证在各类桌面与无头环境下都不会轻易崩溃。

### 2. 内置可玩 6502 演示 ROM 与集成测试（`src/demo_rom.rs` & `tests/emulator_tests.rs`）
- 项目内置了一个迷你 6502 机器码拼装器，直接在内存中生成合法的 iNES 1.0 卡带（含瓦片图形、调色板、背景房间绘制、VBlank NMI 主循环、手柄读取、OAM DMA 与 APU 音效触发）。
- 无参数运行 `cargo run --release` 时即可直接游玩体验；同时它也被用作 `tests/emulator_tests.rs` 的端到端集成测试用例，一次性验证 **CPU → Bus → PPU → APU → Joypad** 全链路协同工作是否正常。
