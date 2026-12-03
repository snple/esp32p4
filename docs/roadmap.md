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
| `pmu` | 浅睡与深睡均已打通（ESP32-P4 v3.2 上验证）。`HP_SLEEP`/`LP_SLEEP` 状态配置、**`HP_ACTIVE` 返回态配置**、唤醒源位图（`TIMER0`/`TIMER1`、`EXT_IO`、`LP_GPIO`、`HP_GPIO`、HP UART、LP 核）、唤醒/拒绝原因解码、入睡前切 XTAL、唤醒后按 `regi2c -> SPLL/CPLL -> ROOT_CLK` 顺序恢复、`#[ramfunc]` 的入睡路径。关键坑（全部上板定位）：①`SLP_WAKEUP_CNTL1.SLP_REJECT_EN` 必须为 1，否则唤醒源不被采样；②`HP_ACTIVE` 返回态不能留复位值；③`PMU_POWER_PD_*_CNTL` 的 force 位复位值全 1（板上 `0x1c`），启动时必须清掉；④`LP_FAST_CLK` 复位接晶振，深睡要先把 mux 切到 RC_FAST；⑤启动时补 IDF `rtc_clk_init` 的 **“Switch to DCDC”**（`PMU_DCM_CTRL.ON_REQ` 是写触发、复位不置位；先摘出反馈分压器、等 1 ms、`LP_FIB_SEL=0xEF`、再放回）；⑥入睡的最后几步必须从 RAM 执行。**⑦也是“关域必卡死”的真正根因：`PMU_POWER_WAIT_TIMER0/1`、`PMU_POWER_CK_WAIT_CNTL`、`SLP_WAKEUP_CNTL3/5/7` 里的等待值是“时间”而不是“周期数”，必须用 μs 常数乘实际 LP 快/慢时钟频率换算（IDF `PMU_SLEEP_MC_DEFAULT` + `pmu_sleep_param_config_default`）。按手册写死的周期数会让数字电源上电等待只有 32 而正确值是 437（本人实测转储对比），状态机因此走不完 `HP_ACTIVE→HP_SLEEP`：`current_st=2`、`active_switch_sleep_end` 永不置位；修好后深睡可关 `PD_TOP`/`PD_CNNT`/`PD_HP_MEM`/`PD_HP_CPU`/LP 外设域并正常定时唤醒（`wake cause 0x2000`、复位原因 `0x05`），浅睡关 `PD_CNNT` 也恢复正常。已上板排除：DC-DC 握手、`DIG_CPU_STALL`、`SLEEP_PRT_SEL`、睡眠期保 HP 调压器、串口排空、不初始化控制台、core 1 parked、pad hold。板级供电（`VDD_LDO`/`VDD_DCDCC`/`VDD_LP`/`VDD_ANA` 均 3.3 V、DCDC 为 MP1605 VREF 0.6 V、200k/200k 分压）经万用表核对正常，与故障无关 | 深睡期间不暂停 RWDT（否则卡死无自救）；`DeepSleep::keep_hp_domains()` 仅在需要保域时使用 |
| `usb` | 主机侧等时传输：驱动与示例已写（`IsoPipe`、`HCCHAR.EPTYPE_ISO`、按帧对齐），**待上板验证** | 需要一台带等时端点的设备（UAC 声卡/麦克风、UVC 摄像头）。设备侧等时已可用并验证过：UAC 2.0 声卡实测不丢包，但服务间隔不能小于 1 ms——核每 2 个微帧才收 1 包，125/250 µs 实测掉到一半/七成 |

**`pmu` 未完成部分**。睡眠路径（浅睡 / 深睡 / 关域）和全部唤醒源都已上板打通，用法与实测
数据见 `usage.md` 的睡眠章节；这里只留**还开着的口子**与**已排除的方向**，避免重复试。

