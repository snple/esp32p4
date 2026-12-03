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
| `pmu` | [pmu.rs](../esp32p4-hal/src/pmu.rs) | HP 状态机浅睡 / 深睡 / 关域深睡：RTC 定时器（TAR0）与 LP 引脚唤醒、唤醒与拒绝原因解码、入睡前切 XTAL 并在唤醒后按 `regi2c → SPLL/CPLL → ROOT_CLK` 恢复；剩余功能与功耗项见 2.1 |

## 2. 缺口

### 2.1 已有驱动，但功能不全

| 模块 | 缺什么 | 前置 |
|------|--------|------|
| `sdhost` | SDIO（CMD52/53 + 卡中断）；MMC 8 位、卡检测/写保护引脚这两项暂不具备条件 | SDIO 需一块 SDIO 外设卡（卡槽里的存储卡不算：其 CSD 命令类 `0x5b5` 无 I/O 模式类，`CMD5` 也无 I/O 电压窗口；P4 自身没有 SDIO 从设备控制器）；8 位 MMC 需 8 位卡与走线，检测引脚需板上有该信号（CMD6 高速模式与 CSD 写保护位已完成；UHS-I 见[第 6 节](#6-非目标)） |
| `i2s` | PDM2PCM 接收（自发自收帧边界问题，需真麦克风/同步时钟验证） | — |
| `emac` | MII 接口（现只 RMII）、TX/RX 校验和卸载、PTP 时间戳 | — |
| `pmu` | 浅睡与深睡均已打通（ESP32-P4 v3.2 上验证）。`HP_SLEEP`/`LP_SLEEP` 状态配置、**`HP_ACTIVE` 返回态配置**、唤醒源位图（RTC 定时器 TAR0、LP 引脚 `EXT_IO`）、唤醒/拒绝原因解码、入睡前切 XTAL、唤醒后按 `regi2c -> SPLL/CPLL -> ROOT_CLK` 顺序恢复、`#[ramfunc]` 的入睡路径。关键坑（全部上板定位）：①`SLP_WAKEUP_CNTL1.SLP_REJECT_EN` 必须为 1，否则唤醒源不被采样；②`HP_ACTIVE` 返回态不能留复位值；③`PMU_POWER_PD_*_CNTL` 的 force 位复位值全 1（板上 `0x1c`），启动时必须清掉；④`LP_FAST_CLK` 复位接晶振，深睡要先把 mux 切到 RC_FAST；⑤启动时补 IDF `rtc_clk_init` 的 **“Switch to DCDC”**（`PMU_DCM_CTRL.ON_REQ` 是写触发、复位不置位；先摘出反馈分压器、等 1 ms、`LP_FIB_SEL=0xEF`、再放回）；⑥入睡的最后几步必须从 RAM 执行。**⑦也是“关域必卡死”的真正根因：`PMU_POWER_WAIT_TIMER0/1`、`PMU_POWER_CK_WAIT_CNTL`、`SLP_WAKEUP_CNTL3/5/7` 里的等待值是“时间”而不是“周期数”，必须用 μs 常数乘实际 LP 快/慢时钟频率换算（IDF `PMU_SLEEP_MC_DEFAULT` + `pmu_sleep_param_config_default`）。按手册写死的周期数会让数字电源上电等待只有 32 而正确值是 437（本人实测转储对比），状态机因此走不完 `HP_ACTIVE→HP_SLEEP`：`current_st=2`、`active_switch_sleep_end` 永不置位；修好后深睡可关 `PD_TOP`/`PD_CNNT`/`PD_HP_MEM`/`PD_HP_CPU`/LP 外设域并正常定时唤醒（`wake cause 0x2000`、复位原因 `0x05`），浅睡关 `PD_CNNT` 也恢复正常。已上板排除：DC-DC 握手、`DIG_CPU_STALL`、`SLEEP_PRT_SEL`、睡眠期保 HP 调压器、串口排空、不初始化控制台、core 1 parked、pad hold。板级供电（`VDD_LDO`/`VDD_DCDCC`/`VDD_LP`/`VDD_ANA` 均 3.3 V、DCDC 为 MP1605 VREF 0.6 V、200k/200k 分压）经万用表核对正常，与故障无关 | 深睡期间不暂停 RWDT（否则卡死无自救）；`DeepSleep::keep_hp_domains()` 仅在需要保域时使用 |
| `usb` | 主机侧等时传输：驱动与示例已写（`IsoPipe`、`HCCHAR.EPTYPE_ISO`、按帧对齐），**待上板验证** | 需要一台带等时端点的设备（UAC 声卡/麦克风、UVC 摄像头）。设备侧等时已可用并验证过：UAC 2.0 声卡实测不丢包，但服务间隔不能小于 1 ms——核每 2 个微帧才收 1 包，125/250 µs 实测掉到一半/七成 |

**`pmu` 未完成部分**。睡眠路径（浅睡 / 深睡 / 关域）已通，下面是还没做的功能与功耗项，
按优先级排列；根因与已排除项见上表 `pmu` 条目。

| 优先级 | 项目 | 现状 | 影响 / 前置 |
|--------|------|------|-------------|
| P0 | 深睡电流实测 | **已量（USB 5 V 进线）**：上电 38 mA（醒）→ 11 mA（睡）→ 周期变化；睡眠态稳定在 **11 mA**。芯片本身是几十 µA 量级，这 11 mA 由板级器件主导（电源 LED、3.3 V LDO 静态、封装内 PSRAM 的片内 LDO、SD 卡与音频 codec 的待机、USB PHY），需逐项拆解才能给芯片归因。**测量前提**：拔掉控制台并停掉主机会自己打开 `ttyACM` 的服务（ModemManager 会打开端口→`rst:0x17` 复位芯片，实测会把 40 s 睡眠量成 20 s）；长窗口可用 `sleep_current` 把 `SLEEP_US` 设成 1 小时，读数即纯睡眠态 | 拆解顺序：拔 SD 卡 → 断 codec 供电 → 去掉/量电源 LED → 断 3V3 串表量芯片单独电流 |
| P0 | 关域路径回归矩阵 | ✅ 已闭合：定时器 comparator 0 / comparator 1 单独唤醒、`TIMER0`+`EXT_IO` 组合、关域浅睡、RWDT 兜底（`rst=0x10`），以及**真正被 LP 引脚触发**的唤醒（`lp_pin_wake`：HP 侧把 LP GPIO8 配成输出并 arm `EXT_IO` 高电平，LP 镜像在睡眠中把它拉高，唤醒 `wake cause 0x1000`、`pins_woken() == 0x100`，无需跳线；用 8 号脚是因为 `EXT_IO` 的位图现在是 `u16`，高位脚要一起验） | — |
| P2 | HP UART 唤醒 | ✅ **已上板闭合**（示例 `uart_wake`）：`UartN::set_wakeup_edges(n)` 写 `UART_SLEEP_CONF2.ACTIVE_THRESHOLD`（HP 实例有 6 个边沿的偏移）并打开 `LP_AON_CLKRST.HP_CLK_CTRL.HP_PAD_UARTn_SLP_CLK_EN`，唤醒源是 `Wakeup::HP_UART0..4`；`HP_SLEEP_HU_SYS_CNTL.UART_WAKEUP_EN` 本来就在驱动的浅睡/深睡预设里（IDF 同）。**只对浅睡有效** —— UART 在 `PD_TOP` 里，深睡掉电（IDF `esp_pmu.h` 对同一个位标注 “light sleep only”）。实测：`wake cause 0x100`、约 400 ms 醒来、`UART_INT_RAW.WAKEUP` = 1、LP 镜像记到 325 个边沿，timer（`0x2000`）没有介入。边沿源：LP 核驱动 LP pad GPIO4，板上 **GPIO4–GPIO5 短接**，GPIO5 作为普通 HP 输入经 GPIO 矩阵接进 `UART0_RXD`。**三个上板才发现的坑**：①同一个 pad 不能既由 LP 矩阵驱动又让 HP 读——`LP_PAD_MUX_SEL` 一旦选中 LP 矩阵，该 pad 的输入就不再进 HP GPIO 输入寄存器，必须用短接的**另一个** pad；②`GPIO_FUNCn_IN_SEL_CFG` 是 **1 基**的（信号 `n` 在 `0x15c + 4*(n-1)`，`InputSignal` 的值就是 `n`），写错一格会静默路由到别的信号；③LP 侧的 `OUT_W1TC` 在 `LP_GPIO + 0x10`，`+0x0c` 是 `OUT_W1TS`，`+0x08` 是普通 `OUT` 寄存器——用 0x08 当 W1TC 时 pad 只会被拉高一次。本板 GPIO2–GPIO3 那对短接被 I2C 上拉钉在高电平（GPIO3 恒高、GPIO2 驱动也拉不低），GPIO7–GPIO8 与 GPIO14–GPIO15 可用（后两者是 LP UART 默认脚） | — |
| P1 | `LP_SLEEP` / `HP_SLEEP` 振荡器掉电 | ✅ 已做：`LP_SLEEP` 全部关断（IDF 同），`HP_SLEEP` 只留 `FOSC`+`LPPLL`，且当 `LP_SLOW_CLK` 选 `XTAL32K` 时自动保留该振荡器 | 深睡时不再给三路振荡器供电 |
| P1 | `SLP_MEM_DBIAS`（flash LDO 通道） | ✅ 深睡改为 0（IDF 值），flash 在睡眠中断电、ROM 唤醒时重新上电；浅睡仍保留 | 已上板验证深睡唤醒正常 |
| P1 | GPIO 隔离 / 睡眠态 pad | **P4 rev≥3 不需要**：IDF 的 `SOC_GPIO_SUPPORT_HOLD_SINGLE_IO_IN_DSLP=1` 且未定义 `SOC_GPIO_NEED_SOFT_ISOLATE_DURING_PD`，深睡路径直接跳过软隔离 | 若在 rev<3 上工作则需补；本板不用做 |
| P2 | 按域保电（替代全保/全关）| ✅ **API 完成、掩码已验证、唤醒回归通过；单域“保住了什么”仍未独立观测**：`DeepSleep::keeping(Keep)` 用位掩码选域（`PD_TOP`/`PD_CNNT`/`PD_HP_MEM`/`PD_HP_CPU`/`LP_PERIPHERALS`），`Keep::NONE` 全关、`Keep::ALL` 全保；`keep_hp_domains()` = `Keep::ALL`，`with_lp_peripherals()` = 加上 `LP_PERIPHERALS`，老调用点行为不变。**验证方式**：唤醒后回读 `PMU_HP_SLEEP_DIG_POWER`（常电域，跨深睡保留），`Keep::PD_HP_MEM` → `0xe0000000`（TOP/CNNT/CPU 关、MEM 与转换器开），`Keep::NONE` → `0xe0a00000`（全关）、`Keep::ALL` → `0x0`；三种掩码都能被 `TIMER0` 唤醒（`cause 0x2000`）。**顺手修掉一个我自己引入的回归**：重构时把 `HP_SLEEP_DCDC_SWITCH_PD_EN` 的极性写反了（保域时反而关转换器），上面的 `0x0` 就是修好后的读数。**两次失败的观测尝试**（都写进了结论，示例未保留）：①“USB 口在睡眠中是否仍枚举”不成立 —— 功能时钟被 `hp_sleep_icg_hp_func=0` 统一门控，与域是否掉电无关；②“RAM 里写标记看是否留存”不成立 —— 试过 `0x4FFA0000`（RAM 区内未分配）和 `0x4FFADD C0`（linker 区末与引导器暂存区之间的缝）都**连纯软件复位都留不住**（读回的是引导流程写进去的代码字节），说明这两处都被引导链用过；`.persist`（NOLOAD 段）也不行：ld 会把它并进一个 `filesz=0` 的 `PT_LOAD`，引导器按 `memsz-filesz` 清零。下一步：用 LP 镜像在睡眠中采样 PMU 的电源状态寄存器（`lp_sleep_watch` 已有这个能力），或上电流表。**浅睡侧按域选择仍有意义**：`PD_CNNT` 可以单独关，`PD_TOP` 不行（代码在 flash 里，掉电后无法原地返回），LP 外设域按 TRM 只能在 `HP_SLEEP↔LP_SLEEP` 切换 | — |
| ~~P2 拒绝睡眠（reject）掩码~~ | ✅ **已上板验证**：`LightSleep::rejecting(sources)` 写 `SLP_WAKEUP_CNTL1.SLEEP_REJECT_ENA`，请求被拒时 `light_sleep` 返回空掩码、`reject_cause()` 指出源。示例 `light_sleep_reject` 用 `EXT_IO` 做源——它是**电平**比较器，把 LP pad GPIO0 配成低电平输出、同时按低电平 arm，请求发出时该源已经成立，于是同一个物理条件给出 A/B：不加拒绝掩码 → 睡眠立即结束（`wake cause 0x1000`）；加 `rejecting(EXT_IO)` → `last_sleep_interrupt()` 只置拒绝位（`0x4000_4000`，bit31 清零）、`reject_cause()` = `0x1000`、返回空掩码；pad 拉高后同一掩码完全不影响一次 100 ms 定时睡眠。**顺手修掉一处语义错误**：此前被拒时把 `SLP_WAKEUP_STATUS0` 原样返回，而该寄存器是**锁存**的，里面还留着上一轮唤醒的位（实测被拒时返回 `0x3000`，其中只有 `0x1000` 属于本次），现在按“结束等待的中断位”判定拒绝并返回空掩码。新增 `Pmu::last_sleep_interrupt()`（`PMU_INT_RAW`：bit31 唤醒 / bit30 拒绝）用于区分“真睡了又醒”与“根本没睡”。**测量坑**：`delay::micros()` 读 HP 机器定时器，浅睡期间不走，用它量睡眠只会得到几百 µs 的进出开销；要用 `Pmu::timer_ticks()`（LP 定时器，常电域）计时 | 深睡不做——深睡入口不返回，被拒会让核永久停在那里 |
| ~~P2 RTC 定时器 comparator 1~~ | ✅ `wakeup_timer1` / `wakeup_timer1_ticks` / `cancel_timer1`，上板 `Wakeup::TIMER1`（`wake 0x40000`）可唤醒关域深睡 | — |
| ~~P2 LP 核协作~~ | ✅ 两个方向都通了：HP→LP 是 `Pmu::wakeup_lp_core(sources)`，LP→HP 是 `esp32p4_lp::lp::pmu::trigger_hp()`（写 `PMU_HP_LP_CPU_COMM.LP_TRIGGER_HP`，bit 30 写触发），对应 HP 侧的 `Wakeup::LP_CORE_WAKEUP`（`PMU_LP_CORE_WAKEUP_HP_EN` = `SLP_WAKEUP_CNTL2[1]`，与 IDF `pmu_bit_defs.h` 一致）。示例 `deep_sleep_lp_wake`：HP 只arm `0x2`、无定时器无引脚，LP 镜像等 500 ms 后触发，上板 `wake cause 0x2`、`reset Some(CoreUsbUart)`、LP 侧记到 68000 ticks | 两个坑：①请求会把唤醒状态清掉（`arm()` 清 `HP_INT_CLR`），早于请求的触发会被丢弃，所以镜像要等 HP 在入睡前放开的 `arg0`；②`LP_TIMER` 在常电域里，睡眠中不保留 LP 外设域也照常计数 |
| P2 | LP 核自睡 / 互相唤醒 | ✅ **已上板闭合**（示例 `lp_self_sleep`）：LP 镜像自己写 `PMU_LP_CPU_PWR1.SLEEP_REQ` 入睡，HP 侧用 `Pmu::trigger_lp_core()`（写 `PMU_HP_LP_CPU_COMM.HP_TRIGGER_LP`）把它叫回来，配 `Pmu::wakeup_lp_core(Wakeup::HP_CORE)` 使能该源。实测：入睡后心跳冻结在 40、状态 `Sleeping`；触发后 `boots 1 → 2`、状态回到 `Running`。**三个必须知道的语义**：①**唤醒是重启不是续跑** —— LP 核从入口重新执行（`slot4` 的启动计数 +1，局部变量清零），这正是它能替代 wake stub 的原因；②入睡请求是**异步**的，写下去之后还会再执行几条指令才停，所以请求前要留时间让状态写入落地（posted store + fence + 空转），请求后不能再发布任何东西；③`LpCore::start()` 默认使能 HP 触发源，**如果不清掉（`wakeup_lp_core(Wakeup::empty())`），核在请求入睡后会立刻被它唤醒**，看起来像“没睡成” | — |
| P2 | pad 唤醒（深睡 / 浅睡） | ✅ **两条路都闭合了，各有一个示例**。TRM 第 11 章「GPIO 唤醒」把它们分得很清楚：**HP GPIO 唤醒**（`GPIO_PINn.WAKEUP_ENABLE` + `INT_TYPE` 4/5，管脚 0–54）只在 HP 被门控时可用，只能结束**浅睡**；**LP GPIO 唤醒**（`LP_GPIO_PINn.WAKEUP_ENABLE` + `INT_TYPE` 1–5，管脚 0–15）边沿/电平都支持，是**深睡**的那条路。驱动对应 `Pmu::wakeup_gpio(pins: u64, high: u64)` 与 `Pmu::wakeup_lp_gpio(pins: u16, trigger)`。**①深睡 `Wakeup::LP_GPIO`（示例 `lp_gpio_wake`）**：`wake cause 0x200`、`LP_GPIO.status` = `0x100`，连续多轮都是 pad 的上升沿结束睡眠，timer（`0x2000`）从未介入。**此前三轮失败的根因找到了：只置了 `WAKEUP_ENABLE`，`INT_TYPE` 还是 0** —— TRM 写明 0 表示「无条件」，检测器等于没开；那几次实验正是用 `lp_gpio::arm_wakeup_output`（它只为 `EXT_IO` 比较器置 enable 位）之后就 arm 了 `LP_GPIO`。TRM 还要求「LP 外设域不掉电」，所以示例用 `DeepSleep::with_lp_peripherals()`；**对照实验**：不带它（`LP_SLEEP_LP_DIG_POWER` 回读 `0x80000000`，域确实关了）也照样被 pad 唤醒，TRM 解释不了这一点，驱动不依赖它、只按文档写。状态在 `LP_GPIO.status`（`lp_gpio::wakeup_status()`）。**②浅睡 `Wakeup::HP_GPIO`（示例 `gpio_wake`）**：LP 核驱动 GPIO4、板上 GPIO4–GPIO5 短接，GPIO5 作普通 HP 输入，`wakeup_gpio(1<<5, 1<<5)` 后 `wake cause 0x4`、`GPIO_STATUS` = `0x20`，timer 未介入。**坑**：检测器用的是 LP IO 时钟（IDF `rtc_io_ll.h` 的注释：HP 侧这条也靠它采样），而它复位后是关的 —— `wakeup_gpio`/`wakeup_lp_gpio` 都会先打开 `LP_PERI` 的 LP IOMUX 时钟与 `LP_GPIO.clk_en`。**状态寄存器不是同一个**：LP 路径报在 `LP_GPIO.status`，HP 路径报在 HP GPIO 的 `GPIO_STATUS`（`Pin::interrupt_status()`，位号就是管脚号），两条路 arm 前都会把各自的锁存清掉。仍只有位定义的是 `TOUCH`/`ETM`/`EMAC_PMT`/`EMAC_LPI`/`BROWNOUT`/`VBAT_UNDERVOLTAGE` | 其余几个要各自的外设驱动先存在 |
| P2 | LP UART 深睡唤醒 | ❌ **结论：这个唤醒源在本芯片上做不出来**。做了三轮上板实验，第三次把变量全部排干净：①LP 镜像在 LP 侧 `LpUart::new_direct(14, 15)` 把 RXD 配到 GPIO15 直连脚，本板 GPIO14–GPIO15 短接；②阈值 `set_wakeup_edges(10)`，唤醒后回读 `sleep_conf2 = 0x14200a`（低 10 位正是 10）；③边沿放慢到 60 ms 一个、共 125 个，并在每次翻转后读空 RX FIFO（`STATUS` 的 FIFO 计数为 0，排除“FIFO 满导致停摆”）；④LP 核确实在跑（`LpShared` 记到 125 个边沿）。结果：`LP_UART.INT_RAW` 一直是 `0x83`（RXFIFO_FULL/FRAME_ERR），**bit19 WAKEUP 从头到尾没置位**，每次都靠 `Wakeup::TIMER0` 兜底返回（`cause 0x2000`）。同一块板上 HP UART 的同类计数器在浅睡里是好的（见上一条），所以不是“这类计数器整体不可用”，而是 **LP UART 的活跃边沿计数器不产生唤醒请求**；最可能的解释是它只在端口自身的时钟门控睡眠态下工作，而“保电以接收数据”与“门控以计数”互斥。**结论**：不加这个 API（试过的 `LpUart::set_wakeup_edges` 未保留），深睡唤醒继续用 `EXT_IO` / `LP_CORE_WAKEUP` / `TIMER0`。若以后要再查，方向是 LP UART 是否有与 `HP_PAD_UARTn_SLP_CLK_EN` 对应的 LP 侧睡眠时钟，或者查 `LP_UART` 在 `LP_SLEEP` 下的时钟源 | — |

| ~~P3 睡眠唤醒桩（wake stub）~~ | **不做了，已删除（实现曾上板通过）**：P4 的 ROM 没有 IDF 那套 stub 钩子（`ESP_ROM_SUPPORT_DEEP_SLEEP_WAKEUP_STUB` 未定义，也没有 `esp_rom_set_rtc_wake_addr`），但复位向量可选——`LP_AON_CLKRST.HPCPU_RESET_CTRL0`(0x5011_1014) bit 15 为 1 从 ROM `0x4FC00000` 起跑，为 0 从 LP SRAM `0x5010_8000` 起跑（TRM 11.63，**地址硬件写死不可配**）。据此做过一版：324 字节 rv32ima 镜像（计数 + `(op,addr,value)` 表解释器，可在桩里重新装 RTC 定时器再睡）、`install`/`install_sleeping`/`disarm`、示例与可复现构建（汇编清单 + `cargo xtask stub-image`），上板实测唤醒后从 `0x50108000` 起跑、多轮再睡、`wake cause 0x2000`。**删除理由**：① 需求被 LP 核完全覆盖且 LP 核更强——睡眠期间就能跑完整程序、够得着 LP 外设与共享内存，而桩只有几百字节汇编、无栈、不能碰 flash；② 桩独有的能力只是“HP 已被唤醒但先别启动”，而用 LP 核时 HP 本就不该是唤醒目标（同一张唤醒源位图也能唤醒 LP 核，TRM 15.4.2.2）；③ 两者抢同一个入口：桩地址硬件固定 `0x50108000`，LP 镜像基址虽可配（`LP_SYS.LP_CORE_BOOT_ADDR` 是 32 位 RW，三种启动模式均上板验证），但 `LpCore::prepare_load` 会清零整块 32 KB LP SRAM，共存得先重排布局、再定义 HP/LP 同时活着时的 PMU 写协议；④ 桩的“再睡”没有看门狗兜底（定时器算错就停在 `park`，需断电）、也不做 cache 回写与关晶振，只适用于“域刚上电、一行 flash 代码没跑过”这一种情形。**保留的事实**：深睡唤醒=核复位（原地恢复要等 PAU）、LP SRAM 入口 `0x50108000`、以及上面那条复位向量位。需要时从 git 历史取回（`fc99555` `a86c753` `1b64b29` `47cb3ad` `09ae0b9`） | — |
| ~~flash deep power-down~~ | **不需要**：深睡已把 flash 的 LDO 通道关掉（`SLP_MEM_DBIAS[3]=0`），flash 直接断电，比 DPD 更彻底；浅睡保留供电、代码还在 flash 里执行，也不能进 DPD | — |
| ~~P2 封装内 PSRAM 的片内 LDO~~ | ✅ 深睡关、下次启动开：通道 2 对应 `PMU_EXT_LDO_P1_0P1A`（0x1d0，`xpd` = bit 8）。IDF 的 `ldo_ll_enable` 里 unit→寄存器是重排过的（`index_array = {0,3,1,4}`），`LDO_ID2UNIT(2)` = unit 1 → 索引 3，正是这一块；该通道同时供 MPLL。`Pmu::deep_sleep` 在 cache 回写之后清 `xpd` 并在 `LP_STORE8[1]` 留标记，`Pmu::init` 见到标记就把 `xpd` 置回（电压/owner/延时都留在常电域里，只需补这一位）。上板实测：唤醒后 `rail boot 0x40200080`（`xpd`=0）→ `init` 后 `0x40200180`，PSRAM 初始化 32 MiB、16 KiB 读回 0 错 | 早先「关掉后板子不响应」是那次烧录没成功的误判，与这一位无关 |
| P3 | PVT 自动 DBIAS | ✅ **接管序列已实现（`Pvt::enable_auto_dbias`），本板上按设计拒绝**：按 IDF 的顺序补全 ①`pvt_dig_dbias_init`（`PMU_HP_ACTIVE_HP_REGULATOR0` 脉冲 `DIG_DBIAS_INIT`、清 `DIG_REGULATOR0_DBIAS_SEL`）；②新增的**易漏一步**：`regi2c` 里 `I2C_BIAS` 寄存器的 `DREG_1P1`(bit7:4) 与 `DREG_1P1_PVT`(bit3:0) 都要写 12（IDF 在 `pmu_init` 里紧跟 PVT 初始化之后写，漏掉会让环路基准不对）；③`pvt_ctrl_config`（`REF_160M`/`PVT_SYS`/`PERI_CLK_CTRL24/25` 时钟与分频、`RST_EN_PVT_PERI_GROUP4` 软复位、`MONITOR_CLK_PVT_EN`、`MONITOR_EN`）；④`pvt_auto_dbias_config`（EDG_MODE=1、DELAY_LIMIT 160/153（rev≥3）/164/157、CHANNEL0/1_SEL=49/53、CHANNEL0/1/2_CFG、CMD0/1/2=0x24/0x5/0x427、TARGET=0xffff、HP/LP gap 由 eFuse `LP_DCDC_DBIAS_VOL_GAP` 按 IDF 公式算出，新增 `Efuse::lp_dcdc_dbias_vol_gap()`）。**本板上板结果与结论**：本板 HP 域由外部 DC-DC 供电（`Pmu::init` 的 `switch_to_dcdc`），因此**内部 HP 稳压器是关着的**（读回 `HP_ACTIVE_HP_REGULATOR0 = 0xc6637ff0`，bit18 `XPD=0`、bit27..31 `DIG_DBIAS=24`、bit14 `DBIAS_SEL=1`）。环路调的就是这只稳压器，所以它调不到任何东西：`HP_DBIAS_VOL`（只读，表示稳压器当前电压）在 100 ms 内从 24 爬到 31（量程上限）并卡住，而实际供电轨没变。因此 `enable_auto_dbias` 会检查 `XPD`，为 0 时返回 `AutoDbiasError::InternalRegulatorOff` 而**不动任何寄存器**；完整序列仍可通过 `enable_auto_dbias_unchecked` 执行（本板实测：`source Pvt`、`timer on`、bias 卡在 31），`disable_auto_dbias` 会停表并把控制权交回软件。配套示例 `pvt_dbias` 同时验证了“接管状态下核心算得对”：4096 项整数闭式校验 + 16 KB 内存拷贝比对通过，之后深睡定时唤醒照常。**未验证**：内部稳压器供电时的收敛行为（本板做不到，需要改板或改供电配置） | 若要真正跑通，需要在内部 LDO 供电的配置下测（`switch_to_dcdc` 不做），并确认 `HP_DBIAS_VOL` 稳定在 24~30 |
| ~~P3 内存 deep-sleep 模式（`MEM_DSLP`）~~ | **不做**：它只在"HP 域保电、内存保数据但不可访问"这一档有意义，而这一档就是 `keep_hp_domains()`；本板睡眠电流由板级器件主导（11 mA），省下的漏电用现有手段量不出来，加了也没法验证对错 | — |
| P3 | 等待周期的时钟校准 | ✅ **定时器换算已校准**（`ClockTree::calibrate_lp_slow`，`light_sleep`/`deep_sleep` 示例启动时调用）：`Pmu::wakeup_timer*` 改用 `timer_hz()`（实测值），状态机的等待周期仍用 `slow_hz()`（标称值）。上板：请求 2 s 浅睡，校准前实测 2.4–2.6 s，校准后 **2.00–2.02 s**；`timer_hz` = 113.7 kHz（多次 113 651–113 849），状态机仍 136 kHz。**历史**：：用 TIMG0 的 `RTC_CALI` 单元（`HP_SYS_CLKRST.peri_clk_ctrl21` 选源 + `TIMG0.RTCCALICFG/1/2`，参比是主晶振，不需要 32 kHz 晶振，IDF `port/esp32p4/rtc_time.c` 同一套）量到本板 `LP_SLOW_CLK` = **113 780 Hz**（标称 136 kHz，**-16 %**）、`LP_FAST_CLK` = **16 789 087 Hz**（标称 17.5 MHz，-4 %）。直接后果：`wakeup_timer(2 s)` 实测睡 **2.4–2.6 s**（+20~30 %）——定时睡眠的绝对时长一直是偏的 | 曾经把实测值同时喂给 `lp_slow_hz()`/`lp_fast_hz()`（即状态机等待也一起缩短 -16 %）后浅睡**挂住**，原因未定位，那条路已回退；现在只改定时器换算，功能稳定。状态机等待为何不能跟着改，仍是未解项。**已把范围收窄到三个寄存器**：`program_wait_cycles` 里只有三处用慢时钟换算——`SLP_WAKEUP_CNTL3` 的 `MIN_SLP_VAL`（450 µs：61→51 cycles）、`SLP_WAKEUP_CNTL5` 的 `LP_ANA_WAIT`（154 µs：20→17，还有 8 位 target + 2 位 shift 的编码）、`SLP_WAKEUP_CNTL7` 的 `ANA_WAIT`（260 µs：35→29）；其余（`POWER_WAIT_TIMER0/1`、`POWER_CK_WAIT_CNTL`）用快时钟，只变 -4 %。**一个可检验的解释**：现在这套标称值让每个等待都比"正确值"宽 20 %（136/113.7），一直能用正是因为这点余量；换成真值后某个等待不再满足硬件的最小/相对要求。**bisect 结论：`program_wait_cycles` 洗清嫌疑**。四组单变量（`MIN_SLP_VAL` 61→51、`LP_ANA_WAIT` 20→17、`ANA_WAIT` 35→29、快时钟侧）各自 5/5 返回；两两组合（min_slp+lp_ana、min_slp+ana、lp_ana+ana）与**三者同时**（stage 7）也都 5/5 返回，最后打印 `all stages survived`。所以当初"把实测值喂给 `lp_slow_hz()`/`lp_fast_hz()` 就挂"**不是等待周期造成的**。真正剩下的差异是那次实验里 `calibrate_lp_clocks` 还测了 RC_FAST，为此写 `PMU_HP_SLEEP_LP_CK_POWER.XPD_FOSC_CLK`——而这是**`HP_SLEEP` 状态预设寄存器**，状态机在入睡/唤醒时按它配置振荡器，运行期改它等于改预设。这与事实一致：现在的 `calibrate_lp_slow` 完全不碰该寄存器（`RC_SLOW` 常开），所以一直稳定。**结论**：慢时钟校准（已发布，`timer_hz()`）安全；若以后要校准 `LP_FAST_CLK`，必须避开写 `HP_SLEEP_LP_CK_POWER`——例如先读回原值、测完写回，或干脆用别的参考源 ||

**深睡逃逸路径（新增结论）**：RTC 看门狗在这块板的深睡里**从未观察到触发**，而且已排查出两处编程错误：①`LP_WDT.CONFIG0[30:28]` 的 stage0 动作应为 **3 = RESET_SYSTEM**，示例里一直写的 4 其实是 `RESET_RTC`；②`CONFIG1` 的 hold 值是 `目标 tick 数 >> (1 + EFUSE_WDT_DELAY_SEL)`（TRM：`startup_timeout = value × 2^(sel+1)`，本 die 读 `RD_REPEAT_DATA2` 得 sel = 0），直接写 tick 数会让超时变成两倍。两处都修好后重测：3 s 超时、**只 arm 看门狗、不 arm 任何唤醒源**，8 s 后板子仍未复位（对照组：arm `TIMER0` 的深睡 6 s 内必定回来，说明“设备重新出现”这个判据有效）。结论：**深睡实验的兜底一律用 `Wakeup::TIMER0`**（已验证），不要把 `DeepSleep::keep_watchdog_running()` 当保命手段；下一步若要查，方向是 LP WDT 在深睡里靠哪个时钟（`LP_DYN_SLOW_CLK` 是否真的喂到它）、以及 `LP_SLEEP_LP_DIG_POWER`/`lp_sleep_lp_ck_power` 是否把它连带关掉。

**观测限制（已定位为 `-O0` 的野跳转，不是 LP 的问题）**：此前「include LP ELF + `LpCore::init` + 较早打印的示例一行都不打印」的现象，用片上 JTAG（USB-Serial/JTAG 就是一个 RISC-V 调试口：`probe-rs list` 显示 `ESP JTAG`，`--chip esp32p4` 可用）直接看出来是**未优化（`-O0`）构建**的一次野跳转。证据链：①把 `mtval` 也记进 trap 记录（新增 `esp32p4_rt::TRAP_VALUE`，`docs/usage.md` 有读法）后，坏 build 的 `TRAP_CAUSE` 是 `0x3000_0005`（load access fault）或 `0x3000_0001`（instruction access fault），`TRAP_EPC`/`TRAP_VALUE` 是 `0x1713962e`、`0x00b98022`、`0x30047073` 这类野地址，且每次重编都变；②用 `probe-rs read --chip esp32p4 -f binary` 把 `.rodata`+`.text` 整段从目标读回、与 ELF **逐字节比对完全一致**（只有 `esp_image` 头部的校验和被 espflash 改写），说明镜像与 MMU 映射都没问题；③`gp`（`__global_pointer$` = `0x4ff205fc`）、`sp`、trap 栈帧都正常；关闭分支预测器、关掉链接器松弛（`--no-relax`）、把镜像推到超过 `0x4001_0000`（64 KiB 页边界）都不能触发或修复；④同一份源码用 `opt-level = 1` 或 `--release` 构建**同一套流程全部正常**（`wake cause 0x2000`）；⑤`lp_pin_wake`、`deep_sleep_lp_wake`、以及一个 73 KB 的 `-O0` 测试程序都正常，所以既不是「`-O0` 一律不行」，也不是「镜像太大」。**做法**：上板验证一律用 `--release` 构建（`-O0` 只当编译检查）；具体是哪一处代码形状触发，留给以后用 `rustc` 侧复现，不再在板子上盲试。

**观测限制**：曾以为"USB Serial/JTAG 在深睡唤醒后只出第一包就死"，实为驱动的写路径缺陷
（`WR_DONE` 空包 + 对已交出的包重复握手→FIFO 永久写满），已在 `usb_serial_jtag` 修掉并上板验证：
深睡循环 10 轮、每轮醒后 25 行，一行不少。剩下的是主机侧而非驱动侧——主机打开端口（DTR/RTS）
本身就以 `rst:0x17` 复位芯片，所以"每轮都看到复位原因 `CoreUsbUart`"是观察者造成的；
另外主机没打开时 `write` 会丢数据，因此示例保留 300 ms 有界延时
（此前的 2000 万次自旋实测 ≈21 s，比任何看门狗都长）。

`PAU`（REGDMA 备份恢复，深睡"原地恢复"）、`LP_ANA_PERI`（brownout / PSDET / 模拟比较器）、
`LP_I2S` VAD、`LP_SYS` TRNG 属独立模块，见 2.2。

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
| ~~深睡（`LP_SLEEP`）~~ | `PMU` / `LP_TIMER` | 已完成并在 v3.2 上验证（[`pmu`](../esp32p4-hal/src/pmu.rs)）：关掉 HP 数字域与 LP 外设域后由 RTC 定时器唤醒，`wake cause = 0x2000`、复位原因 `0x05`，ROM 重启后程序继续跑，见 `deep_sleep` 示例。根因是电源开关等待计数器要按 μs × 实际时钟频率换算（详见 2.1 的 `pmu` 条目）。注意睡眠期间不要暂停 RWDT |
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
| 9 | 低功耗（PMU / LP WDT / brownout / PAU / LP 信箱） | PMU 睡眠-唤醒（浅睡 / 深睡 / 关域）已通过；剩余功耗与 API 收尾见 2.1 的 `pmu` 待办 |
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
