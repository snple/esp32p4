# esp32p4

> ESP32-P4 的 Rust `no_std` 嵌入式支持：由 YAML 寄存器表生成的 PAC、RISC-V 运行时、
> 面向 ESP32-P4 深度定制的 HAL，以及可以直接用 `espflash` 烧写的示例。

## 设计理念

本项目只服务于 ESP32-P4：按这颗芯片的真实结构设计 API，把这颗芯片的每个能力都用好。

## Crate 结构

| Crate | 说明 |
|-------|------|
| [`esp32p4-pac`](esp32p4-pac/) | **PAC**：由 `esp32p4.yaml` 生成，提供寄存器块、字段常量和访问器。勿手改 |
| [`esp32p4-rt`](esp32p4-rt/) | **运行时**：`_start`、trap 入口（保存整数/FPU/`mepc`/`mcause`/`mstatus`，支持嵌套）、CLIC 级别与阈值、`link.x`、CSR/汇编封装 |
| [`esp32p4-macro`](esp32p4-macro/) | **过程宏**：`#[main]` |
| [`esp32p4-hal`](esp32p4-hal/) | **HAL**：时钟树、GPIO / IO MUX、UART（含 UHCI DMA）、I2C 主机/从机（7/10 位地址）、SPI 主机/从机（GPSPI2/3，1/2/4/8 线、CMD+ADDR+DUMMY 帧、GDMA-AXI 收发、从机半双工与 QPI）、并行 IO（PARL_IO，1/2/4/8/16 位、GDMA-AXI 收发、外部使能接收模式）、SD 卡主机（SDHOST）、ADC、温度传感器、GDMA（GDMA-AHB 与 GDMA-AXI，含加权仲裁）与描述符链、SYSTIMER 延时/单调时钟/闹钟、定时器组与看门狗、复位、封装内 PSRAM、USB Serial/JTAG、以太网 MAC、同步 TCP/IP |
| [`esp32p4-usb`](esp32p4-usb/) | **USB 栈**：DWC OTG 全速/高速控制器的设备模式与主机模式驱动（slave 模式、轮询）；协议层全部在跨仓库共享的 [`usb-stack`](../../rp2350/usb-stack)（设备状态机、标准请求、class、主机枚举与控制/bulk/interrupt 传输、HID 键盘） |
| [`esp32p4-lp`](esp32p4-lp/) | **LP 核**：LP 启动代码/向量表/trap、LP GPIO/ADC/温度传感器与信箱、模拟 I2C 的 LP 侧实现、共享内存 ABI，以及 HP 侧 `LpCore`/`LpMailbox`；LP 固件放在 [`esp32p4-lp-examples`](esp32p4-lp-examples/)（独立 workspace，目标 riscv32imac），编 HP 代码时自动构建 |
| [`esp32p4-examples`](esp32p4-examples/) | 示例：GPIO2 blink、UART 回环、I2C 扫描、SPI 主机/从机自检与 SPI DMA、PARL_IO 内部回环、SD 卡读写、ADC 单次与扫描采样、GDMA 存储到存储拷贝、PSRAM 初始化与分区、USB Serial/JTAG、USB CDC、UAC 2.0 声卡、USB HID 主机 |
| [`xtask`](xtask/) | 构建辅助：`cargo xtask gen-pac`（从 `esp32p4.yaml` 生成 PAC）、`cargo xtask svd-to-yaml`（由厂商 SVD 重建 YAML）、`cargo xtask boot-image`（把裸机 ELF 转成 ROM 在 `0x2000` 加载的镜像） |

依赖方向是单向的：`macro` / `rt` → `pac` → `esp32p4` / `esp32p4-usb` → `examples`；
`esp32p4-lp` 只依赖 `pac`。

## 快速开始

需要 `riscv32imafc-unknown-none-elf` target 和 [`espflash`](https://github.com/esp-rs/espflash)：

```bash
rustup target add riscv32imafc-unknown-none-elf
cargo install espflash

cd esp32p4-examples
cargo run --bin blink
```

`blink` 每 500 ms 翻转 GPIO2。完整的构建与烧写、日志配置见
[`docs/usage.md`](docs/usage.md#快速开始)。

## 示例

- `blink` — GPIO2 翻转
- `uart` / `uart_dma` — UART 回环与 UHCI DMA
- `i2c_scan` / `i2c_slave` — I2C 主机扫描与从机
- `spi` / `spi_dma` — SPI 主机/从机与 GDMA-AXI
- `parlio` — PARL_IO 内部回环（TX 主 → RX 从，4 位）
- `adc` / `adc_continuous` — ADC 单次、扫描与连续采样
- `psram` / `psram_dma` — PSRAM 初始化与 DMA 语义
- `usb_cdc` / `usb_uac2` / `usb_host_hid` / `usb_host_iso` — USB 设备（CDC-ACM、UAC 2.0 声卡）与主机（HID、等时流）
- `emac` / `net_tcp_echo` — 以太网与 TCP/IP
- `multicore` — 双 HP 核
- `lp_core` — LP 核启动、心跳与信箱 ping-pong
- `lp_peripherals` — LP 引脚模型、GPIO 中断、UART/I2C/TIMER/WDT 自检（结果见 usage.md）
- `lp_adc` — LP ADC 的 one-shot 与阈值监视唤醒（HP 侧驱动焊盘给电平）
- `lp_tsens` — LP 温度传感器的读数与自动监测唤醒
- `light_sleep` — HP 核浅睡：RTC 定时器验证 + 一次睡眠请求（进入尚未打通）

完整列表和逐项说明见 [`docs/usage.md`](docs/usage.md#示例)。

## 文档

- [使用说明](docs/usage.md) — 外设、总线、USB、网络、DMA、PWM、定时器、示例与日志
- [系统与启动](docs/system.md) — 内存布局、双核、machine timer、PAC 生成、工具链与验证
- [路线图](docs/roadmap.md)
- [启动与镜像布局](docs/boot.md)
- [LP 核方案](docs/lp-core.md)
- [风格指南](docs/style-guide.md)

## 当前范围

已实现 PAC、启动/trap、双 HP 核、GPIO/中断、UART/I2C/SPI/PARL_IO/SD、ADC/TSENS、
GDMA-AHB/AXI 与 DW_GDMA、LEDC/RMT/PCNT/MCPWM、CAN、I2S、USB、EMAC/smoltcp、
PSRAM/MMU/cache、eFuse、时钟/定时器/看门狗、LP 核（启动 + 信箱，LP 外设待补）。

尚未实现 LP 引脚模型与 LP 外设、低功耗睡眠、中断嵌套、完整的 USB OTG 主机/设备栈、EMAC 的
MII/校验和/PTP、运行时 Flash 读写、eFuse 编程等。完整列表见
[`docs/system.md`](docs/system.md#当前范围) 与 [`docs/roadmap.md`](docs/roadmap.md)。

## 许可证

MIT OR Apache-2.0

每个可发布 crate 目录里的 `LICENSE-APACHE` / `LICENSE-MIT` 是指向仓库根同名文件的软链接，
`cargo package` 会跟随链接、把实际内容打进 `.crate`（不是把链接本身打进去）。