| 优先级 | 项目 | 现状 / 下一步 |
|--------|------|----------------|
| P2 | `PD_TOP` 关电的浅睡（TRM Light-sleep2） | **上板结论：单靠寄存器保留清单做不到，先搁置**。做法与实测见示例 `pd_top_sleep`：RTC 看门狗留着跑 + LP SRAM 里的轮次记录，每一轮失败都能被下一次启动认出来并跳过。三组保留清单（只 cache／只外设／全量）配上 `HP_SLEEP_PD_TOP_PD_EN` 的 200 ms 浅睡**全部没回来**，每次都靠 RTC 看门狗复位救回（`done=0`、`failed=0x7`），不用再按 BOOT+RST。已经排除的两条：①清单里的外设部分（中断矩阵、`HP_SYS`、pads、两个 flash 控制器）在**不下电**的浅睡里是纯拷贝，实测原样返回——区间与位图没写错；②cache 那半（配置回写 + L1 invalidate）在**不下电**的浅睡里会直接把程序打死，因为 invalidate 丢掉了栈所在的 L1 脏行——所以清单只能配"真下电"，不能随手挂上。剩下的是硅片层面的：IDF 在 rev3 上根本不让这条路只关 `PD_TOP`——`CONFIG_PM_POWER_DOWN_PERIPHERAL_IN_LIGHT_SLEEP` 会**强制** `PM_POWER_DOWN_CPU_IN_LIGHT_SLEEP`，醒来先跑一段留在 RTC 内存里的 `sleep_flash_p4_rev3_workaround`（两次 dummy 读、补一条 MMU 表项、复位 MSPI AXI/APB），然后**跳回 HP ROM**（`jr 0x4fc00000`），再靠软件 CPU 保留帧把上下文接回来；而且 v3 + PSRAM 时这个选项直接被 Kconfig 禁掉。也就是说 `PD_TOP` 下电在这颗 die 上等价于"CPU 复位后重启"，要做得先搬 IDF 那套 CPU 保留（`rvsleep-frames`）与 MSPI 修补，不是补几个节点能完成的。 |
| — | 独立模块 | `LP_ANA_PERI`（brownout / VBAT）、`LP_TOUCH` 仍缺；`LP_TRNG`、`LP_I2S`、VAD 已做完并验证，模拟比较器的驱动与配置验证已做、比较本身缺外部电压，见 2.2 |

**已闭合的结论**

- **深睡里保不住 HP 域的任何内容，`Keep::ALL` 也不行**（示例 `keep_domains`，五种掩码
  逐一实测）。原因在状态机的目的状态：深睡的落点是 `LP_SLEEP`，而
  `DeepSleep::keeping` 写的是 `HP_SLEEP_DIG_POWER` —— 那只是途中经过的 `HP_SLEEP`
  状态，状态机随后进 `LP_SLEEP` 时 HP 域照样断电，没有任何寄存器能让它在 `LP_SLEEP`
  里留着。所以 HP 的几个 `Keep` 位只影响“切换过程”，要保 HP 的内容只能用浅睡。
  **`LP_PERIPHERALS` 是例外**：它写 `LP_SLEEP_LP_DIG_POWER`，直接作用于落点状态。
  **两个测量坑**（都踩过）：①RAM 里写标记必须过一遍 `cache::writeback` ——
  普通 store 只落在 L1 D-cache，而 cache 在 `PD_TOP` 里，连“保了 RAM”的睡眠都会丢；
  ②`_stack_start + 0x100` 看着是空闲区，其实引导链会写它（一次普通复位就能把它换掉），
  可用的空闲区在镜像之上、`0x4FFAB2C0`（二阶段 bootloader 的暂存区）之下，如
  `0x4FF60000`。
