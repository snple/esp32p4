# ESP32-P4 启动与镜像布局

本文记录 `esp32p4-rt` 为什么这样写 `link.x`，以及 `espflash` 生成的镜像
在 P4 上如何被 2nd-stage bootloader 接受。内容来自 ESP-IDF 源码
（`components/bootloader_support/src/bootloader_utility.c`、
`components/esp_image_verify/src/esp_image_format.c`）和 TRM。

## 1. 谁加载应用

ESP32-P4 的 ROM 先运行 bootloader，bootloader 再从 app 分区加载应用。
它不是 “ROM 直接跳到 ELF entry” 的裸机流程，因此应用镜像必须符合
ESP-IDF 的 app image 格式。

`espflash` 负责：

- 生成 bootloader + 分区表 + app image；
- 写 app image header、segment header、checksum、SHA256；
- 在 `.flash.appdesc` 存在时，把它所在的段排到第一位并回填
  `app_elf_sha256`。

## 2. bootloader 对 P4 应用的两个硬性要求

### 2.1 恰好两个 flash 段

`unpack_load_app()` 在 `SOC_MMU_DI_VADDR_SHARED`（P4）下：

```c
for (每个 segment) {
    if (load_addr 在 DROM/IROM 范围) rom_index++;
}
assert(rom_index == 2);
```

所以镜像必须有 **两个** load address 位于 `0x4000_0000..0x43FF_FFFF` 的段：

- DROM：app descriptor + `.rodata`
- IROM：`.init` + `.text`

只有 RAM 段的镜像会在 bootloader 里触发 assert。

`espflash` 的 `merge_adjacent_segments()` 会把地址连续的段合并（间隙
≤ 4 字节也会补 0 后合并）。因此 `link.x` 在两个 flash 段之间放了一个
**NOLOAD** 的 `.drom_gap` 段：它不进入镜像，但会把 `.text` 推到下一个
`0x100` 边界，保证 DROM 和 IROM 不会被合并。

### 2.2 第一个段必须有 app descriptor

`verify_segment_header()` 对 segment 0 检查：

- `data_len >= sizeof(esp_app_desc_t)`（256 字节）；
- 段数据开头的 `magic_word == 0xABCD5432`；
- 如果 `mmu_page_size` 字段非 0，使用该值；为 0 时使用传统默认页大小；
- `(segment_data_offset % page_size) == (load_addr % page_size)`。

`esp32p4-rt/src/app_desc.rs` 提供 256 字节的 `esp_app_desc_t`，通过
`#[unsafe(link_section = ".flash.appdesc")]` 放到第一个段的最前面。
`espflash` 还会把 `app_elf_sha256` 回填到这个结构里。

## 3. 当前布局

`esp32p4-examples/memory.x`：

```ld
MEMORY
{
    ROM : ORIGIN = 0x40000020, LENGTH = 0x4000000 - 0x20
    RAM : ORIGIN = 0x4FF20000, LENGTH = 0x8DFC0
    SPM : ORIGIN = 0x30100000, LENGTH = 0x2000
}
```

`0x40000020` 跳过 24 字节 image header + 8 字节第一个 segment header。

`0x30100000` 是 8 KB HP SPM（寄存器里叫 HP TCM），同时也被 CPU 复位向量
占用；ESP-IDF 的 `spm_idram_seg` 把整块交给应用，bootloader 的
`verify_load_addresses()` 有专门的 `esp_ptr_in_spm()` 分支接受它。
`link.x` 用它放 `#[tcmfunc]` / `#[tcmdata]` 的代码和数据。

**这份 `memory.x` 面向 v3.0+ die**：128 KB L2 cache 切在 L2MEM 底部
（`0x4FF0_0000`..`0x4FF2_0000`），应用可用 RAM 从 `0x4FF2_0000` 连续到
`0x4FFA_DFC0`（2nd-stage bootloader 的 `iram_loader_seg` 起点），ROM 自己的
`.data`/`.bss` 在顶部 `0x4FFB_FBB0`..`0x4FFC_0000`，位于 `RAM` 之上、碰不到。

### 768 KB L2MEM 内部的洞随芯片版本变化

L2RAM 与 L2 cache 共享这 768 KB，ROM 还占一段，**两个洞的位置由 die 版本
决定**（IDF 里对应 `CONFIG_ESP32P4_SELECTS_REV_LESS_V3`）：

