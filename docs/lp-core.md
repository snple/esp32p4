# ESP32-P4 LP 核支持方案

本文是 ESP32-P4 低功耗处理器（TRM 称 **LP CPU**，部分文档称 ULP RISC-V）的落地
方案：已经确认了哪些硬件事实、当前仓库缺什么、按什么顺序补、每步怎么验收。

> **状态**：P1/P2 已在 ESP32-P4 v3.2 上验证通过（启动、心跳、信箱 ping-pong、
> LP GPIO 闪灯、停核），代码在 [`esp32p4-lp`](../esp32p4-lp/)。P4 的引脚模型与
> LP GPIO 中断已通过；P5 的 LP WDT、LP TIMER 与 LP UART（内部环回、矩阵收发、
> IO MUX 直连三条路径）通过，只剩 I2C 未通，见 [`usage.md`](usage.md#lp-核lpcpu)。
>
> **证据标记**：引用「TRM」「IDF」「PAC」的条目是已核对的事实；标注「必须在 P0
> 上板确认」的条目是由现有代码或手册推导出的结论，尚需硬件验证。

范围与 [`roadmap.md`](roadmap.md) 一致：只做非图形图像功能；LP 核本身不依赖 LP
引脚，也不依赖完整 PMU 深睡，因此可以先于它们落地。

## 1. 结论

LP 核支持拆成三层：

1. **HP 侧控制面**：`LpCore` 负责加载镜像、启动/停止、唤醒、异常与复位状态。
2. **LP 侧运行面**：独立的 LP 启动代码、链接脚本、trap/中断入口。不能复用 HP 的
   [`esp32p4-rt`](../esp32p4-rt/src/lib.rs)，后者面向 CLIC、FPU、两段 flash 镜像和
   HP 内存布局。
3. **跨核数据面**：信箱中断 + 共享内存 ABI。控制面放 LP SRAM，大批量数据才考虑
   L2 SRAM 并做 cache 维护。

先做 **「HP 活跃时的协处理器模式」MVP**：

> HP 加载 LP 固件 → LP 在 LP SRAM 跑 Rust → 通过共享内存/信箱与 HP 心跳或 ping-pong。

这个 MVP 不需要 LP 引脚模型、LP UART/I2C，也不需要 PMU 深睡，能最快验证启动链、
工具链和镜像格式。之后再做独立运行模式与 LP 外设。

## 2. 硬件事实

### 2.1 核心与存储器

| 项目 | 事实 | 依据 |
|------|------|------|
| ISA | RV32IMAC（整数、乘除、原子、压缩），2 级有序流水 | TRM 第 5 章 |
| 最高频率 | 40 MHz | TRM 第 5 章 |
| LP SRAM | 32 KB，`0x5010_8000`–`0x5010_FFFF`，HP/LP 均可访问 | TRM 第 5、9 章 |
| LP ROM | 16 KB，`0x5010_0000`–`0x5010_3FFF` | TRM 第 5、9 章 |
| HP L2MEM | 768 KB，`0x4FF0_0000`–`0x4FFB_FFFF`，LP 可访问，单次约 20 个 LP 周期 | TRM 第 5、9 章 |
| 外设访问 | LP 可访问 LP 外设、HP 外设、HP CPU 外设 | TRM 第 9 章 |
| 原子访问 | **只有 L2 SRAM 支持 HP 与 LP 的跨核原子访问** | TRM 5.8.1 |
| LP 引脚 | LP 外设只能使用 GPIO0–15 | [`style-guide.md`](style-guide.md) |

LP SRAM 对 HP 是直接访问（不过 cache），因此把控制结构放在 LP SRAM 可以避开
HP cache 维护；代价是容量只有 32 KB，且 HP 轮询会占用 LP 访存带宽。

### 2.2 启动与中断

LP 镜像的约定：

```text
0x5010_8000  +0x00  向量表，32 项 × 4 B（0x80 字节）
0x5010_8000  +0x80  复位向量 / 启动代码
```

- `mtvec` 采用向量模式：异常跳到 `mtvec`，中断 ID `n` 跳到 `mtvec + 4*n`。
- `mtvec` 基址需 256 字节对齐；`0x5010_8000` 满足。
- LP 中断 ID 见 TRM 表 5.4-1。v1.3 手册与最新手册在 16（TRNG）和 29（LP_RTC）
  上略有差异，因此向量表固定做满 32 项，按寄存器表/实际外设填写，不依赖“17 还是 18
  个入口”的口径。
- 支持的异常：指令访问错误、非法指令、断点、加载访问错误、原子非对齐、存储访问
  错误（TRM 表 5.4-2）。

**启动地址（已上板确认，ESP32-P4 v3.2）：**

| 路径 | 写入 | 结果 |
|------|------|------|
| 直接启动（默认） | `lp_core_boot_addr = 0x5010_8080` | 通过 |
| 直接启动（对照） | `lp_core_boot_addr = 0x5010_8000` | 也通过 |
| 经 LP ROM | `lp_core_boot_addr = 0x5010_0000`，`boot_addr_hp_lp = 0x5010_8080` | 也通过 |

三种写法都进入了同一段复位向量，说明这颗 die 在取指前会把地址落到镜像基址的
`+0x80`（低 7 位不参与）。默认仍用 `Direct`（写复位向量地址），与 IDF 的
`skip_lp_rom_boot` 一致；`Config::boot` 保留另外两种作为对照。

走 LP ROM 时还有一个已知坑：ROM 会初始化 LP UART，如果 LP UART 时钟未上电可能卡住。
IDF 通过 `LP_SYS.LP_STORE9` bit0 关闭该初始化。直接启动没有这个问题。

### 2.3 时钟、复位与电源

| 功能 | 寄存器 | 说明 |
|------|--------|------|
| LP CPU 时钟 | `LP_DYN_FAST_CLK` | 芯片 Active 时等于 `LP_FAST_CLK`；Deep-sleep 且 LP CPU 使能时仍选 `LP_FAST_CLK` |
| `LP_FAST_CLK` 源 | `LP_AON_CLKRST.LP_CLK_CONF.FAST_CLK_SEL` | 0 = RC_FAST（约 17.5 MHz）、1 = XTAL（40 MHz）、2 = PLL_LP（8 MHz） |
| LP 外设时钟 | `LP_PERI_CLK = LP_DYN_FAST_CLK / 分频` | 分频在 `LP_AON_CLKRST.LP_CLK_CONF` |
| LP 核总线时钟 | `LP_PERI.CLK_EN.CK_EN_LP_CORE` | 必须显式打开 |
| LP 中断时钟 | `LP_PERI.CLK_EN.CK_EN_LP_INTR` | 用 LP 中断时打开 |
| LP RAM 时钟 | `LP_AON_CLKRST.LP_CLK_EN.CK_EN_LP_RAM` | 复位值不明确，建议显式置位 |
| LP TCM 时钟 | `LP_SYS.LP_TCM_PWR_CTRL` 的 `*_CLK_FORCE_ON` | `CK_EN_LP_RAM` 仍不工作时作为后备 |
| LP 核复位 | `LP_PERI.RESET_EN.RST_EN_LP_CORE` | 写 1 再写 0 脉冲复位 |
| 调试模块 | `LP_PERI.CPU.LPCORE_DBGM_UNAVAILABLE` | 清 0 才允许 JTAG 访问 |
| 唤醒/睡眠 | `PMU.LP_CPU_PWR0/1/2`、`PMU.HP_LP_CPU_COMM` | 见第 9 节 |
| 复位原因 | `LP_AON_CLKRST.LPCORE_RESET_CAUSE` | 首次启动后要清 `..._PMU_LP_CPU_MASK`，否则 0x0A 源一直被屏蔽 |

Active 模式下建议把 `LP_FAST_CLK` 切到 XTAL 40 MHz，时序最好算；Deep-sleep 下 XTAL
可能关闭，独立模式要改用 RC_FAST 或 PLL_LP，并在共享 ABI 里记录实际频率。

### 2.4 信箱与共享内存

| 项目 | 事实 |
|------|------|
| 信箱基址 | `0x5011_8000` |
| 消息寄存器 | 16 × 32 位，`MB_MESSAGE_0..15` |
| 中断 | `MB_LP_INTR` 直达 LP CPU（ID 26）；`MB_HP_INTR` 经 HP 中断矩阵（索引 4） |
| 写语义 | 写任一消息寄存器会同时置位 LP 和 HP 的 raw 位，与写者无关 |
| 时钟 | `MB_REG_CLK_EN`（偏移 `0x60`）；复位位在 `LP_AON_CLKRST.RST_EN_LP_MAILBOX` |
| PAC | 已补进 `esp32p4.yaml`（见 5.2） |

HP 侧中断矩阵里与 LP 相关的源：

| 源 | 矩阵索引 | 用途 |
|----|----------|------|
| `MB_HP_INT` | 4 | LP → HP 信箱 |
| `MB_LP_INT` | 5 | HP → LP 信箱（LP 侧另走 ID 26） |
| `PMU_REG_0_INT` | 6 | LP CPU 异常、SoC 唤醒、SoC 睡眠被拒、LP 软件唤醒等 |
| `PMU_REG_1_INT` | 7 | LP CPU 唤醒、LP CPU 睡眠被拒、HP 触发 LP、状态切换等 |
| `LP_SW_INT` | 18 | LP 软件中断 |
| `LP_SYSREG_INT` | 19 | LP 系统寄存器 |

HP 侧 [`interrupt.rs`](../esp32p4-hal/src/interrupt.rs) 的 `Interrupt` 枚举没有
`MB_HP_INT`/`LP_SW_INT`，用 `Source::new(4)`/`Source::new(18)` 即可。

## 3. 两种运行模式

### 3.1 协处理器模式（先做）

HP 保持上电，LP 作为低功耗协处理器：

- LP 代码和数据都在 LP SRAM。
- LP 可通过共享内存访问 HP L2MEM，也可直接访问 HP 外设（前提是 HP 已给该外设上电）。
- 同步用信箱；控制面放 LP SRAM。
- 不涉及 PMU 深睡、PAU、LP 引脚模型。

这是 MVP 的目标模式，也是验证启动链最便宜的路径。

### 3.2 独立模式（已打通）

HP 进入 Deep-sleep/掉电，LP 独立处理唤醒事件：

- LP 只能用 LP 域资源：LP SRAM、LP 外设、LP 引脚。
- PMU 保持 LP 域上电、配置唤醒源，必要时用 PAU 备份寄存器。
- 用的是 LP 引脚模型与 LP UART/I2C/I2S/ADC/TIMER/WDT 等外设。
- 深睡时钟源（XTAL 关闭）由 `Pmu` 处理：入睡前把 `LP_FAST_CLK` 切到 RC_FAST。

这条路径已由四个示例覆盖：`deep_sleep_lp_wake`（LP 在 HP 深睡期间跑完并触发唤醒）、
`lp_pin_wake`、`lp_gpio_wake`（LP 引脚作为唤醒源）、`lp_self_sleep`（HP 叫回入睡的 LP 核）。

## 4. 启动、镜像与内存布局

### 4.1 直接启动流程

1. 停核：`PMU.LP_CPU_PWR1.LP_CPU_SLEEP_REQ = 1`，清 `LP_CPU_WAKEUP_EN`。
2. 开时钟：`CK_EN_LP_RAM`、`LP_PERI.CLK_EN.CK_EN_LP_CORE`；用到中断时再开
   `CK_EN_LP_INTR`。
3. 脉冲复位：`LP_PERI.RESET_EN.RST_EN_LP_CORE = 1 → 0`。
4. 清零整个 LP SRAM，拷贝扁平镜像，写入共享 ABI。
5. 写 `LP_SYS.LP_CORE_BOOT_ADDR = 0x5010_8080`（或 P0 确认后的值）。
6. 配置 PMU：`LP_CPU_PWR0.SLP_STALL_EN = 1`、`SLP_RESET_EN = 1`；
   `LP_CPU_PWR2.LP_CPU_WAKEUP_EN = bit22`（HP CPU 触发）。
7. `PMU.HP_LP_CPU_COMM.HP_TRIGGER_LP = 1`。
8. 等待 LP 在共享区写 `MAGIC/STATE=Running`。同时检查
   `PMU.INT_RAW.LP_CPU_EXC_INT_RAW` 与 `LP_SYS.LP_CPU_EXC_PC`，超时返回错误。

停止用 `LP_CPU_SLEEP_REQ`；重新加载前再走一次复位与清零。`LpCore` 限定在 core0
使用，和 `Multicore` 的约束一致。

### 4.2 LP 内存布局

```text
0x5010_8000  0x080   向量表（32 项）
0x5010_8080  ...     .text / .rodata / .data / .bss
0x5010_EC00  0x1000  栈（向下增长，栈顶 0x5010_FC00）
0x5010_FC00  0x0400  共享 ABI（1 KB）
0x5011_0000          LP SRAM 结束
```

- 链接脚本用 `ASSERT` 检查代码不越过 `0x5010_EC00`、栈不越过共享区。
- HP 加载时清零整个 32 KB，`.bss` 自然为 0；共享 ABI 由 HP 在启动前重新写入。
- 共享 ABI 放在顶部，避免被代码/栈增长覆盖。
- 栈建议 4 KB；LP 固件不要用 `alloc`，少用 `core::fmt`，panic 走 `panic-halt`。

### 4.3 扁平镜像

MVP 不做运行时 ELF 解析。`xtask` 把 ELF 的 `SHF_ALLOC` 段按地址拍平，从
`0x5010_8000` 开始填空洞，输出一个裸二进制：

- HP 侧 `LpCore::load(image: &[u8])` 只负责清零、拷贝、检查大小。
- 镜像固定基址 `0x5010_8000`，入口固定 `0x5010_8080`。
- 将来要支持「从 HP L2 内存运行」时再加镜像头；MVP 不做。
- `LP_SYS.LP_STORE0..15` 是 ROM 的暂存寄存器（`LP_STORE9` 已用于 LP UART init
  控制），不要拿来做共享内存或参数传递。

## 5. 现有基础与缺口

### 5.1 已有

- PAC 已有 `lp_sys`、`lp_peri`、`lp_intr`、`lp_gpio`、`lp_io_mux`、`lp_uart`、
  `lp_i2c0`、`lp_timer`、`lp_wdt`、`lp_adc`、`lp_tsens`、`lp_touch`、`lp_i2s0`、
  `lp_ana_peri`。
- [`clock.rs`](../esp32p4-hal/src/clock.rs) 已有 LP 慢/快时钟源选择、`LP_PERI_CLK`
  分频和 `ClockTree::lp()`。
- [`multicore.rs`](../esp32p4-hal/src/multicore.rs) 已经在操作 `LP_SYS`/`PMU`
  启动 HP core1，启动/停放序列可以借鉴。
- [`cache.rs`](../esp32p4-hal/src/cache.rs) 有 `writeback_invalidate` /
  `invalidate` / `uncached_alias`，LP SRAM 会被 `uncached_alias` 原样返回。

### 5.2 缺口

- LP 侧运行时：`_start`、向量表、trap、链接脚本、LP 内存布局。
- LP 固件构建链：`riscv32imac-unknown-none-elf` 目标、扁平镜像、HP 镜像内嵌 LP 镜像。
- HP 侧 `LpCore`：加载、启动、停止、唤醒源、异常/复位原因。
- `LP_MAILBOX` PAC 块：已补进 `esp32p4.yaml`，PAC 提供 `lp_mb`。
- 跨核 ABI：共享状态、命令/应答索引、心跳与 fault 记录。
- LP 外设与引脚模型：LP GPIO/IO MUX 是 LP UART/I2C/ADC 等的前置。
- PMU 深睡/PAU：独立模式才需要。

### 5.3 为什么不复用 `esp32p4-rt`

HP 运行时负责：

- CLIC 中断与 64 字节对齐的 `mtvec`；
- FPU 上下文与 `mstatus.FS`；
- ESP-IDF 两段 flash 镜像与 HP 地址布局；
- HP 的 `.bss`/`.data` 启动流程。

LP 是 `mtvec + 4*ID` 的向量中断、无 FPU、从 LP SRAM 取指，两者的启动与 trap 模型
不同。复用只会把两边都变复杂。

## 6. 总体架构

```text
HP 应用
  ├─ esp32p4-hal::lp_core     生命周期 / 镜像加载 / 启动停止 / 唤醒
  ├─ esp32p4-hal::lp_mailbox  16 个消息寄存器 + 双向中断
  └─ esp32p4-lp-abi           共享内存布局 / 命令码 / 状态机
             │
             │ 加载扁平镜像、写启动地址、PMU 唤醒
             ▼
LP SRAM 0x5010_8000
  ├─ 向量表 / 复位向量 / 代码 / 数据 / 栈
  └─ 共享 ABI
             ▲
             │ LP 固件：esp32p4-lp-rt + esp32p4-lp-hal
             │ 独立 crate，目标 riscv32imac-unknown-none-elf
```

### 6.1 实现形态（已落地）

刻意只加了一个 crate：`esp32p4-lp` 按目标拆模块，而不是拆 crate。

| 模块 | 作用 | 目标 |
|------|------|------|
| `abi` / `regs` | 共享窗口 ABI、LP 寄存器视图（两边共用） | 双目标 |
| `lp` | `start`（向量表、`_start`、trap）、`mailbox`、`gpio`、`delay`、默认 panic | `riscv32imac-unknown-none-elf` |
| `hp` | `LpCore`（加载/启动/停止/异常/复位原因）与 `LpMailbox` | `riscv32imafc` |
| — | 演示固件不在这里，见下一行的独立 crate | — |
| `esp32p4-lp-examples` | 三份演示固件（`src/*.rs`，在 `Cargo.toml` 里逐个声明为 `[[bin]]`），独立 workspace，只依赖 `esp32p4-lp`，编 HP 示例时自动构建 | `riscv32imac` |
| `lp-link.x` | LP 镜像布局（向量表 0x80 + 栈 + 共享窗口） | — |

库本身不编译、不内嵌任何固件：`LpCore` 只接受调用方给的 ELF 或扁平镜像。固件是普通的
Cargo 目标——`esp32p4-lp` 的 build script 在 `riscv32imac` 下把 `lp-link.x` 挂给本包的
二进制和示例，所以 `cargo build -p esp32p4-lp --target riscv32imac-unknown-none-elf
直接产出可加载的 ELF。`esp32p4-examples` 的 build script 在编 HP 代码时用嵌套 `cargo`
（独立 target 目录 `target/lp-build`，避免抢锁）编 `esp32p4-lp-examples`，拷到
`OUT_DIR/lp-images` 并通过 `ESP32P4_LP_IMAGES` 交给示例。

固件 crate 必须是独立 workspace：同一个 workspace 里，IDE 分析和 `--workspace` 构建都会用
HP 目标，`cfg(lp_target)` 不成立，`esp32p4_lp::lp` 直接看不见。

LP 侧先直接用 `esp32p4-pac` 写 MVP；`esp32p4-lp-hal` 从第一个 LP 外设
（LP GPIO）开始补。

### 6.2 所有权

```rust
pub struct LpCore {
    lp_peri: LP_PERI,
    lp_sys: LP_SYS,
    pmu: PMU,
}

impl LpCore {
    pub fn init(
        lp_peri: LP_PERI,
        lp_sys: LP_SYS,
        pmu: PMU,
        clocks: &ClockTree,
    ) -> Self;
}
```

- `LP_PERI`/`LP_SYS`/`PMU` 由 `LpCore` 拥有；需要和 core1 共存时，先
  `Multicore::release()` 拿回 `LP_SYS`/`PMU`，再交给 `LpCore`。
- `ClockTree` 以 `&` 传入，用于 `set_lp_fast_source` 和 `lp()` 里的复位原因。
- LP 固件启动后拥有 LP 外设寄存器；HP 只保留停止/复位/唤醒能力。
- 所有操作限定在 core0，与 `Multicore` 一致。

### 6.3 HP 侧 API 草案

```rust
pub struct LpCore { /* LP_PERI, LP_SYS, PMU */ }

impl LpCore {
    pub fn init(lp_peri: LP_PERI, lp_sys: LP_SYS, pmu: PMU, clocks: &ClockTree) -> Self;

    /// 停止、清零 LP SRAM、拷贝扁平镜像、写共享配置。
    pub fn load(&mut self, image: &[u8]) -> Result<(), Error>;

    /// 直接启动或经 LP ROM 启动，等待 LP 握手。
    pub fn start(&mut self, wake: WakeupSources) -> Result<(), Error>;

    pub fn stop(&mut self);

    pub fn is_running(&self) -> bool;

    pub fn reset_cause(&self) -> LpResetCause;

    pub fn fault(&self) -> Option<LpFault>;

    /// 归还 PAC 外设。
    pub fn release(self) -> (LP_PERI, LP_SYS, PMU);
}
```

`start()` 阻塞等待握手，超时 `panic`；`try_start()` 返回 `Result`，便于把 LP
崩溃和启动超时区分开。错误枚举只列本模块真正返回的错误，符合
[`style-guide.md`](style-guide.md) 第 6 节。

### 6.4 LP 侧入口

一个 LP 镜像就是一个普通 Cargo 目标，不定义 `_start`，也不装 panic handler：它们由
`esp32p4-lp` 的 `lp` 模块在 LP 目标下提供。

```rust
// esp32p4-lp-examples/src/lp_hello.rs
#![no_std]
#![no_main]

use esp32p4_lp::abi::{LP_SHARED_ADDR, LpShared};

#[unsafe(no_mangle)]
pub extern "C" fn main() -> ! {
    let shared = unsafe { LpShared::at(LP_SHARED_ADDR) };
    shared.publish_running();
    let mut beat = 0u32;
    loop {
        beat = beat.wrapping_add(1);
        shared.set_heartbeat(beat);
    }
}
```

## 7. 跨核通信

### 7.1 信箱

信箱是主同步通道：

- 16 个 32 位消息寄存器，基址 `0x5011_8000`。
- 写任意消息会同时置位 LP 和 HP 的 raw 位；双方只使能自己消费的消息索引，并在
  自己的 ISR 中清自己的 raw。
- 建议分配：消息 0 = HP→LP 命令，消息 1 = LP→HP 应答，消息 2 = LP→HP 事件/心跳。
- LP 侧中断 ID 26；HP 侧矩阵索引 4。
- 备选：`LP_INTR.SW_INT_RAW`（LP ID 3）到 HP 矩阵索引 18 的 `LP_SW_INT`。

HP 侧 API 草案：

```rust
pub struct LpMailbox { /* LP_MAILBOX */ }

impl LpMailbox {
    pub fn send(&mut self, index: usize, value: u32);
    pub fn receive(&self, index: usize) -> u32;
    pub fn enable_lp_irq(&mut self, mask: u16);
    pub fn enable_hp_irq(&mut self, mask: u16);
    pub fn clear_lp(&mut self, mask: u16);
    pub fn clear_hp(&mut self, mask: u16);
}
```

### 7.2 共享 ABI

控制结构放 LP SRAM，字段单写者：

```rust
#[repr(C)]
pub struct LpShared {
    pub magic: u32,          // LP 写
    pub version: u32,        // LP 写
    pub state: u32,          // LP 写：Boot/Running/Sleeping/Fault
    pub heartbeat: u32,      // LP 写
    pub wake_count: u32,     // LP 写
    pub fault_cause: u32,    // LP 写
    pub fault_pc: u32,       // LP 写
    pub cmd: u32,            // HP 写
    pub arg0: u32,           // HP 写
    pub arg1: u32,           // HP 写
    pub result: u32,         // LP 写
}
```

不要在 LP SRAM 里用 `AtomicU32` 做 HP/LP 的读改写：TRM 只保证 L2 SRAM 的跨核
原子性。单写者字段 + `fence`/`compiler_fence` 足够；需要原子队列时再放 L2 SRAM，
并先做压力验证。

### 7.3 大批量数据与 cache

音频、ADC 连续采样等大数据放 L2 SRAM：

- HP 写入后、通知 LP 前：`cache::writeback_invalidate`。
- LP 写入后、HP 读取前：`cache::invalidate`。
- LP 访问 L2 约 20 个 LP 周期一次，不适合高频搬运；高频路径优先 LP 外设 + LP SRAM。
- 当前 HAL 没有把 L2MEM 配成 non-cacheable 的公共 API；MVP 不做这个优化。

### 7.4 中断映射

| 方向 | 通道 | 说明 |
|------|------|------|
| HP → LP | 信箱消息 / `LP_INTR.SW_INT_RAW` | LP ID 26 / ID 3 |
| LP → HP | `MB_HP_INTR` | HP 矩阵索引 4，`Source::new(4)` |
| LP → HP | `LP_SW_INT` | HP 矩阵索引 18，`Source::new(18)` |
| LP 异常 | `PMU_LP_CPU_EXC_INT` | 属 `PMU_REG_0_INTR`，HP 侧用 `Interrupt::PMU0`，配合 `LP_SYS.LP_CPU_EXC_PC` |
| LP 唤醒 | `PMU_LP_CPU_WAKEUP_INT` | 属 `PMU_REG_1_INTR`，HP 侧用 `Interrupt::PMU1`；配合 `LP_CPU_WAKEUP_EN` |

## 8. 异常、复位与诊断

- LP 的 trap 入口保存整数寄存器与 `mepc/mcause/mstatus`，无 FPU 上下文。
- 异常默认记录到共享 ABI 的 `fault_cause`/`fault_pc`，然后停核或死循环；
  HP 通过 `PMU_LP_CPU_EXC_INT` 或心跳超时发现。
- `LP_SYS.LP_CPU_EXC_PC` 和 `LP_CPU_DBG_PC` 可从 HP 侧读取，用于定位。
- 复位原因读 `LP_AON_CLKRST.LPCORE_RESET_CAUSE`；首次启动后清
  `LPCORE_RESET_CAUSE_PMU_LP_CPU_MASK`，否则后续 PMU 复位（0x0A）不会更新原因。
- LP JTAG 是 TAP1；MVP 先靠共享心跳和异常 PC 诊断，JTAG 后置。

## 9. 睡眠与唤醒

Active 模式下 LP 核由 HP 触发唤醒：

- `PMU.LP_CPU_PWR2.LP_CPU_WAKEUP_EN` 置 bit22（HP CPU）。
- `PMU.HP_LP_CPU_COMM.HP_TRIGGER_LP = 1` 唤醒。
- `PMU.LP_CPU_PWR0.SLP_STALL_EN` / `SLP_RESET_EN` 控制睡眠时是否 stall/复位。
- `PMU.LP_CPU_PWR1.LP_CPU_SLEEP_REQ = 1` 请求 LP 睡眠。

LP 固件可以：

- `WFI` 等中断（低延迟，适合协处理器模式）；
- 写 `LP_CPU_SLEEP_REQ` 真正下电 LP 核（高延迟，适合独立模式）。

独立模式的唤醒源见 TRM 表 5.10-1：LP GPIO、LP UART、RTC timer、欠压、ETM、
LP I2S VAD、HP 触发等。深睡还要处理 LP 域供电、XTAL 关闭和 PAU 备份，排在
P3 之后。

## 10. 分阶段落地

| 阶段 | 内容 | 依赖 | 验收 |
|------|------|------|------|
| **P0** | 硬件探针：直接启动 vs ROM、`CK_EN_LP_RAM`/`CK_EN_LP_CORE`、启动/停止、魔术字 | 板子 | HP 读到 LP 写的魔术字 |
| **P1** | `esp32p4-lp` 的 LP 运行时 + `lp-link.x` + `lp-build` + HP `LpCore` + `lp_hello` | P0 | HP 打印 LP 心跳计数 |
| **P2** | `LP_MAILBOX` PAC 块 + 共享 ABI + 双向中断 + `lp_pingpong` | P1 | 1000 次 ping-pong 无丢包 |
| **P3** | LP 睡眠请求、HP 唤醒、唤醒源、异常上报、`lp_sleep_wake` | P1/P2、PMU | 睡眠-唤醒计数正确 |
| **P4** | LP 引脚模型 + LP GPIO + `lp_blink` | P1 | 已完成：引脚模型（模式、上下拉、迟滞/保持、矩阵路由）与 GPIO 边沿中断在 v3.2 通过 |
| **P5** | LP UART / LP I2C / LP TIMER / LP WDT | P4 | 完成：WDT、TIMER 周期中断、UART 与 I2C 全部通过（I2C 与 HP 从机对通，见 usage.md 的验证状态） |
| **P6** | LP ADC / TSENS / TOUCH / I2S / VAD + LP ETM | P4/P5 | LP ADC（`lp_adc`）与 TSENS 的 LP 唤醒路径（`lp_tsens`）已完成，见 [usage.md §LP ADC](usage.md#lp-adc)；其余各自示例 |
| **P7** | LP JTAG 调试、性能计数、PAU/深睡 | P3 | 可选 |

**MVP 是 P0–P2**：LP 能加载、启动、用信箱双向通信。P4–P6 才是完整 LP 外设支持。
P0 是唯一有较大未知数的阶段，先做它；P1 的 `LpCore`、LP 运行时和 `xtask` 可以在
P0 结论出来后并行推进。

## 11. 构建与验证

`rust-toolchain.toml` 已包含 `riscv32imac-unknown-none-elf`。

单个固件（普通 Cargo 构建）：

```bash
cd esp32p4-lp-examples && cargo build
# -> ../target/lp-build/riscv32imac-unknown-none-elf/debug/lp_hello (ELF)
```

编 HP 示例时固件自动构建（嵌套 cargo，独立 target 目录）：

```bash
cargo run --bin lp_core
```

HP 侧只需要把 ELF 交给加载器：

```rust
static LP_IMAGE: &[u8] = include_bytes!(concat!(env!("ESP32P4_LP_IMAGES"), "/lp_hello.elf"));
lp.load_elf(LP_IMAGE)?;
```

验证命令：

```bash
cargo check -p esp32p4-lp --target riscv32imafc-unknown-none-elf
cargo clippy -p esp32p4-lp --target riscv32imafc-unknown-none-elf -- -D warnings
(cd esp32p4-lp-examples && cargo clippy -- -D warnings)
(cd esp32p4-lp-examples && cargo fmt -- --check)
cargo fmt --all -- --check
```

## 12. 风险与未决问题

| 风险 | 事实/推断 | 处理 |
|------|-----------|------|
| 直接启动地址语义 | IDF 用 `0x5010_8080`；TRM 措辞有歧义 | P0 同时试 `0x5010_8080` 和 `0x5010_8000` |
| LP RAM 时钟未开 | `CK_EN_LP_RAM` 复位值不明确 | `LpCore::init` 显式置位，并用 LP TCM 时钟 force-on 兜底 |
| ROM 启动卡在 LP UART | LP ROM 默认初始化 UART | 走 ROM 路径时置 `LP_SYS.LP_STORE9` bit0；默认直接启动 |
| L2 共享数据不一致 | HP 侧 L2 是 cacheable | 控制面放 LP SRAM；L2 数据在交接点做 writeback/invalidate |
| LP SRAM 跨核原子无效 | TRM 只保证 L2 的原子访问 | 控制面用单写者字段 + 信箱；原子队列放 L2 并先验证 |
| 复位原因被 PMU 屏蔽 | 0x0A 复位源默认被 mask | 首次启动后清 `LPCORE_RESET_CAUSE_PMU_LP_CPU_MASK` |
| LP 固件过大 | LP SRAM 只有 32 KB | 不用 `alloc`、少用 `core::fmt`、`panic-halt`；链接脚本加 ASSERT |
| 深睡时钟源 | 深睡时 XTAL 可能关闭 | 独立模式改用 RC_FAST 或 PLL_LP，并在 ABI 记录实际频率 |
| 调试探针 | LP 是 JTAG TAP1，probe-rs 支持未知 | 先靠共享 heartbeat + `LP_CPU_EXC_PC` 诊断，JTAG 后置 |

## 13. 非目标与不做的事

- 不在 MVP 里做 LP 引脚模型、LP UART/I2C/ADC、VAD。
- 不在 MVP 里做 PMU 深睡、PAU、掉电检测。
- 不把 LP 固件链接进 HP flash 直接执行；LP 从 LP SRAM 取指。
- 不假设 HP cache 与 LP 看到同一份 L2 数据。
- 不在 LP SRAM 里用跨核 atomic 做队列。
- 不在 `load()` 写好共享配置后再清零 LP SRAM。
- 不默认 LP ROM 路径没有问题；LP UART 初始化是已知坑。

## 14. 参考

- TRM 第 5 章「低功耗处理器」：ISA、CSR、中断/异常、调试、睡眠唤醒。
- TRM 第 9 章「系统与存储器」：LP SRAM/ROM、L2MEM、地址映射、原子访问。
- TRM 第 11 章「复位与时钟」：LP CPU 复位源、LP 时钟树。
- TRM 第 15 章「低功耗管理」：PMU 唤醒源、电源域。
- TRM 第 24 章「LP 信箱控制器」：消息寄存器与中断语义。
- ESP-IDF `components/ulp/lp_core/lp_core.c`：LP 核启动/加载流程。
- ESP-IDF `components/hal/esp32p4/include/hal/lp_core_ll.h`：P4 的寄存器操作。
- ESP-IDF `components/hal/esp32p4/include/hal/lp_mailbox_ll.h`：信箱读写与中断。
- ESP-IDF `components/ulp/subproject/components/lp_core/port/esp32p4/vector_table.S`：
  P4 LP 向量表布局。
- esp-hal `esp-lp-hal` 与 `examples/peripheral/lp_core`：Rust LP 固件的
  构建与链接参考。
