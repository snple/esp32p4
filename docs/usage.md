# ESP32-P4 使用说明

本文是 [README](../README.md) 的详细使用说明，覆盖示例、构建与烧写、日志、外设、总线、
USB、网络、DMA、PWM 和定时器。

## 示例

| 二进制 | 内容 |
|--------|------|
| `blink` | GPIO2 每 500 ms 翻转一次 |
| `gpio_interrupt` | GPIO3 下降沿中断（`GPIO_INTR0` + CPU 线 21）翻转 GPIO2 |
| `gpio_pads` | 打印若干焊盘的直接 IO MUX 功能，演示 `set_mux_function`/`mux_function` 往返 |
| `efuse` | 打印芯片版本、MAC、Flash/PSRAM 参数，以及安全相关的熔丝（安全启动与摘要吊销、Flash 加密与 `SPI_BOOT_CRYPT_CNT`、六个密钥块的用途/是否可读/是否已烧、HUK 生成状态、JTAG/下载/打印开关），并用版本号配置时钟树 |
| `mmu` | 把 PSRAM 物理页 0 映射到 MMU 表项 512，验证 cached/uncached 别名 |
| `clock` | 打印时钟树与 CPLL/SPLL 状态，并对照 `SYSTIMER`（晶振）和 APB 实测 CPU 频率与 `PLL_F80M` |
| `tcm` | 用 `#[tcmfunc]`/`#[ramfunc]` 把代码放进 8 KB scratchpad / SRAM，并打印落点 |
| `multicore` | 启动第二个 HP 核：两核各 10 万次加锁计数、双向互踢中断、各自读到自己的 core id、每核独立的 machine timer |
| `multicore_queue` | 两核之间传 100 万条带序号的消息：验证共享 L1 D-cache（普通写 + release/acquire 即可），并量出环形队列的往返吞吐 |
| `multicore_timers` | 两核各自的中断源：`msip` 自触发与跨核戳（CLINT 的另一核窗口），以及每核一个 `SYSTIMER` 比较器（core0 1 kHz 走线 22、core1 500 Hz 走线 23），核对计数与 2:1 比例 |
| `lp_core` | LP 核：加载内嵌固件、心跳、信箱 ping-pong、停止 |
| `lp_peripherals` | LP 外设自检：引脚模型、GPIO 中断、UART 自环、I2C 探测、TIMER、WDT |
| `lp_adc` | LP ADC：五个通道的 one-shot（HP 侧驱动焊盘给电平）、阈值监视器的双向唤醒中断、解除监视后计数不再增长 |
| `lp_i2s` | LP I2S 从机接收：HP 侧 bit-bang 出 BCK/WS/SD（三对短接焊盘），`MsbAligned` 与 `Philips` 两种 WS 时序各发 320 帧，逐字检查半字互补与左右交替 |
| `lp_vad` | LP 语音检测：HP 侧依次灌入嘶声、1 kHz 方波、嘶声、断续方波，逐帧统计能量门与语音判定，并纠正手册里"每帧 256 采样"与"取一路"两处说法 |
| `lp_touch` | LP 触摸：LP 核把 GPIO6 配成触摸通道 5，自测内部电容、播种基线、按基线的 5% 设阈值，然后由 Touch FSM 连续扫描；手指按排针时 `active` 与按键计数跟着变 |
| `lp_tsens` | LP 温度传感器：读数与换算、自动监测的唤醒中断、放宽窗口后计数停止 |
| `light_sleep` | HP 核浅睡：RTC 定时器计数与比较器命中验证，然后做两次定时睡眠（一次保 XTAL、一次把 XTAL 与 PLL 全断电），打印唤醒原因与心跳 |
| `light_sleep_reject` | 拒绝睡眠的 A/B：LP pad 配成低电平输出并 arm `EXT_IO` 低电平，同一个条件分别“不拒绝”（立即唤醒）与 `rejecting(EXT_IO)`（空掩码 + `reject_cause()`），最后把 pad 拉高证明拒绝掩码对正常睡眠无副作用；睡眠时长用 `Pmu::timer_ticks()` 量 |
| `deep_sleep` | HP 核深睡：武装 RTC 定时器与 RTC 看门狗后关域进深睡，定时器唤醒并报告原因 |
| `uart_wake` | 浅睡被 **UART 自己的边沿计数器**唤醒：LP 核驱动 LP pad GPIO4，板上 GPIO4–GPIO5 短接，GPIO5 经 GPIO 矩阵接进 `UART0_RXD`，`set_wakeup_edges(100)` 后 `wake cause 0x100`（约 400 ms），另 arm `TIMER0` 做兜底。**只能浅睡**——UART 在 `PD_TOP` 里，深睡掉电。三个坑：①同一个 pad 不能既由 LP 矩阵驱动又让 HP 读（该 pad 的输入不再进 HP GPIO 输入寄存器），必须用短接的另一个；②`GPIO_FUNCn_IN_SEL_CFG` 是 **1 基**的（`0x15c + 4*(n-1)`），写错一格会静默路由到别的信号；③LP 侧的 `OUT_W1TC` 在 `LP_GPIO + 0x10`，`+0x0c` 是 `OUT_W1TS`、`+0x08` 是普通 `OUT` |
| `lp_self_sleep` | LP 核自己请求入睡（`PMU_LP_CPU_PWR1.SLEEP_REQ`），HP 侧 `trigger_lp_core()` 把它叫回来：入睡时心跳冻结、状态 `Sleeping`；触发后 LP 镜像**从入口重启**（`boots 1 → 2`），而不是续跑 |
| `deep_sleep_lp_wake` | 深睡只被 LP 核唤醒：没有定时器、没有引脚，LP 镜像等 500 ms 后写 `PMU_HP_LP_CPU_COMM.LP_TRIGGER_HP`，唤醒原因是 `0x2` |
| `lp_pin_wake` | 深睡被**真实的 LP 引脚电平**唤醒：HP 把 LP GPIO8 配成输出并 arm `EXT_IO` 高电平，LP 镜像 500 ms 后拉高它，唤醒原因 `0x1000`、`pins_woken()==0x100`（不需要跳线；用 8 号脚是为了同时证明位图是 `u16`） |
| `lp_gpio_wake` | 深睡被 **LP GPIO 自己的边沿检测器**唤醒（`Wakeup::LP_GPIO`）：`wakeup_lp_gpio(1<<8, PositiveEdge)` + `DeepSleep::with_lp_peripherals()`，LP 镜像拉高 LP GPIO8，唤醒原因 `0x200`、`lp_gpio::wakeup_status()==0x100` |
| `gpio_wake` | **浅睡**被 **HP GPIO 的逐脚电平检测器**唤醒（`Wakeup::HP_GPIO`）：LP 核驱动 GPIO4、板上 GPIO4–GPIO5 短接，GPIO5 作普通 HP 输入，`wakeup_gpio(1<<5, 1<<5)` 后原因 `0x4`、`GPIO_STATUS` 的 bit5 置位 |
| `wdt_sleep` | 深睡兜底 **A/B**：同一份配置跑两轮，看 RTC 看门狗能不能把芯片叫回来。保住 LP 外设域（`with_lp_peripherals()`）时 1 s 就复位（`rst:0x9` / `ResetReason::CoreRwdg`），普通深睡时同一配置睡到 3 s 被 `TIMER0` 叫醒 —— 看门狗在 `PD_LP_PERI` 里，域断了它就不数了 |
| `keep_domains` | 按域保电到底保住了什么：五种掩码各睡一轮，两个见证者（L2MEM 里的标记 + `MCPWM0.TIMER0_CFG0`），结果全部是复位值，`Keep::ALL` 也不例外 —— 并记录了“RAM 标记必须 `cache::writeback`”这个坑 |
| `sleep_current` | 测待机电流用：几乎全部时间在睡，每轮醒一次打印复位原因与唤醒原因；`MODE` 可选关域深睡 / 保域深睡 / 浅睡 / 常亮，用来对比。**测量时必须拔掉控制台**——挂着 USB Serial/JTAG 时主机每次打开端口都会以 `rst:0x17` 复位芯片，把睡眠截断 |
| `psram` | 初始化封装内 PSRAM，整体作为全局堆使用 |
| `psram_split` | 把 PSRAM 分成「cached 全局堆 + uncached DMA 池」两部分 |
| `psram_dma` | PSRAM 上的 DMA 缓存语义：writeback/invalidate 的两个方向、40 轮单双向校验、PSRAM→PSRAM 拷贝 |
| `defmt_log` | 用 `defmt-rtt` 输出日志（需 `--no-default-features --features defmt-rtt`，JTAG 读取） |
| `usb_serial` | 通过 USB Serial/JTAG 打印并回显，同时翻转 GPIO2（两个驱动共享 `HP_SYS_CLKRST`） |
| `usb_cdc` | 全速 OTG（GPIO26/27）上的 CDC-ACM 虚拟串口，回显主机发来的字节 |
| `usb_cdc_hs` | 高速 OTG（内部 UTMI+ PHY）上的 CDC-ACM，512 字节 bulk 包 |
| `usb_uac2` | UAC 2.0 声卡：高速 OTG 的等时端点 ⇄ I2S0 ⇄ ES8311（I2C + APLL 24.576 MHz），单声道 48 kHz/16 bit 双向，主机可改音量与静音 |
| `usb_host_hid` | 全速 OTG 作主机：枚举 USB 键盘，打印按键的 HID usage code |
| `usb_host_hub` | 全速 OTG 作主机：枚举 HUB，端口上电/复位后枚举下游键盘并读按键 |
| `usb_host_iso` | 两个 OTG 口轮流作主机：打印描述符树，选中带等时端点的 alt setting，连续收发 2 s 并报告包数/字节数/丢帧（待上板验证） |
| `timer` | `TIMG0` 的两路通用定时器：100 ms 周期中断闪灯，外加 1 s 的倒计时闹钟 |
| `machine_timer` | CLINT machine timer（每核一个的 SysTick 等价物）：对 `SYSTIMER` 实测频率、单调性、比较器中断与周期重装、溢出标志 |
| `interrupt_nesting` | 中断级别与嵌套：级别 6 抢占级别 2 的处理器、同级与低级别不抢占、`mintthresh` 阈值压住低级别请求、两条同时挂起时按级别排队 |
| `sleep` | 睡眠回归测试：两核同时睡、错开重叠睡、CPU 变频后再睡，全部以 `SYSTIMER` 为准测量 |
| `alarm` | `SYSTIMER` 比较器：250 ms 周期闹钟 + 5 s 一次性 deadline，主循环用 `sleep_until` 睡到下一个检查点 |
| `watchdog` | `TIMG0` 的 MWDT：1 s 超时复位系统，主循环每 100 ms `feed()` 一次 |
| `emac` | 初始化 RMII 以太网（P4 Function-EV 板的 IP101）、扫描 MDIO、自动协商、打印链路状态并收发 ARP 帧 |
| `net_tcp_echo` | DHCP + TCP echo 服务器（需 `--features net`，无堆、无 async） |
| `uart` | `UART1` 内部回环自检：三组数据原样收发，并打印波特率与帧格式 |
| `uart_dma` | UHCI + GDMA-AHB 的 UART DMA：单/多描述符往返、短包超时恢复、换串口重挂、描述符不足与超长接收 |
| `i2c_scan` | `I2C0` 扫描 7 位地址空间，逐个探测并打印应答的从机 |
| `i2c_slave` | `I2C0` 主机 + `I2C1` 从机：7/10 位地址应答、收发、满 FIFO、寄存器访问、非阻塞接口、START/STOP 标志与时钟拉伸 |
| `adc` | 报告 eFuse 校准是否可用，并在四档衰减下采样 13 个 ADC 焊盘 |
| `adc_etm` | ADC 的 ETM 集成：`SYSTIMER` 启动扫描、ADC 阈值事件与 `SYSTIMER` 停流、ADC 事件驱动 GPIO、GPIO 边沿启动扫描、`arm_scan` 不启动的对照 |
| `adc2` | ADC2 的三条路径：五个焊盘的 one-shot、两通道 GDMA 扫描（内部通道 2/3 交替）、200 ms 连续采样并核对采样率 |
| `dma_mem2mem` | GDMA-AHB 的存储到存储拷贝：单描述符 64 B 与四描述符 16 KB 两种链路，逐字节校验并打印吞吐，另用 `CRC-32/MPEG-2` 校验两个方向的 CRC 单元 |
| `dma_axi` | GDMA-AXI 的存储到存储：三组通道对、四种突发宽度、16 位 CRC（引擎 vs 软件），打印吞吐 |
| `dma_weight` | GDMA-AXI 加权仲裁：两路 8×4095 B 拷贝并发，在 7:7 / 15:1 / 1:15 下比较完成时间 |
| `dw_gdma` | DW_GDMA（`DMA`）：四种传输宽度 × 三种 burst 的 mem2mem 全部逐字节校验，实测 164 MB/s |
| `spi` | GP-SPI2 主机对 GP-SPI3 从机（四根飞线）：时钟模式 0–3 × 1/4/32/64 字节双向校验 |
| `spi_dma` | GDMA-AXI 驱动的 SPI 主机 DMA：MOSI→MISO 回环跑 64 B–8192 B（含多描述符、奇长度、越界检查）、对从机的半双工收发、描述符不足的拒绝 |
| `spi_frames` | 帧 API（CMD/ADDR/DUMMY/DATA）对半双工从机：1/2/4 线数据阶段，两个方向各自校验 |
| `spi_octal` | SPI2 8 线数据阶段：从机逐根采样 D0–D7，确认每一位落在正确的线上 |
| `sd` | SDHOST 上的 SD 卡：识别、读 CID/CSD 与容量、读第 0 块、双块写入后回读比对、CMD6 高速模式与 25/40 MHz 吞吐对比 |
| `adc_scan` | ADC1 样式表扫描：两个通道经 GDMA-AHB 交替采样 32 个样本，打印样本数与读数 |
| `adc_continuous` | ADC1 连续采样：20 kSa/s 灌进八帧描述符环，PWM 方波（GPIO20→GPIO16 跳线）验采样率、占空比与频率 |
| `pau_backup` | PAU/REGDMA 备份寄存器：连续块与地址位图两种描述符、软件触发（entry 3）的备份与恢复，再把同一份清单交给 PMU，验证浅睡时状态机自动备份、唤醒后自动恢复 |
| `pd_top_sleep` | `PD_TOP` 下电的浅睡（三组保留清单逐一实测）：RTC 看门狗留在跑 + LP SRAM 轮次记录，睡死能被下一次启动认出来并跳过；结论见「寄存器保留」一节 |
| `rng` | TRNG：`LP_TRNG` 取 4096 个字（1 µs 一个），做每 bit 平衡、每半字节分布、相邻重复与采样计数四项检查，之后每秒打印一个随机数 |
| `aes` | AES 加速器：FIPS-197 单块、SP 800-38A 的 ECB/CBC/CFB128/OFB/CTR（128/256 位密钥）共 14 项对上 `openssl` 生成的期望值，再量 1000 块的吞吐 |
| `sha` | SHA 加速器：七个模式的 `"abc"`/空串/1000 字节已知答案、两种块尺寸的填充边界、按 1/3/7/64/129 字节切片流式喂入，共 31 项对上主机 `hashlib`/OpenSSL，最后在启动时钟与 400 MHz 两档量吞吐 |
| `rsa` | RSA 加速器：1024 位（e=65537）/2048 位（满长指数）/4096 位模幂、2048 位模乘、1024×1024 乘法共 5 项对上主机 `pow()`，再在 100 与 400 MHz 两档对比常数时间开关的耗时 |
| `ecc` | ECC 加速器：P-192/P-256/P-384 三条曲线上各验 `1*G`、`2*G`、随机 `k*G`、`G+2G`、曲线内/外点的验证、`A*B mod n`、`A/B mod n`、以及 Jacobian 点乘用块自己的模运算换回仿射坐标，共 24 项对上主机实现 |
| `rtc_timer` | RTC timer：48 位计数与机器定时器比对（校准后 0% 误差）、100 次连读单调、两个比较器各 250 ms 轮询命中、双目标 150/450 ms 交叠、时间戳双缓冲、disarm 与溢出标志，最后每秒打印 uptime |
| `ecdsa` | ECDSA 验签：三条曲线上各验一份好签名与八份坏签名（`z`/`r`/`s` 各翻一位、公钥换成 `2G`、`r=0`、`s=0`、`r=n`、`s=n`），共 27 项对上主机实现，并量每次验签耗时。**公钥由软件给，不碰 eFuse** |
| `hmac` | HMAC（在 SHA 加速器上实现）：RFC 4231 的七个用例 × SHA-1/224/256/384/512 共 35 个已知答案，再用 1/3/7 字节分片喂同一条消息，共 38 项 |
| `efuse_burn` | eFuse 烧写路径的空跑：预留密钥块用途、写一块密钥、读回、撞"不能把 1 写回 0"的检查，最后确认 11 个块的硬件读寄存器一个字节都没变（**需要 `--features efuse-burn`，且全程不武装真烧**） |
| `flash` | Flash 读写：探测 id/容量、扇区与块擦除、300 字节跨页写、整 4 KiB 扇区往返、读 app 镜像头，并用主机侧 `espflash read-flash` 复核同一份数据 |
| `comparator` | 模拟电压比较器：`PAD_COMP0` 每个字段与 8 级内部参考阶梯的写读回环，然后实时显示边沿锁存（比较本身需要焊盘上外加电压） |
| `pvt_dbias` | PVT 自动 DBIAS：先在外部 DC-DC 供电下试带检查的 `enable_auto_dbias`（本板被拒 `InternalRegulatorOff`）与 `_unchecked`，再用 `Pmu::run_from_internal_regulator` 把域交给片内稳压器、把 CPU 降到晶振后重新接管；两种状态下都做整数闭式校验 + 16 KB 内存比对，最后深睡定时唤醒验证 |
| `tsens` | 温度传感器：每秒打印一次芯片温度，自动选择测量档位 |
| `tsens_etm` | 温度传感器的 ETM：`SYSTIMER` 发 `StartSample` 取一次样、`OverLimit` 事件把 GPIO2 拉高 |
| `ledc` | LEDC：GPIO2 上扫 0/25/50/75/100 % 占空比并回读波形，再用 100 步渐变拉到满占空比 |
| `rmt` | RMT：GPIO2 上自发自收一段 WS2812 波形，逐脉冲比对电平与时长 |
| `rmt_dma` | RMT + GDMA：4800 个编码的 WS2812 帧（48 倍于通道 RAM）经 GDMA 发、经 GDMA 收，逐编码比对 |
| `pcnt` | PCNT：用 LEDC 的 10 kHz 方波计数，验证限值回绕、标志锁存与暂停/恢复 |
| `mcpwm` / `mcpwm_extras` | MCPWM0：前者查计数器/强制电平/三档占空比/互补加死区，后者查同步、捕获、故障跳闸、载波、ETM、事件比较器与中断 |
| `twai` | TWAI0（CAN 2.0B）：把 TX/RX 路由到同一个焊盘做回环，验证标准/扩展/远程帧往返、过滤器正负向、收发中断、位时序与非法输入 |
| `twai_bus` | TWAI0 + TWAI1 双节点真总线：两根跳线各自成线与总线，帧必须由对端应答才算通过，覆盖标准/扩展/远程帧、过滤器与错误计数 |
| `apll` | 音频 PLL：regi2c 模拟总线上的系数与标定、PMU 上电、频率回算；24.576 MHz 实测误差 0.16 ppm |
| `i2s` | I2S0/1/2 标准双槽与 TDM、I2S0 的 PDM 收发、APLL 时钟源；TX 主 / RX 从 + 内部 BCK/WS 共享、SD 单焊盘回环，另用跳线把数据线接到第二个控制器当逻辑分析仪验证密度 |
| `parlio` | PARL_IO 内部回环：TX 主 4 位 1 MHz 经 GPIO16–23 回送到 RX 从机，TX_CS 作 RX 低有效电平使能，64 B 与 5000 B（多描述符）逐字节校验 |

## 快速开始

`esp32p4-examples/src/blink.rs` 每 500 ms 翻转一次 GPIO2：

```rust
#![no_std]
#![no_main]

use esp32p4_hal::delay::Delay;
use esp32p4_hal::gpio::Pins;
use esp32p4_hal::main;
use esp32p4_hal::pac::Peripherals;
use esp32p4_hal::usb_serial_jtag::UsbSerialJtag;

#[main]
fn main() -> ! {
    let dp = Peripherals::take().unwrap();
    let _serial = UsbSerialJtag::init(dp.USB_DEVICE, &dp.HP_SYS_CLKRST, &dp.LP_AON_CLKRST);
    let pins = Pins::init(dp.GPIO, dp.IO_MUX, &dp.HP_SYS_CLKRST);
    let mut led = pins.pin::<2>();
    led.into_output();
    let delay = Delay::init(dp.SYSTIMER);

    loop {
        led.toggle();
        delay.delay_ms(500);
    }
}
```

### 构建与烧写