| die | L2 cache | ROM 的 `.data`/`.bss` | 应用可用 RAM |
|-----|----------|----------------------|--------------|
| v3.0+（本节默认） | 底部 `0x4FF0_0000`..`0x4FF2_0000` | `0x4FFB_FBB0`..`0x4FFC_0000` | `0x4FF2_0000`..`0x4FFA_DFC0` 一整块 |
| pre-v3.0（v1.x，revision < 300） | **顶部** `0x4FFA_0000`..`0x4FFC_0000` | **中间** `0x4FF3_FBA4`..`0x4FF4_0000` | 被切成两段，见 [§8](#8-换-die-版本或-bootloader) |

本仓库的开发板是 v1.3（revision 103），属于 pre-v3.0，实测数据：

- `0x4FF3_FBA4`..`0x4FF4_0000` 里有 53 个非零字，符号化成
  `rom_default_spiflash_legacy_data`、`rom_default_cache_internal_table`、
  `ets_printf_lock`、`ets_ops_default_table` 等——是 ROM 的活数据。
  把它清零后，下一次 ROM 调用（`Cache_WriteBack_Addr`、PSRAM 初始化）不再返回；
  清零再原样恢复则一切正常；
- `0x4FFA_0000` 起写标记、用 1 MB PSRAM 流量刷两遍 L2、再读回，标记丢失；
  `0x4FF9_F000` 及以下全部保持。

也就是说**在 v1.3 板子上用本节这份 v3 布局**，`.bss` 一旦超过约 130 KB
（`0x4FF3_FBA4 - 0x4FF20000`）就会清掉 ROM 数据，ROM 调用随之挂死；顶端
`0x4FFA_0000` 以上还落在 cache 里。在那样一块板子上调试要换成 §8 的两窗口
布局。

输出段顺序：

```text
.flash.appdesc   ROM  0x40000020   (256 B)
.rodata          ROM  紧随其后
.drom_gap        ROM  NOLOAD，仅推进地址
.text            ROM  下一个 0x100 边界
.trap            RAM  bootloader 拷贝（中断入口 + 分发器）
.ramfunc         RAM  bootloader 拷贝（#[ramfunc]）
.tcm.text        SPM  bootloader 拷贝（#[tcmfunc]）
.tcm.data        SPM  bootloader 拷贝（#[tcmdata]）
.data            RAM  bootloader 拷贝
.bss             RAM  _start 清零
.stack           RAM  NOLOAD
```

debug 构建的 `blink` 镜像（`espflash save-image` 解析结果）：

```text
seg0: addr=0x40000020 len=0x1108   # appdesc + rodata
seg1: addr=0x00000000 len=0x1c8    # espflash 填充段，bootloader 忽略
seg2: addr=0x40001300 len=0x3400   # text
```

`unpack_load_app` 只数 load address 落在 flash 窗口的段，这里正好是 seg0 和
seg2，满足 `rom_index == 2`。seg1 的 `addr=0` 不在 RAM/flash 范围，
`should_load/should_map` 都为 false。

带 RAM 段的镜像（例如 `tcm` 例程）在这些之外再加 RAM/SPM 段，flash 段仍然只有
两个：

```text
seg0: addr=0x40000020 len=6544    # flash: appdesc + rodata
seg1: addr=0x30100000 len=120     # SPM: .tcm.text + .tcm.data
seg2: addr=0x4ff20000 len=192     # RAM: .ramfunc + .data
seg3: addr=0x40001b00 len=16944   # flash: text
seg4: addr=0x4ff200c0 len=976     # RAM: 未初始化但仍需加载的数据
```

## 4. `.data`、`.ramfunc`、`.tcm.text` 和 `.bss`

- `.data`：VMA 在 RAM，espflash 把它作为 RAM segment 写进 app image；
  bootloader 在验证阶段 `memcpy` 到 VMA。因此 `_start` **不**需要从 flash
  拷贝 `.data`。
- `.bss`：NOLOAD，不进入镜像；`_start` 用 `sw zero` 清零。
- `.stack`：NOLOAD，`_stack_start` 在段尾。
- `.ramfunc` / `.tcm.text` / `.tcm.data`：与 `.data` 同一个机制——VMA 在 RAM
  （或 SPM），espflash 把它们作为 RAM segment 写进镜像，bootloader 拷贝。
  `#[ramfunc]` 的函数在 flash cache 挂起时仍可执行，`#[tcmfunc]` 的走 CPU
  自己的总线、不经 cache；两者都只影响被标记的那个函数，它调用的东西仍在
  flash。
- `.trap`：同样是 RAM segment（bootloader 拷贝），装 `_start_trap`、
  `_start_trap_rust` 和分发器 `dispatch`。放在 flash 里的话，中断恰好落在
  cache 挂起期间就会取指失败；放 RAM 后整条路径直到调用 handler 都不碰
  flash（只剩边界检查失败时才会走到的 panic 分支），
  `#[ramfunc]`/`#[tcmfunc]` 的 ISR 才真正能在 cache 关闭时跑完。

如果以后把 `.data` 的 LMA 放到 flash，需要自己加 `AT > ROM` 并在 `_start`
里拷贝；同时注意 espflash 的 `load_address()` 会把 LMA 在 flash 的段按 VMA
（RAM）作为 load address，bootloader 仍会拷贝一次。

## 5. 启动汇编

```text
_start:
    gp = __global_pointer$
    sp = _stack_start
    zero .bss
    mtvec = _start_trap
    mie = 0; mstatus.MIE = 0
    mstatus.FS = Dirty
    call main
    loop
```

### `mtvec` 必须 64 字节对齐

P4 的 HP 核只运行在 CLIC 模式下：`mtvec` 的低位读回总是 `0b11`（MODE=3），
trap 向量基地址取 `mtvec & !0x3f`。因此 `_start_trap` 必须 **64 字节对齐**，
否则基地址落在函数体中间：任何异常都会跳到错误的指令上，异常处理循环里
再出错，表现为**整个核挂死**（`TRAP_CAUSE` 永远写不进去），约 9 s 后被 RTC
看门狗复位——看起来就像“程序没运行、设备每 10 s 重连一次”。

### `mintthresh` / `mintstatus` 不可用

`csrr`/`csrw` 访问 CLIC 的 `mintthresh`（CSR `0x347`）和 `mintstatus`
（CSR `0xFB1`）在 P4（v1.3 实测）上会触发 **illegal instruction** 异常，
尽管 TRM 把它们列为已实现。运行时不碰这两个 CSR：阈值保持复位值 0
（接受所有级别），处理中状态由软件记录。

> 这两条都是“启动即挂死”的坑：`interrupt::init()` 曾写过 `mintthresh`，
> 而 trap 入口只有 4 字节对齐，于是任何示例都到不了 `main`。

## 6. bootloader 交接到应用时的状态

应用入口不是“干净复位”，有几处 bootloader 留下的状态必须处理（`startup::init()`
在 `#[main]` 里做）：

| 状态 | bootloader 行为 | 应用必须做什么 |
|------|-----------------|----------------|
| RTC 看门狗（`LP_WDT`） | `CONFIG_BOOTLOADER_WDT_ENABLE` 默认 `y`，以 9 s 超时启动（`CONFIG_BOOTLOADER_WDT_TIME_MS`）后**不关闭** | 解锁 `WPROTECT` → 清 `CONFIG0.WDT_EN` → 重新加锁。否则约 9 s 后被复位 |
| SWD（超级看门狗） | `bootloader_super_wdt_auto_feed()` 已设置 `SWD_AUTO_FEED_EN` | 无需处理 |
| TIMG0/TIMG1 MWDT | 只关闭 flashboot 保护，不保证定时器停止 | 防御性关闭（先开 `PERI_CLK_CTRL{20,21}` 的 WDT 时钟） |
| core 1 | 只启动 core 0 | 停放 core 1：`PMU.cpu_sw_stall=0x86`、清 `CORE1_CPU_CLK_EN`、置 `RST_EN_CORE1_GLOBAL` |
| 分支预测器 | 保持关闭（cache 配置期间不能用） | 可选：`csrs 0x7c1` 打开，只影响性能 |
| `.data` 段 | 已 `memcpy` 到 VMA | 无需拷贝 |
| `mtvec`/`mie`/`mstatus.FS` | 未替应用设置 | `_start` 设置 |

`CONFIG_BOOTLOADER_WDT_DISABLE_IN_USER_CODE` 默认 `n`，含义是“由 ESP-IDF 应用关闭”，
不是“bootloader 已关闭”——所以裸机程序必须自己关。

## 7. 验证镜像

```bash
cd esp32p4-examples
cargo build --bin blink
espflash save-image --chip esp32p4 \
  ../target/riscv32imafc-unknown-none-elf/debug/blink /tmp/blink.bin
```

可以用下面的脚本检查段数和 entry：

```python
import struct
b = open('/tmp/blink.bin', 'rb').read()
magic, segcount, _, _, entry = struct.unpack_from('<BBBBI', b, 0)
print(f"magic={magic:#x} segments={segcount} entry={entry:#x}")
off = 24
for i in range(segcount):
    addr, length = struct.unpack_from('<II', b, off)
    off += 8
    print(f"  seg{i}: addr={addr:#x} len={length:#x}")
    off += (length + 3) & ~3
```

期望：

- `magic == 0xe9`；
- flash 段（`addr` 在 `0x4000_0000..0x43FF_FFFF`）恰好 2 个；
- 第一个 flash 段以 `32 54 cd ab`（`0xABCD5432` 小端）开头；
- `entry` 落在第二个 flash 段内。

## 8. Rust 版二级 bootloader（`esp32p4-boot`）

`esp32p4-boot` 是用 Rust 重写的二级 bootloader，取代 IDF 那一份。它放在
`0x4FFADFC0`（正是应用 `RAM` 的上界），所以两者内存永不重叠；整份镜像只有 RAM
段，ROM 直接拷进去执行。

已完成并上板实测（v3.2 die，日志走 ROM 的 `ets_printf`，不依赖自己的时钟/USB
初始化）：

| 步骤 | 结果 |
|------|------|
| ROM 加载本镜像（3 个 RAM 段）并跳入 | ✅ |
| 关 ROM 为 flash boot 打开的看门狗（`TIMG0`/`TIMG1`/`LP_WDT`） | ✅ 见下 |
| 超级看门狗（SWD）自动喂狗 | ✅ 见下 |
| 时钟树：CPLL 400 MHz、SPLL 480 MHz、CPU 100 MHz | ✅ 读回 `cpu 100 / cpll 400 / spll 480` |
| L2 cache 128 KB + MMU 页表 + cache 开关 | ✅ 与 IDF bootloader 交出的寄存器一致 |
| 读 `0x8000` 分区表、校验它的 md5 | ✅ 表尾的 `0xEBEB` 条目覆盖它前面的所有条目 |
| 按 `otadata` 选 OTA 槽（两份 select 条目取有效且 `seq` 大的） | ✅ 六个场景见下 |
| 按住 GPIO3 开机 → 忽略 `otadata`，强制 `factory` | ✅ 板上按键实测 |
| 选中槽是空的 → 按 IDF 的顺序回退（低槽 → factory → 高槽） | ✅ `no app image in slot 2` 后落到 `ota_0` |
| 全镜像 SHA-256 与尾部摘要比对 | ✅ |
| flash 段映射进 cache 窗口、RAM 段拷贝到目标地址 | ✅（映射期间停 L2） |
| 交接给应用 `_start` | ✅ `flash` 例程、USB 心跳例程都跑通 |

### 交接失败过的地方（按发现顺序）

1. **看门狗没真正关掉**。`TIMG0_WDTCONFIG0` 的 `WDT_FLASHBOOT_MOD_EN` 是写保护的：
   不先写 `WDTWPROTECT` 的 key `0x50D8_3AA1`，那次 clear 会被硬件丢掉。仅清
   `WDT_EN` 也不够——flashboot 位本身就能让看门狗继续跑，应用起来约 0.6 s
   （25 000 000 个 40 MHz tick）后被 `HP_SYS_HP_WDT_RESET` 复位。TIMG0、TIMG1、
   `LP_WDT` 三个都要先解锁再清。IDF 的 `bootloader_config_wdt` 就是这么做。
2. **超级看门狗（SWD）没人喂**。RTC 看门狗关掉之后 `LP_WDT` 的 SWD 仍在计数，
   不设 `SWD_CONFIG.SWD_AUTO_FEED_EN` 就会周期性复位（实测约 3.5 s，表现为 USB
   设备反复重新枚举）。IDF 由 `bootloader_super_wdt_auto_feed()` 打开自动喂狗，
   应用不负责这件事。
3. **时钟树**。ROM 交出来时 CPU 跑 40 MHz 晶振、两个 PLL 都没开，所以应用里任何
   `PLL_F80M`（UART）、48 MHz（USB PHY）来源的时钟都是死的。半合用的做法是
   `ClockTree` 把 CPLL 设 400、SPLL 设 480、CPU 设 100 MHz。
4. **L2 cache 大小**。L2MEM 和 L2 cache 共用 768 KB，切多少给 cache 决定应用
   `RAM` 从哪开始；`esp32p4-examples/memory.x` 假定 IDF 的 128 KB
   （`0x4FF0_0000`..`0x4FF2_0000`）。改 MMU 之前按 IDF 的
   `set_cache_and_start_app` 停 L2、刷掉整段窗口的 cache line、装映射、再开 L2。
5. **`ets_printf` 只吃 C 字符串**。分区标签是 16 字节定长数组，不给它补 NUL
   就会顺着 `.rodata` 一路打印下去（表现为多行日志被拼成一行乱码）。

### 一个 warm reset 的坑

复位**不会**清 `LP_AON_CLKRST` 里的 `ROOT_CLK` 选择。只要之前任一程序把
`ROOT_CLK` 切到 CPLL，下一次启动 `root_source()` 就已经是 CPLL，而
`set_pll_frequency(Cpll, …)` 在这种情况下会 panic（它拒绝在 CPLL 正供根时钟时
重新调它）。bootloader 要先切回晶振、把分频链置 1，再重新配 PLL。

### 镜像头的 flash 模式要跟 IDF 那份一致

ROM 按 **bootloader 镜像头**里的 `spi_mode`/`spi_size`/`spi_speed` 配置 flash 与
cache，而 `esp32p4-boot` 之后不再重配。`esptool elf2image` 默认写 QIO，实测这种
镜像交出去后应用虽然能跑（flash 侧写测试的指纹能写进去），但应用自己的 USB 串口
时有时无；改成与 IDF bootloader 相同的 **DIO / 40 MHz / 32 MB** 后稳定。

镜像由 `cargo xtask boot-image` 生成（[xtask/src/boot_image.rs](../xtask/src/boot_image.rs)），
产物与 `esptool --chip esp32p4 elf2image --flash-mode dio --flash-freq 40m
--flash-size 32MB` 逐字节相同（实测 v3.2，13424 字节），但不需要 Python 工具链：

```bash
cargo build -p esp32p4-boot --target riscv32imafc-unknown-none-elf --release
cargo xtask boot-image
espflash write-bin 0x2000 target/riscv32imafc-unknown-none-elf/release/esp32p4-boot.bin
```

它做的事就是写这份格式：24 字节镜像头（段数、flash 模式/尺寸/频率、入口、
`wp_pin=0xEE`、chip id 18、版本范围、`hash_appended`）、每段 8 字节头加数据、
一个 16 字节块末尾的 XOR 校验字节，最后是覆盖校验字节的 SHA-256。段必须是 RAM：
落在 flash 窗口里的段会被拒绝（那需要 `elf2image` 的 MMU 页对齐与
`.flash.appdesc` 重排，而 `esp32p4-boot` 按设计没有 flash 段）。

`espflash save-image` 不适用：镜像里没有 app descriptor，它拒绝转换。
另外必须用 `--release`：`esp32p4-boot` 的代码段挤在 32 KB 的 RAM 区里，debug 版链接不进
（改动前就已经如此，`cargo check --workspace` 不受影响）。

### 烧写前要知道的一件事

应用一旦初始化 USB-Serial/JTAG 并正常跑起来，`espflash` 的复位握手就进不去
（板子没有独立的 USB-UART 桥），只能断一次电。验证时先在 RAM 里留一条退路，或者
把 IDF bootloader 备份好：

```bash
espflash read-flash 0x2000 0x6000 idf_bootloader.bin   # 先备份
espflash write-bin 0x2000 idf_bootloader.bin           # 恢复
```

`espflash flash` **默认**写它内置的那份 bootloader（按 die 版本挑
`esp32p4-v0`/`esp32p4-v3`），所以 `cargo run` 一次就把 `0x2000` 换回 IDF 那份——启动
日志里 `load:0x4ffb60d0 / 0x4ffab2c0 / 0x4ffadfc0`、`entry 0x4ffab2ca` 和那句
`ESP-IDF v6.1 2nd stage bootloader` 就是它（本仓库这份是 `0x4ffadfc0 / 0x4ffae400 /
0x4ffb6000`，`entry 0x4ffae400`）。

`espflash flash` 有 `--bootloader <FILE>`，它把给的文件**原样**写到 `0x2000`（实测
4.7.0：回读与 `esp32p4-boot.bin` 逐字节相同，启动日志显示上面那组段地址与
`esp32p4-boot: second stage, in Rust`）：

```bash
espflash flash --chip esp32p4 \
    --bootloader target/riscv32imafc-unknown-none-elf/release/esp32p4-boot.bin \
    target/riscv32imafc-unknown-none-elf/release/blink
```

会用到 `cargo run` 的话，把同一个选项加进 runner
（[esp32p4-examples/.cargo/config.toml](../esp32p4-examples/.cargo/config.toml)），
路径相对该 crate 目录，且 `esp32p4-boot.bin` 要先由 `cargo xtask boot-image` 生成：

```toml
runner = "espflash flash --chip esp32p4 --bootloader ../target/riscv32imafc-unknown-none-elf/release/esp32p4-boot.bin --monitor --log-format defmt"
```

注意它仍会写**自己的分区表**（`nvs`/`phy_init`/`factory@0x10000`），除非用
`--partition-table <CSV>` 指定；应用的落点也由那张表决定。

另一种做法是自己合成一个镜像，一次写完 bootloader + 分区表 + 应用（不需要先有
espflash 的默认布局，也不用连着写两次）：

```bash
espflash save-image --chip esp32p4 --merge --skip-padding \
    --bootloader target/riscv32imafc-unknown-none-elf/release/esp32p4-boot.bin \
    --flash-mode dio --flash-freq 40mhz --flash-size 32mb \
    target/riscv32imafc-unknown-none-elf/release/blink flash.bin
espflash write-bin 0x2000 flash.bin     # bootloader + 分区表 + 应用
```

### probe-rs 也会写 bootloader，而且擦得更狠

`probe-rs download` / `probe-rs run` 对 ESP 目标的默认 `--binary-format` 是 `idf`
（probe-rs-espressif 的 target yaml 里写死），走的是 espflash 的
`IdfBootloaderFormat`：**bootloader + 分区表 + 应用**三段，分别落到 `0x2000`、
`0x8000`、应用分区的偏移。不指定 bootloader 时用它内置的那份
`esp32p4-v3-bootloader.bin`（22864 字节），实测刷完回读 `0x2000` 是
`e9 03 02 1f ca c2 fa 4f`（入口 `0x4ffac2ca`，就是 IDF 那份），本仓库的镜像
（`… 00 e4 fa 4f`，入口 `0x4ffae400`）被覆盖。

要保留自己的那份，就用同名的选项：

```bash
probe-rs download --chip esp32p4 \
    --idf-bootloader target/riscv32imafc-unknown-none-elf/release/esp32p4-boot.bin \
    target/riscv32imafc-unknown-none-elf/release/blink
```

分区表与落点用 `--idf-partition-table <CSV>`、`--idf-target-app-partition <标签>`；
不带它们时写的是 espflash 默认那张三项的表。

还有一点比 bootloader 更容易踩：它**先把 `0x2000` 到应用末尾整段擦掉**再写三段。
实测在 `0x9000` 放 1 KB 的 `0xA5` 标记，`probe-rs download` 之后读回全 `0xFF`，
`otadata`（本仓库布局的 `0xD000`）里的 `seq` 也被清空——所以 `nvs`/`otadata`
这些夹在中间的分区会一起没，别把它当成"只写应用"。

### 串口没输出时，先怀疑 USB 端点，不是交接

症状：`espflash monitor` 只看到 ROM 与本 bootloader 的日志，应用一句没有，紧接着
每秒一条 `Serial write timed out`；`cat /dev/ttyACM0` 读到 0 字节，连 ROM 自己的
`rst:`/`load:` 行也可能断在 `Build:` 之后。这类"整条链路都哑了"的现象出自 CDC
端点本身（主机在包还没被取走时关掉端口、或复位时端点状态没对齐，HAL 的
[`usb_serial_jtag`](../esp32p4-hal/src/usb_serial_jtag.rs) 模块文档记了同一类故障），
不是交接失败——复位 USB 侧就好，不用重烧。

判断应用到底在不在跑，不用接调试器：`led.toggle()` 会把 GPIO2 设成输出并每秒翻转。

```bash
probe-rs read --chip esp32p4 b32 0x500e0020 1   # GPIO_ENABLE 的 bit2 = 1：输出已开
probe-rs read --chip esp32p4 b32 0x500e0004 1   # 隔半秒再读一次，bit2 与上次不同即活着
```

恢复办法：`espflash … --before usb-reset`（或断一次电）。之后同一条命令能把启动日志
和 `defmt` 的 `tick` 一起打出来：

```
starting the application at 40000500
823.860923 [INFO ] hello from ESP32-P4 over USB Serial/JTAG
824.861018 [DEBUG] tick 1
```

### 启动哪个 app

选择顺序与 ESP-IDF 的 `bootloader_utility_load_boot_image` 一样，只是没有
rollback/抗回滚那部分：

1. 分区表：`0x8000` 起最多 `0xC00` 字节，`0x50AA` 是条目、`0xEBEB` 是 md5 条目（覆盖它
   前面的所有字节）、`0xFFFF`+`0xFF`/`0xFF` 是结束条目。md5 对不上就停在这里，不猜。
2. `otadata`（type `data`、subtype `ota`）里两份 32 字节的 `esp_ota_select_entry_t`，
   相隔一个 4 KB 扇区：`ota_seq`(4) + `seq_label`(20) + `ota_state`(4) + `crc`(4)。
   有效的条件是 `ota_seq != 0xFFFFFFFF`、`ota_state` 不是 `INVALID`/`ABORTED`，且
   `crc` 等于 ROM 的 `crc32_le(0xFFFFFFFF, &ota_seq, 4)`——只覆盖 `ota_seq` 四个字节，
   这是 IDF v6 的写法（`esp_rom_crc32_le` 是 zlib 那套「进来先取反、出去再取反」的语义，
   所以它的值不等于 `zlib.crc32`）。
3. 槽位：`1 + (ota_seq - 1) % 槽数`，0 号是 `factory`。没有可用的 `otadata` 就先用
   `factory`；再往下按「低槽 → factory → 高槽」的顺序试，第一个镜像头（`0xE9`）有效的
   才加载。
4. 按键（GPIO3，按下为低）开机时跳过第 2、3 步，直接走 `factory`：更新永远不会写它，
   所以这是把板子拉回来的那条路。没有 `factory` 时仍会退到 `ota_0`。

上板验证用的布局（`espflash flash --partition-table ota.csv …`，两个 app 分别是
`blink` 与 `clock`）：

```csv
# Name,   Type, SubType,  Offset,   Size,     Flags
nvs,      data, nvs,      0x9000,   0x4000,
otadata,  data, ota,      0xd000,   0x2000,
phy_init, data, phy,      0xf000,   0x1000,
factory,  app,  factory,  0x10000,  0x200000,
ota_0,    app,  ota_0,    0x210000, 0x200000,
ota_1,    app,  ota_1,    0x410000, 0x200000,
```

实测：`otadata` 全空 → `factory`；`seq=2` → `ota_1`（跑 `clock`）；`seq=1` → `ota_0`；
第一份 CRC 坏、第二份好 → 仍按 `seq=2` 走 `ota_1`；两份都坏 → `factory`；`seq=2` 但
`ota_1` 头被擦 → `no app image in slot 2` 后落到 `ota_0`；按住按键 + `seq=2` →
`recovery button held: forcing factory`。

### `espflash` 会在段表里插一个零地址段

症状：某个应用的启动日志停在 `copied segment 00000001`，后面什么都没有，也没有
`cannot copy segment`。同一个 bootloader 换别的应用就正常。

原因在应用镜像的段表。`espflash` 为不占满段头的 RAM 段补了一个 **`load = 0`** 的填充段，
例如 `rtc_timer` 的一个构建：

```text
seg 0: load 0x40000020 len 0x604   (flash)
seg 1: load 0x4ff20000 len 0x1b8   (RAM)
seg 2: load 0x00000000 len 0xc     (padding)
seg 3: load 0x40000800 len 0x5068  (flash)
```

bootloader 原来只检查 `load + len > 0x4ffc0000`，所以 `load = 0` 的段被当成普通 RAM 段
拷到**地址 0**——那是 ROM，写下去核就停了。现在的判断是：段必须在应用 RAM
（`0x4ff20000..0x4ffc0000`）里才拷贝，既不在 flash 窗口也不在 RAM 的段打印
`skipped segment N` 后跳过。diagnostics 上这两行日志现在是三段式：
`copied` / `skipped` / `mapped`。

### 已知问题：外部中断停在陷阱入口

**现象**：任何外部中断只要被 CPU 接受，核就停住。可复现的最小形态是把一个比较器武装好
再打开全局中断；应用在此之前的所有输出都正常，之后一句都没有。`alarm`（`SYSTIMER` 的
alarm 中断）一样，所以与 `RTC_TIMER` 无关。

**已经排除的**（都用 probe-rs 读了寄存器）：

- 源与路由：矩阵 `LP_TIMER_REG_0_INT_MAP` 读回路由到的线正确，`INT_STATUS` 里该源为 1；
- CLIC：`clicintip[37]` = 1、`clicintie[37]` = 1、`clicintattr[37]` = `0xc0`（machine、
  正电平、共享入口）、`clicintctl[37]` = `0x1f`（level 0），`mthreshold` 为 0；
- `Level`：换到 1 一样；
- 浮点：应用里 `1.5 * 2` 能算能打印，说明 `mstatus.FS` 与 FPU 本身是好的；
- 段与代码：RAM 里 `_start_trap` 的字节与 ELF 一致，`mtvec` 对齐到 64 字节；
- 处理器状态：`TRAP_CAUSE` 读到 0（没有走异常分支），`IRQ_EPOCH` 读到 0（没进
  `dispatch`），而栈底之上的 `.bss`（`_stack_end` 以下 340 字节处）却被写入了递增的
  计数——像是陷阱入口在保存现场时把栈一路推了下去。

**下一步**：在 `_start_trap` 里加一个 `#[unsafe(no_mangle)]` 的入口计数与 `mepc` 记录
（现在这两个值在 RAM 里，probe-rs 能读），先把"进没进陷阱入口"和"第几条指令出错"分开；
也可以先把 `SAVE_FP` 关掉，一次排除 20 条浮点保存。

### 还缺的

- 写 `otadata`：现在只读，`otadata` 要靠主机或应用写；OTA 的 rollback（应用确认镜像后
  改 `ota_state`）也随之没有；
- 用 4 字节读支持 >16 MiB 的 app 镜像（本 bootloader 自己用 `Flash` 驱动，已经能
  读全 32 MiB，缺的是把段头/cache 窗口这条链也换掉）；
- `MMU_LL_END_DROM_ENTRY` 那一页（IDF 用来让应用找到自己所在的 boot 分区）现在
  没有映射——本仓库的应用不读它，接 `esp_partition` 时要补。

## 9. 换 die 版本或 bootloader

内存图和 bootloader 是一套的，两条必须一起改。

**bootloader 按版本选**。espflash 内置两套 P4 bootloader，按 eFuse 里的
revision 挑：`esp32p4-v0`（revision < 300）与 `esp32p4-v3`（≥ 300）。两者段地址
完全不同（v0 从 `0x4FF28ED0` 起、`iram_loader_seg` 到 `0x4FF2BBD0`；v3 从
`0x4FFAB2C0` 起、`iram_loader_seg` 在 `0x4FFADFC0`）。确认实际用的是哪套：
看启动日志的 `segment N: ... vaddr=0x4FF...`，或 `espflash board-info` 的
revision。

**cache 位置也按版本定**，见 [§3](#768-kb-l2mem-内部的洞随芯片版本变化) 的表。

### 换到 pre-v3.0 die（v1.x，revision < 300）

这类 die 的 L2 cache 在顶部、ROM 数据在中间，连续单区无法同时避开两者，要
换成两个窗口（这也是本仓库在 v1.3 开发板上用的配置）：

```ld
MEMORY
{
    ROM : ORIGIN = 0x40000020, LENGTH = 0x4000000 - 0x20
    RAM : ORIGIN = 0x4FF00000, LENGTH = 0x2BBD0      /* 179 KB */
    RAM_HIGH : ORIGIN = 0x4FF40000, LENGTH = 0x60000 /* 384 KB */
    SPM : ORIGIN = 0x30100000, LENGTH = 0x2000
}
```

同时要：

- `link.x` 里加一个 `NOLOAD` 的 `.ram.high > RAM_HIGH` 段（大缓冲区用
  `#[unsafe(link_section = ".ram.high")]` 放进去）；
- `_start` 清零该段——`NOLOAD` 意味着没有别的东西会把静态变量置零；
- 各自的溢出断言（`_stack_start`、该段结尾）。

`RAM` 止于 2nd-stage bootloader 的 `iram_loader_seg` 起点 `0x4FF2BBD0`（这样
`.data` 的装载地址不会覆盖正在运行的 bootloader）；`RAM_HIGH` 止于 cache
起点 `0x4FFA_0000`。边界附近还有 `0x4FF296B8`（ROM 下载模式共享缓冲）和
`0x4FF28ED0`..`0x4FF35088`（bootloader 镜像），运行期都已废弃，实测可以当
普通 RAM 用。

### 换 cache 大小

bootloader 的 `CONFIG_CACHE_L2_CACHE_SIZE` 不是 128 KB 时，`RAM.ORIGIN`
（v3.0+）或多个区的起点相应平移：256 KB → `0x4FF40000`，512 KB →
`0x4FF80000`，0 KB → `0x4FF00000`；顶端 `0x4FFA_DFC0` 不变。