- **RTC 看门狗在深睡里能触发，前提是保住 LP 外设域**（示例 `wdt_sleep`，一轮 A/B 出结果）。
  它属于 `PD_LP_PERI`，普通深睡把这个域断了，看门狗自然一起停摆 —— 这才是“修好两处
  编程错误后仍不触发”的真正原因。留着域时：1 s 超时、stage0 = `RESET_SYSTEM`、hold 值
  `>> (1 + EFUSE_WDT_DELAY_SEL)`，实测 **1 s 后复位**（`rst:0x9`
  `HP_SYS_LP_WDT_RESET` → `ResetReason::CoreRwdg`）；不留域时同一配置睡到 3 s 被
  `Wakeup::TIMER0` 叫醒。深睡兜底现在是“arm 看门狗 + `with_lp_peripherals()`”，
  `TIMER0` 仍可并用。
- **PAU/REGDMA 的描述符格式与两个触发路径都已上板验证**（示例 `pau_backup`、模块
  [`pau`](../esp32p4-hal/src/pau.rs)）。四条实测出来的规则：①硬件把指针当作 **`head`**
  字的地址（vendor 代码返回的是 `&link->head`，不是结构体首地址），`stat` 那一个字在
  `head` 之前、只有软件用；②最后一节的 `eof` 位（bit31）必须置位，而且**构造节点时
  要先置位再 OR 进 length/mode**，整字覆盖会把它抹掉（这一条让第一版每个节点都被当成
  非结尾，`flow_err=5`）；③`LP_SYS.BACKUP_DMA_CFG1.AON_BYPASS`=1 时状态机只认常电域里
  那份 link 地址、完全不看 `PAU_REGDMA_LINK3_ADDR`，所以**软件触发必须临时清掉它**，
  IDF 的 `sleep_retention_do_extra_retention` 正是这么做的；④描述符和缓冲区要先过
  `cache::writeback`（DMA 看不见 L1 D-cache），触发完再 `invalidate`；⑤`write` /
  `wait` 节点**必须在备份方向跳过**（`head.skip_b`，IDF 的 `REGDMA_LINK_WRITE_INIT`
  宏末两个参数就是 `(1, 0)`）——它们描述的是"恢复时把某个寄存器摆成什么样"，在备份方向
  跑一遍会把刚拷下来的状态当场改掉（一次 cache invalidate 请求跑在备份里，后果是挂死）。
  另外 PAC 里 `PAU` 的基址原来是错的（`0x6009_3000`，那个地址在本芯片上没有东西，
  一读就 load access fault），已按 IDF 的 `DR_REG_REGDMA_BASE` 改成 **`0x5008_2000`**
  并重新生成 PAC。
- **`PD_TOP` 下电后的浅睡不是"补一份保留清单"能解决的**（示例 `pd_top_sleep`，三组清单
  逐一实测）。保留清单的两半分开验证过：外设那半在不给域下电的浅睡里是纯拷贝、原样返回
  （区间与位图正确）；cache 那半在不给域下电的浅睡里直接把程序打死——invalidate 丢掉了栈
  所在的 L1 脏行。给了域下电之后，只 cache、只外设、全量三种组合**都没回来**。原因不在
  清单，在硅片：rev3 上 IDF 让这条路强制连带关 CPU（`select PM_POWER_DOWN_CPU_IN_LIGHT_SLEEP`），
  醒来先跑一段留在 RTC 内存里的 `sleep_flash_p4_rev3_workaround`（dummy 读、补 MMU 表项、
  复位 MSPI AXI/APB），然后跳回 HP ROM，再用软件 CPU 保留帧接回上下文；v3 + PSRAM 时这个
  选项被 Kconfig 直接禁掉。**附带得到一条可复用的自救办法**：`LightSleep::keep_watchdog_running()`
  + LP SRAM 里的轮次记录，能让"睡死"变成 3 s 后自己复位、下一次启动认出是哪一轮死并把
  它标记掉，全程不需要按 BOOT+RST。