需要 `riscv32imafc-unknown-none-elf` target 和 [`espflash`](https://github.com/esp-rs/espflash)：

```bash
rustup target add riscv32imafc-unknown-none-elf
cargo install espflash

cd esp32p4-examples
cargo run --bin blink
```

**上板一律用 `--release` 构建**：默认的 `-O0` 在这块芯片上会出现未定位的野跳转（trap 里
`TRAP_CAUSE` 是 load/instruction access fault，`TRAP_EPC` 是每次重编都变的野地址；镜像与
MMU 映射都已用 JTAG 逐字节比对排除），`opt-level = 1` 及以上全部正常。`-O0` 只当编译检查。
（排查工具：`esp32p4_rt` 的 `TRAP_CAUSE`/`TRAP_EPC`/`TRAP_VALUE` + `probe-rs`。）

`esp32p4-examples/.cargo/config.toml` 已把 runner 配成
`espflash flash --chip esp32p4 --monitor`。只生成镜像、不烧写：

```bash
cd esp32p4-examples
cargo build --bin blink --release
espflash save-image --chip esp32p4 \
  ../target/riscv32imafc-unknown-none-elf/release/blink /tmp/blink.bin
```

#### 双核程序与「烧不进去」的复位问题（已修复）

**根因**：`launch_core1` 要把 core1 的入口地址写进 `LP_SYS.BOOT_ADDR_HP_CORE1`，ROM 读它、跳
过去。跳完之后这个地址**一直留在寄存器里**，而 `HP_SYS_CLKRST`（含 core1 的时钟门控和
`REG_RST_EN_CORE1_GLOBAL`）在 always-on 域，**软件级复位（包括 USB 的 chip reset）不会清它**。
于是每次复位之后 ROM 都会按这个残留地址把 core1 又送回**上一份固件**：core0 停在 ROM 的
下载模式等主机同步，core1 却在跑旧代码，同步永远建立不起来 —— `espflash` 就卡在
`Connecting...`，按 RESET 也没用（只是重跑同一份固件，core1 再次被送回去）。

**修复**：core1 起来之后立刻把那个地址清 0。ROM 只在跳转那一次需要它，清掉以后复位时
ROM 会让 core1 停在它自己的轮询循环里，不再干扰下载。ESP-IDF 的 `call_start_cpu1` 和
esp-hal 的 core1 入口（`start_core1_init_impl`）做的正是这一件事。

**效果**：core1 运行中可以直接 `cargo run` / `espflash flash`，不需要按 BOOT，程序里也不
需要写任何配合代码（实测连续多轮 `multicore_queue`、`multicore_timers` ↔ `blink` 互刷全部成功）。

排查时留下的事实（都指向上面这条）：

| 观察 | 说明 |
|---|---|
| `USB_SERIAL_JTAG.CHIP_RST` 读到 `0x3` | 复位请求被硬件检测并锁存，`CHIP_RST_DIS` 也没被置位 —— **复位确实发生了**，问题在复位之后 |
| `HP_POR_RST_BYPASS_CTRL` 全程 `0xff00ff00` | 没有任何 bypass 位被改坏 |
| core1 睡在 `wfi` 里也烧不了 | 复位后它照样被残留地址叫起来，所以"静止"不解决问题 |
| `reset_core1()` 之后能烧 | 那种状态下 core1 停在复位域内，ROM 不会把它拉起来 |

如果以后遇到**别的**工程（比如 IDF 固件、或者把 boot address 留在寄存器里的程序）烧不进去，
退路仍然是让 ROM 抢在程序之前接管：按住 **BOOT**，按一下 **RESET**，烧一个固件，再按一次
RESET。

### 日志怎么才能看见（选一个 logger）

`defmt` 的日志语句本身不带输出通道：只有接上一个 **logger** 才会真的发出去，
而可用的 logger 有两个、彼此互斥，所以要按你用什么工具读日志来选：

| 读日志的工具 | feature | runner | 通道 |
|---|---|---|---|
| `espflash monitor`（只插 USB 线） | `defmt-usb` | `espflash flash --chip esp32p4 --monitor` | USB Serial/JTAG（CDC-ACM），espflash 直接解码 |
| `probe-rs run`（需要 JTAG 调试器） | `defmt-rtt` | `probe-rs run --chip esp32p4` | RAM 里的 RTT 缓冲，只有调试器能读 |

panic 消息也走同一个 logger：默认 panic handler 先关中断，再用 `defmt` 输出
`PanicInfo`，最后执行 `ebreak`。接了调试器就停在 panic 现场；没接调试器时
breakpoint 异常进入 trap 入口，把 `mcause`/`mepc`/`mtval` 存进
`TRAP_CAUSE`/`TRAP_EPC`/`TRAP_VALUE` 后停住核。没有串口输出时，这三个字可以直接
从调试器或 `probe-rs read --chip esp32p4 b32 <TRAP_CAUSE 地址> 3` 读出来：
`mtval` 是出错的那条访存指令用到的地址，野指针问题靠它一眼就能定位。

两个 logger 各定义一份全局 `defmt` 符号，同时启用会链接失败（build script 会
直接报 `mutually exclusive`）。`esp32p4-examples/.cargo/config.toml` 里的 runner
也要跟着配对切换：

```toml
[target.riscv32imafc-unknown-none-elf]
# espflash + defmt-usb
runner = "espflash flash --chip esp32p4 --monitor"
# probe-rs + defmt-rtt
# runner = "probe-rs run --chip esp32p4"
```

```bash
cd esp32p4-examples

# A. 只插 USB 线：日志走 espflash（默认 features 就是 defmt-usb，
#    帧前缀和 ELF 里的 LOG_FORMAT 标记让 espflash 自动按 defmt 解码）
cargo run --bin efuse          # HAL 和示例自己的日志都可见

# B. 接了 JTAG 调试器：日志走 RTT（runner 也要换成 probe-rs）
cargo run --bin defmt_log --no-default-features --features defmt-rtt
```

默认 features 是 `defmt-usb` + `net`（`defmt` 由它隐含，走 espflash 工作流）。
除 `defmt_log` 外，所有示例都用默认的 `defmt-usb` transport，并在 `main` 开头
调用 `UsbSerialJtag::init` 打开端口——logger 在时钟未打开时会直接丢帧，panic
消息也一样。只有 `defmt_log` 声明了 `required-features = ["defmt-rtt"]`，
是保留的 RTT 示例。

想默认改用 probe-rs/RTT，把 [esp32p4-examples/Cargo.toml](../esp32p4-examples/Cargo.toml)
里的 `default` 改成 `["defmt", "defmt-rtt", "net"]`；各示例开头的
`#[cfg(feature = "defmt-rtt")] use defmt_rtt as _;` 会让它们照常走 RTT。

> `DEFMT_LOG` 必须保留（仓库已配成 `debug`）。defmt 1.x 在没有它时只编译 `error!`，
> 所有 `info!`/`debug!` 会直接在编译期消失，看起来就像"日志没工作"。它配在
> `esp32p4-examples/.cargo/config.toml` 里，所以**要在那个目录下 cargo build/run**；
> 从仓库根目录构建会绕开这份配置，日志同样会消失。

如果 `espflash monitor` 把日志打成一堆二进制乱码，说明它没认出 `defmt` 帧——4.7.0
的 `monitor` 不会自己从 flash 里找 `LOG_FORMAT` 标记，把 ELF 递给它就行：

```bash
espflash monitor --chip esp32p4 --log-format defmt \
  --elf target/riscv32imafc-unknown-none-elf/release/mcpwm
```

## USB Serial/JTAG

P4 内置的全速 USB 设备控制器同时实现了 CDC-ACM 串口和 JTAG 桥，也就是
`espflash` 用来烧写的那个口。一根 USB 线同时提供烧写、日志和调试，不需要
USB 转串口芯片。

```rust
use core::fmt::Write;

use esp32p4_hal::usb_serial_jtag::UsbSerialJtag;

let mut serial = UsbSerialJtag::init(
    dp.USB_DEVICE,
    &dp.HP_SYS_CLKRST,
    &dp.LP_AON_CLKRST,
);

writeln!(serial, "hello").ok();   // 写入并 flush
let mut buf = [0u8; 64];
let n = serial.read(&mut buf);    // 主机发来的字节；没有就返回 0
```

- `init` 只打开 APB 时钟、48 MHz PHY 时钟和内部 PHY，**不复位模块**。千万**不要**在
  应用里脉冲 `LP_AON_CLKRST.RST_EN_USB_DEVICE`（IDF 的 LL 层有这一句）：实测它会让
  CDC 和 JTAG 一起变成“枚举着但不应答”，只能断电并按住 BOOT 复位进下载模式重烧才恢复。
- 写入 `EP1` 的数据留在 64 字节 TX FIFO 里，`flush()` 置 `EP1_CONF.WR_DONE`
  后才作为一包发给主机。
- **“没有输出”先确认有人在读**：`SERIAL_IN_EP_DATA_FREE` 只在主机打开端口轮询时读 1
  （实测端口关着是 `0x0000_0000`、打开后是 `0x0000_0002`），所以没人看的时候第一个字节
  就被丢掉，芯片并不是死了。要判断有没有读者用 `has_host()`（看
  `INT_RAW.IN_TOKEN_REC_IN_EP1`），一次性报告可以先 `wait_for_host()` 再打印 ——
  `wdt_sleep` 的结论行就是这么做的。用 `espflash monitor --no-reset` 重连时也见过
  收不到东西的，换 `cat /dev/ttyACM0` 或重新跑一次 `monitor` 更可靠。
- 除 `write_byte` 外的接口都带约 10 ms 超时：`write` 返回实际写入字节数，`flush`
  返回这一包是否被取走。`write_byte` 在 FIFO 满且无主机时会一直自旋（文档已注明）。
- `HP_SYS_CLKRST` 是借用而不是独占的，所以 USB Serial、GPIO（`Pins::init`）等驱动
  可以同时初始化。
- USB Serial/JTAG 与 `USB_WRAP` 的 OTG FS 共享两个全速 PHY，默认占用 PHY 0；
  两个口同时使用时才需要 `UsbSerialJtag::select_phy`。

`defmt` 默认就走这个端口（`defmt-usb`），日志用 `espflash monitor` 就能看到，
不需要调试器——详见[日志怎么才能看见](#日志怎么才能看见选一个-logger)。示例都在
`main` 开头调用 `UsbSerialJtag::init`；时钟未打开时 logger 丢弃日志，而不是去访问
未上时钟的寄存器。

## USB OTG

P4 有两个独立的 DesignWare OTG 控制器，`esp32p4-usb` 用同一套寄存器定义
（`src/dwc.rs`）驱动它们，**slave 模式**（CPU 搬 FIFO，无 DMA）、**轮询**
（无中断、无 async），既能当设备也能当主机：

| 控制器 | 基地址 | 速率 | PHY | 驱动 |
|--------|--------|------|-----|------|
| `USB_OTG11` | `0x5004_0000` | 全速 12 Mbit/s | 内部全速 PHY，D+/D- 在 GPIO27/26 | `UsbFs` / `UsbHostFs` |
| `USB_OTG20` | `0x5000_0000` | 高速 480 Mbit/s | 内部 UTMI+ PHY，不占 GPIO | `UsbHs` / `UsbHostHs` |

同一时刻一个核只能归一侧所有：设备驱动与主机驱动共用「核是否被占用」的标记，
重复初始化会 panic。

### 设备模式

```rust
use esp32p4_usb::class::cdc_acm::CdcAcm;
use esp32p4_usb::{FsResources, UsbFs};
use esp32p4_usb::{UsbBusAllocator, UsbDeviceBuilder};

let allocator = UsbBusAllocator::new(UsbFs::new(FsResources {
    clkrst: &dp.HP_SYS_CLKRST,
    lp_aon_clkrst: &dp.LP_AON_CLKRST,
    usb_wrap: &dp.USB_WRAP,
    gpio: &dp.GPIO,
    io_mux: &dp.IO_MUX,
}));
let mut serial = CdcAcm::new(&allocator);              // bulk 包大小取 UsbBus::MAX_PACKET_SIZE
let mut device = UsbDeviceBuilder::new(&allocator, 0x303a, 0x1001)
    .manufacturer("Espressif")
    .product("ESP32-P4 CDC")
    .build();

loop {
    device.poll(&mut [&mut serial]);                    // 收发一帧，建议 ≥ 每 5 ms 一次
    let mut buffer = [0u8; 64];
    if let Ok(n) = serial.read(&mut buffer) {
        serial.write_all(&buffer[..n], 1_000_000);      // 预算用完就丢弃，不死等主机
    }
}
```

层次（上三层来自共享 crate `usb-stack`，本仓库只提供最底层驱动）：

```text
class::cdc_acm::CdcAcm        usb-stack：接口描述符 + 端点回调
device::UsbDevice             usb-stack：枚举状态机、标准请求、EP0 控制传输
bus::UsbBus                   usb-stack：allocate / poll / read / write
UsbFs / UsbHs                 esp32p4-usb：DWC OTG 寄存器、FIFO 分配、复位与枚举
```

`UsbFs`/`UsbHs` 通过 `UsbBus::MAX_PACKET_SIZE`（64 / 512）告诉 class 该用多大的
bulk 包，因此同一个 `CdcAcm` 在全速和高速控制器上都能直接用。

要点：

- **DWC 寄存器不在 `esp32p4.yaml` 里**：寄存器手册由 IP 厂商 NDA 限制，
  `USB_OTG11`/`USB_OTG20`，因此 `src/dwc.rs` 按 ESP-IDF 的
  `soc/usb_dwc_struct.h` 手写了设备模式子集（偏移 + 位域常量），其余寄存器一律
  仍走 PAC。
- **FIFO**：共享数据 FIFO 全速 200 words、高速 896 words（运行时从
  `GHWCFG3.DFIFODEPTH` 读）。`alloc_ep` 按 MPS 预留：每个 IN 端点至少 16 words
  的专用 TX FIFO，OUT 端点占 RX FIFO，剩下的都归 RX；装不下直接返回
  `EndpointMemoryOverflow`。
- **OUT 暂存**：轮询把收到的包搬进 1 KiB 的暂存池（`OUT_STAGING_BYTES`），
  `read()` 再从池里取；因此 `UsbBusAllocator` 只有 ~1.3 KiB，可以安全放在
  `main` 的栈上（栈 16 KiB）。
- **控制传输**：EP0 支持多包数据阶段、ZLP 规则和状态阶段；控制端点的 MPS
  必须是 8/16/32/64，描述符与寄存器保持一致。
- **地址**：DWC 要求 `SET_ADDRESS` 的地址在状态阶段之前写入 `DCFG.DAD`，
  所以 `UsbBus::SET_ADDRESS_BEFORE_STATUS = true`。
- **全速口的 OTG 输入**：`USB_OTG11` 通过 GPIO matrix 取 `IDDIG`/`AVALID`/
  `BVALID`/`VBUSVALID`/`SESSEND`，驱动把它们固定成「已上电的总线上的外设」
  电平；同时用 `GOTGCTL.BVALIDOVEN` 强制 B 会话有效（板子不把 VBUS 引到 PHY，
  总线供电的设备掉电后本来也无法工作）。
- **核软复位**：`GRSTCTL.CSftRst` 在 v4.20a 之前的核（全速口）里自清，之后
  （高速口）则保持置位、改由 `CSftRstDone` 报告完成并由软件清这两位。`AHBIdle`
  在发出复位前就已经是 1，不能当完成条件——等它会让后面的 `GUSBCFG.FDMOD`
  落在复位过程中被丢掉，`GINTSTS.CURMOD` 永远不为 0。
- **高速口的 PHY**：需要 `HP_SYS.OTG_SUSPENDM=1` 才能检测拔插；芯片 3.0 起
  D+/D- 的 15 kΩ 下拉由软件控制（`LP_SYS + 0x204` 的 bit1/2 清零），更早的
  版本由 OTG 核自己管，写入被忽略。
- **与 USB Serial/JTAG 共存**：两个全速控制器分时复用两个内部 PHY，默认
  OTG FS 用 PHY2（GPIO26/27），USB Serial/JTAG 用 PHY1（GPIO24/25）；需要交换时
  调 `UsbSerialJtag::select_phy`，OTG 驱动不碰这个选择。
- **等时端点**：没有握手也没有数据翻转；`DOEPCTL.INT` 必须写明服务间隔
  （高速下 `bInterval` 是指数，`4` 要写成 8），否则核不知道在哪几个微帧接收。
  OUT 端点按帧装载 `DOEPTSIZ`（`XFERSIZE` = 一帧的字节数，`PKTCNT` = 一帧的包数），
  在 `OUT_DONE` 状态里重装，因此 `poll()` 必须比端点间隔快得多——48 kHz、
  1 ms 一包的 UAC 声卡在 400 MHz 下实测一次循环 3 µs。
- **限制**：事务级传输（一次 `read`/`write` 一个包）。

### UAC 2.0 声卡（`usb_uac2`）

`usb-stack` 的 `device::class::uac2` 提供 Audio Class 2.0 的音频控制（AC）与
音频流（AS）接口，本仓库的示例把它接到 ES8311 + I2S0：

```text
主机 ══ USB_OTG20（等时）══ Uac2Class ── 字节环 ── I2S0 TX ─┐
                                                          ES8311
主机 ══ USB_OTG20（等时）══ Uac2Class ── 字节环 ── I2S0 RX ─┘
```

- 接口：播放 `0x01 OUT`（`sync None`）+ 录音 `0x81 IN`（`async`），单声道
  S16_LE 48 kHz，每 1 ms 一包 96 字节；`IAD` 把两个接口绑成一个功能。
- 拓扑：`Clock Source → 播放 IT → Feature Unit（静音 + 音量）→ OT`，
  以及 `录音 IT → OT`。Linux 的 UAC2 从不读格式描述符里的 `tSamFreq`，而是读
  Clock Source 的 `GET_RANGE`（先读 2 字节个数，再读 `2 + 12 n`），因此范围里
  必须给出 `48000/48000/0` 这样的单点 triplet。
- 请求编码：UAC 2.0 用 `bRequest = 0x01/0x02` 加 IN 方向位表示
  `GET_CUR`/`GET_RANGE`，与 UAC 1.0 的 `0x81/0x82` 不同；class 两种都接受。
  `wIndex` 高字节是实体 ID、低字节是接口，`wValue` 是
  `(selector << 8) | channel`。
- 音量分辨率报 128（0.5 dB），与 ES8311 的 8 位音量寄存器一致；报 1（1/256 dB）
  会让 Linux 警告「range 大得不像话」。
- 采样时钟来自 APLL：24.576 MHz → MCLK 12.288 MHz（256 × fs），实测
  12 287 998 Hz；I2S0 TX 作主、RX 从 + `share_bck_ws`，两个方向各挂一个
  GDMA 环，软件在环和 USB 包之间做字节队列。主机包迟到时重复最后一帧
  （zero-order hold），比补静音听起来平顺得多。
- **CPU 必须跑到顶频**：bootloader 出来时 CPU 只有 CPLL 的四分之一（本板
  100 MHz），一次主循环 ≈ 12 µs；`ClockTree::set_cpu_frequency` 升到 400 MHz 后
  变成 ≈ 3 µs，`delay::micros` 也要用 `MachineTimer::init(clocks.cpu_hz())`
  重新校准，否则默认按 100 MHz 换算。
- 播放方向实测**不丢包**：连续 4 轮各 6 s 的 48 kHz 播放，每轮 5995/6000 包，
  包间隔最大值 1016 µs（服务间隔 1 ms，抖动 16 µs）；录音 5 s 得到 240000 帧。
- 如果播放出现每 40 ms 一次的 1 ms 空档，先查线缆。曾经用一根劣质线复现过
  2.4 % 的丢包：主循环间隔最大 56 µs、`DOEPCTL.EPENA` 恒为 1、`DOEPTSIZ` 读回
  与写入一致、`GRXSTSP` 无溢出/错误、`DOEPINT` 除 `XFERCOMPL` 外一位都没置起，
  而 usbmon 显示主机 6 s 提交 6042 包（每包 96 字节，completion 全部 status 0）
  设备只收到 5859 包——两端都不认为丢了包，USB 2.0 的等时传输又没有重传，
  于是只可能是链路层的 CRC 错误。换线后丢包归零，同一条链路上的「chirp 失败
  回落全速」和描述符读取超时也一并消失。
- 间隔不要小于 1 ms：slave 模式的核每 2 个微帧才能收 1 包，125 µs 间隔下
  8000 包/s 的主机流只收到 4000 包/s，250 µs 收 74 %；1 ms 才是满速。
  录音方向每秒 1000 包无损。

### 主机模式

主机侧同样是 slave + 轮询，也分两层，且协议层与设备侧一样放在共享 crate
`usb-stack` 的 `host` 模块里，本仓库只提供控制器实现：

```text
host::class::hid::Keyboard     HID boot 键盘（其余 class 自备）
host::Device / host::Pipe      枚举、控制传输、bulk / interrupt 传输
host::Device / host::IsoPipe   枚举、控制传输、等时传输（一次一包）
host::HostController           trait：port_status / reset_port / alloc_channel / configure / setup /
                               transfer_in / transfer_out / transfer_iso_in / transfer_iso_out
UsbHostFs / UsbHostHs          DWC OTG 主机模式驱动（本仓库）
```

`usb-stack` 本身按方向分层：`device`（总线 trait、控制管道、状态机、class）与
`host`（枚举、控制传输、管道、HID），两端共用的词汇表放在根模块
`endpoint` / `descriptor` / `request`——其中 `request::Request` 既解析设备收到的
8 字节 SETUP 包，也负责主机侧构造与编码。

```rust
use esp32p4_usb::host::Host;
use esp32p4_usb::host::class::hid::Keyboard;
use esp32p4_usb::{FsResources, UsbHostFs};

let controller = UsbHostFs::new(FsResources {          // 与设备模式共用资源结构体
    clkrst: &dp.HP_SYS_CLKRST,
    lp_aon_clkrst: &dp.LP_AON_CLKRST,
    usb_wrap: &dp.USB_WRAP,
    gpio: &dp.GPIO,
    io_mux: &dp.IO_MUX,
});
let host = Host::new(&controller);

let device = host.enumerate()?;                       // 复位端口 + 枚举（地址 1）
device.set_configuration(1)?;
let keyboard = Keyboard::open(&device)?;               // SET_PROTOCOL / SET_IDLE + 打开中断端点

let mut previous = Default::default();
loop {
    if let Ok(report) = keyboard.read() {             // 设备没变化时返回 Timeout
        for key in report.new_keys(&previous) {
            defmt::info!("key {}", key);
        }
        previous = report;
    }
}
```

`Host::enumerate` 做的是一套固定序列：复位端口 → `GET_DESCRIPTOR(DEVICE, 8)`
拿到 `bMaxPacketSize0` → `SET_ADDRESS` → 重新读设备描述符 → 读配置描述符
（先读 9 字节头拿 `wTotalLength`）→ 返回 `Device`。之后 `Device::control`
可以发任意控制请求，`Device::open` 把某个端点变成 `Pipe`。

要点：

- **通道与 PID**：每个端点占一个 host channel（`HCCHAR`），驱动按事务编程
  `HCTSIZ` 并置 `ChEna`，等核心 `ChHltd` 后再读 `HCINT`。数据翻转由协议层自己
  记账（`Toggle`），不依赖核心跨传输保存 PID，因此换地址、重配通道都不会错位。
- **NAK 与错误**：NAK 在驱动内重试（`NAK_RETRIES`，约 100 ms，HID 轮询就靠它），
  事务错误重试 3 次；STALL 直接返回 `HostError::Stall`，由调用方发
  `CLEAR_FEATURE(ENDPOINT_HALT)`（`Device::clear_halt`）并重置翻转。
- **FIFO 划分**：RX = 2 个最大包 + 8、非周期 TX = 1 个最大包 + 8、周期 TX =
  1 个最大包 + 8；HS 上共 536 ≤ 896 words。每个 OUT 事务前先 flush 对应 TX
  FIFO，避免上一次失败残留的包被当成新数据。
- **全速口的主机配置**：OTG 输入改接成 A 设备电平（`IDDIG=0`、`AVALID=1`、
  `VBUSVALID=1`、`BVALID=0`、`SESSEND=0`），并打开 `USB_WRAP` 的
  `srp_sessend_override`，让 PHY 认为 VBUS 正常；`GOTGCTL` 用 `AVALIDOV` /
  `VBVALIDOV` 固定会话，`GUSBCFG.FHMOD=1` 强制主机模式。
  低速设备接在端口上时把 `HCFG.FSLSPclkSel`/`HFIR.FrInt` 切换到 6 MHz。
- **高速口的主机配置**：`GUSBCFG` 选 UTMI+（`PHYIF=1`、`TOCAL=5`），并且必须
  把 `LP_SYS + 0x204` 的 bit1/2 **置位**——主机要 15 kΩ 下拉，设备模式则清零。
- **VBUS 由板子提供**：`HPRT.PrtPwr` 只是告诉核心「端口已上电」，芯片本身没有
  5 V 开关；板上没有 VBUS 开关时请用带电源的 HUB。
- **HUB 支持**：`usb-stack` 的 `host::class::hub` 负责 HUB 类请求（读 HUB 描述符、
  端口上电、端口状态/复位、子设备枚举），`host::AddressPool` 分配 1–126 的地址。
  全速口直接支持 FS HUB 及其 FS/LS 下游设备（LS 下游由驱动置
  `HCCHAR.LSPDDev`）。P4 的高速主机核不带 TT（寄存器表里没有 `HCSPLT`），所以
  FS/LS 设备接在高速 HUB 后面会得到 `HostError::Unsupported`，这是非目标而不是待补
  的驱动功能；改用 `UsbHostHs::new_fsls_only` 让高速核以 FS/LS-only 主机工作，HUB
  就会以全速枚举，下游 FS/LS 设备无需拆分事务（与 ESP-IDF 的 `fsls_only` 相同）。
  HS HUB 后面的 HS 设备仍可用普通 `UsbHostHs::new`。
- **等时传输**：`Device::open_iso` 接受 `EndpointType::Isochronous` 的端点（这类
  端点通常只在非 0 的 alt setting 里出现，先用 `Request::set_interface` 选过去），
  返回 `IsoPipe`。等时端点没有握手也没有重传，所以一次调用只搬一包，`read` 返回
  `Ok(0)` 表示这个服务间隔没拿到数据——是丢帧而不是错误，`write` 丢帧同样静默。
  驱动在每次传输前等 `HFNUM` 走一帧再启通道，因此背靠背调用天然是「全速一帧一包、
  高速一微帧一包」；`bInterval` 大于 1 的端点由调用方自己跳帧。`HCCHAR.OddFrm` 没置：
  厂商寄存器表没写它在这个 IP 上的语义，按帧对齐已经能保证包不会落在错误的帧里。
  **状态**：代码与示例已就位，但手上没有等时设备，尚未上板验证。

```rust
// 等时端点通常只在非 0 的 alt setting 上，先切过去再打开。
device.control(&Request::set_interface(1, 1), &mut [])?;
let pipe = device.open_iso(&endpoint)?;               // endpoint 来自配置描述符

let mut packet = [0u8; 96];
loop {
    match pipe.read(&mut packet) {
        Ok(0) => {}                                   // 这个间隔丢帧，下一帧照常
        Ok(length) => play(&packet[..length]),
        Err(error) => break,                          // 设备掉了
    }
}
```

- **限制**：HUB 可级联（全速链路上）；多包流水（transfer level）未实现；主机口不
  支持 SRP/HNP（芯片的 ID/VBUS 悬空）。

## 以太网 MAC

P4 内置 DesignWare 10/100 MAC + DMA，通过 RMII 连接外部 PHY
（LAN8720 / DP83848 / IP101 之类）。寄存器表里没有这个外设，所以寄存器定义来自 TRM
第 53 章，已直接写进 `esp32p4.yaml` 的 `EMAC` 外设。正常构建不需要 TRM 源或 Python。

```rust
static mut BUFFERS: EmacBuffers<8, 4> = EmacBuffers::new();

// 官方 P4 Function-EV 板：IP101GRI，PHY_AD0 上拉 -> MDIO 地址 1，
// nRST 接 GPIO51（拉高前 PHY 不响应 MDIO）。
let mut phy_reset = pins.pin::<51>();
phy_reset.into_output().set_low();
delay.delay_ms(100);
phy_reset.set_high();
delay.delay_ms(300);

let rmii = RmiiPins::new(
    pins.pin::<49>(), // TXEN
    pins.pin::<34>(), // TXD0
    pins.pin::<35>(), // TXD1
    pins.pin::<30>(), // RXD1
    pins.pin::<29>(), // RXD0
    pins.pin::<28>(), // CRS_DV
    pins.pin::<50>(), // REF_CLK（PHY 输出的 50 MHz）
    pins.pin::<31>(), // MDC
    pins.pin::<52>(), // MDIO
);
let (gpio, io_mux) = pins.release();

// SAFETY: `BUFFERS` is only handed to the driver, once.
let mut emac = Emac::init(
    dp.EMAC,
    rmii,
    EmacConfig {
        phy_address: 1, // PHY 的 strapping 决定的 MDIO 地址
        ..EmacConfig::default()
    },
    unsafe { &mut *core::ptr::addr_of_mut!(BUFFERS) },
    EmacResources {
        gpio: &gpio,
        io_mux: &io_mux,
        hp_sys: &dp.HP_SYS,
        clkrst: &dp.HP_SYS_CLKRST,
        lp_clkrst: &dp.LP_AON_CLKRST,
    },
);

let link = emac.autonegotiate();   // 5 s 超时，返回协商结果
emac.transmit(&frame)?;            // 帧不带 FCS
if let Some(rx) = emac.receive() {
    // ...
    emac.release_frame();
}
```

要点：

- **引脚**：RMII 数据/时钟是 **IO MUX 的专用 GMAC 功能（Function 3）**，不是普通 GPIO，
  也不走 GPIO matrix —— 选中功能后 pad 直接连到 MAC，连输出使能都由 MAC 控制，
  `GPIO_ENABLE` 对它无效（IDF `gpio_hal_iomux_out` 的注释："as long as the func sel
  is not GPIO, the oe can only be controlled by the peripheral"）。可用的 pad 分组是
  GPIO28-36 / 40-48 / 49-54。MDC/MDIO 没有专用功能，走 GPIO matrix，可以放在任意引脚，
  但 `OEN_SEL` 仍留给 MAC：MDIO 是双向的，MAC 必须在 PHY 应答前释放总线。
  `RmiiPins::new` 用 `Pin<N>` 参数做类型检查，引脚不带 GMAC 功能会编译失败。
- **时钟**：`RefClock::External` 由 PHY 提供 50 MHz 到 `REF_CLK`（推荐）；
  `RefClock::InternalMpll` 用 MPLL 500 MHz / 10 输出到 `REF_50M_CLK`，需板上回环到
  `REF_CLK`。RMII 模式下 EMAC 时钟树由 `HP_SYS_CLKRST.PERI_CLK_CTRL00/01` 配置，
  复位在 `LP_AON_CLKRST.HP_SDMMC_EMAC_RST_CTRL`（不在 HP 复位门里）。
  另外 `HP_SYS_CLKRST.SOC_CLK_CTRL1.REG_EMAC_SYS_CLK_EN` 才是外设自身的时钟门控，
  没打开时**第一次访问 MAC 寄存器就会 fault**（现象是程序在 `Emac::init` 里静默挂死），
  驱动在钟树配置前先把它置位。
- **DMA**：32 字节增强描述符、`ALT_DESC_SIZE = 1`，描述符和缓冲区必须常驻
  `static`。驱动通过 [`cache`](../esp32p4-hal/src/cache.rs) 在交给 MAC 前 writeback、
  在读回前 invalidate；放在 PSRAM uncached 窗口则不需要维护。
- **描述符和缓冲区各自独占一个 cache 行**（`#[repr(C, align(64))]`）。cache 维护以整行
  为单位，而描述符只有 32 字节：两个描述符共用一行时，写回当前描述符会把它邻居里 DMA 刚
  写好的 `OWN`/状态字一起写回成旧值——那一帧就凭空消失，而**所有错误计数器仍然是 0**
  （MAC 没丢，是驱动把它"写没"了）。症状极隐蔽：跑一阵流量后空闲 ping 从 3 ms 变成
  1–4 s、`rx` 计数每秒为 0 然后一次跳满整个环、TCP 连接大面积超时，重启板子又好一阵。
  诊断方法是把环的"待处理描述符数"（`Emac::rx_pending()`）打出来：卡住时它停在几十个，
  说明帧在环里、是驱动没读。
- **中断**：当前是轮询驱动，`DMAIN_EN` 和 `EMACINTMASK` 全部屏蔽，
  `transmit`/`receive` 都不阻塞等待。
- **统计**：这块 MAC 没有 Synopsys 的 MMC 计数器块，真计数只有 `DMAMISSEDFR` 里的两个:
  `Missed_FC`（没有空闲描述符而丢的帧）和 `Overflow_FC`（RX FIFO 溢出丢的帧）。该寄存器
  **读清**，所以 [`Emac::stats`](../esp32p4-hal/src/emac/mod.rs) 每次采样先累加，返回的是自
  `init` 以来的累计值。描述符状态位和 `DMASTATUS` 都是"看一眼就没了"的一次性状态，不为了
  凑一张 MMC 表去软件复刻。

  ```rust
  let stats = emac.stats();          // rx_missed / rx_fifo_overflows，单调递增
  let pending = emac.rx_pending();   // 环里已收到、但还没被读走的帧数
  ```

  两个数字就能定位方向：`rx_pending` 卡在高位 = 帧在环里、驱动没读；`rx_missed` 在涨 =
  驱动来不及取；两者都是 0 而外部丢包 = 丢在 MAC 之外。
- **PHY**：`mdio_read`/`mdio_write` 是 clause-22 原始寄存器访问，
  `poll_link` 读标准 BMSR/BMCR/ANLPAR 推断速率与双工并同步到 MAC，
  `autonegotiate` 重新发起协商。厂商专有寄存器（例如 LAN8720 的 SCSR）需自行读写。
  IP101 的 ID 是 `0x0243:0x0c54`，`phy_address` 必须与其 strapping 一致
  （`PHY_AD0` 上拉即地址 1），否则 MDIO 全部读回 `0xffff`。
- **站地址过滤**：地址写入 `ADDR0HIGH`（字节 5-4）/`ADDR0LOW`（字节 3-0，字节 0 在 bit7:0）。
  字节序写反时广播/组播照收，但发给本站的单播帧会被 MAC 静默丢弃。
- **用 eFuse 里的出厂 MAC**，不要用 `EmacConfig::default()` 的 `02:00:00:00:00:01`：本地
  管理地址会让部分 AP/网桥的转发行为异常（实测换回真实 MAC 后，宿主机到板子的 ICMP 丢包
  从 10–80% 降到 0%）。`Efuse::mac()` 负责把 `RD_MAC_SYS1`（前两个字节）和
  `RD_MAC_SYS0`（后四个字节）拼成传输顺序，两个寄存器都是"首字节在最高位"。

## TCP/IP（smoltcp）

网络栈适配 `smoltcp 0.14`，**同步轮询、无 async、无执行器**，并且默认不依赖堆。
`Emac` 直接实现 `smoltcp::phy::Device`，`Net` 把 interface 和 socket 表打包，
由应用自己的主循环驱动：

```rust
let mut net = Net::new(
    &mut emac,
    SocketSet::new(&mut SOCKET_STORAGE[..]),   // 或用 Net::new_alloc
    mac_address,
    delay::micros(),                            // TCP ISN 随机种子
);
net.start_dhcp();
net.wait_dhcp(&mut emac, 10_000);               // 忙轮询，仅用于启动阶段

let socket = smoltcp::socket::tcp::Socket::new(rx_buf, tx_buf);
let handle = net.sockets_mut().add(socket);

loop {
    net.poll(&mut emac);                        // 收发所有就绪帧 + 跑 timers
    // 从 net.sockets_mut() 取 socket 做业务
    delay.delay_ms(net.poll_delay().map(|d| d.total_millis().min(20) as u32).unwrap_or(5));
}
```

| feature | 作用 |
|---------|------|
| `net` | 以太网 + IPv4 + TCP/UDP/ICMP + DHCP 客户端 + DNS 客户端，socket 表由用户提供 `&mut [SocketStorage]` |
| `net-alloc` | 同上，但 `Net::new_alloc` 用全局分配器（PSRAM 堆）持有 socket 表 |
| `net-ipv6` | 追加 IPv6 / SLAAC / 分片 |

要点：

- **堆是可选的**：`smoltcp` 自身在关闭 `alloc` 时不分配；只有 socket 表的容器可以放到堆上。
  TCP 的收发窗口永远是用户提供的静态缓冲（`TcpBuffers` 默认 8 KiB × 2）。接收缓冲同时
  是 smoltcp 的重组缓冲：它若只有一个窗口深，一旦一段丢失、后续乱序段就会把它填满，
  通告窗口被钉在 0 —— 空洞永远补不上，连接会一直卡到对端放弃。窗口开大几段后这种情况
  才有余量。
- **不用 async**：`Net::poll()` 一次把所有就绪帧走完就返回；`poll_delay()` 给出下一次需要
  运行的时间（smoltcp 的重传/延迟 ACK 定时器），应用据此 sleep。
- **`Emac` 的数据路径改成 `&self`**：环索引在 `Cell` 里、缓冲区通过裸指针访问，这样
  网络栈可以同时持有接收 token 和发送 token（`Device::receive` 的签名要求）。
- **校验和走软件**（`ChecksumCapabilities::default()`）。MAC 支持硬件校验和，
  但需要额外的描述符位，暂未启用。
- **中断驱动**：`Emac::enable_interrupts(lines::EMAC)` 把 MAC 的 DMA 完成中断接到 CPU，
  `Net::poll_wait()` 用 `wfi` 把核心停住，等 MAC 中断或 smoltcp 的下一个定时器
  （`SYSTIMER` target 0）唤醒。注意 `sleep_ticks` 必须以**任意**中断结束睡眠，否则收到的
  帧要等到比较器到期才被处理（曾经因此多出最多一个睡眠周期的延迟）；写数据到 socket 后
  也要再 `poll()` 一次，否则 echo 要等下一轮唤醒才发出。
- **echo 要先看发送窗口**：从接收缓冲取走的字节已经被 ACK 过，若因为发送窗口满而没能写回
  socket，这些字节就永久丢了（对端不会重传）。所以每次只取 `send_capacity() - send_queue()`
  能容纳的量。
- **监听池**：一个 socket 在 `LastAck` 里等对端最后一个 ACK 时不能接受新连接，对端此时连
  过来会直接吃 RST（`Connection refused`）。示例在 7 端口上挂两个 socket，把关闭窗口遮住。
- **空闲连接要回收**：对端不发 FIN 就消失时 socket 会永远停在 `Established`，两个监听槽都被
  占住后端口就再也接不了连接。示例对 10 s 没有任何数据流动的连接直接 `abort()`；握手/拆链
  中途的状态（`SynSent`/`SynReceived`/`FinWait1`/`FinWait2`/`Closing`）3 s 没进展也直接
  丢掉 —— 半开连接会一直重传，而这些重传会把整条链路拖慢（实测几个半死连接之后，空闲板子的
  ping RTT 从 3 ms 涨到 800 ms）。
- **ICMP echo 回复**已随 `smoltcp/auto-icmp-echo-reply` 打开，板子可以被 `ping`，这是现场
  判断"链路还在不在"最省事的工具。

## 中断

P4 没有 PLIC，用的是 Espressif 自己的 CLIC（TRM 第 1 章）：

```text
外设 → INTERRUPT_CORE0 矩阵 → 32 条 CPU 中断线 → CLIC → 核心
                                     mcause = 0x8000_0000 | (线号 + 16)
```

`esp32p4-rt` 提供最小可用的中断框架：

- `_start_trap` 保存整数寄存器 + 被调用者保存的 FPU 寄存器（`fsw/flw`，只在带 F 的
  target 上生成），调用 Rust 侧分发后 `mret` 返回。除了这些，它还保存 `mepc`、`mcause`
  和 `mstatus`：硬件只有一份 trap 上下文，允许嵌套后就必须自己存一份在栈上，否则外层
  处理器返回时会跳到内层的中断点、并且 CLIC 的当前级别永远降不回来（实测表现为第一个
  嵌套中断之后主循环再也不恢复）。
- CLIC 配置成 **direct 模式**（`SHV = 0`），所有中断都进同一个入口，按 `mcause` 分发，
  不需要 RAM 里的向量表。
- **矩阵里的目标写的是 CLIC ID**（线号 + 16），不是线号本身：`CORE0_xxx_INT_MAP_REG`
  写成 `19` 会让中断落到 CLINT 的 id 19 上，永远不会被取走。`interrupt::route` 会自动加
  偏移，用 `route_of` 读回的是线号。
- `sleep_ticks` 在 arm 比较器前会先清掉可能残留的 `INT_CLR` 请求：上一次睡眠若是通过读计数
  器结束的（而不是比较器中断），残留的请求会让下一次 `int_ena` 置位时立刻触发，实测表现为
  "每隔一次睡眠立刻返回"（20 ms 的目标平均只睡 10 ms）。
- `interrupt::epoch()` 在每次中断分发时自增，`sleep_ticks` 用它判断"这轮睡眠是否被别的中断
  打断"，从而把 CPU 让给调用者。实测有 200 pkt/s 广播流量时，20 ms 的睡眠平均 4.2 ms 就被
  MAC 中断打断，wfi 与忙轮询收到的帧数相同（1195 vs 1199 帧/5 s）。
- 处理器是普通 `fn()`，注册到按 CPU 中断线索引的表里；默认处理期间 `MIE = 0`，因此
  不会被任何中断打断。需要抢占的线可以显式打开（见下面的「级别、嵌套与阈值」）。

HAL 固定占用两条线（见 [`interrupt::lines`](../esp32p4-hal/src/interrupt.rs)）：

| 线 | 用途 |
|----|------|
| 19 | `SYSTIMER` target 0：`Delay::sleep_us` / `sleep_ms` 的定时唤醒 |
| 20 | EMAC DMA 完成（`ETH_MAC_INTR`） |

驱动侧接口：

```rust
// 打开 MAC 中断，处理器只做两件事：清 DMASTATUS、置一个标志
emac.enable_interrupts(esp32p4_hal::interrupt::lines::EMAC, Level::LOW);
// 全局开关（启动最后一步）
unsafe { esp32p4_hal::interrupt::enable() };

loop {
    net.poll_wait(&mut emac, 20);   // 有活干就处理，没活就 wfi 睡 20 ms 或睡到定时器
    // ... 处理 socket，往 socket 写数据 ...
    net.poll(&mut emac);            // 把刚写进 socket 的帧立刻发出去
}
```

ISR 里不碰描述符环：环的所有权仍然只在主循环里，中断只负责把核心叫醒。这样既没有
数据竞争，也不需要临界区。

### HAL 中断接口

[`esp32p4_hal::interrupt`](../esp32p4-hal/src/interrupt.rs) 把矩阵、CLIC 和处理器表包成一套带所有权的 API：

```rust
use esp32p4_hal::interrupt::{self, CpuInterrupt, Interrupt, Level};

fn isr() { /* 清外设状态，置一个标志 */ }

// 1. 占用一条线：检查是否已被占用、路由中断源、设定级别、注册处理器。
//    线保持 masked，外设准备好后再 enable。
let handler = unsafe {
    interrupt::claim(Interrupt::TG0_T0, CpuInterrupt::new(21), Level::LOW, isr)
};
handler.enable();

// 2. 多个源共线时，用矩阵状态区分来源
if interrupt::source_pending(Interrupt::LP_GPIO) { /* ... */ }

// 3. 临界区与 ISR 共享数据
interrupt::free(|cs| COUNTER.borrow(cs).set(0));
```

- **类型安全的源与线**：`CpuInterrupt` 是 0..=31 的 CPU 线（`new` 越界即编译期/运行期
  panic），`Source` 覆盖矩阵全部 128 个源。寄存器表只命名了其中 95 个（例如 EMAC 的
  `SBD_INTR` 就缺失），所以路由接口接收 `impl Into<Source>`：具名的 `Interrupt`
  自动转换，缺失的用 `Source::SBD` 或 `Source::new(id)`。
- **所有权**：`claim` 用原子位图记录已占用的线，第二个驱动再抢同一条线会 panic；
  `InterruptHandler` 在 drop 时 mask、注销处理器并归还线，`leak()` 表示“这条线归程序
  所有”（`Delay` 就是这么做的）。
- **级别**：`mcliccfg.MNLBITS = 3`，每级编码成 8 位字节（级别 0 = `0x1f`，级别 7 =
  `0xff`，低 5 位硬连线为 1）。同时挂起时高一级先被取走；是否还能抢占正在运行的处理
  器，见下一节。
- **临界区**：`free(|cs| ...)` 把 `CriticalSection` 令牌传给闭包，`Mutex<T>` 只有拿到
  令牌才能借数据；`disable_all()` 返回 RAII guard，drop 时恢复 `MIE`。
- **矩阵状态**：`source_pending(source)` 读 `CORE0_INTR_STATUS_REG_n`，共享中断线的
  处理器据此判断是自己的哪个源。

### 级别、嵌套与阈值

级别的三个用法各自独立，可以只用其中一部分：

```rust
use esp32p4_hal::interrupt::{self, CpuInterrupt, Interrupt, Level};

// 1. 排队顺序：两条线同时挂起时，级别高的先跑。给驱动传级别即可，例如
//    systimer/timer/emac 的 enable_*_interrupt 都接受 Level。
let handler = unsafe {
    interrupt::claim(Interrupt::TG0_T0, CpuInterrupt::new(21), Level::new(2), isr)
};

// 2. 抢占：只有显式打开后，级别更高的中断才能打断这条线的处理器。
handler.enable_preemption();
handler.enable();

// 3. 阈值：级别 3 及以下的请求先压住，4 以上的照常进入。
interrupt::set_threshold(Level::new(3));
interrupt::with_threshold(Level::new(3), || { /* 短代码段 */ });
```

- **默认不嵌套**：trap 入口里 `MIE = 0`，处理器跑完才返回，这是所有驱动的默认假设。
  `InterruptHandler::enable_preemption()` 才会在进入该处理器后重新打开 `MIE`。
- **只有更高一级能抢占**：硬件在进入处理器时把 `mintstatus.MIL` 设成该处理器的级别，
  有效阈值取 `max(TH, MIL)`，所以同级和更低级的请求一直排队到它返回；处理器也不会
  重入自己。上板实测（`interrupt_nesting`）：级别 6 的 `COMP2` 在级别 2 的 `COMP1`
  处理器里就地执行，级别 4 打不断级别 4，级别 3 打不断级别 6。
- **可抢占的处理器按主循环的规矩写**：它会在任意位置被更高一级打断，共享状态要么用
  `free`/`Mutex`，要么用原子量；不要在里面 `sleep`、不要用 `Delay` 睡眠、也不要把
  `Mutex::borrow` 的引用带出临界区。
- **阈值是“分级临界区”**：`set_threshold`/`with_threshold` 抬起 CLIC 的
  `mintthresh.TH`，级别在其之下的请求压住、之上的照常进入，比关闭全部中断更温和；
  它不提供 `CriticalSection` 令牌，所以借不到 `Mutex`。
- **`mintthresh` 有两个坑（v3.2 实测）**：`TH` 在寄存器的**低字节**（TRM 写在最高
  字节），`CLIC + 0x8` 的内存映射镜像**不接受写入**（读回恒为 0），所以只能走 CSR
  `0x347`。另外这颗寄存器到 v3.0 才存在（v1.3 上 `csrr/csrw` 会非法指令），
  `interrupt::threshold_supported()` 用 eFuse 版本判断，老芯片上 `set_threshold`
  是空操作。
- **`mintstatus`/`mintthresh` 只当成硬件内部状态用**：运行时不去读 `mintstatus`
  （老 die 上同样不存在），`in_interrupt()`/`current_level()` 由软件按栈式记录，
  嵌套时会自动恢复成外层的值。

### GPIO 中断与外设信号路由

[`gpio`](../esp32p4-hal/src/gpio/mod.rs) 现在覆盖 GPIO 交换矩阵的两件事：

- **中断**：`GPIO_PINn.INT_TYPE` 选边沿/电平，`INT_ENA` 的 bit 13/14/16/17 分别对应
  `GPIO_INTR0..3`；`GPIO_STATUS_INTERRUPT` 是四个线共用的锁存状态，`clear_interrupt()`
  走 `STATUS_W1TC`，`interrupt_pending(line)` 读对应线的 `GPIO_INTRn`。
  `InterruptLine::source()` 直接给出 `Interrupt::GPIO_INTn`，交给 `interrupt::claim`。
- **信号路由**：[`gpio::signal`](../esp32p4-hal/src/gpio/signal.rs) 按 TRM 表 10.12-1 生成了全部
  输入/输出信号的具名常量。发送方向用 `Pin::set_output_signal`（输出使能可来自
  `GPIO_ENABLE` 或外设），接收方向用 `Pin::set_input_signal`；同一个引脚可以同时喂给
  多个输入信号。

```rust
use esp32p4_hal::gpio::signal::{InputSignal, OutputSignal};

tx.set_output_signal(OutputSignal::UART0_TXD_PAD_OUT);
rx.set_input_signal(InputSignal::UART0_RXD_PAD_IN);

button.set_interrupt_type(InterruptType::NegativeEdge);
button.enable_interrupt(InterruptLine::Line0);
let handler = unsafe {
    interrupt::claim(InterruptLine::Line0.source(), CpuInterrupt::new(21), Level::LOW, isr)
};
handler.enable();
```

### 焊盘直接功能（`pins`）

「HP GPIO 矩阵能接任意外设」只对**在矩阵里有信号**的外设成立（UART、I2C、SPI、I2S、
TWAI、PWM、PCNT、RMT、SD、USB 控制信号……）。以下几类是例外，只有固定焊盘：

| 功能 | 焊盘 | 选择方式 |
|------|------|----------|
| **GMAC PHY/RMII** 数据与时钟（TXD0/1、TXEN、TXER、RXD0/1、RXDV、RXER、RMII_CLK） | GPIO28–53 中带 GMAC 功能的那些 | IO MUX 功能 3，**矩阵里没有这些信号** |
| **USB 数据线** USB Serial/JTAG（D-/D+） | GPIO24 / GPIO25 | 焊盘功能 0（模拟通路） |
| **USB 数据线** OTG 全速（D-/D+） | GPIO26 / GPIO27 | 焊盘功能 0（模拟通路） |
| **模拟功能** ADC1 / ADC2 / 触摸 / 比较器 / 32 kHz 晶振 | GPIO16–23 / GPIO49–54 / GPIO2–15 / GPIO51–54 / GPIO0–1 | 焊盘保持浮空，交给模拟模块 |
| **LP 外设**（LP UART、LP I2C、LP SPI……） | 仅 GPIO0–15 | 独立的 LP GPIO 矩阵 |

每个焊盘另有最多 4 个**直接** IO MUX 功能（`IO_MUX_GPIOx.MCU_SEL`）：功能 1 在所有焊盘上
都是 GPIO（走矩阵），功能 0/2/3 是焊盘专有的 —— GPIO2–5 的 JTAG、GPIO8–13 与 37–38 的
UART、GPIO6–11/28–38 的 SPI2 flash、GPIO39–48 的 SD1、GPIO28–53 的 GMAC PHY/RMII。

[`gpio::pins`](../esp32p4-hal/src/gpio/pins.rs) 把 TRM 的「HP IO MUX Pin Functions」和
「GPIO Pin Analog Functions」两张表编成 `PAD_TABLE`：

```rust
use esp32p4_hal::gpio::MuxFunction;

let mut sd_clk = pins.pin::<43>();
sd_clk.set_mux_function(MuxFunction::Sd1Cclk);   // 写 MCU_SEL = 0
assert_eq!(sd_clk.mux_function(), Some(MuxFunction::Sd1Cclk));
sd_clk.set_mux_function(MuxFunction::Gpio);      // 回到矩阵

for pad in esp32p4_hal::gpio::pins::pads_with(MuxFunction::Uart0Txd) {
    // GPIO37
}
```

`PadDesc` 还记录每个焊盘的复位驱动强度、模拟功能（`AnalogFunction`：ADC/触摸/比较器/
32 kHz 晶振/USB PHY）、以及它是否属于 LP 域（GPIO0–15）。`PadDesc::is_usb_phy()` 与
`PadDesc::is_gmac_phy()` 用来判断某个焊盘是不是那两类专用引脚；USB 两对焊盘另有常量
`USB_SERIAL_JTAG_PADS` (24, 25) 与 `USB_OTG_FS_PADS` (26, 27)。

## UART

[`uart`](../esp32p4-hal/src/uart.rs) 覆盖 `UART0..UART4`（LP UART 的寄存器布局相同，但走 LP GPIO
矩阵，等 LP 引脚模型补上再接）：

- 轮询收发：`write`/`write_byte`/`flush`、`read`/`read_byte`/`read_byte_blocking`、
  带截止时间的 `read_timeout`；
- 5–8 数据位、1/1.5/2 停止位、奇/偶校验，信号反相、内部回环与 break；
- 时钟源可选 XTAL(40 MHz) / RC_FAST(17.5 MHz) / PLL_F80M(80 MHz)，默认 PLL_F80M；
  波特率用「整数预分频 + 16 分频小数」计算，`set_baudrate` 返回实际值；
- CTS/RTS 硬件流控（RTS 阈值可配）；
- 每个中断源单独 `enable_interrupt`/`interrupt_pending`/`clear_interrupt`；
- 引脚走 GPIO 矩阵（`set_pins(tx, rx)`），任何 GPIO 都能当 TX/RX/CTS/RTS ——
  UART 的信号都在矩阵里；USB、EMAC PHY 这类没有矩阵信号的请见上一节的例外表。

```rust
let uart = Uart1::init(dp.UART1, &UartConfig::default().baudrate(115_200), &dp.HP_SYS_CLKRST);
uart.set_pins(pins.pin::<20>(), pins.pin::<21>());
uart.write(b"hello\r\n");
uart.flush();
```

示例 [`uart`](../esp32p4-examples/src/uart.rs) 用内部回环自检，三组数据（含 64 字节递增序列）
原样收回；实测 115200 配置下硬件给出 115201，属正常的分频舍入。

### DMA 收发（UHCI + GDMA-AHB）

五个 UART 共用**一个** UHCI（`UHCI0`）和 GDMA-AHB 的一对通道：`CONF0.UART_SEL` 选串口，
发送通道把内存喂进 TX FIFO，接收通道把 RX FIFO 搬进内存。所以同一时刻只有一个 UART 走 DMA，
换串口由每次传输的 `attach` 完成。

```rust
use esp32p4_hal::dma::{AhbDma, Descriptor};
use esp32p4_hal::uart::Uhci;

let dma = AhbDma::init(dp.AHB_DMA, &dp.HP_SYS_CLKRST);
let uhci = Uhci::init(dp.UHCI0, &dp.HP_SYS_CLKRST);
let descriptors = [const { Descriptor::new() }; 2];

uart.write_dma(&uhci, &dma.tx_channel::<0>(), b"hello", &descriptors, 10_000)?;
let mut buffer = [0u8; 5];
uart.read_dma(&uhci, &dma.rx_channel::<0>(), &mut buffer, &descriptors, 10_000)?;
```

- **接收按长度成帧**：UHCI 解码器是面向数据包的，只有包结束时才把字节交给 DMA。三种结束条件
  里 `LEN_EOF`（`UHCI_PKT_THRES`）是唯一逐字节精确的，所以 `read_dma` 就是 `read_timeout` 的
  DMA 版——**恰好** `buffer.len()` 字节，否则 `Timeout`。一次接收上限 `DMA_MAX_PACKET`
  （8191 字节，13 位计数器），更长的由调用方分段。
- **先挂接收再发**：`rx_begin_dma` + `write_dma` + `rx_wait_dma`。128 字节 FIFO 装不下大块
  数据，发完再收必然丢；示例里 4096 字节（两个描述符）就是这么测的。
- **超时即丢弃**：包没结束就没有长度可报，`rx_wait_dma` 超时后复位通道、解码器和 RX FIFO，
  下一包从第一个字节开始（已被搬进内存的半包内容由调用方丢弃）。
- 描述符/缓冲区必须在引擎能访问的内存里（目前用内部 SRAM），一个描述符 4095 字节。
- `write_dma` 用发送链的 `TotalEof` 判定链路结束，再等 UART 发送器真正排空才返回。

| 检查（示例 `uart_dma`，2 Mbaud 内部回环） | 实测 |
|------|------|
| 64 字节往返（各一个描述符） | 发送 983 µs（含引擎启动），351 µs 后收到 64 字节，逐字节一致 |
| 4096 字节（两个描述符，先挂接收） | 全部收回，逐字节一致 |
| 只发 10 字节再等 64 字节 | `Timeout`；随后 64 字节完整到达，半包已被丢弃 |
| 同一个 UHCI 换到 `UART2` | 正确往返，`attached_uart()` 随之改变 |
| 4096 字节只给 1 个描述符 / 接收 8192 字节 | `NotEnoughDescriptors` / `BufferTooLong` |

踩过的坑：

- **`CONF0` 的 FIFO 复位位在影子寄存器里，而且电平有效**：先写 1、再写 0，最后一次性
  `REG_UPDATE` 只会把最终的 0 写进影子寄存器，复位根本没发生。必须 1 → `sync()` → 0 → `sync()`。
  之前那次「初始化后 RX FIFO 里莫名多一个 0x00」就是这个原因（回环使能时的毛刺没被清掉）。
- **中止 DMA 接收必须 `reset_channel()`**，只 `stop_chain()` 时通道的写偏移留在半包位置，
  下一包会从缓冲区中间开始写。

## I2C

[`i2c`](../esp32p4-hal/src/i2c.rs) 是 `I2C0`/`I2C1` 的主机模式驱动：

- 100 kHz / 400 kHz 及介于其间的任意 SCL 频率，时钟源 XTAL 或 RC_FAST；
  时序按 ESP-IDF `i2c_ll_master_cal_bus_clk` 的公式算（预分频 + 低/高/等待高/保持/建立）；
- 7 位与 10 位地址：`write` / `read` / `probe` 及对应的 `write_10bit` / `read_10bit` /
  `probe_10bit`；10 位读会先写两个地址字节、重复起始后再发一次带读标志的首字节；
- `write_read`（重复起始）与 `probe`；每个等待都有以
  `delay::micros()` 为准的截止时间，从机拉伸时钟不会误判超时；
- NACK / 仲裁丢失 / 总线忙 / 超时都有独立错误值；`clear_bus` 发 9 个 SCL 脉冲救总线，
  `reset_fsm` 复位控制器状态机；
- 一条事务最多 8 个命令寄存器、一 FIFO（32 字节，含地址字节）；7 位写 31 字节、读 32 字节、
  写读组合写 30 字节；10 位因地址多一个字节，写 30 字节、读 32 字节，且 10 位组合读写会超过
  8 个命令寄存器，所以只提供单次写/读/探测；超出返回 `TooManyCommands`/`TooMuchData`；
- SCL/SDA 配成开漏、输出使能交给外设，需要外部上拉。

```rust
let i2c = I2c0::init(dp.I2C0, &I2cConfig::default(), &dp.HP_SYS_CLKRST);
i2c.set_pins(pins.pin::<8>(), pins.pin::<9>());

let mut value = [0u8; 1];
i2c.write_read(0x48, &[0x0f], &mut value).unwrap();
```

示例 [`i2c_scan`](../esp32p4-examples/src/i2c_scan.rs) 扫描 7 位地址空间；空总线上每个探测
立刻返回 `NoAcknowledge`（实测 112 个地址约 5 ms）。

### 从机

同一个控制器换个角色就是从机：`I2c0Slave` / `I2c1Slave` 与 `I2c0` / `I2c1` 是两个类型、
共用一个外设，所以一个控制器不可能同时是主和从。寄存器布局同一份宏展开，仍然零 trait、
零实例分派。

- `SlaveConfig`：7/10 位地址（`address` + `ten_bit`）、时钟源、截止时间、是否应答广播地址
  `0x00`、是否拉伸、是否开滤波；运行中可用 `set_address_7bit` / `set_address_10bit` 切换；
- 收发走 32 字节 FIFO：`read`（等主机写完的停止位，把收到的字节取出来）与 `write`
  （把字节排进发送 FIFO 供主机读走），另有 `read_available` / `write_available` 不等人的版本；
- 状态：`is_addressed`、`master_requests_read`、`stretch_cause`（地址匹配 / 发送空 / 接收满 /
  正在回 ACK）、`release_stretch`、`start_detected` / `stop_detected` 与各自的清除、
  FIFO 计数与复位、按源中断（`SOURCE` 直接喂给 `interrupt::claim`）。

**拉伸必须有人服务。** 从机拉住 SCL 时主机就阻塞在自己的调用里，所以单线程轮询会死锁——
拉伸要用中断或另一个线程。`SlaveConfig::stretch` 关掉它之后传输按线速跑，一次传输必须装进
32 字节 FIFO（超出会回绕覆盖未读的数据）。示例两种模式都演示了：其余检查用关闭拉伸的轮询，
拉伸本身用 `SlaveInterrupt` 中断里清 FIFO 来验证。

踩过的坑：

- **`CTR.RX_FULL_ACK_LEVEL` 必须清零，`FIFO_CONF.FIFO_PRT_EN` 必须置位**，否则 FIFO 满时从机
  直接 NACK 地址字节而不是拉住 SCL——主机看到的是 `NoAcknowledge`，而"拉伸"永远不会发生，
  现象和"从机没接上"一模一样；
- 从机模式下 `TRANS_START` 有个坑：手动模式要求每次地址匹配前都置位，否则从机会 ACK 地址但
  状态机不前进。这里用 `SLV_TX_AUTO_START_EN`（被寻址即自动开始发送）；
- 主机中途放弃（自己超时后复位状态机）会让从机停在传输中间，光发新的 START 并不能让它复位；
  这是故障态，正常路径不会出现，但现场调试时要知道；
- **改从机地址后要 `CONF_UPGATE`**：`SLAVE_ADDR`/`ADDR_10BIT_EN` 和时序寄存器一样要等
  `CTR.CONF_UPGATE` 同步一次；不触发时寄存器回读是新值，但硬件仍按旧地址匹配（现场表现：
  刚切到 10 位地址时探测全 NACK）。10 位从机还要置 `ADDR_10BIT_RW_CHECK_EN`，并把
  `SLAVE_ADDR[14:7]` 放地址低 8 位、`[6:0]` 放 `0x78 | addr[9:8]`；
- **一次读事务会清掉从机 RX FIFO**：主从连测时若先写再读，读事务结束后再读 RX FIFO 就只剩
  0；`i2c_slave` 的 10 位项因此先写、立即取走收到的字节，再做读。

示例 [`i2c_slave`](../esp32p4-examples/src/i2c_slave.rs) 让 `I2C0` 当主机、`I2C1` 当从机，
跳线 `GPIO6`–`GPIO7`（SDA）与 `GPIO14`–`GPIO15`（SCL）：主机走 GPIO7/GPIO15，从机走
GPIO6/GPIO14。每轮跑 9 项检查：

| 检查 | 结果 |
|------|------|
| 地址 | `0x55` 被应答、`0x56` 被 NACK、回读地址正确 |
| 10 位地址 | 从机切到 `0x2a5`：探测应答、`0x2a6` 被 NACK、写 2 字节、读 1 字节，再切回 7 位 |
| 接收 | 主机写 4 字节，从机 `read` 拿到的内容一致 |
| 发送 | 从机 `write` 排 4 字节，主机读到同样的 4 字节，发送 FIFO 清空 |
| 满 FIFO | 主机一次写 31 字节（命令寄存器允许的上限），从机读回 31 字节且内容一致 |
| 寄存器访问 | 主机写寄存器号 → 从机读；从机排值 → 主机读，拆成两条事务 |
| 非阻塞 | `read_available` / `write_available` 直接收发 |
| 标志 | START / STOP 都锁存，清除后保持清零，总线空闲 |
| 时钟拉伸 | 31+31 字节穿过 32 字节 FIFO：中断里搬走 32 字节后传输才继续，总线随后仍可用 |

## ADC

[`adc`](../esp32p4-hal/src/adc.rs) 是两路 12 位 SAR ADC 的驱动，两种采法都在：RTC/LP 控制器
的单次转换，以及 HP 数字控制器的样式表扫描（数据经 GDMA-AHB 直接落内存）：

- `ADC1` 八通道（GPIO16–23）、`ADC2` 六通道（GPIO49–54）；ADC 通道不是 GPIO 矩阵信号，
  `AdcInput::new` 从焊盘功能表（[`gpio::pins`](../esp32p4-hal/src/gpio/pins.rs)）反查通道号，
  并把焊盘设成浮空（关输入缓冲、关上下拉、关输出）；
- 每个通道独立衰减：0 / 2.5 / 6 / 12 dB，随 `AdcInput` 携带；
- 阻塞读取 `read_raw`（0–4095）与 `read_millivolts`，也可以 `start` / `is_done` /
  `read_result` 自己轮询；
- 工厂校准来自 eFuse：每次转换前把该单元/衰减对应的 offset 码写进 SAR（模拟 I2C
  寄存器 `ADC_SARn_DREF` + `INITIAL_CODE`），`read_millivolts` 再用参考点、误差多项式
  与逐通道补偿换算成毫伏；eFuse 未烧录时退回标称满量程并如实报告。

```rust
let adc = Adc::init(dp.ADC, dp.LP_ADC, &dp.HP_SYS_CLKRST, &dp.LP_PERI);
let mut sense = pins.pin::<16>();
let input = AdcInput::new(&mut sense, Attenuation::_12dB);
let millivolts = adc.read_millivolts(&input);
```

示例 [`adc`](../esp32p4-examples/src/adc.rs) 先报告校准是否可用，再把 13 个 ADC 焊盘在四档
衰减下各采两次。实测同一浮空焊盘在四档衰减下换算出的电压互相吻合（例如 743/716/668/606
mV，差异来自采样把焊盘电容一点点放掉），说明衰减与校准系数是对得上的。

### 多通道扫描

`Adc::scan` 走 HP 数字控制器：把 `Pattern` 列表写进样式表，控制器按 `timer_cycles` 的
周期逐项采样、循环，每一路转换结果由 GDMA-AHB 写成 4 字节样本（`Sample`：低 12 位是结果，
bit 13–15 是通道号），采满帧后自动停下。

```rust
let patterns = [
    Pattern::new(input_a.channel(), Attenuation::_12dB),
    Pattern::new(input_b.channel(), Attenuation::_12dB),
];
let mut buffer = [Sample::ZERO; 32];
let mut descriptors = [const { Descriptor::new() }; 1];
adc.scan(Unit::Adc1, &patterns, &dma.rx_channel::<1>(), &mut buffer, &mut descriptors, 4_000)?;
```

示例 [`adc_scan`](../esp32p4-examples/src/adc_scan.rs) 每轮采 32 个样本、两个通道交替，
打印各自样本数与最后一次读数。四个只在硬件上才暴露的点：

- **`SAR1_DONE`/`SAR2_DONE` 每转换一次就置位**：拿它判断「整帧采完」会立刻返回，
  缓冲区还是旧内容。整帧结束要看 GDMA 的 `SucEof`（描述符上的 EOF 标志）；
- **停下来的次数由 `CTRL2.MAX_MEAS_NUM` + `MEAS_NUM_LIMIT` 决定**（8 位，所以一次扫描
  最多 256 个样本）；`DMA_CONF.APB_ADC_EOF_NUM` 是给 GDMA 的帧长，不是停止条件；
- **ADC2 接管给数字控制器的极性和 ADC1 相反**：ADC1 是 `SAR1_DIG_FORCE=1`，ADC2 是
  `SAR2_RTC_FORCE=0`；
- **让 FSM 自己管电源**：`XPD_SARn_FORCE=0`，否则 one-shot 留下的「软件强制上电」会让
  FSM 的上下电时序失效。

### 连续采样

`Adc::start_continuous` 让数字控制器一直转下去：定时器不断触发，GDMA-AHB 把一个描述符
环逐帧填满，`Continuous::read` 把已经填好的帧拷出来并把描述符还给引擎。

```rust
let patterns = [Pattern::new(input.channel(), Attenuation::_12dB); 8];
let mut ring = [Sample::ZERO; 64];                 // 8 帧 × 8 样本
let descriptors = [const { Descriptor::new() }; 8]; // 环长 8，装得下整个 buffer
let stream = adc.start_continuous(Unit::Adc1, &patterns, &rx, &mut ring, &descriptors, 200)?;

let mut scratch = [Sample::ZERO; 8];
while running {
    let copied = stream.read_timeout(&mut scratch, 50_000)?;   // 一帧 8 个样本
    use_samples(&scratch[..copied]);
}
stream.stop();
```

- **ADC1 和 ADC2 都能连续采**：ESP-IDF 里"ADC2 连续模式不再支持"那条只对 ESP32-C3/S3
  编译（`#if CONFIG_IDF_TARGET_ESP32C3 || ESP32S3`，Kconfig 也只在那两个目标出现），
  而 P4 的 `ADC_LL_DIG_SUPPORTED_UNIT()` 恒为 1——这条 errata 本来不适用于 P4，之前
  误套过来了。本板实测两个单元行为一致：同样 20 000 Sa/s、同样帧结构；ADC2 的样本
  通道字段是**内部通道号** 2–7，不是 ADC2 自己的 0–5；
- 一个描述符装一帧（一次样式表遍历），环长 ≥2；`read` 是非阻塞的，只交出整帧，
  读得比采得慢时旧帧直接被覆盖（引擎不会停下来等），`read_timeout` 是带超时的版本；
- 每帧的 4 字节样本同扫描一样：低 12 位结果、bit 13–15 通道号；
- 采样率 = `DIGI_CLK_HZ / timer_cycles`，`DIGI_CLK_HZ` 是可导出的常量（见下）。

### ETM：用外部事件启停采样

[`etm`](../esp32p4-hal/src/etm.rs) 把外设事件接到外设任务上，ADC 两头都在里面：

| 方向 | 信号 |
|------|------|
| 任务（别人触发 ADC） | `Task::StartScan`（`ADC_TASK_START0`）、`Task::Stop`（`ADC_TASK_STOP0`）、`Task::OneShot0/1` |
| 事件（ADC 触发别人） | `Event::ConversionComplete`、`Started`/`Stopped`、`ResultDone`、`AboveThreshold0/1`、`BelowThreshold0/1` |

`Adc::arm_scan` 把扫描配置好、把缓冲区交给引擎，但**不启动**控制器——等什么来启动由你决定：

```rust
let mut channel = etm.free_channel().unwrap();
channel.connect(systimer::Event::Alarm0, adc::Task::StartScan);
let armed = adc.arm_scan(Unit::Adc1, &patterns, &rx, &mut buffer, &mut descriptors, TIMER_CYCLES)?;
channel.enable(true);
systimer.alarm0.set_target(systimer.unit0.now() + Duration::from_millis(10));
armed.wait(50_000)?;          // 有超时，触发不来就报错
```

示例 [`adc_etm`](../esp32p4-examples/src/adc_etm.rs) 在板上跑通七段：

1. `SYSTIMER` 比较器 → `START0`：56 个样本在 **12.87 ms** 后到齐（10 ms 定时 + 2.8 ms 转换）；
2. ADC 自己的 `ABOVE_THRESH0` → `STOP0`：连续流被自己的阈值事件停掉，之后不再有新帧；
3. `SYSTIMER` → `STOP0`：外部事件同样能停流；
4. `Adc::reset` 之后普通扫描照常填满 56 个样本；
5. ADC 的 `Started` → `GPIO_TASK_CH2_SET`：GPIO2 在控制器开始转换时被硬件拉高；
6. `GPIO_EVT_CH0_RISE_EDGE`（GPIO3 上升沿）→ `START0`：自己拨一下引脚就起一次扫描；
7. 对照：块复位之后 arm 但不给触发 → `wait` 超时，样本一个都没到。

**一个必须知道的硬件行为**：`ADC_TASK_START0` 留下的启动条件不会自己消失。控制器被它
启动过一次之后，测量上限只停住转换；下一次 `arm_scan` 重置 FSM 重新编程，它就**又自己转
起来**——样本按触发间隔到齐，没有任何事件再触发过，尽管 `CTRL2.TIMER_EN` 读回来是 0。
把所有 ETM 通道关掉、把 GPIO 事件通道解绑都改变不了（实测），而软件启动的
`Adc::scan` 不会留下这个状态。只有块级复位 `Adc::reset`（`RST_EN_ADC` + `RST_EN_LP_ADC`）
能把控制器放回「armed、等触发」。所以「arm 之后等事件」如果要在同一次上电里做第二遍，
中间必须复位——例程第 7 段就是这么做的。

### GPIO 的 ETM 绑定

GPIO 侧的事件与任务绑定在 `GPIO_EXT` 块里（`0x500e_0f00`，不在寄存器表/PAC 中，驱动按
技术手册手写布局）：

| 寄存器 | 偏移 | 字段 |
|------|------|------|
| `GPIO_EXT_ETM_EVENT_CHn_CFG`（n = 0..7） | `+0x60 + 4n` | bits 5:0 引脚号，bit 7 使能 |
| `GPIO_EXT_ETM_TASK_Pm_CFG`（m = 0..13） | `+0xa0 + 4m` | 每字 4 个引脚、每引脚 1 字节：bit 0 使能，bits 3:1 通道号 |

句柄是 `Pin::bind_etm_event(channel)` / `Pin::bind_etm_task(channel)` 配上
`EtmEvent::Rising/Falling/Either(channel)` 与 `EtmTask::Set/Clear/Toggle(channel)`
（信号 id = 1/9/17 + 通道号）。只有 GPIO0–GPIO7 在矩阵里有 id。两个坑：

- 引脚必须先 `init_pad()`：IO_MUX 要切到 GPIO 功能，只 `set_direction_out` 的话输入通路
  看不到跳变，事件根本不会产生；
- 事件方向还要 `set_interrupt_type(PositiveEdge)`（或 `NegativeEdge`/`AnyEdge`）选边沿。

示例 [`adc2`](../esp32p4-examples/src/adc2.rs) 把 ADC2 的三条路径都跑一遍：五个可用焊盘的
one-shot、两通道样式表扫描（内部通道 2/3 各 16 个样本）、以及 200 ms 连续采样
（4000 样本 → 19 996 Sa/s，配置 20 000）。

示例 [`adc_continuous`](../esp32p4-examples/src/adc_continuous.rs) 把 LEDC 的 1 kHz 方波
（GPIO20）跳线接到 GPIO16，连续采 200 ms 后检查四件事：样本数换算出的采样率、
高低电平各自的占比（占空比）、由跳变重建出的方波频率、以及每个样本报告的通道号。实测
20 018–20 024 Sa/s（配置 20 000）、50 % 高、1001 Hz PWM，全部 ok。

三个只在硬件上才暴露的点：

- **数字控制器的时钟要自己配**：它来自 `HP_SYS_CLKRST.peri_clk_ctrl22/23` 的源选择与
  小数分频，而**触发定时器只数其中一半**（4 分频后 4 MHz 的源 → 定时器 2 MHz，实测）。
  驱动在 `Adc::init` 里固定成 XTAL/(4+1)/2 = 4 MHz，并把 `DIGI_CLK_HZ` 全部导出来，
  间隔字段是 12 位，所以速率范围约 977 Sa/s – 4 MSa/s（实际受转换时间限制在几百 kSa/s）。
  之前 `scan` 文档里写的「20 MHz」是错的，只是超时预算宽松、没暴露；
- **eFuse 的 offset 码数字通路也得写**：数字控制器不会自己应用标定，不写的话整条流会
  带着约 1.5 V 的偏移（实测方波被读成 4095 / 1957 而不是 3281 / 0），而且高电平饱和。
  `setup_digi` 现在按第一个样式表条目的衰减写一次 offset 码；
- **描述符环靠 owner 位交接**：引擎填满一帧就把 owner 还给 CPU 并写入长度，`read` 拷完
  后重新置 owner 交回引擎。环不需要 `suc_eof` 标志，也没有 `MAX_MEAS_NUM` 上限——那正是
  连续模式与 `scan` 的区别（`clr_meas_num_limit`）。

### 滤波器与阈值监控器

HP 数字控制器自带两级测量滤波器（`FILTER_CTRL0/1`）与两个阈值监控器
（`THRES0/1_CTRL`），扫描与 one-shot 都能用：

```rust
adc.set_filter(
    FilterIndex::Zero,
    Unit::Adc1,
    Some(Filter { channel: input_a.channel(), coefficient: FilterCoefficient::_4 }),
);
adc.set_monitor(
    MonitorIndex::Zero,
    Unit::Adc1,
    Some(Monitor { channel: input_a.channel(), low: 0, high: 1000 }),
);

if let Some(bound) = adc.monitor_state(MonitorIndex::Zero) {
    adc.clear_monitor(MonitorIndex::Zero); // 状态是锁存的，读后要手动清
}
```

滤波器是一阶 IIR（`value = ((k-1) * previous + new) / k + 0.5`），`k` 取 2/4/8/16/64。
两个只在硬件上才暴露的点：

- **两套通道编码不一样**：滤波器的 `FILTER_CHANNELn` 是 `(unit + 1) << 3 | channel`
  （ADC1 ch0 写 8，与 ESP-IDF 一致），监控器的 `THRESn_CHANNEL` 是 `unit << 3 | channel`
  （ADC1 ch0 写 0）。按监控器的写法配滤波器、或反过来，寄存器不报错但功能静默失效；
- **监控器不需要滤波器**：两者是并行的独立通路，没配 `Filter` 时监控器照样收到样本。
  阈值是 13 位原始码（0–8191），比较结果锁存在 `int_raw` 里，`monitor_state` 读它，
  越界后必须 `clear_monitor` 才能看到下一次状态。

中断经 `ADC_INTR` 进中断矩阵，`enable_monitor_interrupt` 只负责打开传感器自己这一路的
使能。示例 [`adc_scan`](../esp32p4-examples/src/adc_scan.rs) 在扫描里同时配了滤波器和监控器，
每轮打印监控状态（实测高压时 `Some(High)`、窗口放宽后 `None`）。滤波的平滑效果没有做
定量验证：浮空焊盘采到的是一段缓慢漂移，产生不了可比较的阶跃。

## GDMA

[`dma`](../esp32p4-hal/src/dma/mod.rs) 覆盖两套 GDMA 控制器：GDMA-AHB（`AHB_DMA`，基址
`0x5008_5000`）与 GDMA-AXI（`AXI_DMA`，`0x5008_a000`）。两者共用描述符格式、通道模型与
中断位，所以外设驱动只认 [`TransmitChannel`]/[`ReceiveChannel`] 两个 trait——UART 与 I2S
用 AHB 通道，SPI 用 AXI 通道，驱动代码没有差别。P4 上还有第三套独立引擎 DesignWare
`DMA`（[`DwGdma`](../esp32p4-hal/src/dma/dw.rs)）：它的主场是 MIPI CSI/DSI 与 ISP，那些外设本身
不在本仓库范围内（见 roadmap 第 6 节），所以这里只实现与图像无关的通用部分——LLI 块传输与
存储到存储拷贝，作为需要高带宽时的可选路径，见下面的「DW_GDMA」。

- 每个控制器 3 组发送/接收通道：AHB 是 `TxChannel<0..2>`/`RxChannel<0..2>`（可选接
  I3C / UHCI（UART0/1 的 DMA 前端）/ I2S0–2 / ADC / RMT，或用 `Dummy-n` 与配对的另一个
  通道做存储到存储）；AXI 是 `AxiTxChannel<0..2>`/`AxiRxChannel<0..2>`（可选接
  LCD/CAM / SPI2 / SPI3 / PARLIO / AES / SHA，外设编号见 `AxiPeripheral`）；
- 描述符 3 个字（`size`/`length`/EOF/owner + buffer + next）；[`Chain`] 把一个缓冲区按
  4095 字节切成描述符链或环（`mount` / `mount_eof` / `mount_ring`），
  `Descriptor::length()` 读回引擎写入的有效字节数；
- `AhbDma::copy` 在 AHB 通道对 1 或 2、`AxiDma::copy` 在 AXI 任意通道对上做阻塞式存储到
  存储拷贝，自带 cache 维护与截止时间（AXI 侧三对都能用 `Dummy-n` 回环，实测约 33 MB/s，
  与 AHB 同量级）；
- 中断按源单独 `enable_interrupt`/`interrupt_pending`/`clear_interrupt`，另有优先级、
  数据/描述符突发、ETM 启动与 owner 检查；AXI 侧另有可编程的数据突发宽度
  （[`BurstSize`]，8/16/32/64/128 字节）；
- 两个方向的硬件 CRC（[`Crc`]）：任意多项式与位宽（AHB ≤32 位、AXI ≤16 位）、可配位序，
  每条描述符链算一次，结果从 `crc_result()` 读回；[`Crc::compute`] 是同一 LFSR 的软件实现，
  用来核对引擎的输出。`Crc::new(32, 0x04c1_1db7, 0xffff_ffff)` 就是 `CRC-32/MPEG-2`，
  上板实测 `"123456789"` 得 `0x0376_e6e7`，与标准检查值一致。

```rust
let dma = AhbDma::init(dp.AHB_DMA, &dp.HP_SYS_CLKRST);
let descriptors: [Descriptor; 4] = [const { Descriptor::new() }; 4];

let src = [0x5au8; 4096];
let mut dst = [0u8; 4096];
dma.copy(MemChannel::Ch1, &src, &mut dst, &descriptors).unwrap();
```

示例 [`dma_mem2mem`](../esp32p4-examples/src/dma_mem2mem.rs) 每秒跑三遍 GDMA-AHB：单描述符
64 B、四描述符 16380 B（都逐字节校验，实测约 32 MB/s），再用 `CRC-32/MPEG-2` 跑一次带 CRC
的 64 B 拷贝；[`dma_axi`](../esp32p4-examples/src/dma_axi.rs) 把同一套搬到 GDMA-AXI：三组通道
对、四种突发宽度、16 位 CRC，实测约 33 MB/s（`Dummy-n` 回环下 AXI 不比 AHB 快，差在内存侧）。

六个只在硬件上才暴露的点：

- **描述符必须 8 字节对齐**：GDMA-AXI 把一个描述符当两个 64 位字抓取，只有 4 字节对齐的
  12 字节描述符在奇数下标（`+12`）上会被引擎判成 `DSCR_ERR`——SPI 收发的第一个测试就是这样
  挂住的。`Descriptor` 因此带 `align(8)` 并补到 16 字节（第 4 个字不用），同一条描述符链
  两个控制器都能跑；AHB 侧回归通过（`uart_dma`、`dma_mem2mem` 逐字节校验，`i2s` 的
  DMA 数据校验也通过）；
- **描述符要用非缓存别名访问**：P4 的片内 SRAM（`0x4FF0_0000`）和 PSRAM
  （`0x4800_0000`）都过 cache，CPU 写进缓存里的描述符引擎读不到 —— 实测引擎直接回
  `DescriptorError`。`Chain::mount` 因此用 `+0x4000_0000` 的直通别名（
  [`cache::uncached_alias`](../esp32p4-hal/src/cache.rs)）读写描述符的字，并在挂载前清一次
  对应的缓存行；写进描述符的 `next` 仍是普通地址，因为引擎只认访问窗口内的地址；
- **访问窗口**：`AhbDma::init` 把可访问区间配成 `0x4000_0000..0x4FFC_0000`（与 ESP-IDF
  一致），描述符与缓冲区都要落在里面。直通别名（`0x8FF0_0000`、`0x8800_0000`）在窗口外，
  引擎会拒绝，所以 DMA 缓冲区放片内 SRAM 或 cached PSRAM 窗口。片内 SRAM 的读写
  `copy` 已经处理好 cache；cached PSRAM 虽然引擎能写对，但本仓库的 `cache` 维护还回读不到
  引擎写的数据，暂按片内 SRAM 使用。
- **AXI 侧有两个窗口**：`AXI_DMA` 分别校验片内（`0x4FC0_0000..0x4FFC_0000`）与片外
  （`0x4000_0000..0x4C00_0000`）两段地址，`AxiDma::init` 按参考驱动的值写好；另外
  `MISC_CONF.CLK_EN` 必须置位，否则总线时钟开着、通道寄存器仍读回全 0；
- **中断编码与 AHB 不同**：AXI 的 FIFO 分三级，每个方向有 3 个溢出位和 3 个下溢位，
  `RxInterrupt::FifoOverflow` 这类“一位”语义在 AXI 侧对应一组位（见 `dma/axi.rs` 的
  `rx_mask`/`tx_mask`），低位的 `DONE`/`SUC_EOF`/`DSCR_ERR` 与 AHB 完全一致。
- **CRC 的位序是“字节最高位先进”**：LFSR 向高位移动、多项式按写法使用，所以
  `Crc::new(32, 0x04c11db7, 0xffffffff)` 直接就是 `CRC-32/MPEG-2`；`reverse_data(true)`
  改成低位先进，供反射多项式使用。引擎结果在链表最后一个描述符完成时才锁存，读之前要先等
  传输结束；软件按 8 位一组算的实现见 `Crc::compute`。
- **手写链要自己做 cache 维护**：`copy` 内部做了，自己 `mount` 的链必须
  `cache::writeback(src)` + `cache::writeback_invalidate(dst)`，否则引擎读到的是缓存里
  还没落盘的旧数据 —— 上板表现是数据与 CRC 都“慢一拍”，看着像引擎少算了一次。

### GDMA-AXI 的加权仲裁

AXI 引擎可以在多个通道同时活跃时按**权重**分配总线份额。权重是每通道、每方向独立的：

```rust
let dma = AxiDma::init(dp.AXI_DMA, &clocks);
dma.enable_weighted_arbitration(DEFAULT_WEIGHT_TIMEOUT)?;   // 2000 个 AXI 总线周期
dma.rx_channel::<0>().set_weight(15);
dma.tx_channel::<0>().set_weight(15);
dma.rx_channel::<1>().set_weight(1);
dma.tx_channel::<1>().set_weight(1);
```

- 权重 `1..=15`；不启用时引擎回到 `set_priority` 的 0–5 优先级仲裁；
- `enable_weighted_arbitration` 会设置时间片、把 ESP-IDF 里与权重配套的 "opt" 位清零并打开
  `WEIGHT_EN.TX/RX`；`set_weight` 自己也会清对应方向的 "opt" 位；
- **只有 v3.0+ 支持**。更早的 die 上打开全局 `WEIGHT_EN` 会让所有传输永远不完成（v1.3
  上实测记录过）。驱动现在先读 eFuse，旧 die 返回
  `Error::UnsupportedRevision`，不会把引擎卡死。

示例 [`dma_weight`](../esp32p4-examples/src/dma_weight.rs) 让两个通道对各拷 8 × 4095 字节，
同一时刻启动。v3.2 实测（取 5 次最快的一轮）：

| 权重（ch0:ch1） | ch0 | ch1 |
|---|---|---|
| 7:7 | 331 µs | 329 µs |
| 15:1 | 329 µs | 633 µs |
| 1:15 | 632 µs | 330 µs |

权重 15 的一侧保持原速，权重 1 的一侧被压到约两倍时间；交换权重后结果对称，说明仲裁确实
按权重生效。

### DW_GDMA

第三套引擎 `DMA`（[`DwGdma`](../esp32p4-hal/src/dma/dw.rs)）是 DesignWare AHB DMA：4 个通道，
一次传输是"一个块"，寄存器只有 SAR/DAR/BLOCK_TS/CTL 四个，没有描述符链——**但数据实际由
内存里的链表项（LLI，64 字节）驱动**。

范围说明：这套引擎主要服务 MIPI CSI/DSI 与 ISP，而这三个外设属于 roadmap 第 6 节的排除项，
所以驱动只覆盖通用部分（mem2mem + LLI 块），**不做**外设握手角色（CSI/DSI/ISP）与多块类型；
它不是"没有它写不出固件"的模块，GDMA-AHB/AXI 已有 mem2mem，这里提供的是带宽高五倍的选项：

```rust
let dma = DwGdma::init(dp.DMA, &clkrst);
let channel = dma.channel::<0>();
channel.configure(&TransferConfig { width: Width::Bits32, ..TransferConfig::default() });
channel.copy(src, dst, &mut item, 100_000)?;   // item: &mut LinkListItem
```

四个只有上板才暴露的点（都已在驱动里处理）：

- **只写通道寄存器不行**：`SAR`/`DAR`/`BLOCK_TS` 直接写、`LLP` 留 0，硬件报
  `SHADOWREG_OR_LLI_INVALID` 且一个字节都不搬；必须挂一个 LLI 并把 `CTL1` 的
  `LLI_VALID`/`LLI_LAST` 置上；
- **`CFG0` 的 `SRC/DST_MULTBLK_TYPE` 必须是 3（list）**，复位值 0（contiguous）时引擎不看
  `LLP`，传输卡住；
- **`CFG1` 里 `SRC/DST_OSR_LMT` 复位为 0，会把通道憋死**，必须给一个非零的在途请求上限；
  同一个寄存器里还有流控（M2M）与软件握手；
- **LLI 的内存布局不是寄存器顺序**：本案的寄存器把 `CTL` 放在 `LLP` 之前，而 DW 的链表项是
  `sar/dar/block_ts/llp/ctl/...`，照抄寄存器顺序会读到错位的字段。

示例 [`dw_gdma`](../esp32p4-examples/src/dw_gdma.rs) 把 4 种传输宽度 × 3 种 burst 的 12 个组合
全部逐字节校验（各 0 错），并测 16 KB 拷贝：**164 MB/s**，是 GDMA-AHB/AXI 的 33 MB/s 的五倍。

## SPI

[`spi`](../esp32p4-hal/src/spi.rs) 覆盖 GP-SPI2 与 GP-SPI3，两条传输通路：

- **字节传输**：CPU 填/读控制器里 64 字节的数据缓冲（`SPI_W0..W15`），自己触发每次事务，
  不依赖任何 DMA；
- **帧传输**（`Frame`）：命令 + 地址 + DUMMY + 一个数据阶段，每个阶段的行宽单独给，
  正是 flash 类器件要的时序。CPU 路径每段 64 字节一截、CS 跨段保持低电平。

数据搬运有两条路：CPU 走 64 字节缓冲，DMA 由 GDMA-AXI 搬运（SPI2 = `AxiPeripheral::Spi2`，
SPI3 = `Spi3`），长度只受描述符链限制，一个描述符 4095 字节。

- 主机 `Spi2`/`Spi3`：`init` 里配好时钟分频（源为 XTAL 40 MHz）、时钟模式 0–3、位序、
  CS 建立/保持时间、数据线数；`transfer` 做全双工（只能 1 线），`write`/`read` 是它的
  两个退化情形（1 线读时 MOSI 输出 `0xFF`，因为时钟只在有数据可发时才转）；
  `set_mode`/`set_bit_order` 可在配置后切换；
- 数据线数：`Config::lines` 取 `Single`/`Dual`/`Quad`/`Octal`，`set_data_pins` 按顺序给
  D0..Dn 的焊盘（单个 pin，或 2/4/8 元组）。数据线是双向的，焊盘的输出使能取自外设的
  `spi*_pad_oe`，所以控制器只在发数据的阶段驱动它，接收阶段让给对端；GP-SPI3 没有
  8 线模式，初始化时就会拒绝；
- 帧传输：`execute`（CPU）、`execute_write_dma` / `execute_read_dma`（DMA）；
  `LineWidths` 给命令/地址/数据三个阶段的行宽，`LineWidths::QUAD` 即 1-1-4，
  `QPI` 即 4-4-4；
- 主机 DMA：`transfer_dma`（全双工，收发等长）、`write_dma` / `read_dma`（半双工，单向）。
  三者自己把通道接到本实例、开好 owner 检查与描述符写回，调用者只给通道和描述符数组；
  完成判据是最后一个描述符的 owner 位回到 CPU；
- 从机 `SpiSlave2`/`SpiSlave3`：`start` 先武装（填 TX、设长度），`finish` 等主机把时钟
  打完后取回数据，并回报主机实际打了多少位；
- 从机半双工 `SpiSlaveHd2`/`SpiSlaveHd3`：主机先用 CMD + ADDR + 8 个 DUMMY 时钟开场，
  命令字节高 4 位选数据阶段的行宽（`0x21` = 1-1-4 写、`0xA2` = 1-4-4 读…），低 4 位选
  方向（`0x1` Wr_BUF、`0x2` Rd_BUF）。`load_at` 往共享缓冲（`W0..W15`）里放数据、
  `arm` 清事务状态、`wait_read`/`wait_written` 等主机那一笔；`copy_from` 回读缓冲。
  单核上必须先 `arm`，再 `load_at`，等主机跑完再 `wait_*`；
- 从机 DMA 命令：`Wr_DMA`（`0x03`，4 线是 `0x23`）走 `arm_receive_dma` +
  `finish_receive_dma`，`Rd_DMA`（`0x04`/`0x24`）走 `arm_send_dma` + `finish_send_dma`；
  同样是先武装列表、主机跑完再收尾，字节数取描述符写回的长度。通道连到
  `AxiPeripheral::Spi2`/`Spi3`，描述符与缓存规则和主机侧一致；
- QPI：主机发 `En_QPI`（`0x06`）后从机进入 4 线命令模式（`SPI_USER.QPI_MODE` 置位），
  `0xA1`/`0xA2`/`0xA3`/`0xA4` 的 CMD/ADDR/DATA 全是 4 线，`Ex_QPI`（`0xDD`）退回 1 线；
  `qpi_mode()` 回读状态、`exit_qpi()` 可直接清掉；
- 引脚全部经 GPIO 矩阵，任意焊盘都能当 SCK/数据线/CS；`set_cs` 可选，用硬件 CS 时
  一次传输的多段 64 字节之间 CS 保持低电平。

```rust
let spi = Spi2::init(
    dp.SPI2,
    &Config::default().frequency(1_000_000).mode(Mode::_0),
    &dp.HP_SYS_CLKRST,
);
spi.set_pins(pins.pin::<20>(), pins.pin::<21>(), pins.pin::<22>());
spi.set_cs(pins.pin::<23>());

let mut id = [0u8; 3];
spi.transfer(&[0x9f, 0x00, 0x00], &mut id);
```

DMA 的形态（通道来自 `AxiDma`，描述符数组按 TX 半段 + RX 半段排布）：

```rust
let dma = AxiDma::init(dp.AXI_DMA, &dp.HP_SYS_CLKRST);
let tx = dma.tx_channel::<0>();
let rx = dma.rx_channel::<0>();

let mut received = [0u8; 8192];
spi.transfer_dma(&tx, &rx, &sent, &mut received, &descriptors, 400_000).unwrap();
```

示例 [`spi`](../esp32p4-examples/src/spi.rs) 把 SPI2 主机和 SPI3 从机用四根线连起来
（`SCK 20↔16`、`MOSI 21↔17`、`MISO 22↔18`、`CS 23↔19`），跑 4 种时钟模式 × 4 种长度，
两个方向各自校验，上板全部通过。示例 [`spi_dma`](../esp32p4-examples/src/spi_dma.rs) 用两组
接线验证 DMA：把主机 MISO 从焊盘 17（与 MOSI 21 跳线相连）采样做回环，64/1001/4095/8192
字节 × 2 种模式 × 2 种位序逐字节比对，并在接收缓冲后面放了 8 字节哨兵检查引擎有没有写越界
（没有）；再用 SPI3 从机验证两个半双工方向。1 MHz 下 8192 字节实测 65.8 ms，与理论值
（65.5 ms）相差不到 0.5 %。

多线、帧与从机半双工由两个示例覆盖，接线都是 SPI2 主机对 SPI3 从机：

| 示例 | 接线 | 覆盖 |
|------|------|------|
| [`spi_frames`](../esp32p4-examples/src/spi_frames.rs) | `SCK 20↔16`、`CS 23↔19`、`D0 21↔17`、`D1 22↔18`、`D2 32↔26`、`D3 33↔27` | 帧 API + 1/2/4 线数据阶段两个方向各校验一遍，最后用 GDMA-AXI 再跑一遍 64 字节收发 |
| [`spi_octal`](../esp32p4-examples/src/spi_octal.rs) | 同上再加 `D4 46↔2`、`D5 47↔3`、`D6 48↔4`、`D7 6↔5` | 8 线数据阶段：从机 1 线模式逐个采样 8 根线，比对每一位落在哪根线上 |
| [`spi_slave_dma`](../esp32p4-examples/src/spi_slave_dma.rs) | 同 `spi_frames` 的 6 根 | 从机 `Wr_DMA`/`Rd_DMA`（1 线与 4 线数据阶段各一遍，通道 1、64 字节）+ QPI（`0x06` → `0xA1`/`0xA2` → `0xDD`） |

两个只在多线/半双工上才暴露的点：

- **数据线的输出使能必须来自外设**：一根线两个方向都用，焊盘的 `OEN_SEL` 要选
  `spi*_pad_oe`（`route_output_signal_peripheral_enable`），控制器在发数据阶段才驱动它，
  接收阶段让给对端。用 `GPIO_ENABLE` 常开的话两边会互相顶；
- **LP 域焊盘要先交还**：GPIO6 这类 LP 焊盘的 `PAD_MUX_SEL` 跨热复位保留，LP 侧用过之后
  从 HP 侧驱动不到管脚（`esp32p4_lp::release_lp_pad`，示例 `spi_octal` 里就是这一条）。

四个只在硬件上才暴露的点：

- **每次传输前必须写 `SPI_CMD.SPI_UPDATE`**：`SPI_MS_DLEN` 等寄存器有影子副本，不触发
  更新的话从机只收到 1 bit；写完要等 `SPI_UPDATE` 自己清零；
- **数据缓冲是 AFIFO，指针跨事务保留**：`SPI_DMA_CONF.SPI_BUF_AFIFO_RST`（CPU 发送）与
  `SPI_RX_AFIFO_RST`（接收）必须在每次事务前各打一拍。否则第二次事务的读写指针停在上一次
  结束的位置 —— 表现是主机读回自己的 TX（RX 落到了下一个字），从机干脆不再驱动 MISO；
- **`SPI_USR_MOSI` 同时管发送和时钟**：只置 `SPI_USR_MISO` 的话 SCK 不动，读操作也必须
  把 `SPI_USR_MOSI` 打开（用 `0xFF` 填充）。DMA 的单向传输因此改走半双工
  （`SPI_DOUTDIN=0`），此时时钟按启用的那一段长度来打，不需要 `0xFF` 填充；
- **AXI DMA 的描述符要 8 字节对齐**：见 [GDMA](#gdma)。SPI 的收发描述符是同一条链，
  12 字节描述符会让奇数下标直接报 `DSCR_ERR`，接收侧表现为事务永远不结束。

## 并行 IO（PARL_IO）

[`parlio`](../esp32p4-hal/src/parlio.rs) 驱动通用并行总线（`PARL_IO`）：TX 与 RX 各自有
时钟域，数据经 GDMA-AXI 进出内存，CPU 侧没有可读写的 FIFO。它是「任意并行接口」，
不是 SPI/I2S 的替代品：既能当 SPI/I2S 的从机收数据，也能当 I8080 类 LCD 或并行 LED
矩阵的主机发数据。

- 时钟：源可选 XTAL（40 MHz）、`RC_FAST`、`PLL_F160M`（160 MHz）或外部 pad 时钟；
  `HP_SYS_CLKRST` 里的整数 + 小数分频，最高 40 MHz。`tx_configure` / `rx_configure`
  返回实际频率，`clock_source: External` 时这一方向就是从机；
- 位宽 1/2/4/8/16，TX 与 RX 的移位/采样边沿可分别选；1/2/4 位时可翻转字节内位序；
- API：`tx_write` / `rx_read` 是阻塞式单帧收发；`tx_begin` + `rx_begin` 再分别
  `tx_wait` / `rx_wait` 可以跑全双工（先起 RX，再起 TX）；
- 帧长度：`TX_BITLEN` / `RX_BITLEN` **按 bit 计**，单帧上限 `0x7ffff` bit；
  更长的帧改由 GDMA EOF 结束（`TxConfig::eof_from_dma`，v3.0+），RX 也可由外部使能
  结束（`RxConfig::eof_from_enable`）；
- 接收模式：`RxMode::Software`（`RX_SW_EN` + `RX_START`）、`Level`（电平使能，
  可反相）与 `Pulse`（六种子模式）。外部使能信号占用一根 RXD，
  `RxConfig::enable_line` 选 0–15；
- 中断：PARL_IO 自己只有 TX FIFO 空、TX EOF 和 RX FIFO 满；RX 的帧结束走 GDMA
  `SucEof`，硬件接收超时走 GDMA `ErrEof`（`Error::RxTimeout`）。

最小的 TX 配置与发送：

```rust
let parlio = ParlIo::init(dp.PARL_IO, &dp.HP_SYS_CLKRST);
let clock = parlio.tx_configure(
    &dp.HP_SYS_CLKRST,
    &dp.LP_AON_CLKRST,
    &TxConfig {
        clock_source: ClockSource::Xtal,
        clock_hz: 1_000_000,
        bus_width: BusWidth::Eight,
        ..TxConfig::default()
    },
)?;
parlio.tx_write(&dp.HP_SYS_CLKRST, &tx_dma, &payload, &descriptors)?;
```

示例 [`parlio`](../esp32p4-examples/src/parlio.rs) 不需要外接器件：把 GPIO20 的
`CLK_TX_out` 与 `PAD_CLK_RX`、GPIO21/22/23/17 的 `TXD[0..3]` 与 `RXD[0..3]`、
GPIO16 的 `TX_CS` 与 `RXD[15]` 分别路由到同一个焊盘，芯片自己发、自己收。TX 是
1 MHz 4 位主机，RX 把同一时钟当外部时钟、下降沿采样。TX_CS 在帧内保持低电平，
作为 RX 的低有效电平使能，正好对应 I8080 的帧结构。64 字节（单描述符）与 5000 字节
（双描述符）都逐字节比对。

硬件上容易踩的点：

- **先 `TX_READY` 再 `TX_START`**：DMA 把数据推进 FIFO 后 `TX_READY` 才置位；本驱动
  的 `tx_begin` 已经按这个顺序做。`TX_START` 是上升沿触发，帧开始后清 0 停不下来，
  超时只能复位 TX core；
- **core clock 的开关顺序**：配置时关、`*_START` 之后开，`tx_begin` / `rx_begin` 因此
  需要 `&HP_SYS_CLKRST`。外部时钟还要打开 `LP_AON_CLKRST` 里的 pad gate；
- **RX 每次复位 core 后要重新 `REG_UPDATE`**：它不随 APB 配置寄存器保留，驱动在每次
  `rx_begin` 里重新触发并等它自清；TX 没有这个寄存器；
- **`PARL_IO_TX_CS_CFG`（0x4C）已补进 PAC**：厂商寄存器表缺这个寄存器，已补进
  `esp32p4.yaml`，生成后是 `regs().tx_cs_cfg` 的
  `tx_cs_start_delay()` / `tx_cs_stop_delay()`（单位 TX Core 周期）。当前 `ParlIo` 还没把
  它接到 `TxConfig`，所以驱动保持复位值 0；示例依赖的正是这个默认时序，首次上板要确认
  CS 相对数据的相位；
- **PARL_IO 只挂 GDMA-AXI**：用 `AxiDma` 的通道并 `connect(AxiPeripheral::Parlio)`；
  AHB 通道在类型上也能传进来，但选到的是另一个外设；
- **`BusWidth::Sixteen`**：PAC 的字段注释只列到 8 位，实际硬件支持 4 = 16 位；
  16 位时帧长必须是偶数字节，否则 `Error::BusWidthMismatch`。

驱动与示例已通过 `cargo check` / `clippy`，但尚未在板上实测；首次上板时先看 `parlio`
示例打印的失配数，再用逻辑分析仪核对时钟与 TXD 的相位。

## SD 卡

[`sdhost`](../esp32p4-hal/src/sdhost.rs) 驱动 SD/MMC 主机控制器（`SDHOST`，Synopsys
DesignWare MSHC）：[`SdHost`](../esp32p4-hal/src/sdhost.rs) 负责控制器（时钟、总线位宽、命令、块传输），
[`SdCard`](../esp32p4-hal/src/sdhost.rs) 负责卡（SD 规范的识别序列、从 CSD 解出的容量、
512 字节块读写）。

- 命令支持无响应、48 位（R1/R3/R6/R7）与 136 位（R2）响应；
- 块读写走控制器的内部 DMA（IDMAC）：驱动里有一块 2 KB 的暂存区，调用者的切片不需要对齐；
- 多块传输用 CMD18/CMD25 加一次手发的 CMD12（原因见下）；
- 位宽 1/4 位，卡时钟由 160 MHz PLL 分频得到（识别 400 kHz，之后 25 MHz）；
- `CMD6` 切高速模式：先按功能组 1 查询卡支持哪些访问模式，支持就切到高速并升到
  40 MHz（分频是 `160 MHz / (2n)`，50 MHz 落不到整档，40 MHz 是上限内的最高一档）；
  卡不报 `CMD6`（CCC bit 10）或没切成就留在 25 MHz，`SdCard::high_speed()` 说明结果；
- CSD 里的 `PERM_WRITE_PROTECT`/`TMP_WRITE_PROTECT` 会被解出来，`write_protected()`
  报告状态，写保护时 `write_blocks` 直接返回 `WriteProtected`（这是卡自己的标志位，
  不是卡座的写保护开关）。

```rust
// 卡座电源：低电平通电（板上有 10K 下拉，这里显式驱动以免依赖复位默认值）。
let mut power = pins.pin::<45>();
power.set_function_gpio();
power.set_output_enabled(true);
power.set_low();

let host = SdHost::init(dp.SDHOST, &dp.HP_SYS_CLKRST, &dp.LP_AON_CLKRST, &dp.PMU);
host.set_pins(
    pins.pin::<43>(),
    pins.pin::<44>(),
    (pins.pin::<39>(), pins.pin::<40>(), pins.pin::<41>(), pins.pin::<42>()),
);

let card = SdCard::init(&host)?;
let mut block = [0u8; 512];
card.read_blocks(&host, 0, &mut block)?;
```

示例 [`sd`](../esp32p4-examples/src/sd.rs) 识别卡（32 GB SDHC，容量 62 521 344 块）、读出
CID/CSD、读第 0 块（`0x55AA` 引导签名），再在卡尾写两个块并回读逐字节比对，最后用同样
的 4 块读对比 25 MHz 与 40 MHz 的吞吐。上板实测：`high_speed=true`、别名为 40 MHz，
4 块读 **4435 KiB/s @ 25 MHz、5377 KiB/s @ 40 MHz**。

提升只有 21%，因为每笔 2 KB 传输的固定开销（命令、IDMAC 启动、CMD12、busy 等待）比
数据本身还长；时钟翻倍摊薄不了这部分。

### SD 存储卡不等于 SDIO 卡

卡槽里插的这块是 **SD 存储卡**（memory card），它只实现存储命令集。SDIO 是**另一类
设备**（Wi-Fi/蓝牙/串口扩展等），协议上是卡的「功能 0..7」：`CMD5` 报 IO 能力、
`CMD52` 读写单个功能寄存器、`CMD53` 块访问功能 FIFO、DAT1 上的卡中断。二者外形、
插槽、引脚都一样，所以「插着卡」并不等于「有 SDIO 设备」。

板上实测能直接区分：

- 卡的 CSD 命令类位图是 `0x5b5`：basic(0)、block read(2)、block write(4)、erase(5)、
  write protect(6)、lock(7)、app cmd(8)、switch(10)，**bit 9（I/O mode）为 0**——
  存储卡没有 I/O 功能类；
- `CMD5` 没有给出 I/O 电压窗口（真正的 IO 卡必须报，`io_ready`/电压窗口都不为 0）。

要验证 `CMD52/53` 得有一块 SDIO 外设卡；P4 只有 SDHOST（主机），自己没有 SDIO 从设备
控制器，所以也没法拿第二块 P4 当被测设备。

四个只在硬件上才暴露的点：

- **槽位的引脚走 IO MUX，不是 GPIO 矩阵**：P4 的两个卡槽路径不同，槽 0（片上 SD 焊盘）
  用固定的 `SD1_*` 焊盘功能，槽 1 才走矩阵。命令里的 `CARD_NUMBER` 也要选对（这里是 0）。
  走错路径时命令发得出去、卡却不回响应；
- **供电分两路，缺一路都不行**：卡座本身的电源由板上的开关管给，栅极接 GPIO45 并带
  10K 下拉，所以**低电平才是通电**、高电平切断（下拉让复位后的默认状态就是通电）；
  SD 接口的电平域则由片上 LDO 通道 4 供，`SdHost::init` 里打开
  `PMU.EXT_LDO_P1_0P2A`（3.3 V 直连）。缺任意一路，所有命令都超时，看起来像接线错误。
  断电再上电后卡会重新上电复位，需要重新走一遍识别；
- **`COMMAND_DONE` 比响应早到**：中断位置起来时 `RESP0..3` 还是上一条命令的内容，必须等到
  `STATUS.RESPONSE_INDEX` 变成刚发的命令号再读，否则每条响应都会晚一条命令；
- **多块写不能用硬件的自动 CMD12**：`SEND_AUTO_STOP` 置位时数据阶段永远等不到 `DATA_OVER`
  （卡总线已经传完 1024 字节），改成数据阶段结束后手发 CMD12 就正常。另外 IDMAC 的描述符
  与缓冲区都过 cache，必须用 `cache::writeback`/`invalidate` 维护（直通别名在这条 DMA 上
  读不到）。

## 温度传感器

[`tsens`](../esp32p4-hal/src/tsens.rs) 驱动低功耗域里的温度传感器（`LP_TSENS`）：

- `init` 打开 `LP_PERI` 的时钟、脉冲复位，给传感器上电，等稳定后就能连续读数；
- 传感器有 5 个测量档位（50~125 / 20~100 / -10~80 / -30~50 / -40~20 °C），档位越窄
  精度越高。档位通过模拟块 `I2C_SAR_ADC` 的 `TSENS_DAC` 字段选择（走 `regi2c`）；
- `update()` 读一次，若结果不在当前档位内就换档、等稳定再读，返回毫摄氏度；
  想固定档位就用 `set_range()` + `millidegrees()`；
- 硬件自动监测：`set_sample_rate()` / `set_thresholds()` / `set_monitoring_delta()` /
  `enable_monitoring()` + `enable_sampling()`，越界后 `interrupt_pending()` 置位，
  `monitoring_reason()` 告诉你越的是上限还是下限。

换算用参考手册的定点公式 `T = 0.4386 × value − 27.88 × offset − 20.52`，`offset` 由档位
决定，不需要浮点。

```rust
let mut sensor = TemperatureSensor::init(dp.LP_TSENS, &dp.LP_PERI);

loop {
    defmt::info!("{} m°C", sensor.update());
    delay.delay_ms(1_000);
}
```

示例 [`tsens`](../esp32p4-examples/src/tsens.rs) 每秒打印一次温度。上板实测室温约 23.8 °C，
并且五个档位各自换算出的温度互相吻合（24.0 / 24.0 / 23.8 / 24.4 / 24.6 °C），说明档位
的 DAC 值与 offset 表是对的；把窗口设成永远越界时监测中断能正确置位并报告是「超过上限」。

### ETM：采样与越界信号

传感器在事件任务矩阵里只有三个信号，两个方向各占一部分：

| 方向 | 信号 |
|------|------|
| 任务（别人触发传感器） | `Task::StartSample`（`TMPSNSR_TASK_START_SAMPLE`）、`Task::StopSample`（`TMPSNSR_TASK_STOP_SAMPLE`） |
| 事件（传感器触发别人） | `Event::OverLimit`（`TMPSNSR_EVT_OVER_LIMIT`） |

上板实测的行为与手册的字面描述不完全一致，两条都值得记下来：

- **`StartSample` 只取一次样**，不碰 `SAMPLE_EN`。把窗口设成当前读数已经越界、连续采样
  关掉，再用 `SYSTIMER` 发一次 `StartSample`，越界中断随即置位，而 `sampling()` 仍是
  `false`。想开连续监测还是得走 `enable_sampling()`。
- **`StopSample` 没有任何可观测效果**：既不清 `SAMPLE_EN`，也不停连续监测（发完 20 ms 后中断
  仍照常置位）。它大概只结束 `StartSample` 启的那一次采样，而这次采样在微秒级就完成了。
- **`OverLimit` 事件正常**：接 `EtmTask::Set(pin)` 后，连续监测一越界引脚就抬起来，
  中断也同时 latched，两者是同一个触发源。

示例 [`tsens_etm`](../esp32p4-examples/src/tsens_etm.rs) 把任务与事件两个方向都跑一遍。

### LP 核的唤醒路径

同一个监测窗口也能直接叫醒 LP 核：[`esp32p4-lp`](../esp32p4-lp/src/lp/tsens.rs) 的
`LpTsens` 在 LP 侧配置采样率、阈值、绝对/变化量模式和中断，中断 ID 是 21
（`interrupt::TSENS`，对应 `LP_INTR.STATUS` 的 `LP_TSENS_INTR_ST`），handler 里用
`monitoring_reason()` 读越界方向、`clear_interrupt()` 清标志。

```rust
let mut sensor = LpTsens::init();
sensor.set_range(Range::Normal);
interrupt::register(interrupt::TSENS, on_limit);
interrupt::enable(interrupt::TSENS);
interrupt::enable_global();
sensor.set_thresholds(0xff, 0);       // 任何读数都越界
sensor.enable_monitoring(true);
sensor.enable_interrupt(true);
sensor.enable_sampling(true);
```

两个寄存器事实：

- **`LP_TSENS_INT_ENA` 是写 1 清零**（TRM 64.5）。HAL 原来的 `enable_interrupt` 用
  读-改-写，等于把刚打开的使能位清掉；现在 HP 与 LP 两侧都改走 `INT_ENA_W1TS` /
  `INT_ENA_W1TC`。
- **`CTRL.INT_EN` 与 `CTRL.WAKEUP_MASK` 手册没有说明**，实测把它们清零后中断照常到达
  LP 核，所以驱动不去动这两位。

`lp_tsens` 示例在 v3.2 上通过：`Normal` 档读回 raw 108（26.8 °C），窗口设成
`0xff..=0` 后收到 20 次唤醒且全部报“超上限”，清标志后把窗口放宽到 `0..=0xff`，
采样仍在运行（`SAMPLE_EN` 为 1）但计数停在 20；解除中断后再读 `INT_ENA` 回到 0。

## LED PWM（LEDC）

[`ledc`](../esp32p4-hal/src/ledc.rs) 是 LEDC：4 个定时器（`XTAL_40M` / `FOSC_20M` / `REF_80M`
时钟、8 位小数分频、1–20 位分辨率）驱动 8 个通道，通道可选任意定时器，支持相位偏移、
空闲电平和 16 段占空比渐变。

```rust
let ledc = Ledc::init(dp.LEDC, &dp.HP_SYS_CLKRST);
let timer = ledc.timer::<0>();                 // Timer<'_, 0>：编号在类型里
timer.configure(TimerConfig::new(5_000, 13)).unwrap();

let mut pin = pins.pin::<2>();
pin.route_output_signal(OutputSignal::LEDC_LS_SIG_OUT_PAD_OUT0);

let channel = ledc.channel::<0>();             // Channel<'_, 0>
channel.bind(&timer);                          // 定时器只能绑到真实存在的句柄
channel.configure(ChannelConfig::new());
channel.set_duty(timer.duty_fraction(1, 4));   // 25 %
timer.start();
```

句柄带编号、寄存器名是宏生成的字面量，所以**一次调用里没有 `match`、没有 `&dyn`**：越界编号是
`const { assert!(N < 8) }` 的编译错误。`duty_fraction` 放在定时器上，因为满量程只有定时器知道
它的分辨率。

三个只有上板才暴露的位：

- **`TIMER_RST` 复位后是「复位中」**：只清 `TIMER_PAUSE` 不会让计数器跑，`start` 必须同时
  清 `TIMER_RST`；
- **`DUTY_START_CHn` 是占空比生效的闸门**：只写 `DUTY_CHn` 不会到达比较器，静态占空比
  也必须置位它（配渐变时它同时是渐变开关）；
- **时钟源字段复位值是 `REF_80M`，但 80 MHz 参考未必在跑**：漏了
  `ClockTree::enable_ref(RefClock::F80M, true)` 时定时器根本不计数，输出一直停在低电平
  （实测：`TimerConfig::new(1_000, 8)` 得到恒定低电平，而不是 2 kHz 或 1 kHz）。
  驱动因此把 `ClockSource::Ref80m` 定成默认，并在文档里要求先开参考时钟；要完全不依赖它
  就显式 `set_clock_source(ClockSource::Xtal40m)` 配 `TimerConfig { clock: Xtal40m, .. }`。

示例 [`ledc`](../esp32p4-examples/src/ledc.rs) 在 GPIO2 上把 PWM 打回自己的输入缓冲：1 kHz、
12 位，实测 25/50/75/100 % 的高电平占比是 24.93/49.97/74.47/99.98 %；100 步、每步一个周期
的渐变在约 100 ms 内把占空比从 0 拉到 4000/4095，关掉输出后引脚停在 idle 电平。

## RMT（红外/WS2812 波形）

[`rmt`](../esp32p4-hal/src/rmt.rs) 管 4 个发送通道（0–3）与 4 个接收通道（4–7）。384 字的
脉冲 RAM 存 16 位编码（bit15 电平、bit14:0 时钟数），duration 为 0 表示结束。

```rust
let rmt = Rmt::init(dp.RMT, &dp.HP_SYS_CLKRST);
rmt.set_clock_source(&dp.HP_SYS_CLKRST, ClockSource::Xtal40m, 2)?; // 20 MHz tick

let tx = rmt.tx_channel::<0>();                // TxChannel<'_, 0>
let rx = rmt.rx_channel::<0>();                // RxChannel<'_, 0>
tx.configure(&TxConfig::new(1))?;
rx.configure(&RxConfig::new(1, 1_000))?;
tx.send(&pulses, 10_000)?;
```

驱动按 ESP-IDF 的做法直接读写脉冲 RAM（NONFIFO，`SYS_CONF.APB_FIFO_MASK=1`），不走 APB
FIFO。上板踩到的坑（都已写进注释）：

- **寄存器表里 RMT 在 `0x500D_4000`，TRM 说那是保留地址**，实际在 `0x500A_2000`；同时脉冲
  RAM 完全没有寄存器，补了 `TX_CHn_MEM`/`RX_CHn_MEM` 之后才能访问；
- **`SYS_CONF` 前面还有一级时钟 mux**：它复位在 80 MHz 节点上，只改 PCR 的
  `RMT_CLK_SRC_SEL` 会让 tick 频率和配置完全对不上，两处都要写；
- **接收载波解调复位时是开的**：默认阈值会把所有输入脉冲当载波滤掉，接收器只报 idle 超时，
  `configure_rx` 必须显式关掉；
- **接收期间 RAM 归接收器**（`MEM_OWNER`），读完要交回总线，否则读写互相干扰；
- **一段波形的最后一个脉冲通常读不到**：idle 间隔结束接收时那个电平还在计数。

示例 [`rmt`](../esp32p4-examples/src/rmt.rs) 让 TX 通道 0 与 RX 通道 0 共用 GPIO2，发一段
48 个编码的 WS2812 数据，回读的 47 个完整脉冲电平与时长全部一致。随后在**通道 2** 上再跑一遍
（GPIO17 出、GPIO21 回，用跳线），覆盖非 0 通道：那块 RAM 在另一个地址、只拥有两块，回读 15 个
脉冲同样零错配。

### GDMA

只有**发送通道 3** 和**接收通道 7**（即 `rx_channel::<3>()`）的 RAM 接在 GDMA 接口上，所以
`send_dma`/`receive_dma` 只长在 `TxChannel<'_, 3>` 与 `RxChannel<'_, 3>` 上，别的通道加不上：

```rust
let tx = rmt.tx_channel::<3>();
let dma_tx = dma.tx_channel::<1>();
tx.configure(&TxConfig::new(1))?;
tx.send_dma(&dma_tx, &codes, &descriptors, 10_000)?;   // codes 以 Code::END 结尾

let rx = rmt.rx_channel::<3>();
rx.receive_dma_with(&dma_rx, &mut codes, &descriptors, 50_000, || {
    tx.send_dma(&dma_tx, &codes, &descriptors, 10_000)
})?;
```

- **DMA 搬的是 RAM 里的 32 位字，不是 `Pulse`**：一个字装两个 16 位编码，所以 DMA 缓冲是
  [`Code`](../esp32p4-hal/src/rmt.rs) 的紧密数组（`Code::from` / `Pulse::from` 互转），用
  `[Pulse]` 会把 4 字节的 `level`/`period` 结构原样搬过去，发出来的是乱码；
- **发送要先让引擎填满 RAM**：`DMA_ACCESS_EN` 一置位，APB 就再也碰不到这块 RAM，所以顺序是
  挂描述符 → 启动 GDMA → 等 RAM 非空 → `TX_START`，否则先发出去的是复位残留；
- **乒乓阈值必须清零**：`CHn_TX_LIM`/`CHm_RX_LIM` 复位值是 128，比通道 RAM 的 96 个编码还大，
  不清零时 RMT 按 128 个编码判满，DMA 侧只看到 `DMA_ACCESS_FAIL` 溢出中断而收不到数据；
- **环形 RAM 靠 `MEM_TX_WRAP_EN`/`MEM_RX_WRAP_EN` 循环**：引擎持续覆盖、RMT 持续播放/接收，
  才能一次搬远超 96 个编码的序列；传输结束把这两个位与 `DMA_ACCESS_EN` 一起还原。

示例 [`rmt_dma`](../esp32p4-examples/src/rmt_dma.rs) 发 100 颗 WS2812（4802 个编码、9604 字节、
5 个描述符），同脚回环用 GDMA 收回来：4800 个编码全部回读，前 4799 个逐个与发送一致、尾部是
接收器补的结束标记（最后一个低电平脉冲还在计数时 idle 就结束了接收），零错配。

## 脉冲计数（PCNT）

[`pcnt`](../esp32p4-hal/src/pcnt.rs) 是 4 个独立单元，每个单元两个通道加一个 16 位有符号
计数器：脉冲边沿动作、控制电平动作、单元级毛刺滤波、上下限回绕、两个阈值与零点观察点。

```rust
let pcnt = Pcnt::init(dp.PCNT, &dp.HP_SYS_CLKRST);
let unit = pcnt.unit::<0>();                   // Unit<'_, 0>
unit.channel::<0>().configure(ChannelConfig::rising_edge()); // Channel<'_, 0, 0>
unit.set_limits(0, 800);
unit.enable(Trigger::HIGH_LIMIT);
```

单元与通道这两维编号都在类型里（`Unit<'_, N>`、`Channel<'_, N, C>`），所以既不会把单元 1 的
配置写到单元 0 上，也不会混用通道 0 和 1；`&dyn` 那套按单元返回寄存器 trait 的写法已经去掉。

- **脉冲模式与控制模式的三档编码不同**：脉冲是 `0=保持/1=加/2=减`，控制是
  `0=加/1=减/2=保持`，所以分成 `EdgeAction` 与 `ControlMode` 两个枚举；
- 上下限是**回绕**而不是饱和，限值窗太窄会把计数变成锯齿；
- `PULSE_CNT_RST` 是普通读写位，清零要「置位再清除」，否则计数器会一直被按在 0。

示例 [`pcnt`](../esp32p4-examples/src/pcnt.rs) 用 LEDC 的 10 kHz 方波在 GPIO2 上计数：100 ms
数到 1000 个边沿，800 步回绕后计数停在 201；暂停时保持在 0，恢复后 10 ms 内再数 100 个。

## 电机控制 PWM（MCPWM）

[`mcpwm`](../esp32p4-hal/src/mcpwm.rs) 覆盖两个控制器（`Mcpwm0`/`Mcpwm1`）的定时器、操作器
与死区：时钟源与群分频、每定时器预分频与计数模式、比较器 A/B、按事件的输出动作
（保持/低/高/翻转）、死区、强制输出电平，以及 `GeneratorConfig::edge_aligned` /
`::complementary` 两个常用组合。群时钟由 `Timer::configure` 从 `PERI_CLK_CTRL20` 回读，
不需要再手工告诉它时钟频率。

配置走**按实例类型化的句柄**：`mcpwm.timer::<N>()` / `operator::<N>()` / `capture::<N>()` /
`fault::<N>()` / `capture_timer()` 返回该实例的句柄（`mc0::Timer<'_, N>` 等，MCPWM1 对应
`mc1`），`N` 在编译期检查范围。每个句柄的 inherent impl 由宏按实例号生成一次，寄存器名在
展开时替换，所以**寄存器访问只有一份代码，运行期零实例分发**——模块里没有 trait、没有
`dyn`，剩下的 `match` 全部是在解码一个**值**（计数模式、跳闸形状、时钟源），没有一处按实例
选寄存器。和 RP2350 的 `pwm` 模块是同一个形状。

事件与任务也是句柄给的，调用方不需要（也无法）写「第几号」：

```rust
let timer = mcpwm.timer::<0>();
let capture = mcpwm.capture::<1>();
mcpwm.enable_event(timer.zero_event(), true);        // EVT_EN bit 3
mcpwm.enable_task(capture.capture_task(), true);     // TASK_EN bit 20
channel.connect(timer.zero_event(), capture.capture_task());
```

`mc0::Event` / `mc0::Task`（MCPWM1 是 `mc1::Event` / `mc1::Task`）是 `#[repr(u8)]` 枚举，
判别值**就是**位表偏移（`EVT_EN`、`TASK_EN`、`INT_*` 与 `SOC_ETM` id 每控制器一张连续位表），
所以信号身份、位号和名字只有一处定义，搬动变体会在 `const` 断言和 `match` 处立刻报错。两类
信号**按控制器分成两个类型**：两个控制器位表布局完全相同，共用类型的话把 MCPWM0 的事件喂给
`Mcpwm1::enable_event` 会静默写到 MCPWM1 的同名位，现在那样写是编译错误。

调试与批量操作：`raw()` 取回偏移，`name()` 给出信号名（`timer0-zero`、`capture1-capture` …），
`Event::ALL` / `Task::ALL` 是整个位表，`into()` 直接转成 `etm::EventId` / `etm::TaskId`
（`Channel::connect` 收 `impl Into<…>`，不用再经过控制器方法）。

```rust
let mcpwm = Mcpwm0::init(dp.MCPWM0, &dp.HP_SYS_CLKRST);
mcpwm.set_clock_source(&dp.HP_SYS_CLKRST, ClockSource::Xtal40m, 1)?;

let timer = mcpwm.timer::<0>();
timer.configure(&dp.HP_SYS_CLKRST, TimerConfig::new(20_000))?;

mcpwm
    .operator::<0>()
    .configure(&timer, GeneratorConfig::complementary(1000, DeadTime::active_high(10, 30)))?;
timer.start();
```

句柄之间不混用：`Operator::configure(&timer, …)` 的定时器号来自句柄的**类型**（`T` 直接
作为常量写进 `OPERATORn_TIMERSEL`），所以操作器绑哪个定时器只有一个来源，也不存在写错索引
的可能。同一实例号的句柄不是同一个类型（`Timer<'_, 0>` ≠ `Timer<'_, 1>`），因此
`for timer in [t0, t1]` 这种写法不成立——需要各自写，或者把循环体抽成函数用宏展开。

比较器与死区延迟都以定时器 tick 计，必须在周期内：超过周期的比较器永远不会命中，输出就是
平的。这个约束没有运行期校验（校验就要按定时器号去查周期，正是要消灭的那类分派），
`configure` 拿到的句柄就是这些数值的对齐对象。

几个容易踩的点：

- **`TIMER_START` 是 3 位命令而不是运行标志**：`2` 才是「启动并持续运行」，`0`/`1` 是
  「到下一个零点/周期点停」；
- **零点事件是 `UTEZ`/`DTEZ`，不是 `UT0`/`DT0`**：后者对应 `event_t0`，只由故障或同步
  输入触发。把「零点置高」写进 `UT0`，发生器就再没有把输出拉高的动作——定时器照常计数、
  寄存器回读全对，焊盘却是一条平线。这个驱动最初的「输出不出来」就是这个错配；
- 发生器的 `UT*`/`DT*` 动作按**计数方向**区分（向上/向下），不是信号边沿；边沿对齐只需要
  写 `UT*`；
- 所有配置寄存器都用**立即更新**（`0`）写入。影子寄存器的按事件更新在这里既没用、也有
  风险：定时器还没启动时按 `TEZ` 更新，有效周期会停在复位值；
- 死区发生器复位时对 A/B 都是旁路的，配置 `DeadTime` 才会打开，延迟按**定时器 tick**
  （TRM 的 `PT_clk`）计；死区模块是用输出 A 生成 B 的，所以配了死区之后 `comparator_b`
  与 `actions_b` 不会到达焊盘；
- 延迟单元也是计数器：**定时器停着时延迟永远不会走完**，此时用 `force` 改一个要跨过
  延迟沿的电平，焊盘上看不到——先旁路死区（或让定时器跑起来）再强制；
- 预分频只在定时器（重新）启动时生效，改变频率要 `timer.stop()` → `timer.configure()` → `timer.start()`。

**当前状态**：下表是这套驱动在板上逐层验证的结果（40 MHz 晶振，20 kHz），句柄化重写
之后重新跑过一遍，数值与重写前一致。

| 检查 | 结果 |
|------|------|
| 群时钟回读 / 周期 | 40 MHz → period 1999 |
| 计数器 | 采样到 104…1938，落在 0…1999 内 |
| 强制电平 | 拉高时 16 次读回全为高，拉低时全为低 |
| 占空比 25/50/75 % | 比较值 499/999/1499，RMT 实测高电平 499/999/1499 tick |
| 互补 + 死区（RED 10 / FED 30） | 实测高电平 988 = 999 − 10，说明 RED 加在上升沿 |

示例 [`mcpwm`](../esp32p4-examples/src/mcpwm.rs) 每秒重跑一遍这套检查，每层单独打印
`ok`/`FAIL`。

### 同步、捕获、故障、载波、ETM、事件比较器与中断

[`mcpwm`](../esp32p4-hal/src/mcpwm.rs) 还覆盖了 MCPWM 的其余子模块：

- **同步**：`Timer::sync_input` / `enable_sync_input` / `sync_output` / `set_sync_phase` /
  `software_sync`。同步事件把计数器重载成相位寄存器里的值并复位预分频，多个定时器因此
  可以锁相；`SyncOutSource::Zero` / `Period` 让一个定时器成为另一个的时基源。
- **故障检测**：`mcpwm.fault::<N>()` 的 `enable(active_high)` / `disable` / `active` 配三个
  GPIO 故障输入的极性与使能，`mask()` 给出该输入的 `FaultMask` 供 `TripConfig::sources`
  使用；`Operator::configure_trip` 按模式（逐周期 / 一次性）设置每个输出的动作、触发源、
  软件触发和刷新点；`trip_status` / `release_trip` / `software_trip` 负责状态与恢复。
- **捕获**：`Capture::configure` / `enable` / `value` / `last_rising` / `capture_now`，加
  `mcpwm.capture_timer()` 句柄上的自由运行捕获定时器（`start` / `stop` / `set_phase` /
  `sync_input` / `software_sync`）。
- **载波**：`Operator::configure_carrier` / `disable_carrier`。
- **ETM**：`enable_event` / `enable_task` 打开 MCPWM 内部的事件与任务，句柄给出的
  `mc0::Event` / `mc0::Task` 用 `into()` 换成 `SOC_ETM` 的信号 id（`Channel::connect`
  直接收 `impl Into<…>`）；配合 [`etm`](../esp32p4-hal/src/etm.rs) 模块（50 个通道，
  `connect` + `enable`）就能让任意事件触发任意任务。
- **事件比较器**：`Operator::set_event_comparator` / `enable_event_comparator` /
  `event_comparator_id` 操作每操作器多出来的两个比较点 `OPn_TSTMP_E1/E2`
  （`EventComparator::E1` / `E2`，与寄存器同名）。它们不碰输出，只产生 ETM 事件，用来在
  PWM 周期的固定位置启动一次转换、一次捕获或别的外设。
- **中断**：`mc0::Event` 的每一位同时也是中断位，`enable_interrupt` / `interrupt_pending` /
  `clear_interrupt` / `clear_interrupts` 直接对应 `INT_ENA` / `INT_ST` / `INT_CLR`
  （事件仍由句柄给出，如 `timer.zero_event()`）；
  `Mcpwm0::SOURCE` / `Mcpwm1::SOURCE` 是 `interrupt::claim` 要的中断源。

```rust
// 每个定时器零点触发一次 CAP1 捕获，全程不经 CPU
let timer = mcpwm.timer::<0>();
let capture = mcpwm.capture::<1>();
mcpwm.enable_event(timer.zero_event(), true);
mcpwm.enable_task(capture.capture_task(), true);
let mut channel = etm.free_channel().unwrap();
channel.connect(timer.zero_event(), capture.capture_task());
channel.enable(true);
```

几个在板上踩过的坑：

- **载波周期是 `8 × (prescale + 1)` 个 PWM_clk**，多出来的 8 来自三位的占空比字段；按
  `prescale + 1` 算会差 8 倍；
- **逐周期跳闸靠 TEZ/TEP 刷新**，定时器真的在跑才会自动恢复；一次性跳闸只能 `release_trip`
  手动清；
- 跳闸与软件同步的触发位是**边沿触发**，驱动里统一「先写 0 再写 1」，否则隔一次就丢；
- 同一路故障同时配了 OST 和 CBC 时，OST 会先锁住，看起来像「CBC 不恢复」——测试时要把另
  一种模式的触发源清空；
- **ETM 要三个时钟一起开**：`SOC_CLK_CTRL3.reg_etm_apb_clk_en`（不开则寄存器读回全 0）、
  `SOC_CLK_CTRL1.reg_etm_sys_clk_en` 与 `SOC_ETM.CLK_EN`；MCPWM 侧还要先置 `EVT_EN` /
  `TASK_EN` 的对应位，事件/任务才会真正进出矩阵。

上板结果（GPIO2 回环到 CAP0/CAP1 与 RMT，GPIO3 驱动 FAULT0）：

| 检查 | 结果 |
|------|------|
| 同步 | 定时器 1 自由计数到 13553 tick，打开同步输入后回到相位附近（1401），采样跨度 1952 < 一个 PWM 周期 |
| 捕获 | 94 个上升沿，相邻捕获值之差恰为 2000 tick |
| 故障 | OST：故障拉高后输出 0/16 高、状态置位，`release_trip` 后恢复；CBC：999 → 全低 → 恢复 999 |
| 载波 | prescale 16 / duty 4/8 实测高 63、低 59（周期 122 ≈ 128 tick），关掉后回到 999 |
| ETM | 通道 0 接 TEZ(63) 与 CAP1 任务(133)，95 次捕获、相邻差 2000 tick |
| 事件比较器 | E1=500 / E2=1200，经 ETM 触发捕获，实测落在零点之后 500 / 1200 tick |
| 中断 | 10 ms 收到 200/200 个 TEZ 中断；屏蔽 CPU 线后 `INT_ST` 置位，`clear_interrupts` 后清零 |

示例 [`mcpwm_extras`](../esp32p4-examples/src/mcpwm_extras.rs) 每秒重跑这七项检查（同步、捕获、
故障、载波、ETM、事件比较器、中断）。

## CAN（TWAI）

[`twai`](../esp32p4-hal/src/twai.rs) 覆盖三个 TWAI 控制器（`Twai0`/`Twai1`/`Twai2`）。先把硬件
事实说清楚：**P4 的 TWAI 是经典 CAN 2.0B，没有 CAN-FD**（`soc_caps.h` 里没有
`SOC_TWAI_SUPPORTS_FD`，TRM 第 54 章也没有 FD 的帧格式），所以这里只有标准帧/扩展帧、
数据帧/远程帧、最多 8 字节载荷。路线图早先写的「CAN-FD ×3」是错的，已更正。

```rust
let twai = Twai0::init(dp.TWAI0, &dp.HP_SYS_CLKRST);
twai.configure(&Config {
    timing: Timing::for_bitrate(XTAL_HZ, 500_000, 875).unwrap(),
    mode: Mode::SelfTest,
    filter: Filter::Standard { id: 0x123, mask: 0x7FF },
});
twai.start();

let mut frame = Frame::data(Id::Extended(0x1AB_CDEF), &[1, 2, 3]).unwrap();
frame.self_reception = true;   // 发送的同时收进接收缓冲
frame.single_shot = true;      // 失败不重试
twai.transmit(&frame).unwrap();
twai.wait_transmitted();
let received = twai.receive().unwrap();
```

- **位时序**：`Timing::for_bitrate(clock, bitrate, 采样点千分比)` 只在
  `clock / (bitrate × quanta)` 整除时接受（`quanta = 1 + tseg1 + tseg2`），再在合法的
  tseg1/tseg2 里挑采样点最接近的组合。一个量子是 `prescaler` 个时钟周期，而寄存器里只放
  `prescaler / 2 − 1`，所以预分频只能是偶数。40 MHz 晶振下 125k/250k/500k 都拿到 87.5 %，
  1 Mbit/s 最接近的是 90 %。
- **过滤器**：硬件只有一个过滤器（`acceptance_filter_mode` 恒为单过滤器），32 位 code/mask
  与**帧缓冲共用 `0x40`–`0x70`**，只有在复位模式里才是 ACR/AMR。`Filter::{AcceptAll, Raw,
  Standard, Extended}` 把这些编码收在里面。
- **收发**：`transmit` 先把 13 字节写进发送缓冲，再用**一次**命令写入触发（`TX_REQUEST` 是
  自清位，单次发送要 `TX_REQUEST | ABORT_TX` 同时写）；`receive` 读完缓冲再 `RELEASE_BUFFER`
  让 FIFO 前进；`frames_pending()` 是 FIFO 深度。
- **状态与中断**：`status()`、`bus_state()`（Active/Passive/Off）、`error_counters()`；
  `Interrupts` 是一组位，配 `enable_interrupts` / `interrupts()`，`Twai0::SOURCE` 直接喂给
  `interrupt::claim`。**读中断寄存器会清掉除 RI 以外的全部标志**，所以 `interrupts()` 一次
  读完再解码，本身就是「读即应答」。

没有收发器也能自测，但要两件事同时成立：`Mode::SelfTest`（不因缺少应答报错）+
`self_reception`（帧同时进接收缓冲）。而且**发送电平必须回到 RX 输入**——自接收不是外设内部的
数字回环，位流仍然是从 RX 引脚进来的。省掉收发器与杜邦线的办法是把 `TWAI0_TX` 与
`TWAI0_RX` 路由到**同一个焊盘**：焊盘的输入缓冲读到的就是它自己被驱动的电平。示例就是这么
接的。

踩过的坑：

- 只把 RX 上拉、TX 悬空时，控制器看到的是浮空/带噪声的总线：`STATUS` 里 RS/TS 常亮、
  发送请求永远不完成、错误计数一直是 0。发不出去的后果是**卡住而不是报错**，很容易误判成
  「时钟没开」；
- 帧缓冲那段地址**读的是接收缓冲、写的是发送缓冲**，所以回读校验拿到的是上一次收到的帧，
  不是刚写进去的那一帧；
- 复位模式下同一段地址是 ACR/AMR（`data0`–`data7`），`data8`–`data12` 在复位模式里不存在，
  读回 0；
- 时钟：`soc_clk_ctrl2.reg_twaiN_apb_clk_en` + `peri_clk_ctrl115.reg_twaiN_clk_en`，源固定
  40 MHz 晶振（`clk_src_sel` 只有一位，0 = XTAL；RC_FAST 精度不够，不做），`clock_divider`
  只影响 CLKOUT、与位率无关。**复位位在时钟块里叫 `REG_RST_EN_CAN0/1/2`**（bit 26/27/28），
  PAC 里就是 `reg_rst_en_can0`——名字不同，位置和 IDF 的 `reg_rst_en_twai0` 一致；
- 中断使能寄存器的字段名带 `ext_` 前缀（`ext_receive_int_ena` 等），位置与中断寄存器相同。

**当前状态**（40 MHz 晶振，500 kbit/s，87.5 %，自测模式 + 同焊盘回环）：

| 检查 | 结果 |
|------|------|
| 标准帧往返 | ID `0x123`、3 字节载荷原样回来 |
| 扩展帧往返 | ID `0x1ABCDEF`、8 字节载荷原样回来 |
| 远程帧 | `remote` 置位、DLC 4、无载荷 |
| 过滤器 | `0x123` 放行、`0x124` 丢弃（`Filter::Standard { id: 0x123, mask: 0x7FF }`） |
| 中断 | 1 次发送中断 + 1 次接收中断（处理器把帧读走），事后无残留标志 |
| 位时序 | 125k/250k/500k/1M 精确命中，采样点 87.5/87.5/87.5/90 % |
| 非法输入 | 9 字节载荷、标准 ID `0x800`、扩展 ID `0x20000000`、1234567 bit/s 全部被拒 |

示例 [`twai`](../esp32p4-examples/src/twai.rs) 每秒重跑一遍这套检查，每项单独打印 `ok`/`FAIL`。

### 双节点与真总线

自测模式不需要应答，所以它证明不了 ACK 逻辑。真要验证得让另一颗控制器在总线上应答：
[`twai_bus`](../esp32p4-examples/src/twai_bus.rs) 用 `TWAI0` + `TWAI1`、`Mode::Normal`、500 kbit/s，
跳线 `GPIO16`–`GPIO20`、`GPIO17`–`GPIO21`。

**关键在于两根线必须各自是一根总线，而不是两个节点的点对点交叉线。** 一条 CAN 总线是所有
发送端的线与，任何发送者都要能听到自己发出的显性位；把 A 的 TX 只接到 B 的 RX，A 就永远听不到
自己，第一位的位监视立刻失败，TEC 涨到 128、直接 bus-off——现象很像「收不到应答」，实测时
`tec 128 / rec 0` 就是这个。没有收发器时的正确接法：

- 每个跳线对里塞进**两个**发送端：`TWAI0_TX` 同时路由到 `GPIO16` 与 `GPIO21`，`TWAI1_TX`
  同时路由到 `GPIO17` 与 `GPIO20`；两根线于是都携带两个节点；
- 每个控制器读**自己所在那根线**：`TWAI0_RX` 取 `GPIO16`（也就是它自己的输出焊盘，输入缓冲
  读回的就是线上的电平），`TWAI1_RX` 取 `GPIO17`；
- 四个焊盘都开**开漏 + 上拉**，这才等价于收发器给出的线与：显性靠拉低、隐性靠上拉，两个
  驱动器共享一根线不会对打。

结果（每轮重跑，测了多轮稳定）：

| 检查 | 结果 |
|------|------|
| 标准帧 A→B | 内容一致、发送完成、`tec 0` 且状态 Active（即对端应答了） |
| 扩展帧 B→A | 同上，反向 |
| 远程帧 A→B | ID/DLC 保留、无载荷，应答正常 |
| 过滤器 | 被拒的 ID 不进接收缓冲，但发送端仍然拿到应答（验收过滤在应答之后） |
| 空闲后 | 两个节点的 tec/rec 全为 0，状态都是 Active |

## I2S（音频）

[`i2s`](../esp32p4-hal/src/i2s.rs) 覆盖三个 I2S 控制器（`I2s0`/`I2s1`/`I2s2`）的**标准双槽模式**
（Philips 与 MSB 对齐）、主/从角色、8–32 bit 槽宽，数据通路全部走 GDMA-AHB。和 MCPWM 一样，
每个控制器的寄存器实现由宏展开一次，所以没有 trait、没有实例分派；差别只在于 I2S1/2 的时钟
分频字段散在不同的 `PERI_CLK_CTRL` 寄存器里，宏参数把寄存器名和字段名都带上。

```rust
let i2s = I2s0::init(dp.I2S0, &dp.HP_SYS_CLKRST, &dp.LP_AON_CLKRST);
let clock = i2s.tx_configure(&StandardConfig {
    sample_rate: 48_000,
    data_bits: 16,
    slot_bits: 16,
    slot: Slot::Both,
    standard: Standard::Philips,
    ..StandardConfig::default()
})?;                                  // 40 MHz / (3 + 131/512) = 12.288 MHz, BCK 1/8

let dma = AhbDma::init(dp.AHB_DMA, &dp.HP_SYS_CLKRST);
i2s.tx_write(&dma.tx_channel::<0>(), &samples, &descriptors)?;
```

- **时钟树不在外设里**：源选择、模块门控和分数分频器都在 `HP_SYS_CLKRST`
  （`f = f_src / (N + b/a)`，`2 ≤ N ≤ 256`，`a ≤ 512`），外设里的 `TX/RX_BCK_DIV_NUM` 再把
  它分到 BCK。`StandardConfig` 进，`Clock` 出：MCLK、BCK、分频比、以及实际能拿到的采样点都
  能打出来。分频只在能整除时才接受，40 MHz 晶振下 48 kHz × 256 得到 12.2855 MHz
  （误差 −0.02 %），BCK 1.536 MHz 精确。
- **标准模式就是双槽 TDM**：`TDM_EN` 必须置一、`PDM_EN` 必须清零，`MSB_SHIFT` 选 Philips
  （WS 比数据早一个 BCK）还是 MSB 对齐。`StandardConfig` 用 `Slot::{Both, Left, Right}` 决定哪
  一槽带数据；mono 只是少搬一半数据，帧宽（也就是 BCK）不变。`TdmConfig` 把它推广到最多 16
  槽：`channels` 是每帧槽数，`active` 是带数据的槽，没被选中的槽既不占 DMA 数据、也不改变帧宽
  （BCK 仍是 `采样率 × channels × slot_bits`）。
- **收发**：`tx_begin`/`tx_wait`（或合并的 `tx_write`）与 `rx_begin`/`rx_wait`（或
  `rx_read`）负责描述符链、cache 维护、`RX_EOF_NUM` 和起停顺序；`tx_stream_begin` /
  `rx_stream_begin` 把描述符挂成**环**，同一段缓冲反复播放（或反复覆盖），是连续播放/采集
  的形态，用 `tx_stream_stop` / `rx_stream_stop` 停下。`tx_bck_count()` 是硬件 BCK 计数器，
  用来量真实位时钟；`share_bck_ws(true)` 让同一控制器的两个半区共用 BCK/WS，全双工不需要把
  时钟引出芯片。
- **中断**：`Interrupts::{RX_DONE, TX_DONE, RX_HUNG, TX_HUNG}`，配
  `enable_interrupts` / `interrupts()` / `clear_interrupts()`，`I2s0::SOURCE` 给
  `interrupt::claim`。`set_hung_timeout` 调整从机等不到 BCK/WS 的判定时间。

### 音频 PLL

[`apll`](../esp32p4-hal/src/apll.rs) 是这套 HAL 里唯一一个**不在内存映射里**的外设：P4 的 APLL
参数挂在 regi2c 的模拟总线（block 0x6F、host 1）上，另外还需要 PMU 的 `IMM_HP_CK_POWER` 把
模拟部分上电、`LP_AON_CLKRST` 打开 `hp_audio_pll_clk_en` 的门控。三条都要做，缺一个的现象是
「寄存器写进去了，频率出不来」。

```rust
let mut apll = Apll::enable(24_576_000, &dp.LP_AON_CLKRST, &dp.PMU)?;
let real = apll.frequency_hz();          // 24575996，误差 0.16 ppm
i2s.set_clock_source(&dp.HP_SYS_CLKRST, ClockSource::Apll, real);
```

- `out = xtal × (4 + sdm2 + sdm1/256 + sdm0/65536) / ((o_div + 2) × 2)`：分子必须落在
  350–500 MHz，所以可用范围是 5.3–125 MHz；`enable` 在参数空间里搜最近的组合，`set_frequency`
  重写 SDM 并重跑标定，`frequency_hz` 用同一公式从寄存器反算——**报出来的就是实际值**，不是
  目标值。
- 标定序列是「写 `CAL` 为 0x0f、0x3f、0x1f，再轮询 `CAL_END`」，标定期间输出必须停。
- 上板验证：目标 24.576 MHz（48 kHz × 512，也就是 12.288 MHz MCLK 的两倍）→ 24575996 Hz。
  之后把它当作 I2S 时钟源，`mclk_divider` 用整数 2 + 0/512 得到 12.288 MHz MCLK，64 字节的
  传输正好数到 512 个 BCK（期望 512，容差 ±1）。

踩过的坑：

- **APLL 的低频端要求 MCLK 分频向上取整**：PLL 回读值常常比标称值低几个 ppm，`source / mclk`
  因此落到 1，而分频器的最小值是 2。现在只要源在 2 × MCLK 的 0.5% 以内就取 N = 2（误差是
  ppm 级），不再是 `RateUnsupported`。
- **没有 CPU 数据通路**：P4 的 I2S 没有 `TXFIFO`/`RXFIFO` 寄存器，FIFO 只由 GDMA 填/排，
  所以每个传输都必须先接上 DMA 通道（`Peripheral::I2s0..2`）；
- **起停顺序**：先复位半区与 FIFO，再启动 DMA，最后置 `TX_START`。反过来（先启动外设）会让
  发送半区在没有数据时饿死，`TX_HUNG` 锁存，之后 FIFO 只进不出——HAL 现在自己按正确顺序
  做这件事；
- **`TX/RX_UPDATE` 是自清位**，要把格式寄存器压进数据通路，写完要等它归零再 `START`；
- **从机的模块时钟**：从机靠自己的模块时钟采样，TRM 要求 `f(I2S_TX/RX_CLK) ≥ 8 × f(BCK)`。
  只把 BCK 分频寄存器留给主机、从机不写分频器时，它的模块时钟停在复位值（40 MHz/256 ≈
  156 kHz），现象是**收不到任何数据、也不报错**——这一条花了最多时间。现在从机也会写自己的
  分频器，`mclk_multiple` 不够 8 倍时直接返回 `Error::SlaveClockTooSlow`；
- **`RX_EOF_NUM` 必须等于描述符长度**，它是外设告诉 DMA「这一帧结束」的字节数，所以单次读
  不超过一个描述符（4095 字节）；
- `BCK_DIV_NUM` 不能为 1，也就是 BCK 分频至少 2；`mclk_multiple` 用 256 时 24 bit 槽要取 3
  的倍数（384）才能整除；
- **`TX_TDM_SKIP_MSK_EN` 会缩短帧**：置一之后硬件只发送被选中的槽，帧宽随之变小，而接收侧没有
  对应位——两端对 BCK 的理解就差一个槽数倍，现象是接收侧永远等不到一帧结束。这个驱动把这个位
  一直清零，槽的空隙靠「不占 DMA 数据」实现，帧宽保持不变。

### PDM 发送

`PdmTxConfig` 走 PCM2PDM，**只有 I2S0 有这个转换器**，所以 `tx_configure_pdm` 只挂在 `I2s0`
上——在 I2S1/2 上调用是编译错误，不是静默无效。PDM2PCM 接收端没有进来，原因见本节末尾。

- **位时钟是算出来的，不是配出来的**：转换器每个采样花 `64 × (fp / fs)` 个位时钟（默认 128），
  所以 `sample_rate` 一确定位时钟就定了，MCLK 只需能整出 ≥ 8 的 BCK 分频。16 kHz → BCK
  2.048 MHz，MCLK 16.384 MHz 正好能被 40 MHz 晶振分出来；48 kHz 要 49.152 MHz，必须换 APLL。
- **`TX_PDM_SIGMADELTA_IN_SHIFT` 必须是 `x2`（值 2），不是参考驱动里的 `x1`**：这一条是上板
  量出来的。`x1` 时 ±16384 的输入在数据线上只有 0.38–0.62 的密度（应该是 0.25–0.75），也就是
  整条链路的增益只有一半；改成 `x2` 后密度是 0.263–0.736，和理论值对齐。
- **PDM 主机只驱动数据线**：拿计数器量过，PDM 模式下 WS、BCK、MCLK 三个引脚都是 **0 Hz**，只有
  数据线在动。所以把自己的数据线接回本机接收半区时，接收半区只能当主机、自己产生位时钟；代价是
  两端异步，接收端要落到流里得费点功夫（下面说为什么没做）。
- **PDM 切换回标准模式要清两个位**：`PCM2PDM_CONV_EN` 和 `CHAN_MOD`。前者留着会让标准传输仍然
  按 128 位/采样搬运——1024 字节正好数到 65536 个 BCK，也就是 8 倍；后者留着会把两槽帧当成
  mono 的通道映射。这两个都是「只跑一次看不出来、跑第二轮才炸」的类型，现在 `tx_apply` 每次都写。

没有示波器时怎么验证：把数据线同时引出到 `GPIO16`，再用另一个控制器（`I2S1`）以 **8 bit 槽 ×
2 槽 = 每个 BCK 一个字节** 的方式从 `GPIO20`（跳线连回 `GPIO16`）采样，8 MHz 下 4 KiB 缓冲就是
4 ms 的完整波形。密度、游程、位周期都能直接数出来——这套 PDM 的结论就是这么得到的。WS 与 BCK
则经 `GPIO17`/`GPIO18` 接到 PCNT 上数边沿，那就是「0 Hz」这个结论的来源。

**PDM2PCM 接收端没有进来。** 按参考配置实现过，能解出正确波形：多轮实测相位吻合 87–95 %、
RMS 23800–24900（链路增益 1.4×），说明解码是对的。问题是它必须当主机、自己产生位时钟，于是要
接管 MCLK 分频器（每次使用前都得重新配置，否则前一次的标准配置会把所有权拿走）；即便如此，
大约每十轮仍有一轮会「只交付一帧 16 个采样就停住」，再加最多 8 次重试也救不回来。

推测（未验证）：这是**自发自收**特有的问题——发送端不提供时钟，两端异步，PDM2PCM 一旦在帧边界
上与数据错开就停在那里；真实的 PDM 麦克风反过来的，时钟由 ESP 提供、数据与时钟同步，不会出现
这种情况。所以它更可能缺的是「一份同步的输入」，而不是驱动本身写错了。要验证需要一支 PDM 麦克风
或能提供同步时钟的信号源。

**当前状态**（40 MHz 晶振，48 kHz、16 bit、Philips、256× MCLK，TX 主 / RX 从 + 内部
BCK/WS 共享，SD 单焊盘回环）：

| 检查 | 结果 |
|------|------|
| 时钟 | 40 MHz /(3 + 131/512) = 12.2855 MHz MCLK，/8 = 1.536 MHz BCK，误差 −0.02 % |
| 位时钟读数 | 1024 字节（立体声）= 8193 个 BCK（期望 8192），mono = 16385（期望 16384） |
| 立体声回环 | 1024 字节逐字节相同 |
| mono（仅左槽）回环 | 1024 字节逐字节相同，BCK 不变 |
| TDM 4 槽 | 4 × 8 bit，BCK 1.536 MHz，8193/8192 个 BCK，数据逐字节相同 |
| TDM 有空洞（`active = 0b1010`） | 每帧仍 4 槽（16393/16384 BCK），但 DMA 每帧只搬 2 字节 |
| 环形流 | TX 环（32 字节模式）与 RX 环（40 字节窗口）各跑 10 ms：15359/15360 个 BCK，窗口内容是该模式的某个相位，无中断残留 |
| 中断 | `TX_DONE` 触发、读取后清零 |
| PDM（仅发送） | 16 kHz（BCK 2.048 MHz），1 kHz 半幅方波：第二个控制器在数据引脚上量到密度 260–735 ‰（理论 250–750），WS/BCK 引脚都是 0 Hz；62.5 Hz 方波被 35.5 Hz 高通用掉约 3 dB |
| APLL | 目标 24.576 MHz → 24575996 Hz（0.16 ppm），重调 22.5792 MHz 后回到目标；作为 I2S 时钟源时 MCLK 分频为 2 + 0/512，64 字节传输数到 513/512 个 BCK |
| 非法配置 | 数据位宽 > 槽宽、0 bit、5 MHz、100 Hz、从机 128×、TDM 空掩码、奇数帧长全部被拒 |

示例 [`i2s`](../esp32p4-examples/src/i2s.rs) 每秒重跑一遍这套检查，每项单独打印 `ok`/`FAIL`。

## eFuse 与芯片版本

[`efuse`](../esp32p4-hal/src/efuse.rs) 只读 BLOCK0/1 的寄存器快照（bootloader 已在复位时加载）：

- `chip_version()`：主/次版本，`revision()` 采用 ESP-IDF 的 `major*100+minor`；
  `cpll_hz()` 在 v3.0 之前返回 360 MHz，v3.0 起返回 400 MHz。
- `mac()`：出厂 48 位 MAC。
- `flash_type()` / `flash_page_size_code()` / `flash_ecc_enabled()` /
  `flash_power_up_delay_ms()`。
- `psram_capacity_code()` / `psram_vendor()` / `package_version()` /
  `temperature_code()`。

需要版本相关默认值的模块现在直接吃这个句柄：

```rust
let efuse = Efuse::init(dp.EFUSE);
let clocks = ClockTree::init_from_efuse(dp.HP_SYS_CLKRST, dp.LP_AON_CLKRST, &efuse);
let psram = Psram::init(PsramConfig::from_efuse(&efuse))?;
```

## 外部内存 MMU 与 cache

[`mmu`](../esp32p4-hal/src/mmu.rs) 把 PSRAM 控制器的 1024 个 64 KB 表项做成带所有权的
`Region`：

```rust
let alias = Region::map(0, 512, 1).unwrap();   // 物理页 0 → 表项 512
let cached = alias.cached_ptr();               // 0x4A00_0000
let uncached = alias.uncached_ptr();           // 0x8A00_0000
alias.unmap();
```

映射表用一个全局位图记录占用，重叠映射返回 `Error::AlreadyMapped`；`map`/`unmap` 会自动
失效对应窗口的 cache 行。`Psram` 现在内部就持有这个 `Region`。

[`cache`](../esp32p4-hal/src/cache.rs) 补齐了 DMA 一致性和现场保护：

- `writeback`（只清脏位）、`invalidate`（丢弃副本）、`writeback_invalidate`（交给 DMA
  后还要读回）；
- `suspend()` / `resume()` 暂停 L1 I/D 与 L2，用于改 Flash/PSRAM 时序或重映射 MMU；
  这两个包装函数放在 `.ramfunc`，调用方的临界区也必须从 RAM 执行。

### PSRAM 上的 DMA 缓冲区

`0x4800_0000` 窗口是带 cache 的，`0x8800_0000` 是同一批物理页的非 cache 别名。给引擎用
的缓冲区要放在**带 cache 的窗口**里，然后按方向维护——两条规则和内部 SRAM 一样，但都是
上板才确认的：

- 引擎看不到还留在 core 里的脏行：写完 `src` 立刻交给 GDMA，引擎读到的是**上一次**的内容，
  必须 `writeback`（实测：写 `0xaa` 后不 writeback，引擎读到 `0xaa`；再写 `0x55` 不 writeback，
  引擎仍读到 `0xaa`）；
- 引擎写进 `dst` 的数据要 `invalidate` 之后 core 才读得到；
- **别用 `0x8800_0000` 别名给 DMA**：引擎不认这个别名（描述符挂上去通道永远不完成）。

示例 [`psram_dma`](../esp32p4-examples/src/psram_dma.rs) 把这些规则逐一验过，并在 40 轮
4080 字节上断言读写两个方向都 0 错。

### PSRAM 的时钟与读采样校准

PSRAM 驱动只支持 **v3.0 及以后**的芯片，总线固定 250 MHz（MPLL 500 MHz）。

[`Psram::init`](../esp32p4-hal/src/psram/mod.rs) 在 bring-up 里会扫读采样窗口：先扫 DQS
相位 4 档，再在选中的相位下扫 31 组「数据 delayline / DQS delayline」组合；每组要连续
100 次读回同一份 128 字节参考数据才算出窗口，最后把最宽窗口的中点写进 `IOMUX_MSPI_PIN`
（相位取窗口的第一点）。算法与 ESP-IDF 的 `mspi_timing_by_dqs.c` 一致，数据通过
`PSRAM_MSPI1` 的直连事务搬运，不依赖 MMU 映射，所以在 `map()` 之前就能跑。v3.0 专属的
rev3 workaround 只在 `revision == 300` 时启用。

校准结果打在 debug 日志里（`PSRAM: read window phase … data delay …`）。v3.2 板实测窗口是
phase 0、data delay 1 / dqs 0（18 组连续可用）。上板压力结果：200 轮 64 KB 读、200 轮
`64k + 2` 起点的 4080 字节读、50 轮 64 KB PSRAM→PSRAM 全部 0 错；`psram_dma` 的 40 轮
4080 字节读写也各 0 错。

两端都在 PSRAM 的 [`AxiDma::copy`](../esp32p4-hal/src/dma/axi.rs) 同样可用，上面那 50 轮
就是用这条路径跑的；一端在内部 RAM 的传输不受影响。

## 低功耗管理（PMU）

P4 的电源管理单元在 `HP_ACTIVE`、`HP_SLEEP`、`LP_SLEEP` 三个状态之间切换：软件先把每个
状态要做的事写好（哪些电源域断电、哪些时钟门控、调压器与模拟等待多长时间），再由状态
机自己完成切换和回来的过程。`esp32p4-hal` 的 [`pmu`](../esp32p4-hal/src/pmu.rs) 模块
把这块包了起来。

```rust
use esp32p4_hal::pmu::{LightSleep, Pmu, Wakeup};

let pmu = Pmu::init(dp.PMU, dp.LP_TIMER, &clocks);

pmu.wakeup_timer(1_000_000);                  // RTC 定时器 1 s 后比较器 0 命中
let cause = pmu.light_sleep(Wakeup::TIMER0, LightSleep::new());
assert!(cause.contains(Wakeup::TIMER0));
```

几个已经确认过的硬件事实：

- **`Pmu::init` 顺带写好 v3 的三处模拟缺省值**：内存宏的低功耗模式
  （`LP_SYS.HP/LP_MEM_AUX_CTRL` 的 `[2:0]` = `MEM_AUX_DEEPSLEEP`）、eFuse 修剪的
  1.1 V 偏置基准（`I2C_BIAS_DREG_1P1` / `..._PVT` = 12）和 MPLL 的 IR 校准电容
  （`I2C_MPLL_IR_CAL_EXT_CAP` = 3，在 `Psram::init` 启动 MPLL 时写入）。这些没有 API，
  但决定了睡眠与稳压器是否按这颗 die 的修剪值工作，所以睡眠相关的代码都要在
  `Pmu::init` 之后跑。
- **`LP_FAST_CLK` 默认来自 XTAL**（bootloader 的选择），`LP_SLOW_CLK` 默认是
  RC_SLOW（实测约 113.7 kHz）。RTC 定时器按 `LP_SLOW_CLK` 计数：100 ms 实测
  11370 个 tick，50 ms 的闹钟在 59.8 ms（轮询延迟内）命中。
- **RTC 定时器当唤醒源不需要开中断**：PMU 直接看比较器输出，`PMU_WAKEUP_ENA` 的
  bit13 对应 TAR0、bit18 对应 TAR1（`Wakeup::TIMER0` / `TIMER1`）。两个比较器都可以
  arm：`wakeup_timer()` / `wakeup_timer1()`，各自 `cancel_timer()` / `cancel_timer1()`；
  关域深睡的实测里 `Wakeup::TIMER1` 单独就能唤醒（`wake 0x40000`）。
- **LP 核可以被同一批唤醒源唤醒**：`Pmu::wakeup_lp_core(sources)` 把位图写进
  `LP_CPU_WAKEUP_EN`，LP 核就能在 HP 域断电期间继续跑（观察者/协处理）。
- **LP 核也能自己请求入睡**：`esp32p4_lp::lp::pmu::sleep_lp()` 写
  `PMU_LP_CPU_PWR1.SLEEP_REQ`，HP 侧用 `Pmu::trigger_lp_core()`
  （`PMU_HP_LP_CPU_COMM.HP_TRIGGER_LP`）把它叫回来。三个必须知道的语义：
  ①**唤醒是重启不是续跑**——LP 核从入口重新执行，中间状态留不住，要传值只能走 LP SRAM
  或共享内存；②入睡请求是**异步**的，写下去之后还会再跑几条指令，所以请求前要让状态写入
  落地、请求后不能再发布任何东西；③`LpCore::start()` 默认使能 HP 触发源，**不清掉
  （`wakeup_lp_core(Wakeup::empty())`）核会在请求入睡后立刻被唤醒**，看起来像「没睡成」。
- **反过来，LP 核叫醒 HP 是写 `PMU_HP_LP_CPU_COMM.LP_TRIGGER_HP`**（bit 30，写触发），
  对应 HP 侧 arm 的 `Wakeup::LP_CORE_WAKEUP`（`SLP_WAKEUP_CNTL2[1]`）；LP 侧封装在
  [`esp32p4_lp::lp::pmu::trigger_hp`](../esp32p4-lp/src/lp/pmu.rs)。`LP_CORE_EXCEPTION`
  是另一回事（LP 核自己出异常）。上板实测：HP 只 arm `0x2`、无定时器无引脚，500 ms 后
  被 LP 唤醒，`wake cause 0x2`。两个坑：①**请求会清唤醒状态**（`arm()` 清 `HP_INT_CLR`），
  早于请求的触发被丢弃，所以触发要等 HP 在入睡前放开一个握手字；②`LP_TIMER` 在常电域，
  睡眠中不保留 LP 外设域也照常计数。
- **`Wakeup::EXT_IO` 覆盖全部 16 个 LP 引脚（GPIO0–15）**，`EXT_WAKEUP_SEL`/`EXT_WAKEUP_LV`
  是引脚位图与电平位图，API 收 `u16`；焊盘本身要先配成 LP GPIO 输入（LP 侧用 `LpPin`，
  HP 侧直接写 `LP_IO_MUX` 的 `MUX_SEL`/`FUN_IE`）。
- **flash 的供电通道 VO1 由状态机管**：`HP_SLEEP`/`LP_SLEEP` 下要不要给 VO1 供电由
  `HP_SLEEP_HP_REGULATOR0` 的 `SLP_MEM_DBIAS[3]` 决定（VO2/3/4 只受软件控制）。这一位
  漏了会让 flash 在睡眠中断电，而唤醒后要执行的指令就在 flash 里。
- **拒绝睡眠**：`LightSleep::rejecting(Wakeup::...)` 允许某些源在“外设正忙”时拒绝请求，
  状态机会放弃切换、原地返回：`light_sleep` 返回空掩码，`reject_cause()` 指出是谁拒的。
  深睡没有这个能力——入口不返回，被拒会让核停在那里。**已上板验证**（`light_sleep_reject`）：
  `EXT_IO` 是电平比较器，把 LP pad 配成低电平输出、同时按低电平 arm，请求发出时该源已经
  成立——不加拒绝掩码时睡眠立刻结束并报 `EXT_IO`，加了之后 `reject_cause()` = `EXT_IO`、
  `light_sleep` 返回空掩码，pad 拉高后同一掩码不影响一次 100 ms 的定时睡眠。
  两个实现细节：①`SLP_WAKEUP_STATUS0` 是**锁存**的，被拒的请求根本没睡，里面留的还是上一轮
  的位，所以“是否被拒”要看结束等待的中断位（`Pmu::last_sleep_interrupt()`，bit30 = 拒绝、
  bit31 = 唤醒），命中拒绝时 `light_sleep` 返回空掩码；②**别用 `delay::micros()` 量睡眠**，
  它读 HP 机器定时器，睡眠期间不走（实测一次 100 ms 的睡眠只“量到”约 400 µs），
  要用 `Pmu::timer_ticks()`——LP 定时器在常电域，睡眠中照常计数。
- **看门狗可以用来兜底**：`LP_WDT` 在 LP 域里照常计数，配成 stage0 = 系统复位、并且
  不让 PMU 在睡眠中暂停它（`LightSleep::keep_watchdog_running`），一次叫不回来的睡眠
  就会以复位收场，而不是把芯片停在那里（复位原因
  `ResetReason::SysSuperWdg`）。注意它需要先脉冲 `RST_EN_LP_WDT` 释放复位，再把
  `0x50d8_3aa1` 写进 `WPROTECT`，否则配置被静默丢弃。
- **LP SRAM 是睡眠后的唯一通道**：USB Serial/JTAG 控制台在系统时钟停掉后不会自己回来，
  要看“上一轮跑到哪一步”只有两个办法：LP SRAM 里留标记（HP 直接读写，需先打开
  `CK_EN_LP_RAM` 并释放其复位），或者靠复位后重新打印。

### 上板结论

**浅睡已打通**（ESP32-P4 v3.2）：100 ms 定时唤醒稳定返回，唤醒原因是 `RTC_TIMER` 比较器 0；
XTAL/PLL 保持供电和全部断电两种配置都验证过（后者同时验证了唤醒后的时钟恢复）。

实测踩过的三个坑，每一个单独都足以让 CPU 停在睡眠里：

1. **`PMU_SLP_WAKEUP_CNTL1.SLP_REJECT_EN` 必须置 1**，即使没有任何源被允许拒绝睡眠。
   这一位为 0 时状态机照样进入 `HP_SLEEP`（CPU 停住、LP 域还活着、看门狗还能复位），
   但**唤醒源根本不被采样**——`PMU_INT_RAW` 的 wakeup 位永远不置。IDF 的
   `pmu_ll_hp_set_reject_enable()` 是无条件写 1 的。
2. **"返回态"必须配置**：`PMU_HP_ACTIVE` 复位值是 `ICG_SYS_CLOCK_EN=0`（关 `ROOT_CLK`）、
   `XPD_PLL=0`（PLL 断电）、`xpd_bias=0`、`dcm_mode=0`（DCDC 被切成 LDO 模式），
   bootloader 也没写过。唤醒时状态机重新应用这套配置，所以它必须描述"当前真正运行的
   状态"——`Pmu::init` 现在会写好。
3. **出入睡眠有顺序**：睡眠会断掉模拟总线主控（regi2c）和 PLL，而 PLL 分频寄存器在
   模拟总线上，所以唤醒后要**先恢复 regi2c，再重配并重新校准 SPLL/CPLL，最后才把
   `ROOT_CLK` 切回 CPLL**；入睡前则相反，先把 CPU 切到 XTAL。

不需要做的（都试过、结果一样）：保持 XTAL 供电、`LP_FAST_CLK` 切 RC_FAST、强制 LP 时钟
门控、打开 LP 中断矩阵时钟、睡眠期间保 PLL、管脚保持、CPU/功能时钟不门控、关最小睡眠
保护。

两个实用注意点：USB Serial/JTAG 控制台在睡眠后会重新枚举（主机要重新打开串口），
而且主机没打开时 `write` 会丢数据（所以复位后立刻打印的日志会丢，要先等一会儿）。

**深睡唤醒后控制台是能用的**，实测连跑 10 轮（每轮睡 3 s，醒来打 25 行）一行不少。
前提是驱动侧守两条规则，否则端口会"留着电但写不进去"，看起来像"睡醒后串口死了"：
`WR_DONE` 只在有排队字节、且这批字节还没交接时写一次；主机没取走的包不重复触发。
两条都写在 `usb_serial_jtag` 的模块文档里，是这块板子上踩出来的。

还有第三条，量待机电流时必须知道：**主机打开端口的动作本身会复位芯片**。挂着监视器测深睡时，
每一轮睡眠都会让串口断开、监视器重连、重连时以 `rst:0x17`（USB UART 复位）把芯片拉起来，
于是"睡 40 s"看起来只有 20 s —— 实测如此。所以电流测量要先把监视器关掉，让板子自己按
定时器睡下去。

**深睡已打通**（ESP32-P4 v3.2）：`Pmu::deep_sleep` 关掉 `PD_TOP`、`PD_CNNT`、`PD_HP_MEM`、
`PD_HP_CPU` 与 LP 外设域之后，RTC 定时器把芯片唤醒（`Wakeup::TIMER0`、复位原因
`ResetReason::CorePmuPowerDown`），ROM 重启后程序继续跑，`deep_sleep` 示例即是这条路径。

除上面浅睡的三条之外，深睡还要做到四件事，缺一件就停在切换态：

1. **启动时清掉所有 `PMU_POWER_PD_*_CNTL` 的 force 位**（复位值是 `0x1c`：强制上电、
   强制不复位、强制不隔离）。它们压过状态机，域永远下不了电。`Pmu::init` 会清。
2. **`LP_FAST_CLK` 先切到 RC_FAST**：深睡会给晶振掉电，而状态机、`LP_DYN_SLOW_CLK` 和
   RTC 看门狗都跑在 `LP_FAST_CLK` 上，留在 XTAL 就会让整个常电域失钟。
3. **从板上的 DC-DC 交接到片内 HP 稳压器**：DC-DC 靠芯片反馈环稳压，而深睡要关掉它正在
   稳的那个域。顺序照 IDF：`dbias` 提到 30 让稳压器接管 → DC-DC 目标电压降到 24 →
   等 185 µs → `PMU_DCM_CTRL.off_req|done_force` 关掉 DC-DC。另外**每次启动**还要做一遍
   IDF `rtc_clk_init` 的 "Switch to DCDC"（摘出反馈分压器 → `ON_REQ` 写触发 → 稳定 1 ms
   → `LP_FIB_SEL=0xEF` → 放回），`PMU_DCM_CTRL` 的 `ON_REQ` 是写触发、复位不置位。
4. **电源开关的等待值是"时间"而不是"周期数"**（这是关域必卡死的根因）：`POWER_WAIT_TIMER0/1`、
   `POWER_CK_WAIT_CNTL`、`SLP_WAKEUP_CNTL3/5/7` 里的计数器跑在 LP 快/慢时钟上，必须用
   **µs 常数 × 实际时钟频率**换算（IDF 的 `PMU_SLEEP_MC_DEFAULT` +
   `pmu_sleep_param_config_default`）。照 TRM 写死周期数会让上电等待只有 32 而正确值是
   437，状态机给域重新上电的时间不够，`HP_ACTIVE → HP_SLEEP` 就永远走不完——
   `PMU_MAIN_STATE.current_st` 停在 2、`ACTIVE_SWITCH_SLEEP_END` 永不置位，唤醒源只被
   记录不被处理。同一处缺陷也会让**浅睡关域**卡死。`Pmu` 现在按 `lp_slow_hz()`/
   `lp_fast_hz()` 换算：最小睡眠 450 µs、HP 模拟等待 260 µs、LP 模拟等待 154 µs、
   供电等待 2 µs、HP 上电等待 26 µs、晶振稳定 250 µs、PLL 稳定 50 µs。

深睡期间有三件事要记住：

- **兜底可以用 RTC 看门狗，但必须同时保住 LP 外设域。** RWDT 在 `PD_LP_PERI` 里，普通深睡
  会把这个域断掉，看门狗就一起停摆 —— 这是它以前"怎么都不触发"的真正原因。可用的组合是
  `DeepSleep::new().with_lp_peripherals().keep_watchdog_running()` 加上先 arm 好看门狗
  （stage0 = `RESET_SYSTEM`、hold 值 `>> (1 + EFUSE_WDT_DELAY_SEL)`），实测 1 s 后复位
  （`rst:0x9`、`ResetReason::CoreRwdg`）。更省事的做法是 arm 一个较长的 `Wakeup::TIMER0`：
  真正的唤醒源没来，定时器也会把芯片带回来，程序照样能打印"是谁没来"，而且不需要多供电一个域。
- **`keeping(Keep::…)` 里只有 `LP_PERIPHERALS` 真正改变了深睡**。深睡的目的状态是
  `LP_SLEEP`：`Keep::LP_PERIPHERALS` 写的是 `LP_SLEEP_LP_DIG_POWER`（落点状态），所以
  LP 外设域能整段保住（RTC 看门狗就在里面）；而 `PD_TOP`/`PD_CNNT`/`PD_HP_MEM`/`PD_HP_CPU`
  写的是 `HP_SLEEP_DIG_POWER` —— 那只是途中经过的 `HP_SLEEP` 状态，状态机进 `LP_SLEEP`
  时 HP 域照样断电。**实测（`keep_domains`，五种掩码）：RAM 里的标记和 `MCPWM0` 的寄存器
  全都没留住，`Keep::ALL` 也不例外**，所以别指望用 `Keep` 在深睡里保 HP 的内容 ——
  要保 HP 只能用浅睡。多保一个域的唯一代价是睡眠电流。
- **唤醒仍然是核复位**：`deep_sleep` 不返回到调用点，保域只是让内容留下来。

**引脚唤醒有两条路，别混用**（TRM 第 11 章「GPIO 唤醒」）：

| 唤醒源 | 寄存器 | 条件 | 能结束哪种睡眠 | 状态在哪 |
|--------|--------|------|----------------|----------|
| `Wakeup::EXT_IO` | `PMU_EXT_WAKEUP_SEL/LV/ST` | 电平，逐脚选高/低 | 深睡、浅睡 | `pins_woken()`（16 位） |
| `Wakeup::LP_GPIO` | `LP_GPIO_PINn.WAKEUP_ENABLE/INT_TYPE` | 边沿 + 电平 | 深睡 | `lp_gpio::wakeup_status()` |
| `Wakeup::HP_GPIO` | `GPIO_PINn.WAKEUP_ENABLE/INT_TYPE` | 只电平（4/5） | **只有浅睡** | `GPIO_STATUS`（`Pin::interrupt_status()`） |

- `Pmu::wakeup_pins(pins: u16, high: u16)` 是 `EXT_IO`：管脚 0–15、只能电平，
  `pins_woken()` 回读也升到 16 位（`pins 0x100` 就是 8 号脚）。
- `Pmu::wakeup_lp_gpio(pins: u16, trigger: InterruptType)` 是深睡里唯一支持**边沿**的
  pad 源。TRM 要求 LP 外设域不掉电，所以配 `DeepSleep::with_lp_peripherals()`
  （本板实测不带它也能唤醒，按文档写更稳）。**`INT_TYPE = 0` 等于没开检测器** ——
  先 `lp_gpio::arm_wakeup_output()` 再 arm `LP_GPIO` 是以前失败的原因。
- `Pmu::wakeup_gpio(pins: u64, high: u64)` 是 `HP_GPIO`：管脚 0–54、只能电平，只对浅睡
  有效（HP 掉电后没有东西拿来比较）。两条 pad 路都需要 LP IO 时钟，驱动会替你打开。

为待机电流做的三处取舍（都与 IDF 的深睡预设一致）：

- **`LP_SLEEP` 的振荡器全部关断**（`FOSC`/`XTAL32K`/`RC32K`/`LPPLL`）。这不会让常电域
  失钟：在 `LP_SLEEP` 状态下状态机的 `LP_DYN_FAST_CLK` 跟随 `LP_SLOW_CLK`，而 RTC 定时器
  与看门狗数的是同源的 `LP_DYN_SLOW_CLK`，两者都不经过这些门控。唯一例外是 `LP_SLOW_CLK`
  选了 `XTAL32K`——驱动会查时钟树，把 `XTAL32K` 那一档留着。
- **`HP_SLEEP` 只留 `FOSC` 与 `LPPLL`**：过渡阶段 `LP_DYN_FAST_CLK` 用 `LP_FAST_CLK`，
  而驱动把 `LP_FAST_CLK` 指向了 RC_FAST，所以 RC 振荡器必须在。
- **`SLP_MEM_DBIAS[3]`（flash 自己的 LDO 通道）在深睡中关掉**：flash 断电，ROM 在唤醒时
  重新给它上电；浅睡保留这一位，因为浅睡是原地返回、代码还在 flash 里。
- **封装内 PSRAM 的供电通道也关掉**（`PMU_EXT_LDO_P1_0P1A`，0x1d0，`xpd` = bit 8）。它属
  LDO 通道 2，同时也是 MPLL 的电源；睡眠里所有喂给它的负载都下电了，留着只是让 PSRAM
  白吃待机电流。**通道映射不是顺序的**：IDF `ldo_ll` 里 unit→寄存器是
  `index_array = {0,3,1,4}`，`LDO_ID2UNIT(2)` 是 unit 1，落在索引 3，也就是 `P1_0P1A`
  （我们 PAC 里 `ext_ldo_p10p1a`）。关掉只清 `xpd`，电压/owner/延时都在常电域里跟着睡过去，
  所以下次启动只要把 `xpd` 置回——`Pmu::deep_sleep` 在 `LP_STORE8[1]` 留标记，`Pmu::init`
  见到标记就恢复。上板实测：唤醒后 `xpd`=0，`init` 后置回，PSRAM 初始化 32 MiB、
  16 KiB 读回 0 错。

**LP 时钟要校准，否则"睡 2 秒"不是 2 秒**。`LP_SLOW_CLK` 的标称值只用来描述时钟树；RTC 定时器
实际数的速率要用 TIMG0 的 `RTC_CALI` 单元以主晶振为基准测（`ClockTree::calibrate_lp_slow`，
不需要 32 kHz 晶振）。本板实测 `RC_SLOW` = 113.7 kHz（标称 136 kHz，**-16 %**），未校准时
`wakeup_timer(2 s)` 实测睡 2.4–2.6 s，校准后 2.00–2.02 s。因此 `Pmu` 有两个频率：
`timer_hz()`（实测，`wakeup_timer*` 与看门狗超时用它）和 `slow_hz()`（标称，状态机等待用它）。
状态机等待故意保留标称值：那些等待是**最小时间要求**，`SLP_WAKEUP_CNTL3/5/7` 里按标称值
换算出来的周期数比"精确值"宽约 20 %，这点余量正好吸收 RC 振荡器的温度漂移；换成实测值
（bisect 做过，四组单变量、三组两两组合、三者同时，全部 5/5 返回）虽然也能跑，但把余量压到
几乎没有，换不来任何可测收益，所以和 IDF 一样用标称值。**别在运行期写
`HP_SLEEP_LP_CK_POWER` 这类状态预设寄存器**：状态机在入睡/唤醒时按它配置振荡器，改它等于
改预设；曾经为了测 RC_FAST 写过它的 `XPD_FOSC_CLK`，那之后浅睡就挂住（同一轮里的等待周期
已被 bisect 洗清），要碰这类寄存器得先读回原值、用完写回。

### 寄存器保留（PAU / REGDMA）

浅睡如果要把 `PD_TOP` 断电，域里的外设回来就是复位的，得有人先把寄存器搬出去再搬回来。
干这件事的是 PAU 里的寄存器 DMA：它走一条描述符链，CPU 停着也能跑。描述符用
[`pau::Retention`](../esp32p4-hal/src/pau.rs) 在一段调用方提供的 RAM 里搭出来：

```rust
static mut SCRATCH: [u32; 64] = [0; 64];

let scratch = unsafe { &mut *core::ptr::addr_of_mut!(SCRATCH) };
let mut retention = Retention::new(scratch);
retention.continuous(MCPWM0_BASE + 0x04, 2);   // 两个连续寄存器
// retention.addr_map(base, [0b11, 0, 0, 0], 2);  // 或按位图挑
// retention.write(reg, value, mask);            // 或恢复时写一个定值
// retention.wait(reg, value, mask);             // 或等某个位稳定

pmu.wakeup_timer(200_000);
let cause = pmu.light_sleep_retaining(Wakeup::TIMER0, LightSleep::new(), &mut retention);
```

交给 `light_sleep_retaining` 之后，备份和恢复都由状态机做（入睡时拷到内存、唤醒时拷回），
不需要软件触发。也可以自己驱动：`retention.backup()` / `retention.restore()` 走 entry 3
（vendor 代码留给软件测试的那一路）。

上板实测（`pau_backup`）与四个必须知道的点：

- 硬件拿到的指针是 **`head`** 字的地址，不是节点结构体首地址；`stat` 那个字在 `head`
  之前，只有软件用，本驱动不写它。
- 最后一节的 `eof`（bit31）必须置位，而且**先置位再 OR length/mode**：整字赋值会把它
  抹掉，结果是每个节点都被当成"后面还有"，传输以 `flow_err=5` 报错。
- `LP_SYS.BACKUP_DMA_CFG1.AON_BYPASS`=1 时，状态机只认常电域里存的那份 link 地址、
  完全不看 `PAU_REGDMA_LINK3_ADDR`；所以**软件触发必须临时清掉它**再恢复（IDF
  `sleep_retention_do_extra_retention` 同款）。
- 描述符与缓冲区要先 `cache::writeback`（DMA 看不见 L1 D-cache），触发完 `invalidate`；
  `Retention` 的 `backup()`/`restore()` 和睡眠路径都替你做。

清单本身还多一条：**`write` / `wait` 节点只做恢复方向**（`head.skip_b`，IDF 的宏末两个
参数就是 `(1, 0)`）。它们描述"恢复时把某个寄存器摆成什么样"，在备份方向跑一遍会把刚拷下来
的状态当场改掉。

**`PD_TOP` 断电还不行，而且不是清单的问题**（示例 `pd_top_sleep`，三组清单逐一实测）：
`pau::retain_system()` 的两半分开验证过——外设那半（中断矩阵、`HP_SYS`、pads、两个 flash
控制器）在不给域下电的浅睡里是纯拷贝、原样返回；cache 那半在不给域下电的浅睡里会把程序
打死（invalidate 丢掉了栈所在的 L1 脏行）。给了域下电之后，只 cache、只外设、全量三种组合
**都没回来**。rev3 上 IDF 的路子也不只是寄存器清单：那个选项会强制连带关 CPU，醒来先跑一段
留在 RTC 内存里的 MSPI 修补（dummy 读、补 MMU 表项、复位 MSPI AXI/APB）再跳回 HP ROM，
然后用软件 CPU 保留帧接回上下文；v3 + PSRAM 时 Kconfig 直接禁掉这个选项。细节见路线图 2.1
的 P2 项。**在把 CPU 保留搬过来之前，不要在应用里打开 `HP_SLEEP_PD_TOP_PD_EN`。**

试这条路时用得上现成的自救姿势（`pd_top_sleep` 就是这么写的）：`LightSleep::keep_watchdog_running()`
让 RTC 看门狗在睡眠里继续数，外加 LP SRAM（`0x5010_f800`，magic + 轮次 + 结果位图）记一份
"这一轮正在跑"——睡死之后 3 s 自己复位，下一次启动认出是哪一轮、记下来、跳过，全程不用
按 BOOT+RST。注意**看门狗要在醒来后的活儿干完之后才 disarm**：恢复把栈搞坏时，程序是在
「函数返回之后」才死的，提前 disarm 就没人救了。

### PVT 自动偏置（DBIAS）

`Pvt::enable_auto_dbias` 把核心偏置（`DBIAS`）交给 PVT 环路，让它随工艺角与温度自己调
——就是 IDF 的 `ESP_ENABLE_PVT`。环路调的是**片内 HP 稳压器的偏置**，本板启动时已切到
外部 DC-DC（`XPD=0`），所以要先把域交回去：

```rust
use esp32p4_hal::clock::RootSource;

// 片内稳压器是上电/睡眠用的，不保证全速：先把 CPU 降到晶振
unsafe { clocks.set_root_source(RootSource::Xtal) };
pmu.run_from_internal_regulator();            // XPD 置位 + DC-DC 关掉，偏置落回 24
pvt.enable_auto_dbias(&pmu, &efuse)?;         // 这时的 XPD 检查才通过
// ……
pvt.disable_auto_dbias(&pmu);                 // 交回软件控制
pmu.switch_to_dcdc();                         // 域还给外部 DC-DC
unsafe { clocks.set_cpu_frequency(360) };     // 时钟恢复
```

实测（`pvt_dbias` 示例）：接管后 `HP_DBIAS_VOL` 稳定在 24、环路定时器在跑、整数闭式校验与
16 KB 内存比对都通过；DC-DC 供电时带检查的入口按设计返回 `InternalRegulatorOff`。

三个要知道的点：

- **`HP_DBIAS_VOL` 是"当前实际在用的偏置"**，谁供电就反映谁的设定：外部 DC-DC 时是
  `DCDC_ACTIVE_VSET`（27），片内稳压器时是 `DBIAS`（24）。它不是"稳压器输出"的锁存值。
- **延时链计的是 PVT clock 的周期数**，两个分频字段（`PERI_CLK_CTRL24.PVT_CLK_DIV_NUM`、
  `PERI_CLK_CTRL25.PVT_PERI_GROUP_CLK_DIV_NUM`）要写 `PVT_CLK_DIV` 本身（= 1，IDF 的值），
  **不是"分频值 − 1"**。写成 0 时计数只有一半，环路永远判"电压偏低"，把偏置一路推到 31
  停在那儿 —— 这是驱动里修掉的一个真 bug（旧版本跑 `pvt_dbias` 就是这个现象）。
- **别从"人为写歪的偏置"起步**：把 `DBIAS` 强写成 31 再 engage，实测芯片会失联（控制台没
  输出、`probe-rs` 报 `Timeout during DMI access`），只能"按住 BOOT 再 RST"进下载模式重烧
  才恢复。交接完偏置自然是修剪值 24，直接 engage 就行。

`Pmu::deep_sleep` 的唤醒是复位芯片而不是原地恢复，那部分要等 PAU。功耗侧还没做的
（深睡按域选择、等待周期的 RC 校准值）见路线图 2.1 的 `pmu` 待办。

## 随机数（TRNG）

[`rng::Rng`](../esp32p4-hal/src/rng.rs) 是 rev3 上那个独立的 `LP_TRNG` 块
（`0x5012_6000`），不是手册旧版写的 `LP_SYS.RNG_DATA`（那是 rev<3 的通路，IDF 的
`rng_ll.h` 也按芯片版本分叉）：

```rust
let mut rng = Rng::init(dp.LP_TRNG);      // 开时钟、解复位、起环形振荡器
let seed = rng.next_u32();                // 每个数之间隔 1 µs
let mut bytes = [0u8; 16];
rng.fill(&mut bytes);                     // 长度不必是 4 的倍数
```

- **读得比 1 MHz 快没有意义**：手册说每个 `RC_FAST_CLK` 周期才进 1 bit 熵，所以
  `next_u32()` 自带 1 µs 间隔；要自己控制节奏就用 `data()`（不节流）。
- **熵源**：环形振荡器（`RNG_SAMPLE_ENABLE`）+ 内部定时器（`RNG_TIMER_EN`，
  分频 255）。手册推荐再让 SAR ADC 工作以提高熵，本驱动不依赖它。
- **`sample_count()` 是"它到底在不在跑"的判据**：振荡器停了寄存器照样返回数字，
  单看平衡性要很多字才看得出来。
- 块在 `PD_LP_PERI` 里：浅睡不掉配置，切了 LP 外设域的深睡回来后要重新 `init`。

实测（`rng` 示例，4096 字 @1 MHz）：`LP_TRNG version 0x250103`、采样计数在涨、
每 bit 的 1 个数 1969–2075（期望 2048 ± 192）、每半字节 239–284（期望 256 ± 93）、
相邻重复 0，两次运行都是这个量级。

## AES 加密加速器

[`aes::Aes`](../esp32p4-hal/src/aes.rs) 用 `AES` 块的 **Typical AES 模式**（CPU 逐块喂
`TEXT_IN`、读 `TEXT_OUT`），块模式在驱动里拼：

```rust
let aes = Aes::init(dp.AES, &dp.HP_SYS_CLKRST);
aes.set_key(&KEY_128, Direction::Encrypt);   // 16 或 32 字节，同时选定方向
let mut block = *b"sixteen bytes ok";
aes.encrypt_block(&mut block);               // 单块；key 留在寄存器里
aes.ecb_encrypt(&mut buffer);                // 整片，16 字节对齐
aes.cbc_encrypt(&mut iv, &mut buffer);       // iv 会被推进到最后一组之后
aes.ctr_apply(&mut counter, &mut buffer);    // 加解密同一个调用
aes.ofb_apply(&mut iv, &mut buffer);
aes.cfb128_encrypt(&mut iv, &mut buffer);
```

- **只有 128 和 256 位密钥**：`MODE_REG[1:0]` 的 192 位编码在这个块里是保留值。
  `set_key` 按长度选，其它长度直接 panic。
- **字节序是最容易错的一处**：寄存器按小端装字节串，`TEXT_IN0` 就是块的第 0–3 字节，
  `KEY0` 是密钥前 4 字节。IDF 的 `aes_ll.h` 也是 `memcpy`，没有做字节交换。
- **`STATE` 只看 0/1**：典型模式下写完 `TRIGGER` 后轮询 `STATE` 回到 0 再读结果
  （DMA 模式的 `DONE` = 2 不会出现）。协议与 IDF 的 `aes_hal_transform_block` 一致：
  写块 → 触发 → 等 idle → 读块。
- **`init` 顺带解了 DS 与 KM 的复位**：手册要求这几个块共享资源时一起解，留在这里免得
  以后写 DS/key manager 时要绕着走。
- **没做**：多块一次搬完的 DMA 链式模式，以及它才能给的 GCM、CFB8、XTS_AES。代价是每块
  一次触发一次轮询。需要 GCM 的话下一步是把 DMA 模式补上。

实测（`aes` 示例）：FIPS-197 单块（128/256 位密钥）、SP 800-38A 四块向量的
ECB/CBC/CFB128/OFB/CTR（128 位密钥）与 ECB/CBC/CTR（256 位密钥）、以及 CBC/CFB128 的
解密回原文，**14 项全过**（期望值由主机上的 `openssl enc` 生成，不是本实现的输出）。
1000 块（16 KB）ECB 3654 µs、CTR 3675 µs，合 **4.4 MB/s**：每块的固定成本是两组
`TEXT_IN/TEXT_OUT` 寄存器搬运加一次触发与轮询，块模式本身几乎不占时间（ECB 与 CTR 相差
不到 1%）。

## SHA 哈希加速器

[`sha::Sha`](../esp32p4-hal/src/sha.rs) 用 SHA 块的 **Typical SHA 模式**：每写满一个
512/1024 位的信息块就触发一次，链值留在 `H_MEM` 里给下一块用。

```rust
let sha = Sha::init(dp.SHA, &dp.HP_SYS_CLKRST);
let mut digest = [0u8; MAX_DIGEST_BYTES];
// 一次算完：自动做 FIPS 180-4 填充，返回 digest_bytes() 长的那一段
let d = sha.digest(Hash::Sha256, b"abc", &mut digest);

// 增量：尾部缓冲由驱动管，调用者看不到填充
let mut hasher = sha.hasher(Hash::Sha512);
hasher.update(b"first half");
hasher.update(b"second half");
let d = hasher.finish(&mut digest);

// 原始步骤：自己填充的调用者（HMAC 之类）用这两个
sha.block(Hash::Sha256, &padded_block, /* first = */ true);
sha.finish(Hash::Sha256, &mut digest);
```

- **七种模式**：SHA-1、SHA-224、SHA-256、SHA-384、SHA-512、SHA-512/224、SHA-512/256。
  SHA-512/*t* 没做：它要先用 mode 7 现算初始哈希，眼下没有用例。
- **字节序是唯一容易错的地方**：`M_MEM` 与 `H_MEM` 都是按字节排的，读回来的状态字
  与 FIPS 180-4 印的数字正好字节倒序（实测 `"abc"` 的 SHA-256 在 `H_MEM0` 里是
  `bf1678ba`，即 `ba7816bf` 反转）。所以驱动两端都用 `from_le_bytes`/`to_le_bytes`。
  IDF 在本芯片上也是这么做的——`HAL_SWAP32` 只存在于 ESP32 那一份 `sha_ll.h`。
- **SHA-512 的 64 位字由硬件拆半**：高 32 位进偶数号 `M_MEM`，低 32 位进奇数号，所以
  128 字节整块拷贝进去、64 字节整块读出来对七种模式都成立。
- **`init` 的复位序列有讲究**：先把 `RST_EN_SHA` 置 1 再清 0，然后还要清 `CRYPTO`、
  `DS`、`HMAC`、`ECDSA` 的复位——手册明说这几位置 1 会把 SHA 一起按住。
- **一次只能算一条消息**：链值在 `H_MEM` 里，第二个 `Hasher`（或中途调 `digest`）会
  把它冲掉。硬件支持存/取 `H_MEM` 做 interleave，本驱动不暴露。
- **等完成就是轮询 `BUSY` 回 0**，与 IDF 的 `sha_hal_hash_block` 一样（写完块 → 触发 →
  等 idle）；没有额外握手。

实测（`sha` 示例，31 项全过，期望值由主机 `hashlib`/OpenSSL 生成）：`"abc"` 与空串七种
模式全对；1000 字节消息七种全对；64 字节块与 128 字节块两侧的填充边界
（55/56/63/64/65、111/112/127/128/129）全对；同一条 1000 字节消息按 1/3/7/64/129 字节
切片喂 `Hasher`，结果与一次算完全一致。块版本 `0x20240823`。

吞吐（16 KB，`SYSTIMER` 计时）：启动时钟 100 MHz 下 SHA-256 2411 µs、SHA-512 2116 µs
（6.7 / 7.7 MB/s）；把 CPU 提到 400 MHz 后 1421 / 1224 µs（11.5 / 13.3 MB/s）。块的时钟
跟着 CPU 走，但每块的固定开销（16/32 次寄存器写 + 轮询）占比很大，所以只快了 1.7 倍而
不是 4 倍。

## RSA 加速器

[`rsa::Rsa`](../esp32p4-hal/src/rsa.rs) 提供 RSA 块的三个操作。操作数都是 32 位小端字
（字 0 是最低位），一次运算里所有操作数等长：

```rust
let rsa = Rsa::init(dp.RSA, &dp.HP_SYS_CLKRST);
let mut out = [0u32; 64];
rsa.exp_mod(&base, &exponent, &modulus, &mut out);   // Z = X^Y mod M
rsa.mod_multiply(&x, &y, &modulus, &mut out);        // Z = X*Y mod M
rsa.multiply(&x, &y, &mut wider);                    // Z = X*Y，结果两倍长
```

- **模运算要两个软件算出来的参数**：`r = R² mod M`（`R = 2^(32n)`）与
  `M' = -M⁻¹ mod 2^32`。驱动里的 `montgomery()` 用 `64n` 次模加倍现算 `r`、五步牛顿迭代
  算 `M'`；结果读回来就是 `X^Y mod M`，不用再做蒙哥马利进出转换。
- **长度限制**：模幂与模乘 1..=128 字（4096 位），普通乘法 1..=64 字（结果两倍长）。
  `MODE` 写 `n-1`，普通乘法写 `2n-1`。
- **底数必须先小于模数**：块不做约简（IDF 是用 mbedtls 先约简的），本驱动没有除法，直接
  返回 `false`；模数要求是奇数，这是蒙哥马利的前提。
- **`QUERY_IDLE` 才是完成判据**（0 忙、1 空闲）：写完启动位要先让硬件几个周期把忙标志立
  起来再轮询，否则会立刻读到空闲、拿到半写好的结果。
- **`SEARCH` 只对指数有意义**：模幂时把 `SEARCH_POS` 设成指数最高 1 位的下标并打开它，
  17 位的公钥指数就不必按 32 个字走——实测 1024 位模幂从 178 ms 降到 10 ms。
- **`CONSTANT_TIME` 是安全/速度的开关**：复位值 1 表示时间与指数无关（慢）；写 0 打开手册
  的加速选项（2048 位随机指数 1.34 s → 1.01 s），代价是耗时跟着指数走，可被侧信道利用。
  IDF 走的是快的那条。

实测（`rsa` 示例，5 项全过，期望值由主机 `pow()`/整数运算生成）：1024 位指数 65537、
2048 位满长指数、4096 位（128 字，块的上限）模幂，2048 位模乘，1024×1024 乘法。启动时钟
100 MHz 下分别是 10.3 ms、1.34 s、10.4 s、28 ms、0.21 ms；把 CPU 提到 400 MHz 后 2048 位
模幂仍是 1.32 s——**RSA 块的时钟不跟 CPU 走**，那 1.3 s 是块本身的吞吐。

余下没做：DS（数字签名）与 HMAC 外设的密钥都只能来自 eFuse 或 key manager
（`SET_PARA_KEY` 只收 eFuse 块号，块内没有写密钥的寄存器），本板 eFuse 未烧，这两个要等
密钥烧写那条链路。ECDSA 是例外——本芯片那块只做验签，公钥由软件给、私钥用不到，见下一节。

## ECC 加速器

[`ecc::Ecc`](../esp32p4-hal/src/ecc.rs) 用 ECC 块算 P-192/P-256/P-384 三条 NIST 曲线上的
点乘、点加、点验证和四个模运算。操作数是 32 位小端字，长度按曲线取 6/8/12 个字：

```rust
let ecc = Ecc::init(dp.ECC, &dp.HP_SYS_CLKRST, &dp.HP_SYS);
let mut qx = [0u32; 8];
let mut qy = [0u32; 8];
ecc.point_mul(Curve::P256, &k, &gx, &gy, &mut qx, &mut qy);        // Q = k*P（仿射）
ecc.point_mul_jacobian(Curve::P256, &k, &gx, &gy, &mut qx, &mut qy, &mut qz);
ecc.point_add(Curve::P256, &px, &py, &qx, &qy, &qz, &mut rx, &mut ry);
ecc.verify(Curve::P256, &x, &y);                                   // Option<bool>
ecc.mod_mul(Curve::P256, ModBase::N, &a, &b, &mut out);
```

- **寄存器映射按 rev3.0 起的布局**：`k`/`PX`/`PY`/`QX`/`QY`/`QZ` 六块各 48 字节，从
  `0x100` 起每 `0x30` 一块。手册与 PAC 里的 `0x100/0x120/0x140…`、32 字节一块是 rev3.0
  **之前**的映射，所以驱动按偏移直接读写存储器，不走 PAC 的 `px_mem0…7`。
- **`CONF` 也自己拼**：`START` 在 bit0、`KEY_LENGTH` 在 `[3:2]`、`MOD_BASE` 在 bit4、
  `WORK_MODE` 在 `[8:5]`、`SECURITY_MODE` 在 bit9、`VERIFICATION_RESULT` 在 bit29；PAC 那个
  只有一位的 `key_length` 同样是旧映射。
- **模运算的结果不在同一个地方**：模加/模减的结果在 `PX`，模乘/模除的在 `PY`（IDF 的
  `ecc_hal_read_mod_op_result` 也是这么读的）。
- **标量长度要正好等于曲线的字数**：多传会直接被驱动拒绝，少传则按无符号整数补齐。
- **`SECURITY_MODE` 默认开**：点乘时间与标量无关（抗侧信道），代价是慢一点；
  `set_constant_time(false)` 关掉。
- **`init` 还要给存储器上电**：rev3.0 起 `HP_SYS.ECC_PD_CTRL` 有独立电源开关，IDF 的
  `ecc_ll_power_up` 会清 `ECC_MEM_PD`/`FORCE_PD`，这里照做。

实测（`ecc` 示例，三条曲线各 8 项、共 24 项全过，期望值由主机上的曲线实现生成）：一次
`k*G`（常数时间开）在 100 MHz 下 P-192 13.5 ms、P-256 28.3 ms、P-384 90.5 ms。

## ECDSA 验签

[`ecdsa::Ecdsa`](../esp32p4-hal/src/ecdsa.rs) 是安全这一块里**唯一不需要烧熔丝就能上板
验证的**：手册给这个模块只列了一个工作模式 `Signature Verify`（`WORK_MODE = 0`），私钥
根本不参与，`z`、`(r, s)`、公钥 `(Qx, Qy)` 五个输入全部由软件写入：

```rust
let ecdsa = Ecdsa::init(dp.ECDSA, &dp.HP_SYS_CLKRST);
// z 是哈希按曲线位数左截断后的值，小端字
ecdsa.verify(Curve::P256, &z, &r, &s, &qx, &qy);   // Option<bool>
```

- **流程照手册的五个阶段走**：写 `CONF`（曲线 + `SOFTWARE_SET_Z`）→ `START` → 轮询
  `STATE` 到 LOAD → 写 `Z`/`R`/`S`/`Qx`/`Qy` → `LOAD_DONE` → 轮询回 IDLE → 读
  `RESULT.OPERATION_RESULT`。
- **`r`/`s` 不用自己范围检查**：0 和 ≥ 曲线的阶 `n` 都被硬件判为无效，直接返回 `false`。
- **又是 rev3 的寄存器图**：五块操作数存储器在 `0x3e0/0x410/0x440/0x470/0x4a0`，各 48
  字节（`32-ECDSA-latest` 手册与 IDF 的 `register/hw_ver3` 一致）；PAC 是旧图（`r_mem`
  在 `0xa00`、只有 8 个字）。`CONF` 也不能走 PAC：rev3 在 bit4 插了 `SOFTWARE_SET_K`，
  `SOFTWARE_SET_Z` 因此挪到了 bit5。
- **它会占用 ECC 与 MPI，并在结束时把它们复位**：所以 `init` 要把 ECDSA、ECC、RSA 三个
  时钟都打开、三个复位都放出来。实测把 `Ecc::set_constant_time(false)` 之后再跑一次验签，
  `SECURITY_MODE` 从 `false` 回到了复位默认的 `true`（示例最后打印的那行）——ECC/MPI 的
  寄存器状态不会跨过验签留着。本驱动每次调用都重写 `CONF`，所以现有 API 不受影响，但自己
  保存这两个块寄存器状态的代码要当心。
- **P-384 需要 rev ≥ 3.0 的 die**，和 ECC 块的条件一样。

实测（`ecdsa` 示例，三条曲线各 9 项、共 27 项全过；期望值由主机上的一份 Python 曲线实现
生成，签名在拷进来之前先在那里自验过）：一份好签名，加上 `z`/`r`/`s` 各翻一位、公钥换成
`2G`、`r=0`、`s=0`、`r=n`、`s=n` 八份坏签名。100 MHz 下一次验签 P-192 29.2 ms、
P-256 60.4 ms、P-384 193.2 ms。跑完 `espflash board-info` 仍是 `Flags: 0x00000000`、
`Key Purposes: [0, 0, 0, 0, 0, 0, 19]`——**熔丝一个位都没动**。

## HMAC

HMAC 外设用不了：它没有写密钥的寄存器，`SET_PARA_KEY` 只接受 eFuse 块号。所以
[`hmac::Hmac`](../esp32p4-hal/src/hmac.rs) 是在 SHA 加速器上做那两遍哈希
（`H((K ^ opad) || H((K ^ ipad) || message))`）——既是应用现在就能用的 HMAC，也是将来烧了
密钥之后校验 HMAC 外设的对照基准。

```rust
let sha = Sha::init(dp.SHA, &dp.HP_SYS_CLKRST);
let mut hmac = Hmac::new(&sha, Hash::Sha256, b"key");
hmac.update(b"message");
let mut digest = [0u8; MAX_DIGEST_BYTES];
hmac.finish(&mut digest);
```

- **长密钥先哈希、短密钥补零到块的 64 / 128 字节**（SHA-1/224/256 一块 64 字节，
  SHA-384/512 一块 128 字节），这是 RFC 2104 的规矩，补到摘要长度是常见错误。
- **一次只能有一条消息**：它借的是 SHA 块的 `H_MEM`，所以同一个 `Sha` 上不能并发开
  两个 `Hmac`（和 `Hasher` 的限制一样）。

实测（`hmac` 示例）：RFC 4231 的七个用例 × 五种哈希（SHA-1/224/256/384/512）共 35 个已知
答案全过，其中用例 6、7 的密钥比块长、必须先哈希；再把用例 2 按 1、3、7 字节分片喂进去，
与一次性算出的结果一致——**38/38**。

## eFuse

[`efuse::Efuse`](../esp32p4-hal/src/efuse.rs) 只读打开控制器就能拿到全部 11 个块：芯片版本、
MAC、Flash/PSRAM 参数，以及安全相关的熔丝。

```rust
let mut efuse = Efuse::init(dp.EFUSE);
efuse.chip_version();                 // v3.2 / rev 302 / CPLL 400 MHz
efuse.block(5);                       // BLOCK5（KEY1）的八个字
efuse.key_purpose(1);                 // 这块密钥是给谁用的
efuse.secure_boot_enabled();          // 以及 flash 加密、RD_DIS/WR_DIS、JTAG 开关……
efuse.block_readable(5);              // 读保护的块读回来是全 0，和"没烧过"一样，要问这个
```

**读保护的坑**：`RD_DIS` 覆盖的块（BLOCK4–BLOCK10）读回来是全零，与"空块"无法区分，所以
`block_readable()` 才是判据。

### 烧写路径：两道开关，默认一道都不开

eFuse 只能 0→1，烧错不可逆。所以写路径被两道独立的开关挡着：

1. **编译期**：`esp32p4-hal` 的 `efuse-burn` feature。不开时，镜像、烧写序列、RS 校验和、
   `burn()` 全都不存在（`efuse_burn` 示例也声明了 `required-features`）。
2. **运行期**：`Efuse::arm_hardware_burn(&mut self)`，每次复位都回到 `false`。不调用它，
   `burn()` 只把数据写进 `PGM_DATA`、算 RS 校验和、更新 RAM 镜像，**永不写 `PGM_CMD`** ——
   与 IDF 的 `CONFIG_EFUSE_VIRTUAL` 同一个形状。

```rust
// feature 打开、但没有 arm：模拟
let mut efuse = Efuse::init(dp.EFUSE);
efuse.burn_key_purpose(1, KeyPurpose::HmacUp)?;   // Ok(Burn::Simulated)
efuse.burn(5, key_bytes)?;                        // 只动镜像
efuse.block_hardware(5) == before;                // 硬件读寄存器一个字节没变

// 真的烧（本仓库至今没有在真片上执行过）：
efuse.arm_hardware_burn();
efuse.burn(5, key_bytes)?;                        // Ok(Burn::Hardware)，并读回校验
```

读一律走镜像（feature 打开时），所以"烧完再读"看到的是模拟值；`refill_from_hardware()`
把镜像丢回硬件值，`block_hardware()` 永远绕过镜像。

序列本身与 IDF 的 `efuse_hal_program` 一致：`CONF.OP_CODE = 0x5a5a` → `CMD = (块号 << 2)
| PGM_CMD` → 轮询 `PGM_CMD` 归零 → 清 `PGM_DATA`/`PGM_CHECK_VALUE` → 重新 `READ_CMD` 两次
（手册提到的硬件勘误）。BLOCK1–BLOCK10 的 12 字节 Reed-Solomon 校验和由 ROM 的
`ets_efuse_rs_calculate` 现算（IDF 也是这么做的），BLOCK0 没有编码。

`burn()` 还会拦两类错误：数据把已有的 1 写回 0（`BurnError::NotOnlyZeros`），以及密钥块的
用途字段已被 `WR_DIS` 锁死（`BurnError::Protected`）。

实测（`efuse_burn` 示例，`--features efuse-burn`，**未 arm**）：用途改成 `HmacUp`、BLOCK5
写入 0xA5 图案，镜像都能读回；清位请求被 `NotOnlyZeros` 拒；11 个块的硬件读寄存器逐字比对
**完全未变**，`refill_from_hardware()` 之后又回到 `User`/空块；`espflash board-info` 同时
确认 `Flags 0x00000000`、六块 purpose 全 0、安全启动/Flash 加密仍关闭。

## 模拟电压比较器（ANACOM）

[`comparator::Comparator0`](../esp32p4-hal/src/comparator.rs) / `Comparator1` 管
`LP_SYS.PAD_COMP0/1`：两路比较器各看一对固定焊盘（0 = GPIO51/52，1 = GPIO53/54），
主电压高于参考时 `COMP_OUT` 为高。两个实例是两个类型（宏按实例生成，字段与锁存
都按名字写死），构造时要借 `&Pins` —— 边沿锁存在 `GPIO` 块里，借它同时就把"GPIO
时钟必须开着"变成了编译期前提。

```rust
let comparator = Comparator0::new(&pins);
comparator.set_internal_reference(5);   // 0.5 × VDD_IO（8 级，0.1 × VDD_IO 一档）
comparator.enable();
let edges = comparator.edges();         // 上一次 clear 之后有没有升/降
comparator.clear();
```

要点：

- 比较结果**不在寄存器里**，能读的是**边沿锁存**：`GPIO.INT_RAW` 的
  `COMPn_POS/NEG/ALL`。方向不重要时读 `changed()`（`ALL`），它可以同时作为
  `GPIO_PAD_COMP_INT` 的中断源（`set_interrupt_enabled(true)`）。
- 用内部参考时参考焊盘可以不管；用**外部参考**时参考焊盘必须交给模拟通路
  （`Pin::init_pad()` 清 IE/OE/上下拉），手册要求模拟焊盘浮空。
- **实测到的限制**：本板 GPIO51–54 四根全接在以太网 PHY 上（51 是 PHY 复位，其余是
  PHY 数据线），唯一能造的激励是用 GPIO 输出驱动焊盘，而这既不是手册要的浮空，也会
  和 PHY 打架。这样试出来的"边沿"时有时无、每次运行还不一样。所以**配置已回读验证**
  （`PAD_COMP0` 每个字段、8 级阶梯 0→7 全部写读一致，见 `comparator` 示例），
  **比较本身还没有可信的验证**；要验就在 GPIO51 上分压或外接一个电压，参考取中间档，
  然后看示例结尾那行实时打印。

## 定时器

按用途分成三层：

| 模块 | 硬件 | 计数单位 | 用途 |
|------|------|----------|------|
| [`time`](../esp32p4-hal/src/time.rs) | `SYSTIMER` unit 0 | 16 MHz tick（62.5 ns） | 单调时钟：`Instant` / `Duration`；52 位，约 8.9 年回绕 |
| [`systimer`](../esp32p4-hal/src/systimer.rs) | `SYSTIMER` COMP0 / COMP1 / COMP2 | 同上 | 绝对 deadline（一次性）与固定周期闹钟，带中断 |
| [`machine_timer`](../esp32p4-hal/src/machine_timer.rs) | CLINT `mtime` / `mtimecmp`（每核一个） | 一个 CPU 周期 | `Delay` 睡眠的唤醒源；也可自己拿来做每核 tick |
| [`timer`](../esp32p4-hal/src/timer/mod.rs) | `TIMG0` / `TIMG1`，各 2 路 + 1 个 MWDT | 可配预分频，默认 1 µs | `TimerGroup0/1` → `Timer00/01/10/11` 通用计数器 + `Watchdog0/1` 看门狗 |
| [`rtc_timer`](../esp32p4-hal/src/rtc_timer.rs) | `RTC_TIMER`（`LP_TIMER` 块） | `LP_SLOW_CLK`，本板约 113 kHz | 48 位、**睡眠与复位都不清零**的计数；两个比较器（也是 PMU 的定时唤醒源）；事件时间戳 |

`time` 只读计数器，永远自由运行（计数器的启动也是按需的：第一次读 tick 时自己打开时钟门，
所以 `Instant::now()` / `delay::micros()` 在任何驱动存在之前就可用）。**它没有任何写副作用，
也不占 comparator 或中断线**，两核随便读。

按用途分两种等待，别混用：

- **`delay::delay_us` / `delay::delay_ms`**：不需要任何句柄，自旋等够时间。驱动内部的寄存器
  时序（`regi2c` 上电、PSRAM PHY 稳定、温度传感器建立时间等）用它——在寄存器序列中间把核
  停下来没有意义；
- **`Delay::sleep_*`**：较长的等待，用 `wfi` 把核停下来。

### RTC timer：唯一跨睡眠的时间基准

[`rtc_timer::RtcTimer`](../esp32p4-hal/src/rtc_timer.rs) 是 `LP_TIMER` 块的驱动，也是
[`Pmu`](../esp32p4-hal/src/pmu.rs) 内部持有的那一个（`pmu.rtc_timer()` 可以拿回来用）。
它数 `LP_SLOW_CLK`，在浅睡、深睡和除 LP 系统上电复位以外的任何复位中都继续走：

```rust
let rtc = RtcTimer::init(dp.LP_TIMER, &dp.LP_AON_CLKRST);
let hz = clocks.lp_slow_timer_hz();            // 校准后的真实频率
let now = rtc.ticks();                          // 48 位计数
let us = RtcTimer::ticks_to_micros(now, hz);

rtc.alarm0.arm_after(RtcTimer::micros_to_ticks(250_000, hz));
while !rtc.alarm0.pending() { core::hint::spin_loop(); }
rtc.alarm0.clear();
```

- **两个比较器是两个类型**：`rtc.alarm0` / `rtc.alarm1`，每个只碰自己的 `TARx` 与中断线，
  与 [`systimer`](../esp32p4-hal/src/systimer.rs) 的 `alarm0/1/2` 同一个形状。没有运行时
  的 `Comparator` 分支，`unsafe { Alarm0::steal() }` 也能把寄存器访问交给中断处理函数。

- **`init` 要两样时钟**：块在 `LP_AON_CLKRST.LP_CLK_PO_EN` 的总线/慢速门后面，自己还有
  `DATE.CLK_EN`；两样都不开时寄存器读回全零。`Pmu::init` 以前替它做这件事，现在由
  `RtcTimer::init` 自己做，`Pmu::init` 把它包了一层。
- **一次读数约 200 µs，不是指令级的**：`BUF0` 只在 `UPDATE` 命令后更新，命令跨到
  always-on 域，要等一个 `LP_SLOW_CLK` 周期（本板 8.8 µs）；而 `UPDATE` 的触发位是
  write-one-to-act，**连着写两次 1 不会产生第二个动作**，必须先写 0、隔一个总线周期再写 1。
  驱动因此在"值变了"上等待而不是数固定循环——之前按 CPU 周期数等 8 次，读到的其实是上一个
  快照，间隔 100 ms 的两次读数看起来只差 100 ms，但放在中断里 re-arm 就会把 target 设到过去。
- **比较器命中后不自动重载**：`pending()` 是锁存标志，`clear()` 清它、`disarm()` 清它并
  关掉比较器；周期性的用法要在处理函数里重新 `arm_after()`。
- **两个比较器各自一条中断线**：`CMP0`/溢出在 `LP_TIMER_REG_0_INTR`，`CMP1`/LP 侧溢出在
  `LP_TIMER_REG_1_INTR`，矩阵里是 `Interrupt::LP_TIMER0/1`。`claim_interrupt()` 会把整条线
  的源一起应答（overflow 与匹配共线），`alarm0.claim_interrupt()` / `release_interrupt()`。
- **两个 `BUF` 是最新与上一次的触发时间**：`trigger_log()` 用软件打点，`log_event()` 打开
  系统复位 / CPU stall / 晶振上下电的时间戳；`logged()` 返回 `(BUF0, BUF1)`，新的触发把
  `BUF0` 推给 `BUF1`。
- **换算必须用 `lp_slow_timer_hz()`**：`RC_SLOW` 的名义值是 136 kHz，本板实测
  113.4–113.5 kHz（低 16%）。不校准就用名义值，100 ms 会走成 83.5 ms。

实测（`rtc_timer` 示例，全部轮询、不依赖中断）：`ticks()` 与机器定时器比 100 ms 差 0%
（100071 µs vs 100188 µs）；100 次连读单调；比较器 0、1 各自 250 ms 命中（250019 /
250010 µs）；两个同时武装时 150 ms / 450 ms 各自命中；两次 `trigger_log()` 后 `BUF1`
等于上一次的 `BUF0`；`disarm()` 同时清掉锁存标志。

### 换成外部 32.768 kHz 晶振

板上焊了 32.768 kHz 晶振时，可以把它接到 `LP_SLOW_CLK` 上——RTC 定时器与 LP 看门狗都改用
它计数，前者也就不再需要校准：

```rust
clocks.enable_lp_slow_xtal32k(&dp.PMU);          // 配偏置网络 + 上电
clocks.set_lp_slow_source(LpSlowSource::Xtal32k); // 切源，内部等 300 µs
let hz = clocks.lp_slow_timer_hz();               // 32768
```

- **引脚是固定的**：`XTAL_32K_P` = GPIO1、`XTAL_32K_N` = GPIO0。振荡器工作时这两个 pad
  归它所有，不能再作他用。
- **上电位不在时钟树里**：晶振的供电是 `PMU.HP_SLEEP_LP_CK_POWER.XPD_XTAL32K`，所以
  `enable_lp_slow_xtal32k` 要一个 `&PMU`（`Pmu::regs()` 可以给）。偏置网络
  `XTAL32K.DAC/DRES/DGM/DBUF` 取 ESP-IDF 给晶振的 `3/3/3/1`；时钟使能
  `HP_XTAL_32K_CLK_EN` 复位值就是 1，不用碰。
- **没有"起振完成"状态位**：32 kHz 晶振起振要毫秒级，判断办法只能是切过去数一段时间的
  tick。切源本身要等 300 µs（always-on 域的 mux 是异步的，与 ESP-IDF 的
  `rtc_clk_slow_src_set` 一致）。
- **切回之前先切源**：`disable_lp_slow_xtal32k()` 只断供电，如果 mux 还指着它，RTC 定时器
  和看门狗会停数。
- **深睡会替它保电**：`Pmu::deep_sleep` 看着 `lp_slow_source()`，源是 `Xtal32k` 时把
  `HP_SLEEP_XPD_XTAL32K` 写进睡眠配置（既有的那半段代码），所以用一个"两秒"的定时唤醒
  不会因为晶振掉电而睡死。
- **校准自动失效**：`calibrate_lp_slow()` 只在源是 `RcSlow` 时做事，晶振是精确的。

实测（`rtc_timer` 示例开头那段探测）：切换后 100 ms 数到 **3278 个 tick（32780 Hz）**，
与 32768 差 0.04%（量化误差来自 100 ms 的测量窗口）；切回 `RC_SLOW` 并重新校准后，
后面的检查仍是 0% 误差。没有晶振的板子切过去会数到 0 个 tick，示例据此打印
`no crystal on this board` 并切回。

### 有源晶振（外部 32 kHz 时钟输入）

有源晶振（自带振荡电路、直接输出 32.768 kHz 方波）走的是第三个源：`OSC_SLOW_CLK`，
从 **`XTAL_32K_N`（GPIO0）** 输入。手册在"配置这个 GPIO"之后还要求配 Hold，对应：

```rust
clocks.enable_lp_slow_osc(&dp.PMU, &dp.LP_IO_MUX);
clocks.set_lp_slow_source(LpSlowSource::OscSlow);
```

- **片上振荡器必须先关**（`PMU.HP_SLEEP_LP_CK_POWER.XPD_XTAL32K` = 0），否则它和外部
  电路会同时驱动 GPIO0。若之前用过内部晶体，断供电后它还会余振一会儿，隔几毫秒再
  `set_lp_slow_source` 更稳妥。
- **pad 0 要打开输入（`LP_IO_MUX.PAD0.REG_PAD0_FUN_IE`）并开 hold**
  （`LP_IO_MUX.LP_PAD_HOLD` bit0）。信号从 pad 的模拟通路直接进 mux，不经过 IO MUX 的
  功能选择；hold 是为了让 pad 在睡眠中不被改。
- **与 `enable_lp_slow_xtal32k` 互斥**——两者配的是同一对引脚（GPIO0/GPIO1）。用有源晶振
  时 GPIO1 空着。
- **无法校准**：片上校准单元是拿某个时钟去比 40 MHz 晶振，而这个源本身就是慢时钟。
  `lp_slow_timer_hz()` 只能报名义值 `OSC_SLOW_HZ`（32768），精度等于振荡器自己的精度。
  这也是 ESP-IDF 在 P4 上不支持它的原因——它的 `clk_ll_rtc_slow_set_src` 注释写着
  "osc_slow clock can not be calibrated to get its actual frequency"。
- **未上板验证**：本板 GPIO0/GPIO1 上焊的是无源晶体，要验有源晶振得改板。自测办法同上面
  那段探测：切到 `OscSlow` 后数 100 ms 的 tick，再看要不要切回。

### 主晶振（40 MHz）换成有源时钟

**文档上支持**：datasheet 的引脚说明里 `XTAL_N`（100 脚封装的 99 号脚）写的是 "External clock
input/output connected to chip's crystal or oscillator"，`XTAL_P` 与它成对（"P/N means
differential clock positive/negative"）。TRM 只写"40 MHz external crystal clock"，是 datasheet
把 oscillator 也列进来了。

**软件一行都不用改**：

- `PMU.HP_ACTIVE_XPD_XTAL_REG.XPD_XTAL`（bit31）已由 `Pmu::init` 打开，接有源时钟时同样要它，
  给输入那一路供电；
- `ClockTree` 里 40 MHz 只有一个 `XTAL_HZ` 常量，没有探测频率或判断"有没有晶体"的代码；
- `calibrate_lp_slow()` 拿 `XTAL_HZ` 当基准量慢时钟，外来时钟确实是 40 MHz 时校准结果自然对。

**没有旁路位**：TRM 和 PAC 里 40 MHz 这一路只有 `XPD_XTAL` 一位上电控制（`HP_ACTIVE`/
`HP_SLEEP`/`LP_SLEEP`/`TIE_HIGH`/`TIE_LOW` 各一份），没有把内部反相放大器切成缓冲器、或断开
反馈电阻的模式位。所以内部振荡器始终接在那两个脚上，"单端时钟进哪一极、要不要 AC 耦合"
这类问题没有寄存器可调，datasheet v0.7 也没给外部时钟输入的电气参数表——只能照模块原理图或
自己实测。

**实测判据很直接**：40 MHz 不对，SPI flash 根本读不出来，bootloader 连第一行日志都打不出来；
能跑到串口打印就说明供钟成立。想再确认精度，可以看 `lp_slow_timer_hz()` 的校准值（它是拿
XTAL 当尺子量的，XTAL 偏了它也跟着偏）。

**中断路径没有验证**：在这块板子上，只要一个外部中断被 CPU 接受，核就停在陷阱入口
（`systimer` 的 `alarm` 示例一样），细节与已排除的项见
[boot.md](boot.md#已知问题外部中断停在陷阱入口)。驱动的 `claim_interrupt()`/`release_interrupt()`
已经写好，等那个问题解决后再上板。

### `SYSTIMER` 是全芯片共享的：为什么睡眠不用它

`SYSTIMER` 只有一个计数器、三个 comparator，两个 HP 核看到的是同一份寄存器。旧实现让
`Delay` 抢 COMP0 来唤醒，这在双核下是错的：**一核醒来时关掉 target 0 的使能，会把另一个核
的唤醒源一起关掉**，那个核就卡在 `wfi` 里（`TIMER_FIRED` 这个全局标志也分不清是谁的到期）。
用锁串行化同样不行——一核睡 1 s 会把另一核的睡眠堵 1 s。

现在分工是：

| 用途 | 硬件 | 为什么 |
|------|------|--------|
| `time` / `delay_us` / `delay_ms` | `SYSTIMER` 只读 | 16 MHz 来自晶振，与 CPU 变频无关；读没有副作用 |
| `Delay::sleep_*` | 每核自己的 CLINT `mtimecmp` | 比较器和中断都是每核的，两核可以同时睡 |
| `Systimer` 的 3 个 alarm | `SYSTIMER` COMP0/1/2 | 一个 `Systimer` 独占，COMP0 也从 `Delay` 手里还回来了 |

睡眠要保持"至少等够"的语义，所以截止时间记在 `SYSTIMER`（晶振，不随 CPU 变频变化）上，
machine timer 只负责唤醒：早醒就按剩余量再 arm 一次，最多 4 轮，剩下的自旋。这样即使 µs→tick
的换算有误差，也只会多花一次短睡眠，绝不会提前返回。

`mtime` 数的是 CPU 周期，所以换算比例在运行时**对 `SYSTIMER` 标定**（两端成对取样，避免
取样偏差；两次结果一致才采用），并在 [`clock::generation`](../esp32p4-hal/src/clock.rs) 变化时
重新标定——`set_dividers` / `set_root_source` / `set_cpu_frequency` 都会 bump 它。代码里没有
写死任何频率。

一个核只有一个 machine timer 中断（CLIC id 7），所以 `Delay::sleep_*` 第一次停核时把它拿走；
想要自己的周期 tick 就用 `MachineTimer`，两者同时用会在第二次 claim 时 panic 而不是静默覆盖。

示例 `sleep` 就是这一改动的回归测试：

| 检查 | 实测 |
|------|------|
| 两核同时睡 20 ms | 各自测到 20005 / 20004 µs（第 2 轮起） |
| 错开 5 ms 重叠睡 12 ms | 12004 / 12004 µs |
| 改 CPU 频率后再睡 10 ms | 90↔180 MHz 每轮切换，10014 / 10004 µs |

```rust
let start = Instant::now();
do_work();
let elapsed: Duration = start.elapsed();   // 与 delay::micros() 同一个时间源
```

### 定时器组：`TimerGroup0/1`、`Timer00/01/10/11` 与 `Watchdog0/1`

```text
TimerGroup0 ─┬─ Timer00      矩阵源 TG0_T0
             ├─ Timer01      TG0_T1
             └─ Watchdog0    TG0_WDT
TimerGroup1 ─┬─ Timer10      TG1_T0
             ├─ Timer11      TG1_T1
             └─ Watchdog1    TG1_WDT
```

`TimerGroup0::init(dp.TIMG0, &clkrst)` 接管 `TIMG0` 的所有权，打开时钟门、把两路计数器和
看门狗复位到已知状态，然后像硬件那样把部件作为**公开字段**持有——`group.timer0`、
`group.timer1`、`group.wdt`。每个部件是独立类型，各持有一个指向本组寄存器的 `TIMG` 句柄
（不是全局指针、也没有类型转换）；CPU 线由 group 拥有，`group.enable_timer0_interrupt(...)` /
`enable_timer1_interrupt(...)` 负责申请、路由、释放。计时器的方法全部取 `&self`：

- 时钟源可选 `XTAL_CLK` 40 MHz、`RC_FAST_CLK`（约 17.5 MHz）、`PLL_F80M_CLK` 80 MHz，
  16 位预分频（2..=65536）；默认 40 → 1 tick = 1 µs。`timer.ticks(Duration)` 负责把时间段
  换算成这个定时器的 tick。
- 54 位计数器，可增可减；重载值（`set_reload_value`）决定 `start()` 从哪儿开始，
  闹钟值（`set_alarm`）是绝对 tick 数。
- **没有东西会自己启动**：配置完再 `timer.start()`——它先停计数器、从重载值重新装入，
  然后才开始计数，所以重启一定是确定性的。`stop()` / `is_running()` / `counter()` 配套。
- 闹钟触发后硬件会清掉 `ALARM_EN`。开启 auto-reload 时计数器从重载值重新开始，HAL 的
  中断壳清状态后自动重新武装，周期性闹钟因此不需要用户干预；一次性闹钟保持关闭。
- 每路有独立的矩阵源，CPU 线由调用者传入；`group.enable_timer0_interrupt(line, handler)`
  （或 `..._timer1_...`）内部走 `interrupt::claim`，线被占用会 panic，drop group 或调用
  `disable_timer0_interrupt()` 时自动屏蔽并交还该线。

```rust
let group = TimerGroup0::init(dp.TIMG0, &dp.HP_SYS_CLKRST);
let fast = &group.timer0;
let slow = &group.timer1;

// 100 ms 周期中断
group.enable_timer0_interrupt(CpuInterrupt::new(21), tick);
fast.set_reload_value(0);
fast.set_alarm(fast.ticks(Duration::from_millis(100)));
fast.set_auto_reload(true);
fast.start();

// 1 s，倒计数
slow.set_direction(Direction::Down);
group.enable_timer1_interrupt(CpuInterrupt::new(22), slow_tick);
slow.set_reload_value(slow.ticks(Duration::from_secs(1)));
slow.set_alarm(0);
slow.set_auto_reload(true);
slow.start();

unsafe { interrupt::enable() };
```

中断里没有 `&Timer00`，用 `unsafe { Timer00::steal() }` 拿到**同一个类型**的副本
（和 `Pin::<N>::steal()` 一个模式）：一个寄存器都不写，不启动计数、不持有 CPU 线，
drop 它也不会影响 owner。四路计数器和两个看门狗都能这样 `steal()`；中断的申请与交还则
始终留在 group 上。

`Watchdog0` / `Watchdog1` 是 MWDT，就是 `group.wdt`：`set_timeout(MwdtStage::Stage0,
Duration::from_secs(1))` 配合 `set_stage_action(stage, MwdtStageAction::ResetSystem)`，
然后 `enable()`；之后必须在超时前 `feed()`，否则系统复位。它也有 `steal()`，因此在别处
喂狗不需要持有 group。`startup::init` 已经把 bootloader 留下的看门狗关掉了，所以不碰它的
程序不会被 reset。

### 时钟树：`ClockTree`

`ClockTree::init(dp.HP_SYS_CLKRST, dp.LP_AON_CLKRST)` 拥有两个时钟/复位控制器，并 `Deref`
到 `HP_SYS_CLKRST` 的寄存器块，所以可以直接传给其它驱动（`TimerGroup0::init(dp.TIMG0, &clocks)`）：

- **ROOT_CLK 选源**：`XTAL_CLK` 40 MHz / `CPLL_CLK`（360 或 400 MHz）/ `RC_FAST_CLK`（约
  17.5 MHz）。`root_source()` / `root_hz()` 读取，`set_root_source()`（unsafe）切换。
- **SoC 分频链**：`CPU → MEM → SYS → APB` 串联。`dividers()`、`cpu_hz()`（含分数分频）、
  `mem_hz()`、`sys_hz()`、`apb_hz()`；`set_dividers()` 按硬件要求的顺序写入每级并用
  `SOC_CLK_DIV_UPDATE` 锁存（升频先 APB 后 CPU，降频反之），超出
  `CPU/MEM/SYS/APB` 上限会 panic。
- **CPU 变频**：`set_cpu_frequency(mhz)` 支持 360/180/90（360 MHz CPLL）或
  400/200/100（400 MHz CPLL），自动配 MEM/APB 分频，最后才切换源；标记为 unsafe，
  因为 flash/PSRAM 的 MSPI 时序重调不在驱动里（ESP-IDF 会挂起外部 cache 再切）。
- **参考时钟 `PLL_FxxM`**：`RefClock::{F20M,F25M,F50M,F80M,F120M,F160M,F240M}`，
  `ref_hz()` / `ref_enabled()` / `set_ref_divider()` / `enable_ref()`（F50/F25 来自 MPLL，
  其余来自 SPLL）。
- **LP 时钟**：`lp_slow_hz()`（RC_SLOW / XTAL32K / OSC_SLOW）、`lp_fast_hz`（RC_FAST / XTAL /
  PLL_LP）、`lp_peri_hz()` 及对应设置函数。
- **源门控**：`source_enabled()` / `set_source_enabled()`（XTAL / RC_FAST / CPLL / SPLL / MPLL）。
- **CPLL / SPLL 的模拟侧**：`Pll::{Cpll,Spll}` + `set_pll_frequency()` 在 regi2c 上写分频、
  跑自校准（等 `ANA_PLL_CTRL0` 的 `*_CAL_END`）并回填 `Sources`；`pll_multiplier()` 直接读
  模拟寄存器，`enable_pll()` / `disable_pll()` 管 PMU 的上电 tie 与输出门控。分频编码按
  eFuse 版本选（v0.x 写 `倍频-4`，v1.0 起直接写倍频）。

MPLL 不在这里（由 PSRAM 初始化提供），APLL 在 [`apll`](../esp32p4-hal/src/apll.rs)。树按
[`Sources`](../esp32p4-hal/src/clock.rs) 表报告频率：`init_from_efuse` 按版本填 CPLL，
`set_pll_frequency` 之后表里的对应项随之更新。

| 检查（示例 `clock`，v1.3 板） | 实测 |
|------|------|
| 启动时 CPU（CPLL 90 MHz） | 90038377 Hz |
| CPLL 下电再上电 | 输出门控关闭，分频回落到 x8；重写后 x9 |
| 重写 CPLL 360 MHz 分频并标定后 | 360020338 Hz |
| CPU 分频链 180 / 90 / 360 MHz | 180013578 / 90012856 / 36001… |
| `PLL_F80M`（SPLL/6）经 LEDC 输出、PCNT 以 APB 计数 | 80008000 Hz（树报 80 MHz） |

PLL 只有在 `ROOT_CLK` 不在它上面时才能重调（`set_pll_frequency` 会 assert）；SPLL 还供着
USB Serial/JTAG 的 48 MHz，重调它会让 USB 连接瞬断。

### `SYSTIMER` 比较器闹钟

`SYSTIMER` 的 3 个比较器里，COMP0 归 `Delay`，另外两个是
[`systimer::Systimer`](../esp32p4-hal/src/systimer.rs) 的部件：`systimer.alarm1`（COMP1）与
`systimer.alarm2`（COMP2）。`Systimer::init(dp.SYSTIMER)` 接管外设所有权，每个 alarm 各持有
一个指向同一寄存器的句柄；CPU 线由 `Systimer` 拥有，`enable_alarm1_interrupt(line, handler)` /
`enable_alarm2_interrupt(...)` 负责申请与释放，drop 时自动屏蔽并交还。

- **target 模式**：一次中断，比较值是完整的 52 位计数器值，也就是一个 `Instant`
  （`alarm.set_target(Instant::now() + Duration::from_secs(5))`）。
- **period 模式**：每 δt 一次中断，δt 存在 26 位寄存器里，因此上限约 67 秒
  （`alarm.set_period(Duration::from_millis(10))`）。周期模式由硬件自己重新武装，
  handler 只要应答。
- 中断是电平型，HAL 的中断壳负责清 `int_clr`；`enable_alarmN_interrupt` 内部走
  `interrupt::claim`，线被占用会 panic。`unsafe { Alarm1::steal() }` 同样给中断上下文
  一份只访问寄存器的副本。

```rust
let systimer = Systimer::init(dp.SYSTIMER);
let delay = systimer.delay();          // COMP0，独占的 Delay 驱动

let periodic = &systimer.alarm1;
systimer.enable_alarm1_interrupt(CpuInterrupt::new(21), tick);
periodic.set_period(Duration::from_millis(250));

let one_shot = &systimer.alarm2;
one_shot.set_target(Instant::now() + Duration::from_secs(5));
```

厂商寄存器表只描述每个 TIMG 的 timer 0，timer 1 落在保留区里。`esp32p4.yaml` 已按
TRM 布局（两路相隔 0x24，与 ESP-IDF 的 `timg_hwtimer_reg_t hw_timer[2]` 一致）补出
完整的两组，`cargo xtask gen-pac` 生成的 `T1CONFIG`…`T1LOAD` 和 `WDTx` 一样都是
PAC 的寄存器类型与访问器，HAL 里没有裸指针读写。

## LP 核（LP CPU）

[`esp32p4-lp`](../esp32p4-lp/) 同时包含 LP 侧运行时和 HP 侧控制器，只有一个 crate：

| 目标 | 模块 | 内容 |
|------|------|------|
| `riscv32imafc-unknown-none-elf` | `LpCore` / `LpMailbox` | 加载镜像、启动/停止、异常与复位原因、信箱 |
| `riscv32imac-unknown-none-elf` | `lp` | `_start`、向量表、trap、LP GPIO、信箱、粗延时 |

LP 示例单独成 crate：[`esp32p4-lp-examples`](../esp32p4-lp-examples/)，只有 `src/*.rs`，
每个镜像在 `Cargo.toml` 里声明成一个 `[[bin]]`，只依赖 `esp32p4-lp`。它是**独立的 workspace**，`.cargo/config.toml` 把 target 钉成
`riscv32imac-unknown-none-elf`——否则主 workspace 的分析/构建会用 HP 目标，看不到 LP 侧代码。

LP 镜像固定在 LP SRAM：`0x5010_8000` 起是 32 项向量表，`0x5010_8080` 是复位向量，
栈顶 `0x5010_FC00`，最后 1 KB 是共享窗口。布局由
[`lp-link.x`](../esp32p4-lp/lp-link.x) 定义，加载器会清零整块 32 KB 再拷贝。

```rust
let mut lp = LpCore::init(dp.LP_PERI, dp.LP_SYS, dp.PMU, &dp.LP_AON_CLKRST, Config::default());
lp.load_elf(include_bytes!("../lp_hello.elf"))?;  // 直接给链接好的 ELF
lp.start()?;                                     // 写入启动地址、PMU 唤醒、等待握手

let shared = lp.shared();
defmt::info!("{} {:?}", shared.heartbeat(), lp.status());
```

共享窗口是一组单写者字段（`abi::LpShared`）：LP 写 `magic`/`state`/`heartbeat`/
`fault_*`，HP 写 `cmd`/`arg0`/`arg1`。LP SRAM 不保证跨核原子访问，控制面因此不用锁，
需要队列时把数据放 L2 SRAM 并做 cache 维护。

信箱有 16 个 32 位消息寄存器：写任何一个都会同时置位两边 raw 位，所以每边只使能、
只清除自己消费的消息。约定消息 0 是 HP→LP 命令、消息 1 是 LP→HP 应答。

启动地址有两种解释（TRM 说"寄存器值 + 0x80"，IDF 直接写复位向量），
`Config::boot` 提供 `Direct` / `BasePlusOffset` / `LpRom` 三种，默认 `Direct`
（写 `0x5010_8080`）。在 ESP32-P4 v3.2 上三种写法都能启动，见
[`lp-core.md` §2.2](lp-core.md#22-启动与中断)。

`lp_core` 示例的四项检查都已在 v3.2 上通过：心跳（约 5.7M 次/秒，40 MHz 时钟）、
100 次信箱 ping-pong、LP GPIO2 每 500 ms 翻转、停核后状态变 `Sleeping`。

### LP 外设与引脚模型

`lp` 模块按能力拆开，全部只在 `riscv32imac-unknown-none-elf` 下编译：

| 模块 | 内容 |
|------|------|
| `gpio` | 引脚模型：`LpPin<Input/Output/OpenDrain/Analog>`、上下拉、驱动强度、迟滞/保持、LP GPIO 矩阵路由（14 个输入信号、16 个输出选择） |
| `interrupt` | LP 中断分发：注册 `fn()`、按中断 ID 使能、`LP_INTR.STATUS` 驱动的派发 |
| `uart` | LP UART：矩阵或 IO MUX 引脚、波特率按 `LP_PERI_CLK` 计算、阻塞收发 |
| `i2c` | LP I2C 主机：命令列表（START/WRITE/STOP/END）、100 kHz 时序、`write`/`read`/`probe` |
| `timer` | LP TIMER：48 位计数器与比较器 0 中断 |
| `wdt` | LP 看门狗：四阶段，阶段 0 配置为中断 |
| `adc` | LP ADC：`LpAdc` 的 one-shot（`start`/`is_done`/`read_result`、`read_raw`）与阈值监视器（绝对/变化量、按速率自动采样、唤醒中断） |
| `tsens` | LP 温度传感器：`LpTsens` 的五档量程、读数换算、自动监测与唤醒中断 |
| `regi2c` | 模拟 I2C 主机的 LP 侧最小实现：只够读写 SAR ADC 的 trim 寄存器 |
| `clock` | 读回 LP 快速时钟与 `LP_PERI_CLK`，并打开外设所属的衍生时钟 |

寄存器定义一律来自 `esp32p4-pac`。LP mailbox 没有出现在厂商寄存器表里，已补进
`esp32p4.yaml`，`cargo xtask gen-pac` 生成 `LP_MB`；因此 `regs.rs` 已经删除，两侧
共用一个 `Mailbox`。按引脚号索引的
`PINn`/`FUNCn`/`PADn` PAC 只能逐个字段写出来（`PAD12` 甚至被生成成 `pad120`），
所以这部分用基址加偏移访问，偏移由 `offset_of!` 对着 PAC 布局做编译期断言
（mailbox 的 16 个消息寄存器同样如此）。

换到 PAC 当场抓出两个手写错误和一个陷阱：`LP_TIMER_UPDATE` 是 bit 28 不是 bit 0；
`LP_TIMER_TAR0_HIGH` 里的 `TAR_EN0` 是比较器使能；`LP_UART_CONF1.CLK_EN`
（bit 21）置位会让端口停摆。

LP 引脚模型的三个要点，都是上板核对出来的：

- pad 的 `LP_PAD_MUX_SEL` 必须是 1（归 LP GPIO 矩阵管），`FUN_SEL` 用 1（LP_GPIO）；
- 输入路径要显式打开 `LP_PAD_FUN_IE`，否则引脚恒读 0；
- 外设信号走矩阵：`LP_GPIO_FUNCn_OUT_SEL = 信号号`（输出使能交给外设），
  `LP_GPIO_FUNCn_IN_SEL = 引脚号`，另外 `16`/`24` 表示恒 0/恒 1。

中断路径和标准 RISC-V 不同，容易踩坑：LP CPU 的中断是向量式的，`mtvec + 4 * n`
是第 `n` 号中断的入口，**并且 `mie` 的第 `n` 位使能第 `n` 号中断**（`n` 取
[`lp-core.md`](lp-core.md) 表 5.4-1 的 ID：UART 7、I2C 17、GPIO 18、TIMER 27、
WDT 28）。只置 `mie.MEIE`（bit 11）什么也开不了。

外设时钟有三层，缺一层就表现成"寄存器读写正常、功能不动"：`LP_PERI.CLK_EN` 的
外设门控、`LP_AON_CLKRST.LP_CLK_PO_EN` 的衍生时钟（`LP_DYN_FAST_CLK` 与
always-on 慢时钟）、外设自己的门控（`LP_UART_CONF1.CLK_EN`、
`LP_I2C_CTR.CLK_EN`、`LP_TIMER_DATE[31]`）。

#### 当前验证状态（ESP32-P4 v3.2）

`lp_peripherals` 示例在 LP 核里跑完全部检查，把结果写进共享窗口的诊断槽
（`LpShared::slot(0..15)`），HP 侧只负责加载、启动和打印：

| 检查 | 结果 |
|------|------|
| GPIO 输出后回读 pad | 通过 |
| GPIO 边沿 → 中断 handler 计数 | 通过（`mie` 按中断 ID 使能后才通） |
| LP 看门狗阶段 0 中断 | 通过 |
| LP TIMER 比较器 0 周期中断 | 通过（三次匹配后 handler 重新武装） |
| LP UART 内部 loopback（`CONF0.LOOPBACK`） | 通过 |
| LP UART 矩阵输出：TXD 空闲为高，发 `0x00` 时拉低（回读 pad） | 通过 |
| LP UART 经矩阵收发（GPIO6↔GPIO7 短接，3 字节帧） | 通过，可重复 |
| LP UART 走 IO MUX 直连（GPIO14↔GPIO15 短接） | 通过，可重复 |
| I2C 空闲电平（上拉后 SCL/SDA 为高） | 通过 |
| LP I2C 与 HP 从机对通 | 通过：GPIO14/15 作 SCL、GPIO6/7 作 SDA，HP `I2C1` 从机在 `0x50` 应答；空地址 `0x51` 返回 NACK，LP 写 1 字节到从机、再读回从机预置的 `0xa5` |

UART 矩阵路径曾经一直不通，根因是**漏了 `SIGn_IN_SEL`**：TRM 10.4.7.1 的第一步就
要求置位它，外设才会从矩阵取输入；不清零它时外设读的是自己的 IO MUX 直连输入，
所以直连路径能通、矩阵路径永远收不到。两者互斥——`LpUart::init_direct` 会显式清掉
`SIG_IN_SEL`。

`LP_UART_CONF1.CLK_EN`（bit 21）不是必需的：名字像是"打开时钟"，但置 1 会让端口
直接停摆，保持复位值 0 才是可用配置；`CONF0.MEM_CLK_EN` 才是 FIFO 需要的门控。

把 TXD 和 RXD 短接后，端口会收到自己发出的每一个字节，所以每一步测量前都要清接收
FIFO。`clear_rx` 用软件排空而不是脉冲 `RXFIFO_RST`：该位由外设自己的时钟采样，两次
紧邻的读-改-写照常会"置位又清零"而硬件根本没看到，旧字节就留在 FIFO 里，表现为读到
上一帧的 `0x00`。

LP TIMER 曾经失败，原因不在时钟而在**中断组选错**：TRM 19.6 里 `INT_RAW` 是"到达
目标时刻 0"，`LP_INT_RAW` 是"到达目标时刻 1"；目标写在 `tar0` 却使能、读取
`LP_INT_*`，就永远等不到。改用 `INT_ENA/INT_RAW/INT_CLR` 后三次匹配都能进 handler。

LP I2C 最初在地址字节后停住，根因在命令列表而不是电气：`RSTART` 的 `byte_num`
没有意义，地址必须由紧随其后的 `WRITE` 发出；`READ`/`STOP` 的操作码是 3/2（从 HP
驱动复制时抄反成了 2/3），并且 STOP 后还要一条 `END`，否则状态机会继续执行陈旧的
命令槽。改正后 100 kHz 下用内部上拉就能与 HP 从机对通。

**LP UART 不能当深睡唤醒源**（三轮上板）。阈值回读正确（`SLEEP_CONF2` 低 10 位 = 10）、
边沿放慢到 60 ms 一个共 125 个、FIFO 每次读空、LP 核确实在跑，`LP_UART.INT_RAW` 的
bit19（`WAKEUP`）**从头到尾没置位**，每次都是 `TIMER0` 兜底。同一块板 HP UART 的同类
计数器在浅睡里正常，所以是 LP UART 的活跃边沿计数器不产生唤醒请求。深睡唤醒用
`EXT_IO` / `LP_GPIO` / `LP_CORE_WAKEUP` / `TIMER0`。

**没有睡眠唤醒桩这种东西**：P4 的 ROM 没有那套钩子，醒了只能让复位向量从 LP SRAM
`0x50108000` 起跑。仓库里曾实现过一个几百字节、无栈的桩并上板通过，但它被 LP 核完全
覆盖（LP 核在睡眠里能跑完整程序、够得着 LP 外设与共享内存），两者还抢同一个入口，所以
已删除；需要时从 git 历史取回（`fc99555` `a86c753` `1b64b29` `47cb3ad` `09ae0b9`）。

### LP ADC

[`adc`](../esp32p4-lp/src/lp/adc.rs) 在 LP 核里驱动两个低功耗 SAR 控制器，两条路径：

- one-shot：`start(unit, channel, attenuation)` + `is_done` / `read_result`，
  或一步到位的 `read_raw`；
- 阈值监视器：`start_monitor(unit, channel, attenuation, Monitor::absolute(low, high)
  .rate_hz(n))`（或 `Monitor::delta(decrease, increase)`）后，控制器按自己的定时器
  采样并把结果和窗口比较，越界时置 `LPADC_COCPU_SARADCn_WAKE`；`monitor_trigger`
  读出方向（高/低，变化量模式下是增/减）并清标志，`stop_monitor` 解除。只有
  `WAKEUP_SEL` 选中的那一个单元能把唤醒信号送出去，所以两个单元不能同时当唤醒源。

```rust
let adc = LpAdc::init();
let code = adc.read_raw(Unit::Adc1, 0, Attenuation::_12dB);

interrupt::register(interrupt::ADC, on_threshold);
interrupt::enable(interrupt::ADC);
interrupt::enable_global();
adc.start_monitor(Unit::Adc1, 0, Attenuation::_12dB, Monitor::absolute(500, 2_500));
```

四个上板才暴露的点：

- **必须写 eFuse 的初始码**：每次转换前把该单元/衰减的 `INITIAL_CODE` 与 `DREF`
  经模拟 I2C 写进 SAR（LP 侧新增的 `regi2c` 模块）。缺这一步时 0 V 焊盘读回
  原始码约 **1970**（12 dB），补上后是 **2**——这不是小数点级的误差，而是 comparator
  起始码不对造成的整段偏移。校准块版本 < 1 的芯片退回复位值，LP 侧没有自校准。
- **`READERn_CTRL.SARn_INT_EN` 是中断的总闸**：置 1 之后 `LPADC_INT_ST` 才会反映
  唤醒标志、LP 核才收得到中断；漏掉它时监视器照常采样、轮询能读到标志，但中断
  永远不来。
- **`LPADC_INT_ENA` 是写 1 清零**：使能要走 `INT_ENA_W1TS`，关闭走 `INT_ENA_W1TC`。
  对 `INT_ENA` 做读-改-写会把刚要打开的那一位清掉（实测 `int_ena` 读回 0）。
- **`DONE` 在新一次启动后要过几个周期才落下**：start 脉冲之后立刻轮询会拿到上一次
  转换的数据（表现为相邻两个通道读到同一个值）。`read_raw` 先等 `DONE` 变 0 再等它
  变 1。

时钟沿用 LP 域：`LPADC_CLK = LP_DYN_FAST_CLK / 5`（40 MHz 晶振下 8 MHz），
`LPADC_SARCLK` 再经 reader 的 `/3`，低于 5 MHz 的精度上限。监视器的采样率按
`LPADC_CLK` 分频，2 kSa/s 对应分频 4000。

`lp_adc` 示例在 v3.2 上通过：HP 侧把 GPIO16/18/50 驱动为低、GPIO17/49 驱动为高，
LP 侧 12 dB 下读回 `2–3 / 3425 / 8–20` 与 `3418 / 1–3`；随后在 GPIO16 上以 1 kHz
来回翻转，窗口 500–2500、2 kSa/s，收到 **100 次唤醒（上 51、下 49）**，
`stop_monitor` 之后计数停在 100 不再增长，`LPADC_CLK` 读回 8 MHz。

注意焊盘归属：ADC 通道是 HP 焊盘，LP 镜像不能配置它们；示例由 HP 侧先把
`LP_PERI.CLK_EN` 的 `CK_EN_LP_ADC`/`CK_EN_LP_EFUSE` 打开（LP 侧写这些门控不生效，
和 LP UART/I2C 的结论一致），再把焊盘配成普通 GPIO 输出给电平。

### LP I2S（只收）

[`i2s`](../esp32p4-lp/src/lp/i2s.rs) 驱动低功耗 I2S 的**接收**侧：没有发送、没有 DMA，
采样落进块自己的 256×32 位内存，软件一次读一个字（读 `LP_I2S + 0xc00`，硬件读指针自动
前进，永远读到最老的那个；满了就覆写最老的，慢读者丢样本而不是卡住接收）。
**一个字就是一帧**：两个 16 位声道挤在同一个 32 位字里（左声道在高半、右声道在低半，
实测出来的，不是猜的），所以 256 字的内存装 256 帧。

```rust
let i2s = LpI2s::init(bck_pin, ws_pin, sd_pin, Standard::MsbAligned);
i2s.set_clock(ClockSource::LpPeri, 2);   // LP_I2S_RX_CLK >= 8 × BCK
i2s.start();
let mut words = [0u32; 8];
let n = i2s.read(&mut words);
```

上板实测（`lp_i2s` 示例）：HP 侧用三对短接焊盘（4/5、7/8、14/15）bit-bang 出
BCK/WS/SD，LP 侧作从机，16 位双声道、左右交替 `0xaaaa`/`0x5555` 与它的反码。两种
WS 时序各发 320 帧：

| `Standard` | 结果 |
|---|---|
| `MsbAligned`（WS 与最高位同时变） | 320/320 帧，319 个半字互补、319 个保持交替，无坏字 |
| `Philips`（WS 比最高位早一个 BCK） | 同上 |

五个上板才清楚的细节：

- **`Standard` 不是纸面选项**：先用 `Philips` 配一支"WS 与最高位同时变"的主机，
  收到的每个字只有最低位错（右声道的 LSB 被换成下一个声道的第一位）——正是漏掉
  那一个 BCK 延迟的样子。换成 `MsbAligned` 一次全对。
- **Philips 主机要多发一帧**：数据比 WS 晚一个 bit 单元，最后一帧的最后一位没有
  clock 出去，接收侧就少一个完整字。
- **`CLK_GATE` 是块能不能动的前提**：`LP_I2S.CLK_GATE`（`0x0f8`）的 `CLK_EN` 与两个
  `CG_FORCE_ON` 不开，寄存器读得到、数据一个也不进内存。
- **`LP_SYS.LP_MEM_AUX_CTRL` 不要照抄 IDF**（这条是读代码得出的，没上板验）：v3 的
  这颗寄存器整字算一个字段（`bitpos: [31:0]`），IDF 的 `lp_i2s_ll_enable_mem()` 直接
  `LP_SYS.lp_mem_aux_ctrl = !en`，等于把整字写成 `0`，连带抹掉 `Pmu::init` 在 bits[2:0]
  写的 `MEM_AUX_DEEPSLEEP`(4)。本驱动不碰这个寄存器。

版本寄存器 `LP_I2S.DATE`（`0x0fc`）读回 `0x2305040`，是"块活着、时钟到了"的最快判据。
示例里 LP 侧边收边读，才装得下 320 帧（256 字的环形内存装不下全部）。

### LP 语音检测（VAD）

[`vad`](../esp32p4-lp/src/lp/vad.rs) 驱动 `LP_I2S0` 页脚那颗检测器（TRM 第 66 章）。
它不是独立外设，而是吃掉接收端刚收满的那一段：`Vad::enable()` 之后，只要 LP I2S 在收数据，
它就一段接一段地跑能量门、FFT、长时频谱散度，并推动内部状态机。

```rust
let i2s = LpI2s::init(bck_pin, ws_pin, sd_pin, Standard::MsbAligned);
i2s.set_clock(ClockSource::LpPeri, 2);
let vad = Vad::init(Config::default());
vad.enable();
i2s.start();

while !vad.frame_done() {}
vad.clear_frame_done();
let state = vad.state();
if state.active { /* 这一段被判定为语音 */ }
```

`Config` 是状态机的全部旋钮（初始帧数、能量门、四个跳转阈值、是否跳过通带检查），
默认值就是寄存器复位值；`state()` 一次读回判决结果、两个计数器、64 位能量、判决阈值、
三个子带的最大幅度和学到的噪声底。

上板实测（`lp_vad` 示例，HP 侧把 8 kHz 的双声道码流 bit-bang 进三根短接焊盘）：

```
hiss      :  23 frames,  18 over the energy gate,   0 called speech
1 kHz tone:  24 frames,  24 over the energy gate,  23 called speech
hiss again:  24 frames,  24 over the energy gate,   7 called speech
syllables :  24 frames,  24 over the energy gate,  21 called speech
judged 95 frames over 6144 words: 64 words per frame
hears the tone true, the syllables true; hiss stays quiet true, state falls back true
verdict: ok
```

四件只有上板才知道的事：

- **一次判决只吃 128 个采样，不是手册说的 256。** 1536 个字喂进去出来 24 次
  `VAD_DONE`，即每 64 个字一次；一个字装两个 16 位采样，所以是 128 采样（8 kHz 下 16 ms）。
  能量也是按这 128 个采样算的：单声道 ±0x2000 的方波读回 `0x1_0000_0000`，正好是
  `128 × 0x2000²/2`。手册的 256 采样大概是指重叠 50% 的 FFT 窗。连带后果：
  `init_frame_num` 的单位是 16 ms，手册建议的 100–200 其实是 1.6–3.2 秒。
- **一个字的两个半字都是采样点，左声道在前。** 只把方波放在左声道、只放在右声道，两种
  都能被判为语音；两半都放，能量读数翻倍。没有"只取一路"这种模式。
- **`VAD_DONE` 是电平不是脉冲**：不清就一直为 1，清掉后下一段又立刻拉高。轮询时必须
  计"上升沿"，否则一次判决会被数成两次（第一版示例正是这么错的）。
- **拿纯数字静音去学噪声会让 `noise_std` 停在 0**，检测器仍然能用，但初始帧里垫一点
  嘶声（几百 LSB）更接近真实麦克风，判决也更稳。

判定链路是"能量门 → 通带 → LTSD"，所以纯音也能过：本板没有麦克风，示例就用 1 kHz 方波
当真语音，用断续的方波当音节。真机上把 `LP_I2S` 接上麦克风即可，`Config` 不用改。

### LP 触摸

[`touch`](../esp32p4-lp/src/lp/touch.rs) 驱动 14 路电容触摸通道（TRM 第 61 章）。原理很简单：
触摸传感器用固定电流给焊盘充放电，手指靠近让电容变大、充放电变慢，于是"数够 N 次充放电花了
多少个 LP 快时钟周期"就是测量值。计数由 Touch FSM 在常电域完成，所以 LP 核（和以后的深睡）
都能用。

```rust
let mut touch = Touch::init(Config::default());   // 时钟门控、模拟参数、滤波器
touch.enable(1 << 5);                            // 通道 5 = GPIO6
let baseline = touch.measure(5);                 // 单次测量，返回滤波后的值
touch.set_threshold(5, (baseline / 20).max(1));  // 硬件自己判"按下"
touch.start();                                   // FSM 按自己的定时器连续扫描
if touch.active() & (1 << 5) != 0 { /* 被按住 */ }
```

`Config` 是模拟前端的全部旋钮（充放电次数、输出分频、RC 滤波、驱动强度、LDO 偏置、
上电等待与测量间隔），默认值取 ESP-IDF 的 `V3_DEFAULT_SAMPLE_CONFIG`。`state()` 之外的
三个读法都在驱动里：`read(ch, Data::Smooth)` 是滤波值、`Data::Benchmark` 是缓慢跟随的
基线，`measure(ch)` 是"软件触发一次并等完成"。`set_internal_capacitor(Some(n))` 把焊盘
换成片内校准电容，用来验模拟通路本身。

上板实测（`lp_touch`，手指按 GPIO6 排针）：

```
LP_TOUCH_DATE 0x2502194, channels 0x20, baselines 3485 / 0 (threshold 174 / 0)
analogue path: pad reads 3484, internal capacitor 4 reads 3372
scans  63809, active 0x0020, presses   1 | ch5 4925 (max rise 1440, min 3372)
  << touch detected, press #1 >>
scans  65866, active 0x0020, presses   1 | ch5 31796 (max rise 28311, min 3372)
scans  90420, active 0x0000, presses   1 | ch5 3523 (max rise 43414, min 3372)
```

四条上板才清楚的事：

- **裸排针就是一支够用的电极**：基线 3 485 计数，手指按上去读到 **44 330**（12.7 倍），
  噪声只有 ±30。真触摸板通常只变几十个百分点——裸针几乎没有初始电容，所以倍数才这么夸张。
- **不用手指的自检**：`EN_CAL` 把焊盘换成片内电容，读数立刻跟着变（3 484 → 3 372）。
  模拟前端没跑起来时读数是 0，换电容也不动 —— 这是分辨"驱动写错"和"焊盘不对"的最快办法。
- **某一路测不完会把整个 FSM 卡住**：本板通道 10（GPIO11）读数饱和在 `0xffff` 且永远不
  完成，`CHN_STATUS.SCAN_CURR` 就停在那一路，之后**所有**通道都不再更新。块内部有测量超时
  专治这种情况，但把 FSM 从卡住的测量里拽出来要一次 PMU 握手（`TOUCH_PWR_CNTL.FORCE_DONE`
  保持一个慢时钟周期），而且静默跳过一个通道相当于把配错的焊盘藏起来，所以驱动默认不开。
- **`XPD_WAIT` 是 15 位不是 8 位**：把上电等待截到 8 位（15 µs 而不是 256 µs）时，头几次
  测量读回 0、`MEAS_DONE` 永不置位，看起来就像模拟前端坏了。

焊盘要用**浮空**的 HP 焊盘：GPIO 功能、输入输出都关、上下拉都关（`Pin::init_pad()` 加
`set_direction_in()` 正好是这个状态），触摸前端直接接在焊盘上。通道号与 GPIO 的关系是
通道 `n` = GPIO `n+1`（通道 0 是内部通道，没有引脚）。本板的 GPIO2 挂着 LED、GPIO3 挂着
按键、GPIO4/5 互相短接、GPIO10 没引到排针，所以示例用 GPIO6。

### 编译 LP 固件

LP 固件是普通的 Cargo 目标，只是换一个 target：`esp32p4-lp` 的 build script 会为
`riscv32imac-unknown-none-elf` 挂上 `lp-link.x`，向量表、复位向量和栈都由链接脚本摆好。

编译 HP 程序时它会自动被编出来——Cargo 没有跨 target 的依赖，所以
`esp32p4-examples/build.rs` 自己驱动一次嵌套 `cargo`：

```text
cargo build --manifest-path esp32p4-lp-examples/Cargo.toml
    --target riscv32imac-unknown-none-elf --bins --release
    --target-dir target/lp-build
```

嵌套构建用自己的 target 目录（`target/lp-build`），不会和父构建抢锁；产物拷到本 crate 的
`OUT_DIR/lp-images` 并通过 `ESP32P4_LP_IMAGES` 交给示例。所以：

```bash
cargo run --bin lp_core      # 一条命令：先编 LP 固件，再编 HP 程序并烧写
```

改 `esp32p4-lp/src`、`esp32p4-lp-examples/src` 或 `lp-link.x` 都会触发重新编译。

只编固件（不看 HP 代码）：

```bash
cd esp32p4-lp-examples
cargo build
# -> ../target/lp-build/riscv32imac-unknown-none-elf/debug/lp_hello (ELF)
```

在这个目录里直接用编辑器/rust-analyzer 打开，分析的就是 LP 目标，`esp32p4_lp::lp`
是可见的；在主 workspace 里打开只会看到 HP 那一半。

自己的固件就照 `esp32p4-lp-examples` 建一个 crate：

```toml
# my-lp/Cargo.toml
[package]
name = "my-lp"
edition = "2024"

[dependencies]
esp32p4-lp = { path = ".../esp32p4-lp" }
```

```rust
// my-lp/build.rs：为目标挂上链接脚本
fn main() {
    if std::env::var("TARGET").unwrap_or_default().starts_with("riscv32imac") {
        println!("cargo:rustc-link-arg=-T<路径>/esp32p4-lp/lp-link.x");
        println!("cargo:rustc-link-arg=--nmagic");
    }
}
```

```rust
// my-lp/src/main.rs
#![no_std]
#![no_main]

use esp32p4_lp::abi::{LP_SHARED_ADDR, LpShared};

#[unsafe(no_mangle)]
pub extern "C" fn main() -> ! {
    let shared = unsafe { LpShared::at(LP_SHARED_ADDR) };
    shared.publish_running();
    loop { /* ... */ }
}
```

```toml
# .cargo/config.toml：目标与链接脚本
[build]
target = "riscv32imac-unknown-none-elf"

[target.riscv32imac-unknown-none-elf]
rustflags = ["-C", "link-arg=-T<路径>/esp32p4-lp/lp-link.x", "-C", "link-arg=--nmagic"]
```

自己的应用要自动编译 LP 固件时，在应用的 build script 里做同样的事：跑上面那条嵌套
`cargo`，把产物拷进 `OUT_DIR`，再 `cargo:rustc-env=LP_IMAGE_DIR=...`，源码里
`include_bytes!(concat!(env!("LP_IMAGE_DIR"), "/my-lp.elf"))`。

HP 侧加载：

```rust
lp.load_elf(include_bytes!("../my-lp.elf"))?;  // 复制 SHF_ALLOC 段
// 或者 lp.load(&flat_binary)?  // 已经拍平过的镜像
```

`LpCore::load` 也接受已经拍平的二进制，二者选一即可。库本身不含任何预编译固件。

## Flash 读写（`SPI1`）

[`flash::Flash`](../esp32p4-hal/src/flash.rs) 是 IDF 那套 flash 栈的移植，分层与 IDF 一一对应：

| 层 | IDF | 这里 |
|---|---|---|
| 请求切分、边界、cache 处理 | `esp_flash_api.c` | `Flash::read/write/erase_region/erase_chip` |
| 芯片语义（写使能、页编程、擦除、轮询状态） | `spi_flash_chip_generic.c` | 文件末尾的 `read_status`/`program_page`/`erase`/`wait_ready` |
| 一条线上命令 | `spi_flash_hal_common_command` | `command()` |
| pads、时钟、探测 | `esp_flash_spi_init.c` | `Flash::init` |

```rust
let flash = Flash::init(dp.SPI1);        // 探测：RDID → 容量 → 需要时清写保护
flash.info();                             // id / size / page / sector / block
flash.read(0xFFF000, &mut buffer);        // 24 位地址、单线读（0x03）
flash.write(0xFFF000, &data);             // 按页切分，每页前发 WREN，写完等 WIP
flash.erase_sector(0xFFF000);             // 4 KiB（0x20）
flash.erase_region(0xE00000, 0x10000);    // 对齐到块时用 64 KiB 块擦除（0xD8）
flash.erase_chip();                       // 0xC7
```

- **`SPI_MEM_CTRL` 是整件事的关键**：复位值里 `fdummy_rin`/`fdummy_wout`（bit 2/3）为 1，含义是
  “dummy/数据相由 MSPI 控制器**驱动**总线”。留着它们，数据相一个字节也动不了：用户模式
  `RDID` 在任何分频和采样沿下都返回 `f5 d5 75`、`FLASH_PP` 写不进任何字节、`FLASH_READ` 连
  缓冲区都不碰。每条命令前把 CTRL 写成 `仅 WP 高`（也就是 IDF 的
  `bootloader_flash_execute_command_common` 里 `ctrl.val = 0` 再加 WP），实测立刻变成
  `c8 40 19`；命令结束后把原值写回，控制器恢复 bootloader 留下的样子。
- **全片 32 MiB 都能读写（已实现）**：短命令（`0x03`/`0x02`/`0x20`/`0xD8`）带 24 位地址，
  只能到前 16 MiB；芯片另有 4 字节变体 **`0x13` 读 / `0x12` 页写 / `0x21` 扇区擦 / `0xDC` 块擦**，
  地址相 32 位。`opcode_for()` 按「这次传输的结尾是否越过 16 MiB」自动选，所以**跨界的一次突发也
  正确**。P4 rev≥1 还要在 `SPI_MEM_CACHE_FCTRL.SPI_MEM_CACHE_USR_ADDR_4BYTE`（SPI1+0x3C bit 1）
  声明地址相宽度——这正是 IDF `spimem_flash_ll_set_addr_bitlen()` 做的事，之前漏了它，所以最初
  用 `0x21`/`0xDC` 时芯片只收到 3 个地址字节、把 bootloader 擦了。
  上板实测（12 项全过）：`0x1FFF000` 读出主机的 `11 12 … 20`；从 `0xFFFFF0` 读 32 字节得到
  「低半区尾部 `FF` + 主机在 `0x1000000` 写的 `aa bb cc dd`」；在 `0x1EE0000` 写 300 字节后
  由主机 `espflash read-flash` 复核一致。
- **仍然停在 16 MiB 的两处（与驱动无关）**：
  ① **app 镜像**不能跨 16 MiB —— bootloader 用 ROM 的 `esp_rom_spiflash_read` 读段头，实测
  请求 `0x1FFF000` 返回的是 `0xFFF000` 的字节；`espflash` 也据此拒绝 >16 MB 的 app 分区。
  ② **cache 窗口**的取指/读仍按 3 字节地址：把 MMU entry 指到物理页 `0x1FF`，读回来是页
  `0xFF` 的内容。所以资源要么走本驱动的 4 字节命令（慢一点、要停 cache），要么放低 16 MiB。
- **不要用芯片的 4 字节"模式"（`0xB7`）**：它能进不能退（`0xE9` 实测无效），一旦发出而没退出，
  二级 bootloader 读不了自己的镜像（它仍发 3 字节），**必须掉电**才恢复——这条踩过两次。
  上面那套 4 字节 opcode 完全不需要碰这个粘滞状态。
- **那次误擦的教训保留在此**：用 `0x21`/`0xDC` 却只发 3 个地址字节时，芯片按 4 字节取数，
  相位错位，把 `0x0`–`0x10000` 的 bootloader 擦了。现在同一个 opcode 配上 32 位地址相就是
  正确行为——区别只在于 `opcode_for()` 与 `command()` 是否一致。
- **每次操作都停 L2 cache 并从 RAM 执行**（`cache::suspend` + `#[ramfunc]`）；数据经 64 字节
  栈缓冲区中转，所以可以传 `include_bytes!` 之类的 flash 内数据。
- **不做**：分区表、OTA、加密、擦除中途的 suspend/resume、四线/双线读（QE 协商）。
- **写保护**：`Flash::init` 只在状态寄存器里真有 BP 位时才调 `unlock()`（`WREN` + `WRSR 0`），
  与 `bootloader_flash_unlock` 同形。

实测（`flash` 示例，7 项全过）：`id 0xc84019`、32 MiB、page 256 / sector 4096 / block 65536；
扇区擦除后全 `0xFF`；300 字节跨页写 553 µs 读回逐字节相同、其后仍 `0xFF`；整 4 KiB 写
6.9 ms 读回完全相同；64 KiB 块擦除后读回全 `0xFF`；读 `0x10000` 拿到 app 镜像头
`e9 04 02 50`。**同一份数据用主机侧 `espflash read-flash 0xFFF000 0x180` 复核一致**。

> 历史：`1feae90` 里先用 ROM 的 `esp_rom_spiflash_*` 打通读写（那份实现已删除），它证明芯片、
> pads、时钟、命令相都是好的，只差上面那个 CTRL 位；`403cb14` 是 ROM 版本，`1feae90` 之前则是
> 自己驱动 MSPI 失败的一轮（`FLASH_RDID`/`FLASH_RDSR`/`FLASH_SE` 可用、数据相全废）。

## 板级调试须知

这一节是"板子上才看得出来"的东西，与具体外设无关。构建与日志的注意事项见
[构建与烧写](#构建与烧写)与 [USB Serial/JTAG](#usb-serialjtag)（`--release`、有没有读者、
`monitor --no-reset`、别脉冲 `RST_EN_USB_DEVICE`）。

- **跨复位取证只能放 LP SRAM 或常电域寄存器**：`0x4FFA0000`、`0x4FFADDC0` 连软复位都留不住，
  `.persist`（NOLOAD）会被引导器清零。要在 HP RAM 里放标记，地址得选在镜像之上、
  `0x4FFAB2C0`（二阶段 bootloader 的暂存区）之下 —— `0x4FF60000` 实测可用 —— 而且
  **必须 `cache::writeback`**：普通 store 只落在 L1 D-cache 里，睡眠/复位后读回的是 L2 里的
  旧内容。
- **"睡死"可以自救**：`LightSleep::keep_watchdog_running()` 加上 LP SRAM 里的轮次记录，能让
  睡死变成 3 s 后自己复位、下一次启动认出是哪一轮死的并跳过，全程不用按 BOOT+RST。

**不必做的事**（都试过或核对过，结论明确）：

- **flash deep power-down**：深睡已把 flash 的 LDO 通道关掉（`SLP_MEM_DBIAS[3]=0`），比 DPD
  更彻底；浅睡时代码还在 flash 里跑，本来也不能进 DPD。
- **`MEM_DSLP`（内存 deep-sleep 模式）**：只在"HP 域保电、内存保数据但不可访问"这一档有意
  义，而这一档就是 `keep_hp_domains()`；省下的漏电在 11 mA 的板级本底下量不出来。
- **GPIO 软隔离 / 睡眠态 pad 配置**：P4 rev≥3 不需要（IDF 未定义
  `SOC_GPIO_NEED_SOFT_ISOLATE_DURING_PD`）。
- **`PMU_RF_PWC.MSPI_PHY_XPD`**：它是 MPLL 的供电开关（IDF 在 `clk_ll_mpll_enable/disable`
  里成对操作），PSRAM/MPLL 路径已经置位，不需要 MPLL 的程序也不该为它多耗电。
