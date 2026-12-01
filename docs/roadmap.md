# ESP32-P4 HAL 驱动路线图

本文件回答三个问题：**已经实现了什么**、**还缺什么**、**按什么顺序补**。范围限定为
**非图形图像**功能（排除清单见[第 6 节](#6-非目标)）。判定标准只有一条：**没有它，就
写不出一份像样的固件**。新模块遵循 [`style-guide.md`](style-guide.md)（第 2、4、6、9、
11、13 节），骨架、所有权模型与验证流程和既有模块一致（见[第 5 节](#5-完成标准)）。

## 1. 现状

已实现且经过验证的模块，按「基础 → 通信 → 外设 → 系统」排列（`parlio` 目前只通过
编译与静态检查，上板结果待补）：

| 模块 | 文件 | 状态 |
|------|------|------|
| `time` / `delay` | [time.rs](../esp32p4-hal/src/time.rs) · [delay.rs](../esp32p4-hal/src/delay.rs) | 单调时钟、自旋延时、停核睡眠 |
| `clock` | [clock.rs](../esp32p4-hal/src/clock.rs) | ROOT_CLK 选源、各级分频、PLL_FxxM、LP 时钟、CPU 变频、CPLL/SPLL 模拟侧分频与标定 |
| `reset` / `system` / `startup` | [reset.rs](../esp32p4-hal/src/reset.rs) · [system.rs](../esp32p4-hal/src/system.rs) · [startup.rs](../esp32p4-hal/src/startup.rs) | 外设复位、软复位、复位原因、看门狗清理 |
| `timer` | [timer/mod.rs](../esp32p4-hal/src/timer/mod.rs) | TIMG0/1 四路计数器与两个 MWDT |
| `systimer` | [systimer.rs](../esp32p4-hal/src/systimer.rs) | COMP0/1/2 闹钟，中断可以按核接线 |
| `machine_timer` | [machine_timer.rs](../esp32p4-hal/src/machine_timer.rs) | 每核 CLINT 64 位比较器 + CLIC id 7 |
| `interrupt` | [interrupt.rs](../esp32p4-hal/src/interrupt.rs) | CLIC 线与矩阵、`claim`/`InterruptHandler`、级别抢占（`enable_preemption`）、`mintthresh` 阈值 |
| `gpio` | [gpio/](../esp32p4-hal/src/gpio) | 电气配置、四路中断、完整 HP 交换矩阵路由、IO MUX 功能表、ETM 事件与任务（`GPIO_EXT` 手写布局，限 GPIO0–GPIO7） |
| `cache` / `mmu` / `tcm` | [cache.rs](../esp32p4-hal/src/cache.rs) · [mmu.rs](../esp32p4-hal/src/mmu.rs) · [tcm.rs](../esp32p4-hal/src/tcm.rs) | cache 维护、外部内存映射、8 KB HP SPM 代码放置；内部 SRAM 的 ROM 数据窗口与 L2 cache 位置随 die 版本变化，`memory.x` 按版本给（见 [boot.md §3](boot.md)） |
| `efuse` | [efuse.rs](../esp32p4-hal/src/efuse.rs) | 只读：芯片/块版本、MAC、Flash/PSRAM 参数 |
| `psram` | [psram/](../esp32p4-hal/src/psram) | MPLL、MSPI、MMU 映射、250 MHz 总线、DQS + delayline 读窗口校准、分配器（仅 v3.0+） |
| `uart` | [uart.rs](../esp32p4-hal/src/uart.rs) | UART0–4 轮询 + 按源中断、流控、GPIO 矩阵路由、UHCI + GDMA 的 DMA 收发 |
| `i2c` | [i2c.rs](../esp32p4-hal/src/i2c.rs) · [lp/i2c.rs](../esp32p4-lp/src/lp/i2c.rs) | I2C0/1 主机与从机（7/10 位地址）；LP I2C 主机 |
| `spi` | [spi.rs](../esp32p4-hal/src/spi.rs) | SPI2/3 主机与从机：CPU 64 B 与 GDMA-AXI 的 DMA（含从机 `Wr_DMA`/`Rd_DMA`）、1/2/4/8 线数据阶段、帧（CMD/ADDR/DUMMY/DATA）、从机半双工共享缓冲与 QPI |
| `sdhost` | [sdhost.rs](../esp32p4-hal/src/sdhost.rs) | SD 卡识别、容量解码、1/4 位总线块读写、CMD6 高速模式（40 MHz）、CSD 写保护位 |
| `twai` | [twai.rs](../esp32p4-hal/src/twai.rs) | TWAI0/1/2 经典 CAN 2.0B（P4 无 CAN-FD） |
| `emac` / `net` | [emac/](../esp32p4-hal/src/emac) · [net.rs](../esp32p4-hal/src/net.rs) | RMII + MDIO + DMA，smoltcp 同步栈 |
| `usb` | [esp32p4-usb](../esp32p4-usb/) | OTG 设备/主机 DWC 驱动（slave、轮询；设备侧含等时端点，UAC 2.0 声卡在板上验证） |
| `usb_serial_jtag` | [usb_serial_jtag.rs](../esp32p4-hal/src/usb_serial_jtag.rs) | USB Serial/JTAG 控制台 |
| `adc` | [adc.rs](../esp32p4-hal/src/adc.rs) | ADC1/2 one-shot + 样式表扫描 + ADC1/2 连续采样（GDMA 环）+ IIR + 阈值监控 + ETM 启停（`START0`/`STOP0` 与阈值事件；`START0` 留下的启动条件要块复位才清） |
| `tsens` | [tsens.rs](../esp32p4-hal/src/tsens.rs) | LP_TSENS 温度传感器：读数与五档位、硬件采样率与阈值监测、ETM（`StartSample` 取一次样、`OverLimit` 事件） |
| `i2s` | [i2s.rs](../esp32p4-hal/src/i2s.rs) | 标准双槽/TDM + PDM 发送（PDM 接收未落地，见 2.1） |
| `parlio` | [parlio.rs](../esp32p4-hal/src/parlio.rs) | 通用并行 IO：1/2/4/8/16 位、XTAL/RC_FAST/PLL_F160M/pad 时钟与小数分频、GDMA-AXI 收发、软件/电平/脉冲接收模式、RX 超时；`TX_CS_CFG` 已补进寄存器表，驱动暂未暴露延迟配置。**待上板验证** |
| `apll` | [apll.rs](../esp32p4-hal/src/apll.rs) | 音频 PLL：系数搜索、regi2c、三步标定 |
| `ledc` / `rmt` / `pcnt` / `mcpwm` | [ledc.rs](../esp32p4-hal/src/ledc.rs) · [rmt.rs](../esp32p4-hal/src/rmt.rs) · [pcnt.rs](../esp32p4-hal/src/pcnt.rs) · [mcpwm.rs](../esp32p4-hal/src/mcpwm.rs) | PWM 家族全功能，RMT 通道 3/7 支持 GDMA，MCPWM 无剩余 |
| `etm` | [etm.rs](../esp32p4-hal/src/etm.rs) | SOC_ETM 50 通道事件/任务连接 |
| `dma` | [dma/](../esp32p4-hal/src/dma) | GDMA-AHB + GDMA-AXI：通道句柄、描述符链/环、mem2mem、突发宽度、硬件 CRC、加权仲裁（v3.0+）；DW_GDMA（`DMA`）：4 通道、LLI 块传输、mem2mem（它的 CSI/DSI/ISP 外设角色属第 6 节排除项，不做） |
| `multicore` | [multicore.rs](../esp32p4-hal/src/multicore.rs) | 双 HP 核启动（启动后清 core1 的 boot address，core1 运行期间照样能重新烧录）、跨核软中断（矩阵源 79/80 与 CLINT `msip`）、软件 Mutex、SPSC `Queue` |
| `spin` | [spin.rs](../esp32p4-hal/src/spin.rs) | 有界自旋助手 |

## 2. 缺口

### 2.1 已有驱动，但功能不全

| 模块 | 缺什么 | 前置 |
|------|--------|------|
| `sdhost` | SDIO（CMD52/53 + 卡中断）；MMC 8 位、卡检测/写保护引脚这两项暂不具备条件 | SDIO 需一块 SDIO 外设卡（卡槽里的存储卡不算：其 CSD 命令类 `0x5b5` 无 I/O 模式类，`CMD5` 也无 I/O 电压窗口；P4 自身没有 SDIO 从设备控制器）；8 位 MMC 需 8 位卡与走线，检测引脚需板上有该信号（CMD6 高速模式与 CSD 写保护位已完成；UHS-I 见[第 6 节](#6-非目标)） |
| `i2s` | PDM2PCM 接收（自发自收帧边界问题，需真麦克风/同步时钟验证） | — |
| `emac` | MII 接口（现只 RMII）、TX/RX 校验和卸载、PTP 时间戳 | — |
| `pmu` | 浅睡已打通（ESP32-P4 v3.2 上验证）。`HP_SLEEP`/`LP_SLEEP` 状态配置、**`HP_ACTIVE` 返回态配置**、唤醒源位图（RTC 定时器 TAR0/TAR1、LP 引脚）、唤醒/拒绝原因解码、入睡前切 XTAL、唤醒后按 `regi2c -> SPLL/CPLL -> ROOT_CLK` 顺序恢复、`#[ramfunc]` 的 `request_sleep`。关键坑：`SLP_WAKEUP_CNTL1.SLP_REJECT_EN` 必须为 1（否则唤醒源不被采样）；`HP_ACTIVE` 返回态不能留复位值（否则根时钟关、PLL 断电）。**深睡入口已实现但唤不醒**：DC-DC → 片内 LDO 的交接已按 IDF 实现并上板验证（不交接时芯片在入睡瞬间断电），之后芯片进入 `LP_SLEEP` 后再不返回，RTC 定时器与 RTC 看门狗都不响应；需要能在睡眠期间存活的观察者才能继续 | 深睡唤醒（需要观察者/PAU retention） |
| `usb` | 主机侧等时传输：驱动与示例已写（`IsoPipe`、`HCCHAR.EPTYPE_ISO`、按帧对齐），**待上板验证** | 需要一台带等时端点的设备（UAC 声卡/麦克风、UVC 摄像头）。设备侧等时已可用并验证过：UAC 2.0 声卡实测不丢包，但服务间隔不能小于 1 ms——核每 2 个微帧才收 1 包，125/250 µs 实测掉到一半/七成 |

### 2.2 完全没有驱动

**低功耗与 LP 域**（电池设备必需，也是 P4 上仅次于时钟树的复杂模块）：

| 模块 | PAC 块 | 备注 |
|------|--------|------|
| ~~LP 核（ULP RISC-V）~~ | `LP_SYS` / `LP_PERI` / `LP_INTR` | 已完成并在 v3.2 上验证（[`esp32p4-lp`](../esp32p4-lp/)）：加载、启动/停止、共享内存、信箱、LP GPIO |
| ~~LP 引脚模型~~ | `LP_IO_MUX` / `LP_GPIO` | 已完成：`LpPin` 模式/上下拉/迟滞/保持与 14 路矩阵输入、16 路输出选择，v3.2 上回读与边沿中断通过 |
| ~~LP UART / LP I2C / LP TIMER / LP WDT~~ | `LP_UART` / `LP_I2C0` / `LP_TIMER` / `LP_WDT` | 已完成（[`esp32p4-lp`](../esp32p4-lp/src/lp/)）：WDT、TIMER、UART（内部环回/矩阵/直连）通过，寄存器定义取自 PAC；I2C 驱动已写但未通，见 2.1 |
| ~~LP ADC~~ | `LP_ADC` | 已完成（[`esp32p4-lp`](../esp32p4-lp/src/lp/adc.rs)）：one-shot 与阈值监视唤醒（绝对/变化量），eFuse 初始码经 LP 侧 `regi2c` 写入；v3.2 上双向唤醒中断与解除监视通过，见 `lp_adc` 示例 |
| LP 语音与模拟前端 | `LP_I2S0` / `LP_TOUCH` | 尚无驱动；VAD 与 LP I2S 一起做 |
| 掉电检测 / PSDET / 模拟比较器 | `LP_ANA_PERI` | brownout 等 |
| ~~浅睡（PMU 状态机）~~ | `PMU` / `LP_TIMER` | 已完成并在 v3.2 上验证（[`pmu`](../esp32p4-hal/src/pmu.rs)）：定时器唤醒稳定返回，见 2.1 与 `light_sleep` 示例 |
| 深睡（`LP_SLEEP`） | `PMU` / `LP_TIMER` | 入口已实现，**唤醒未打通**：供电路径（DC-DC → 片内 LDO）已按其上板验证的时序实现，进入睡眠后芯片不再返回，见 2.1 与 `deep_sleep` 示例 |
| 睡眠寄存器备份 | `PAU` | 深睡若要“原地恢复”而不是复位，需要它 |
| TRNG | `LP_SYS`（RNG 寄存器） | 非独立外设块 |
| VAD（语音活动检测） | `LP_I2S0`（VAD 寄存器） | 属语音处理，不在图形图像排除范围内 |

**安全与加密**（TLS、安全启动的前提）：

| 模块 | PAC 块 |
|------|--------|
| AES（含 XTS_AES）、SHA | `AES` / `SHA` |
| RSA、DS、ECC、ECDSA、HMAC | `RSA` / `DS` / `ECC` / `ECDSA` / `HMAC` |
| key manager | `LP_HUK` |

**通信与存储**：

| 模块 | PAC 块 | 备注 |
|------|--------|------|
| I3C | `I3C_MST` / `I3C_SLV` | — |
| GPIO_SD | `GPIO_SD` | Sigma-Delta 调制 ×4 |
| BITSCRAMBLER | `BITSCRAMBLER` | 片外存储器数据扰码 |
| 运行时 Flash 读写 | `SPI0` / `SPI1` | 现在烧录完全依赖 `espflash` |
| eFuse 编程 | `EFUSE` | 现在只读 |

**DMA 与调试监测**：

| 模块 | PAC 块 | 备注 |
|------|--------|------|
| AXI_ICM | `AXI_ICM` | AXI 互连/QoS 配置 |
| ASSIST_DEBUG | `ASSIST_DEBUG` | 总线/栈/区域监控 |
| TRACE | `TRACE0` / `TRACE1` | RISC-V 追踪编码器 |
| PVT | `PVT` | 工艺/电压/温度监测 |

### 2.3 寄存器表/PAC 缺块，暂无法驱动

TRM 有专门章节，但 `esp32p4.yaml` 没有对应 peripheral，PAC 里没有寄存器块：

- **AXI 性能监测器**（TRM 第 23 章）：9 个监测端口、2 个监测单元。
- **权限控制 PMS/APM**（TRM 第 21 章）：机器/用户模式访问控制。

补法：直接往 `esp32p4.yaml` 加外设，再跑 `cargo xtask gen-pac`。LP 信箱控制器
（TRM 第 24 章）就是这样补上的，现在可用，见 [lp-core.md §5.2](lp-core.md#52-缺口)。
TRNG 与 VAD 不属于此类（寄存器分别在 `LP_SYS` 与 `LP_I2S0` 内，等 LP 引脚与
LP I2S 驱动落地即可）。

## 3. 关键依赖

- ~~**LP 核 bring-up**~~ → 已完成（`esp32p4-lp`）；后续 LP 外设与独立运行仍依赖 LP 引脚模型与 PMU 深睡。
- **LP 引脚模型** → 所有 LP 外设（LP UART/I2C/I2S/ADC/TIMER/TOUCH）与 VAD。
- ~~**AXI_DMA** → SPI 的 DMA、PARL_IO、AES/SHA 的 DMA 路径。~~ 已完成（`AxiDma`），
  SPI 与 PARL_IO 的 DMA 已用上，AES / SHA 需要各自的驱动。
- **UHCI** → UART0/1 高速收发。
- **PMU + PAU** → 低功耗与 LP 核的独立运行模式；协处理器模式只需 PMU 唤醒路径。
- **加密套件 + TRNG** → TLS 与安全启动。

## 4. 推荐节奏

| 阶段 | 内容 | 验收 |
|------|------|------|
| 0 | ~~eFuse / 芯片版本、MMU/cache 公共 API~~ | 已完成：`clock`/`psram` 不再需要手工参数 |
| 1 | ~~GPIO 信号矩阵 + GPIO 中断~~ | 已完成：引脚可路由到任一外设信号 |
| 2 | ~~UART（UART0–4）~~ | 已完成：回环示例通过 |
| 3 | ~~I2C（I2C0/1）~~ | 已完成：`i2c_scan` 示例通过 |
| 4 | ~~GDMA-AHB~~ | 已完成：mem2mem 逐字节校验通过 |
| 5 | ~~SPI/SD、ADC/TSENS、PWM 家族~~ | 已完成：各自示例通过 |
| 6 | ~~双 HP 核~~ | 已完成：`multicore` 示例跨核互踢与加锁计数通过；core 1 运行时的烧录问题也已解决（启动后清 core1 boot address） |
| 7 | ~~LP 核 bring-up（[lp-core.md](lp-core.md)）~~ | 已完成：`lp_core` 示例（心跳 + 信箱 ping-pong + LP GPIO 闪灯），v3.2 实机通过 |
| 8 | LP 引脚模型 | LP 外设可复用现有驱动 |
| 9 | 低功耗（PMU / LP WDT / brownout / PAU / LP 信箱） | 睡眠-唤醒示例 |
| 10 | 加密套件 + TRNG | TLS / 安全启动前提 |
| 11 | ~~AXI_DMA~~ → ~~SPI DMA~~ / ~~PARL_IO~~ / AES / SHA | SPI DMA、PARL_IO 已完成；AES / SHA 各自示例 |
| 12 | 调试与监测（TRACE / PVT / ASSIST_DEBUG / AXI_ICM / BITSCRAMBLER） | 按需补齐 |

阶段 0–6 完成后，HAL 具备「接串口就能调试、接按键就能交互」的最小闭环；7 先补 LP 核
bring-up，8–9 补齐 LP 外设与低功耗路径；10 起是安全与高速外设；11–12 按需求推进。

## 5. 完成标准

沿用 [`style-guide.md`](style-guide.md)：

- **骨架**（第 2 节）：owner 类型持有 PAC 外设，子部件各自持有句柄，宏生成重复类型；
  中断线归 owner，`unsafe fn steal()` 只给寄存器访问。
- **所有权与子句柄**（第 4 节）：`init`/`release`、`Deref` 到寄存器块（如 `ClockTree`）。
- **错误处理**（第 6 节）：`try_*` 返回 `Result`，无法恢复的配置错误用 `panic`。
- **宏约定**（第 9 节）：重复类型用宏生成，避免 trait/`dyn` 的实例分发。
- **验证**（第 11 节）：`cargo check --workspace`、`cargo clippy --workspace`、
  `cargo doc -p esp32p4-hal --no-deps`（无新断链）、`rustfmt --check` 全绿。
- **交付物**（第 13 节）：`src/<name>.rs` + `lib.rs` 注册 + 至少一个
  `esp32p4-examples` 示例 + README 对应小节。

## 6. 非目标

- 图形与图像：`LCD_CAM`、MIPI DSI/CSI、`JPEG`、`ISP`、`H264`、`PPA`、VDMA（TRM 第 7
  章）、2D-DMA（TRM 第 8 章）。
- 无线：ESP32-P4 没有 WiFi/蓝牙射频。
- I2C 从机的**双地址模式**：第二个地址字节被当作寄存器地址，要求 RAM 走 non-FIFO 直址
  访问；本仓库的从机只提供 FIFO 模型（`read` / `write`），10 位地址已经支持。
- 安全启动 / Flash 加密的完整流程：镜像布局见 [`boot.md`](boot.md)，相关 eFuse 编程排
  在第三档。
- **SD 卡的 UHS-I**（1.8 V 信号、SDR50/104）：要先把卡供电切到 1.8 V 再做电平切换，
  本板没有这条通路；驱动停在 3.3 V 的 CMD6 高速模式（40 MHz）就够用。
- **USB 主机的 TT**（高速 HUB 后面接 FS/LS 设备）：P4 的高速主机核不带拆分事务（寄存器
  表里没有 `HCSPLT`），这类设备接在高速 HUB 后面访问不到；FS/LS 设备走全速口，或把高速
  核配成 FS/LS-only（`UsbHostHs::new_fsls_only`），HS HUB 后面的 HS 设备照常可用。
- **任务调度器**（协作式或抢占式）：HAL 提供原语，不提供调度模型。`multicore` 给出
  `Mutex`、SPSC `Queue`、跨核 `signal`/msip 和三路 `SYSTIMER` 比较器，需要调度的程序
  用它自己搭（`embassy-executor`、`rtic` 或应用自带的 RTOS）。一旦 HAL 自己排任务，
  抢占、优先级、时间片这些会跟着来，那是内核而不是驱动层的事。
- **跨核数据 cache 维护**：两个 HP 核共享同一个 L1 D-cache（`L1CACHE_D` 一个时钟门控，
  `L1CACHE_I0/I1` 两个），所以核与核之间传递数据只需要 `Release`/`Acquire`，
  `multicore_queue` 用一百万条消息验证过。需要维护的只有 I-cache，而它只在"一个核写的
  字节被另一个核当指令取"时才用得上（动态补丁、LP 固件加载），目前没有这种用例；
  真要写代码给另一个核执行，用 `cache::suspend`/`resume` 兜底即可。