- **rev3 的模拟初始化已按 IDF `pmu_init` 补全**（三处，均为 `Pmu::init` 之外的静默缺口）。
  ①`LP_SYS.HP_MEM_AUX_CTRL` / `LP_MEM_AUX_CTRL` 的 `[2:0]`：复位是 0，IDF 在 v3 上写
  `MEM_AUX_DEEPSLEEP`(4) 并从此不再改，现在 `Pmu::init` 写同样值（板上读回 `0x2074`）。
  ②`I2C_BIAS_DREG_1P1` / `..._PVT` = 12（eFuse 修剪的 1.1 V 偏置基准）：以前只在
  `Pvt::engage` 里写，现在提到 `Pmu::init`，不启用 PVT 的程序也拿到正确基准。
  ③`I2C_MPLL_IR_CAL_EXT_CAP` = 3（MPLL 的 IR 校准电容）：以前完全没写，而 `mpll::enable`
  为了保住这个 trim 只做读改写的位操作，等于一直用 0 校准；现在在重启校准状态机前写入。
  **`PMU_RF_PWC.MSPI_PHY_XPD` 核对后不是缺口**：它是 MPLL 的供电开关（IDF 的
  `clk_ll_mpll_enable/disable` 成对操作），我们在 PSRAM/MPLL 路径里已经置位，
  不需要 MPLL 的程序也不该为它多耗电；板上读到的 0 正是这个原因。
  验证：`psram` 示例跑到 blink 循环（PSRAM 初始化与两次分配断言通过）、`light_sleep`
  25+ 轮 `0x2000`、`deep_sleep` 唤醒后 `SLP_WAKEUP_STATUS0 = 0x2000`、`pvt_dbias`
  仍稳定在 27 / 24。
- **PVT 自动 DBIAS 之前“收敛不了”，是我们把它的时钟分频写错了**（示例 `pvt_dbias`）。环路调的是
  内部 HP 稳压器的偏置（`HP_ACTIVE_HP_REGULATOR0` 的 `DBIAS`），把 `DIG_REGULATOR0_DBIAS_SEL`
  清 0 就是把偏置交给它。此前实测“环路把 `HP_DBIAS_VOL` 从 24 爬到 31 卡死”，根因在
  `Pvt::enable_monitor` 把 `PVT_CLK_DIV_NUM` 当“分频值 - 1”写了 0、`PVT_PERI_GROUP_CLK_DIV_NUM`
  干脆没写（复位值也是 0）；IDF 两个字段都直接写 `PVT_CLK_DIV` = 1。延时链计的是这个
  时钟的周期数，分频错了计数只有一半，环路永远判“电压偏低”就把偏置推到头。改成 1 之后：
  外部 DC-DC 供电时环路稳定停在 `27`（那是 `DCDC_ACTIVE_VSET`，环路量得准但没有调节权），
  内部稳压器供电时稳定停在 `24`，都不再爬升。**`HP_DBIAS_VOL` 是“当前实际在用的偏置”**，
  谁供电就反映谁的设定，不是“稳压器输出”的锁存值（旧结论已改正）。
- **想让环路真正调节，先 `Pmu::run_from_internal_regulator()` 再把 CPU 降到晶振**：该调用
  用 `switch_to_hp_ldo()` + `shutdown_dcdc()` 把域交给片内稳压器（偏置 30 交接、落回 24），
  带检查的 `Pvt::enable_auto_dbias` 这时的 `XPD` 检查通过，实测 `core check ok`、环路停在
  24。**但从“人为写歪的偏置”起步会让芯片失联**：把 `DBIAS` 强写到 31 再交给环路，控制台
  立刻没输出、`probe-rs` 报 `Timeout during DMI access`，只能手动“按住 BOOT 再 RST”进下载
  模式重烧才恢复。所以“环路能否把偏置从错误值拉回来”这个实验**不要重做**；正常用法是
  交接完 `DBIAS` 就停在修剪值（24），直接 engage。

