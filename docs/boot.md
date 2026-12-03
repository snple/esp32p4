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

已完成并上板实测（日志走 ROM 的 `ets_printf`，不依赖自己的时钟/USB 初始化）：

- ROM 加载本镜像（3 个 RAM 段）并跳入；
- 关闭 ROM 为 flash boot 打开的看门狗保护（`LP_WDT`/`TIMG0` 的
  `WDT_FLASHBOOT_MOD_EN`，不清就会 `HP_SYS_HP_WDT_RESET`）；
- 读 `0x8000` 分区表、选 `factory`（无则第一个 OTA 槽）；
- 读段头、算全镜像 SHA-256 与尾部摘要比对（**通过**，实测 `0x5138` 字节镜像）；
- 把两个 flash 段映射进 cache 窗口（entry 0 = flash 页 1），两个 RAM 段拷到
  目标地址。

**未通**：跳到应用 `entry` 后死机/复位，应用最早的串口输出是乱码 —— 说明 IDF
bootloader 在跳转前还做了我们没做的事，首猜是 **CPU/flash 时钟树**（乱码很像
分频不对），其次是**应用 `memory.x` 假设的 L2 cache 128 KB 布局**。

在此之前板上保留 IDF 的那一份：

```bash
espflash read-flash 0x2000 0x6000 idf_bootloader.bin   # 先备份
espflash write-bin 0x2000 idf_bootloader.bin           # 恢复
```

构建与烧写（bootloader 全在 RAM，`espflash save-image` 因找不到 appdesc 拒绝，
所以用 IDF 自带的 esptool 转镜像）：

```bash
cargo build -p esp32p4-boot --target riscv32imafc-unknown-none-elf
esptool --chip esp32p4 elf2image -o boot.bin \
    target/riscv32imafc-unknown-none-elf/release/esp32p4-boot
espflash write-bin 0x2000 boot.bin
```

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
