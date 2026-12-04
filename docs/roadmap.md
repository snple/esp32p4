# ESP32-P4 HAL 驱动路线图

本文件回答两个问题：**还缺什么**、**按什么顺序补**。范围限定为**非图形图像**功能（排除
清单见[第 6 节](#6-非目标)）。已完成模块的清单、用法与上板实测数据都在
[`usage.md`](usage.md)，这里不再重复；判定"缺不缺"的标准只有一条：**没有它，就写不出一份
像样的固件**。新模块遵循 [`style-guide.md`](style-guide.md)（第 2、4、6、9、11、13 节），
骨架、所有权模型与验证流程和既有模块一致（见[第 5 节](#5-完成标准)）。

## 1. 现状

基础、通信、外设、系统四类模块（时钟/复位/中断/GPIO、UART/I2C/SPI/SD/TWAI/EMAC/USB、
ADC/TSENS/I2S/PWM 家族、DMA/多核/PSRAM/PMU/PAU/TRNG/PVT）、加密类的 AES/SHA 与 flash 读写
（含全 32 MiB，见 §2.2）**已实现**；LP 域除触摸与 brownout 外也已打通（LP 核、引脚模型、UART/I2C/I2S/ADC/TIMER/WDT、TRNG、VAD，以及浅睡/
深睡/关域三档睡眠）。除下表两处外，全部上过板并留有实测输出。

代码已写但**还没上板**的只有两处，都卡在外部条件上：

| 模块 | 状态 | 缺什么条件 |
|------|------|-----------|
| `parlio` | 驱动与内部回环示例已就位，只过了 `cargo check`/`clippy` | 一条上板实测 |
| `usb` 主机等时 | `IsoPipe`、`HCCHAR.EPTYPE_ISO`、按帧对齐都已写 | 一台带等时端点的设备（UAC 声卡/麦克风、UVC 摄像头） |

设备侧等时已可用并验证过（`usb_uac2` 声卡实测不丢包），但服务间隔不能小于 1 ms：核每
两个微帧才收一包，125/250 µs 实测掉到一半/七成。

另一个不在 HAL 模块之列、但已经通则的交付物是 **`esp32p4-boot`**（用 Rust 重写的二级
bootloader）：时钟树、L2 cache、看门狗都已上板打通，应用能从它手里正常启动；分区表
md5、按 `otadata` 选 OTA 槽、按键回 `factory` 也已上板验证，剩下的是写 `otadata`
（含 rollback）与 >16 MiB 镜像，见 [§2.3](#23-rust-二级-bootloaderesp32p4-boot)。

## 2. 缺口

### 2.1 已有驱动，功能不全

| 模块 | 缺什么 | 前置条件 |
|------|--------|----------|
| `sdhost` | SDIO（CMD52/53 + 卡中断） | 一块 SDIO 外设卡。卡槽里的存储卡不算：它的 CSD 命令类 `0x5b5` 没有 I/O 模式类，`CMD5` 也没有 I/O 电压窗口；P4 自身没有 SDIO 从设备控制器 |
| `sdhost` | MMC 8 位、卡检测/写保护引脚 | 8 位卡与对应走线；检测引脚要板上有该信号（CMD6 高速模式 40 MHz 与 CSD 写保护位已完成） |
| `i2s` | PDM2PCM 接收 | 真麦克风或同步时钟。自发自收时两端异步、帧边界对不上（推测，未验证） |
| `emac` | MII 接口（现只 RMII）、TX/RX 校验和卸载、PTP 时间戳 | — |
| `usb` | 主机等时传输的**上板验证** | 等时设备 |
| `parlio` | 上板验证；`TX_CS_CFG` 的延迟配置未暴露 | — |
| `aes` | 多块一次搬完的 DMA 链式模式、GCM、CFB8、XTS_AES | — |
| `sha` | 多块一次搬完的 DMA 模式（现在每块一次触发）；SHA-512/*t* 要先算初始哈希 | — |
| `comparator` | 比较本身未验证：配置回读全部通过，但缺两个可调的外部电压 | `ANACOM0/1` 的焊盘是 GPIO51–54，本板四根都接以太网 PHY（51 是 PHY 的复位） |
| `pmu` | `PD_TOP` 关电的浅睡 | **不做**。rev3 上这条路强制连带关 CPU，要做先搬 IDF 的 CPU 保留帧（`rvsleep-frames`）与 MSPI 修补；结论与实测见 usage.md 的「寄存器保留」一节 |

### 2.2 完全没有驱动

**低功耗与 LP 域**：

| 模块 | PAC 块 | 备注 |
|------|--------|------|
| 掉电检测 / VBAT | `LP_ANA_PERI` | brownout（`BOD_MODE0/1`）与 `VDDBAT` 欠/过压 + 充电控制；阈值与参考在模拟 I2C 里（`I2C_BOD` = 0x6a、`I2C_BIAS_OR_DREF_VBAT`），验证要真的让电源跌落。**本板这两条都验不了**：VBAT 由板上电池/USB 直接供给，无法拉低，DC-DC 也没有可程控的输入，所以驱动可以先写、结论只能停在"配置回读"。**PSDET 不需要驱动**：它靠 eFuse 开启、无需配置，复位源 0x1b 已由 `ResetReason::SysPsdet` 解码 |

**安全与加密**（TLS、安全启动的前提）：

| 模块 | PAC 块 | 前置条件 |
|------|--------|----------|
| DS、HMAC | `DS` / `HMAC` | 密钥只能来自 eFuse 或 key manager，eFuse 烧写那条链路先要有 |
| key manager | `LP_HUK` | 同上：HUK 在 eFuse 里 |

`RSA`（大数乘法/模乘/模幂）、`ECC`（P-192/P-256/P-384 的点乘/点加/验证/模运算）、`ECDSA`
（这块在 P4 上只做验签，公钥由软件给，**不需要烧熔丝**）与软件 `HMAC`（跑在 SHA 加速器
上，RFC 4231 全过）已可用，见 [usage.md](usage.md) 的「RSA 加速器」「ECC 加速器」
「ECDSA 验签」「HMAC」四节。

**通信与存储**：

| 模块 | PAC 块 | 备注 |
|------|--------|------|
| I3C | `I3C_MST` / `I3C_SLV` | — |
| GPIO_SD | `GPIO_SD` | Sigma-Delta 调制 ×4 |
| BITSCRAMBLER | `BITSCRAMBLER` | 片外存储器数据扰码 |
| Flash 在 **cache 窗口**上的 32 位地址 | `SPI0` | 驱动的 4 字节命令（`0x13`/`0x12`/`0x21`/`0xDC` + 32 位地址相 + `CACHE_FCTRL` 的地址位）已让 CPU 能读写全 32 MiB。缺的是 **cache/XIP 侧**：MMU entry 指到物理页 `0x1FF` 读回来是页 `0xFF` 的内容，即 cache 自己的 flash 读仍是 3 字节地址；`SPI_MEM_CACHE_FCTRL.SPI_MEM_CACHE_USR_ADDR_4BYTE` 单独置位会让 cache 失步（实测两次锁板，掉电才恢复），正确组合未找到 |
| eFuse 编程 | `EFUSE` | 读路径完整，写路径也写好（`efuse-burn` feature + 运行时 arm 两道开关，含 RS 校验和与 `PGM_CMD` 时序），但**从未在真片上烧过**：等一个愿意花掉密钥块的场合 |

**调试与监测**：

| 模块 | PAC 块 | 备注 |
|------|--------|------|
| AXI_ICM | `AXI_ICM` | AXI 互连/QoS 配置 |
| ASSIST_DEBUG | `ASSIST_DEBUG` | 总线/栈/区域监控 |
| TRACE | `TRACE0` / `TRACE1` | RISC-V 追踪编码器 |

### 2.3 Rust 二级 bootloader（`esp32p4-boot`）

用 Rust 重写 ESP-IDF 那份二级 bootloader。动机三条：摆脱 IDF 二进制依赖、**支持 >16 MiB
的 app 镜像**（IDF 那份用 ROM 的 24 位读去读段头，这是目前 app 镜像唯一剩下的硬限）、
以及自定义启动流程（恢复模式/多 app）。代码在 `esp32p4-boot/`，构建/烧写/回退与实测细节见
[boot.md §8](boot.md#8-rust-版二级-bootloaderesp32p4-boot)。

它放在 `0x4FFADFC0`（应用 `RAM` 的上界），镜像只有 RAM 段，ROM 直接拷入执行；日志走 ROM 的
`ets_printf`，因此不依赖自己的时钟/USB 初始化。

| 步骤 | 状态 |
|------|------|
| ROM 加载镜像并跳入（3 个 RAM 段） | ✅ 实测 |
| 关 ROM 为 flash boot 开的看门狗（三个都要先解锁再清） | ✅ 实测，不清则 0.6 s 后 `HP_SYS_HP_WDT_RESET` |
| 超级看门狗（SWD）自动喂狗 | ✅ 实测，不设则约 3.5 s 周期性复位 |
| 时钟树：CPLL 400 / SPLL 480 / CPU 100 MHz | ✅ 实测，读回一致 |
| L2 cache 128 KB、MMU 页表、cache 开关 | ✅ 实测，寄存器与 IDF bootloader 一致 |
| 读 `0x8000` 分区表、校验表尾 md5 | ✅ 实测 |
| 按 `otadata` 选 OTA 槽，选中槽为空时按 IDF 顺序回退 | ✅ 实测，六个场景见 boot.md §8 |
| 按住 GPIO3 开机强制 `factory` | ✅ 板上按键实测 |
| 全镜像 SHA-256 与尾部摘要比对 | ✅ 实测 |
| flash 段映射进 cache 窗口、RAM 段拷贝到目标地址 | ✅ 实测 |
| 交接给应用 `_start` | ✅ 实测：`flash` 例程跑完 11 项检查，USB 心跳例程持续输出 |

镜像要用 `esptool elf2image --flash-mode dio --flash-freq 40m --flash-size 32MB`
生成：ROM 按 bootloader 镜像头配置 flash 与 cache，`esp32p4-boot` 之后不再重配。

剩下的功能（不是"交接"的缺口）：

- 写 `otadata`：现在只读，`ota_state` 的 rollback（应用确认镜像后写回）随之没有；
- 用 4 字节读把 >16 MiB 的 app 镜像也接上（驱动已能读写全 32 MiB，缺的是把段头读取和
  cache 窗口这条链换掉）；
- `MMU_LL_END_DROM_ENTRY` 那一页（IDF 让应用据此找到自己的 boot 分区），接
  `esp_partition` 前要补。

回退：`espflash write-bin 0x2000 idf_bootloader.bin`（先 `espflash read-flash 0x2000
0x6000` 备份）。注意应用一旦正常占用 USB-Serial/JTAG，`espflash` 的复位握手就进不去，
只能断电重启。

### 2.4 寄存器表/PAC 缺块，暂无法驱动

TRM 有专门章节，但 `esp32p4.yaml` 没有对应 peripheral，PAC 里没有寄存器块：

- **AXI 性能监测器**（TRM 第 23 章）：9 个监测端口、2 个监测单元。
- **权限控制 PMS/APM**（TRM 第 21 章）：机器/用户模式访问控制。

补法：直接往 `esp32p4.yaml` 加外设，再跑 `cargo xtask gen-pac`。LP 信箱控制器与
`LP_TRNG`（rev3 起的独立块 `0x5012_6000`）都是这样补上并做完的，见
[lp-core.md §5.2](lp-core.md#52-缺口)。

## 3. 关键依赖

- **加密套件 + eFuse 编程 + TRNG** → TLS 与安全启动。TRNG、AES、SHA 已完成，eFuse 编程是这条链的缺口。
- **一块 SDIO 卡** → `sdhost` 的 I/O 模式；**一台等时设备** → `usb` 主机侧收尾。
- **可程控电源** → brownout/VBAT 的验证。本板缺这个条件（VBAT 拉不低、DC-DC 输入不可控），这两项因此只能写驱动、不能给结论。
- **PMS/APM 进 PAC** → 权限控制，也是安全启动分区保护的前提。
- **IDF bootloader 在跳转前的寄存器基准** → 已拿到（时钟树、L2 cache、MMU 都对比过），
  `esp32p4-boot` 的交接因此通了；后续换 die 或换 cache 大小时还要再取一次。

## 4. 推荐节奏

| 阶段 | 内容 | 验收 |
|------|------|------|
| 1 | HMAC 外设 / DS / key manager | 各自示例：标准向量 + 与软件实现互验（RSA、ECC、ECDSA 验签、软件 HMAC 已完成） |
| 2 | eFuse 编程；Flash 全片读写已完成；`esp32p4-boot` 余下的功能（写 `otadata`/rollback、>16 MiB 镜像） | 擦写回读、eFuse 位读回，并与 `espflash` 的布局一致；`esp32p4-boot` 能稳定接过应用并支持 >16 MiB 镜像 |
| 3 | 上板补齐：`parlio`、USB 主机等时 | 内部回环逐字节校验；等时连续 2 s 不丢帧 |
| 4 | brownout/VBAT（需要可程控电源） | 电压跌落时复位/中断，VDDBAT 欠压与充电控制 |
| 5 | 按需：I3C、GPIO_SD、BITSCRAMBLER、TRACE、ASSIST_DEBUG、AXI_ICM、PMS/APM | 有明确用例再做 |

阶段 1–2 是"能不能做安全固件"的分界；3–4 是把已有的东西收尾；5 纯按需。

## 5. 完成标准

沿用 [`style-guide.md`](style-guide.md)：

- **骨架**（第 2 节）：owner 类型持有 PAC 外设，子部件各自持有句柄，宏生成重复类型；
  中断线归 owner，`unsafe fn steal()` 只给寄存器访问。
- **所有权与子句柄**（第 4 节）：`init`/`release`、`Deref` 到寄存器块（如 `ClockTree`）。
- **错误处理**（第 6 节）：`try_*` 返回 `Result`，无法恢复的配置错误用 `panic`。
- **宏约定**（第 9 节）：重复类型用宏生成，避免 trait/`dyn` 的实例分发。
- **验证**（第 11 节）：`cargo check --workspace`、`cargo clippy --workspace`、
  `cargo doc -p esp32p4-hal --no-deps`（无新断链）、`rustfmt --check` 全绿；能上板的模块
  必须给出示例与实测输出。
- **交付物**（第 13 节）：`src/<name>.rs` + `lib.rs` 注册 + 至少一个
  `esp32p4-examples` 示例 + README 对应小节。

## 6. 非目标

- 图形与图像：`LCD_CAM`、MIPI DSI/CSI、`JPEG`、`ISP`、`H264`、`PPA`、VDMA（TRM 第 7
  章）、2D-DMA（TRM 第 8 章）。
- 无线：ESP32-P4 没有 WiFi/蓝牙射频。
- I2C 从机的**双地址模式**：第二个地址字节被当作寄存器地址，要求 RAM 走 non-FIFO 直址
  访问；本仓库的从机只提供 FIFO 模型（`read` / `write`），10 位地址已经支持。
- 安全启动 / Flash 加密的**完整流程**：镜像布局见 [`boot.md`](boot.md)。eFuse 编程本身
  在[第 4 节](#4-推荐节奏)第 2 阶段，但"从签名到量产烧写"的流程不在本仓库范围内。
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