- **状态机等待周期就留在标称时钟上**（不用 `timer_hz()` 的实测值）。bisect 已证明换过去
  能跑：`program_wait_cycles` 里三处慢时钟等待（`SLP_WAKEUP_CNTL3` 的 `MIN_SLP_VAL`、
  `SLP_WAKEUP_CNTL5` 的 `LP_ANA_WAIT`、`SLP_WAKEUP_CNTL7` 的 `ANA_WAIT`）单改、两两组合、
  三者同时都 5/5 返回；快时钟侧（`POWER_WAIT_TIMER0/1`、`POWER_CK_WAIT_CNTL`）同样返回。
  当年“把实测值喂给 `lp_slow_hz()`/`lp_fast_hz()` 就挂”与等待周期无关 —— 那轮实验还为了
  量 RC_FAST 在运行期写了 `HP_SLEEP_LP_CK_POWER.XPD_FOSC_CLK`，而它是 `HP_SLEEP` 的**状态
  预设**，状态机入睡/唤醒时按它配置振荡器。保留标称值的真正理由不是“改了会挂”，而是这些
  等待是**最小时间**要求：本板 `RC_SLOW` 实测 113.7 kHz（标称 136 kHz，-16 %），按标称
  换算出的周期数正好比精确值宽约 20 %，这点余量吸收 RC 振荡器的温漂；换成实测值把余量
  压到零，没有任何可测收益。IDF 也用标称值。
- **别在运行期写状态预设寄存器**（`HP_SLEEP_*` / `LP_SLEEP_*` 的电源与时钟预设）。要碰就
  先读回原值、用完写回；RC_FAST 校准就卡在这里。

**已排除（结论明确，不要再试）**

- **LP UART 深睡唤醒做不出来**：三轮上板，阈值回读正确（`sleep_conf2` 低 10 位 = 10）、
  边沿放慢到 60 ms 一个共 125 个、FIFO 每次读空、LP 核确实在跑，`LP_UART.INT_RAW` 的
  bit19（WAKEUP）**从头到尾没置位**，每次都是 `TIMER0` 兜底。同一块板 HP UART 的同类计数器在
  浅睡里正常，所以是 LP UART 的活跃边沿计数器不产生唤醒请求。深睡唤醒用 `EXT_IO` /
  `LP_GPIO` / `LP_CORE_WAKEUP` / `TIMER0`。
- **睡眠唤醒桩（wake stub）已删除**：P4 的 ROM 没有那套钩子，只能靠复位向量从 LP SRAM
  `0x50108000` 起跑；实现曾上板通过，但被 LP 核完全覆盖（LP 核睡眠中能跑完整程序、够得着
  LP 外设与共享内存，桩只有几百字节汇编、无栈、碰不到 flash），且两者抢同一个入口。需要时
  从 git 历史取回（`fc99555` `a86c753` `1b64b29` `47cb3ad` `09ae0b9`）。
- **flash deep power-down 不需要**：深睡已把 flash 的 LDO 通道关掉（`SLP_MEM_DBIAS[3]=0`），
  比 DPD 更彻底；浅睡代码还在 flash 里执行，本来也不能进 DPD。
- **`MEM_DSLP`（内存 deep-sleep 模式）不做**：它只在"HP 域保电、内存保数据但不可访问"这一档
  有意义，而这一档就是 `keep_hp_domains()`；省下的漏电在 11 mA 的板级本底下量不出来。
- **GPIO 软隔离 / 睡眠态 pad：P4 rev≥3 不需要**（IDF 未定义 `SOC_GPIO_NEED_SOFT_ISOLATE_DURING_PD`）。

**观测限制**

