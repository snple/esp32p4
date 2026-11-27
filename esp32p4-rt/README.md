# esp32p4-rt

ESP32-P4 高性能 RISC-V 核的最小运行时。

## 代码组织

`_start`、`_start_trap` 是 `src/rt.rs` 里的 `global_asm!` 字符串，没有单独的
`.S` 文件；它们必须在任何 Rust 代码用到栈之前执行，用汇编写最直接。

`asm.rs` 里的内联汇编写数字标签时从 `2` 开始：`1b` 会被当成二进制字面量，
`binary_asm_labels` 是 deny 级 lint。

## 启动流程

ESP-IDF 2nd-stage bootloader 完成：

1. 映射两个 flash 段（DROM + IROM）；
2. 把 RAM 段拷贝到各自虚拟地址；
3. 跳到 ELF entry（`_start`）。

`_start` 然后：

1. 设置 `gp`、`sp`；
2. 清零 `.bss`；
3. 安装 direct-mode `mtvec`，关闭 `MIE`、清零 `mie`；
4. 设置 `mstatus.FS = Dirty`；
5. `call main`，返回后原地循环。

## Trap

`_start_trap` 保存 `ra/t0-t6/a0-a7`（带 F 扩展时再加 `fcsr` 与
`ft0-ft11`/`fa0-fa7`），把栈帧指针传给 `_start_trap_rust`：

- 中断：`mcause` 的低位就是 CLIC id，交给 [`dispatch`](src/interrupt.rs)
  分发到该 CPU 中断线注册的 handler，然后 `mret` 返回；
- 异常：没有恢复路径，把 `mcause` / `mepc` 写进 `TRAP_CAUSE` / `TRAP_EPC`
  后 `wfi` 停住，方便调试器查看。

`_start_trap`、`_start_trap_rust` 和 `dispatch` 都在 `.trap` 段，`link.x` 把它
放进 RAM：中断可能在 flash cache 挂起（flash 写、MSPI 调频）时到来，整条
分发路径都不该取 flash。handler 自己要在 cache 关闭时运行，需要标
`#[ramfunc]` 或 `#[tcmfunc]`。

P4 的中断控制器是 **CLIC**（48 条中断线、8 级优先级）。`_start` 把 `mtvec` 设为
direct 模式（`MODE=0`）：所有异常和中断都进同一个 `_start_trap`。以后若要
硬件向量化，需要配置 `mtvt` 指向 64 字节对齐的向量表，并把 `mtvec.MODE`
设为 3。

## 链接脚本

`build.rs` 把 `link.x` 放到 `OUT_DIR` 并加入链接搜索路径。`link.x`：

- `ENTRY(_start)`、`EXTERN(main)`；
- `INCLUDE memory.x`（由应用自己的 `build.rs` 提供）；
- 段 0：`.flash.appdesc` + `.rodata`；
- 一个 NOLOAD 间隙段（bootloader 要求 P4 镜像恰好两个 flash 段）；
- 段 1：`.init` + `.text`；
- RAM：`.trap`（中断入口与分发器，bootloader 拷贝）、`.data`（bootloader 拷贝）、
  `.bss`（`_start` 清零）、`.stack`。

应用侧 `memory.x` 模板（v3.0+ die）：

```ld
MEMORY
{
    ROM : ORIGIN = 0x40000020, LENGTH = 0x4000000 - 0x20
    RAM : ORIGIN = 0x4FF20000, LENGTH = 0x8DFC0
}
```

`0x4FF20000` 对应 bootloader 默认保留 128 KB L2 cache；`0x4FFADFC0` 是
可用 RAM 顶端，其上是 ROM 的 `.data`/`.bss`。内部 SRAM 里这两个洞的位置随
die 版本变化（pre-v3.0 把 cache 放顶部、ROM 数据放中间，单区会同时踩到），
换版本时要连 bootloader 一起改，见 `docs/boot.md` §3 与 §8。

## 应用描述符

`src/app_desc.rs` 提供一个 256 字节的 `esp_app_desc_t`，放在
`.flash.appdesc`。这是 `espflash` 生成 ESP-IDF 应用镜像时要求的；
普通启动不依赖其中的版本/项目名字段。

## 模块

- `asm`：`nop` / `wfi` / `fence` / `ebreak` / `delay_cycles`
- `register`：`mstatus` / `mtvec` / `mcause` / `mepc` / `mhartid` /
  `mcycle` / `minstret` / `misa`
- `interrupt`：`disable` / `enable` / `restore` / `free`