- **上板一律 `--release`**：`-O0` 会出现未定位的野跳转（详见 `usage.md` 的构建一节）。
- **控制台“没输出”先看有没有读者**：`SERIAL_IN_EP_DATA_FREE` 只有在**主机打开端口轮询**时才读
  1（实测：端口关着 `0x0000_0000`，打开后 `0x0000_0002`），所以没人看的时候 `write` 在第一个
  字节就丢了，**芯片并没有死**。判定“有没有人读”要用 `INT_RAW.IN_TOKEN_REC_IN_EP1`（端口关着
  时 `INT_RAW = 0x3`，打开后 `0x103`），驱动里已封装成 `UsbSerialJtag::has_host()` /
  `wait_for_host()`；一次性报告用后者等读者，别用固定延时硬等。
  另外 `espflash monitor --no-reset` **不保证真的重开端口**（也见过它连上却收不到），要重新
  看输出就用 `cat /dev/ttyACM0` 或再跑一次 `monitor`。
- **千万不要在应用里脉冲 `LP_AON_CLKRST.RST_EN_USB_DEVICE`**：IDF 的 LL 层有这一句，但在应用里
  调用会让 USB-Serial/JTAG 变成“枚举着但 CDC 与 JTAG 都不应答”，只有**断电 + 按住 BOOT 复位
  进下载模式重烧**才能恢复（实测两次）。那个“复位后失联”的现象不需要它，见上一条。
- **跨复位取证只能放 LP SRAM 或常电域寄存器**：`0x4FFA0000`、`0x4FFADDC0` 连软复位都留不住，
  `.persist`（NOLOAD）会被引导器清零。要在 HP RAM 里放标记，地址得选在镜像之上、
  `0x4FFAB2C0` 之下（`0x4FF60000` 实测可用），而且**必须 `cache::writeback`**：
  普通 store 只落在 L1 D-cache 里，睡眠/复位后读回的是 L2 里的旧内容。

### 2.2 完全没有驱动

**低功耗与 LP 域**（电池设备必需，也是 P4 上仅次于时钟树的复杂模块）：

| 模块 | PAC 块 | 备注 |
|------|--------|------|
| ~~LP 核（ULP RISC-V）~~ | `LP_SYS` / `LP_PERI` / `LP_INTR` | 已完成并在 v3.2 上验证（[`esp32p4-lp`](../esp32p4-lp/)）：加载、启动/停止、共享内存、信箱、LP GPIO |
| ~~LP 引脚模型~~ | `LP_IO_MUX` / `LP_GPIO` | 已完成：`LpPin` 模式/上下拉/迟滞/保持与 14 路矩阵输入、16 路输出选择，v3.2 上回读与边沿中断通过 |
| ~~LP UART / LP I2C / LP TIMER / LP WDT~~ | `LP_UART` / `LP_I2C0` / `LP_TIMER` / `LP_WDT` | 已完成（[`esp32p4-lp`](../esp32p4-lp/src/lp/)）：WDT、TIMER 周期中断、UART（内部环回/矩阵/直连）、I2C（命令列表与 HP 从机对通）全部在 v3.2 上通过，见 `lp_peripherals` 示例与 usage.md 的验证状态。**LP UART 不能当深睡唤醒源**，见 2.1「已排除」 |
| ~~LP ADC~~ | `LP_ADC` | 已完成（[`esp32p4-lp`](../esp32p4-lp/src/lp/adc.rs)）：one-shot 与阈值监视唤醒（绝对/变化量），eFuse 初始码经 LP 侧 `regi2c` 写入；v3.2 上双向唤醒中断与解除监视通过，见 `lp_adc` 示例 |
| ~~LP I2S~~ | `LP_I2S0` | 已完成并在 v3.2 上验证（[`lp/i2s`](../esp32p4-lp/src/lp/i2s.rs)）：只收不发、无 DMA，数据进块内 256×32 内存；从机 TDM 16 位双声道，一个 32 位字装一帧的两个声道，`MsbAligned` 与 `Philips` 两种 WS 时序各跑一遍 320 帧全对（`lp_i2s` 示例，HP 侧用三根短接焊盘 bit-bang 出 BCK/WS/SD） |
| ~~LP 语音检测（VAD）~~ | `LP_I2S0`（VAD 寄存器） | 已完成并在 v3.2 上验证（[`lp/vad`](../esp32p4-lp/src/lp/vad.rs)）：能量门、状态机四个阈值、`VAD_DONE`/`VAD_RESET_DONE` 与手动单帧模式；`lp_vad` 示例把嘶声、1 kHz 方波、嘶声、断续方波依次灌进接收端，检测器对纯音 23/24 帧判为语音、对嘶声 0 帧、退回静音后 7 帧内落回。**上板纠正了手册的两处说法**：一次 `VAD_DONE` 对应 64 个字（128 采样，手册写 256），且一个字的两半都是采样点（不是只取一路） |
| LP 触摸 | `LP_TOUCH` + `LP_ANA_PERI` | 尚无驱动；验证要人按电极（GPIO0–15 任一根飞线即可），不可自动化 |
| 模拟电压比较器 | `LP_SYS`（`PAD_COMP0/1`）+ `GPIO`（边沿锁存） | 驱动已写（[`comparator`](../esp32p4-hal/src/comparator.rs)）：`XPD`/参考模式/8 级内部参考阶梯与边沿锁存；**配置已上板回读验证**，比较本身还缺两个外部电压（`ANACOM0/1` 的焊盘是 GPIO51–54，本板上四根都接以太网 PHY） |
| ~~TRNG~~ | `LP_TRNG` | 已完成并在 v3.2 上验证（[`rng`](../esp32p4-hal/src/rng.rs)）：rev3 起是独立块（`0x5012_6000`），不是手册旧版写的 `LP_SYS.RNG_DATA`；4096 字统计检验（每 bit 平衡、每半字节分布、相邻重复）通过，见 `rng` 示例 |
| 掉电检测 / VBAT | `LP_ANA_PERI` | brownout（`BOD_MODE0/1`）与 `VDDBAT` 欠/过压 + 充电控制（IDF 的 `brownout`/`vbat`）；阈值与参考在模拟 I2C 里（`I2C_BOD` = 0x6a、`I2C_BIAS_OR_DREF_VBAT`），验证要真的让电源跌落，未做。**PSDET 不需要驱动**：它靠 eFuse（`PVT_GLITCH_EN`/`MODE`）开启、无需任何寄存器配置，复位源 0x1b 已由 `ResetReason::SysPsdet` 解码 |
| ~~浅睡（PMU 状态机）~~ | `PMU` / `LP_TIMER` | 已完成并在 v3.2 上验证（[`pmu`](../esp32p4-hal/src/pmu.rs)）：定时器唤醒稳定返回，见 2.1 与 `light_sleep` 示例 |
| ~~深睡（`LP_SLEEP`）~~ | `PMU` / `LP_TIMER` | 已完成并在 v3.2 上验证（[`pmu`](../esp32p4-hal/src/pmu.rs)）：关掉 HP 数字域与 LP 外设域后由 RTC 定时器唤醒，`wake cause = 0x2000`、复位原因 `0x05`，ROM 重启后程序继续跑，见 `deep_sleep` 示例。根因是电源开关等待计数器要按 μs × 实际时钟频率换算（详见 2.1 的 `pmu` 条目）。注意睡眠期间不要暂停 RWDT |
| ~~睡眠寄存器备份~~ | `PAU` | 已实现（[`pau`](../esp32p4-hal/src/pau.rs)）：描述符链、软件触发与状态机交接均上板验证（`pau_backup`）；`PD_TOP` 关电的浅睡单靠清单不成立，见 2.1 的 P2 |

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
VAD 不属于此类（寄存器在 `LP_I2S0` 内，随 LP I2S 一起做完）；TRNG 例外，
它其实是一个独立块（`LP_TRNG`，`0x5012_6000`），已按这个路径补进 PAC 并做完，
见 2.2。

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
