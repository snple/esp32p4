//! The PAU and its register DMA: keeping peripheral state across a sleep.
//!
//! A sleep that powers `PD_TOP` down takes every HP peripheral with it, and the
//! state machine brings the domain back up reset. The registers a program had
//! put in there are gone unless something copies them out first — which is what
//! the register DMA in the PAU does: it walks a linked list of descriptors in
//! RAM, copying register blocks to memory before the sleep and back afterwards,
//! without the CPU running.
//!
//! The descriptors are [`Retention`]'s: it lays them out in a scratch area the
//! caller provides and hands back the address of the first one. A node covers
//!
//! - a block of consecutive registers ([`Retention::continuous`]),
//! - selected words of a block, by bitmap ([`Retention::addr_map`]),
//! - a masked write, e.g. "clear this interrupt" ([`Retention::write`]),
//! - a wait for a register to reach a value ([`Retention::wait`]).
//!
//! # Two ways to run it
//!
//! [`Retention::backup`] and [`Retention::restore`] trigger the DMA from
//! software (entry 3, which is reserved for exactly that). A sleep does not need
//! them: with the state machine's retention bits set — which
//! [`Pmu::light_sleep_retaining`](crate::pmu::Pmu::light_sleep_retaining) does —
//! the PMU runs entry 0 in the backup direction on the way into the sleep and in
//! the restore direction on the way out. The PAU is inside `PD_TOP` and powers
//! down with it, which is why the restore address is also written into the
//! always-on `LP_SYS`, where the wake path can still read it.
//!
//! # Layout of a node
//!
//! The hardware reads fixed-size words, and the vendor headers describe them as
//! a structure of bitfields; this module writes the same layout as words so the
//! descriptors can live in a plain `[u32]`. The address handed to the block
//! points at the **head** word — the vendor code returns `&link->head`, not
//! `link` — so that is word 0 here:
//!
//! ```text
//! word 0        head        length [9:0] | mode [19:16] | skip_r [29] | skip_b [30] | eof [31]
//! word 1        next        address of the next node, 0 for the last one
//! word 2        backup      register block, for a backup
//! word 3        restore     register block, for a restore (write/wait: value)
//! word 4        mem         memory block (write/wait: mask)
//! word 5..      the buffers, only for continuous/addr_map nodes
//! ```
//!
//! An `addr_map` node puts its four bitmap words between the body and the
//! buffers. The vendor structures carry a `stat` word *in front* of the head for
//! bookkeeping between linked lists; nothing in the hardware reads it, so this
//! module does not carry one.

use esp32p4_pac::{HP_SYS_CLKRST, LP_SYS, PAU};

/// A node is `head`, `next` and three more words of body.
const NODE_WORDS: usize = 5;
/// The four bitmap words of an `addr_map` node.
const MAP_WORDS: usize = 4;

/// Word offsets inside a node; see the module documentation.
const HEAD: usize = 0;
const NEXT: usize = 1;
const BACKUP: usize = 2;
const RESTORE: usize = 3;
const MEM: usize = 4;

/// `head.mode`: copy register blocks, `length` words at a time.
const MODE_CONTINUOUS: u32 = 0;
/// `head.mode`: copy the words `map` selects.
const MODE_ADDR_MAP: u32 = 1;
/// `head.mode`: write `value & mask` to the register.
const MODE_WRITE: u32 = 2;
/// `head.mode`: wait until the register matches `value & mask`.
const MODE_WAIT: u32 = 3;

const HEAD_LENGTH_SHIFT: u32 = 0;
const HEAD_MODE_SHIFT: u32 = 16;
const HEAD_SKIP_R: u32 = 1 << 29;
const HEAD_SKIP_B: u32 = 1 << 30;
const HEAD_EOF: u32 = 1 << 31;

/// Which of the four link address registers a transfer uses.
///
/// Entry 0 is what the PMU state machine reads (and what the always-on copy in
/// `LP_SYS` holds); entry 3 is the one the vendor code reserves for software
/// triggers.
pub const ENTRY_SLEEP: u32 = 0;
/// See [`ENTRY_SLEEP`].
pub const ENTRY_SOFTWARE: u32 = 3;

/// Why a transfer did not complete.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Error {
    /// The DMA raised its error interrupt; the low bits of `REGDMA_CONF` say
    /// what kind (`flow_err`).
    Flow(u32),
    /// The DMA never finished. The bus is recovered as far as software can:
    /// the start bit is cleared, but whatever the list left half-done stays.
    Stuck,
}

/// A linked list of descriptors, laid out in a caller-provided scratch area.
///
/// Every builder method appends one node and returns `&mut Self`. The buffers a
/// backup writes into are inside the same area, right behind each node, so the
/// whole thing is one slice the caller owns — and for a sleep it has to live in
/// memory that survives the sleep (HP RAM for a `PD_TOP` power-down, LP SRAM for
/// a deep sleep).
///
/// The area is not zeroed on construction; a node is written in full before any
/// transfer reads it.
///
/// # Panics
///
/// The builder methods panic when the scratch area is too small for the node
/// they were asked for.
pub struct Retention<'a> {
    words: &'a mut [u32],
    /// Words of `words` handed out so far.
    used: usize,
    /// Word index of the first node, once there is one.
    first: Option<usize>,
    /// Word index of the last node, so the next one can be chained onto it and
    /// the end-of-list bit moved.
    last: Option<usize>,
}

impl<'a> Retention<'a> {
    /// Wraps a scratch area. Nothing is written to the hardware.
    pub fn new(words: &'a mut [u32]) -> Self {
        Self {
            words,
            used: 0,
            first: None,
            last: None,
        }
    }

    /// Backs up `len` consecutive words starting at `regs`.
    pub fn continuous(&mut self, regs: u32, len: usize) -> &mut Self {
        let node = self.reserve(NODE_WORDS + len);
        let buff = self.address(node + NODE_WORDS);
        self.words[node + HEAD] |=
            (len as u32) << HEAD_LENGTH_SHIFT | MODE_CONTINUOUS << HEAD_MODE_SHIFT;
        self.words[node + BACKUP] = regs;
        self.words[node + RESTORE] = regs;
        self.words[node + MEM] = buff;
        self
    }

    /// Backs up the words of `regs` that `map` selects.
    ///
    /// `map` is a bitmap in units of 4 bytes from `regs`, four words of 32 bits
    /// each; `len` is the number of words the map spans, which is what the
    /// hardware walks.
    pub fn addr_map(&mut self, regs: u32, map: [u32; 4], len: usize) -> &mut Self {
        let node = self.reserve(NODE_WORDS + MAP_WORDS + len);
        let buff = self.address(node + NODE_WORDS + MAP_WORDS);
        self.words[node + HEAD] |=
            (len as u32) << HEAD_LENGTH_SHIFT | MODE_ADDR_MAP << HEAD_MODE_SHIFT;
        self.words[node + BACKUP] = regs;
        self.words[node + RESTORE] = regs;
        self.words[node + MEM] = buff;
        self.words[node + NODE_WORDS..node + NODE_WORDS + MAP_WORDS].copy_from_slice(&map);
        self
    }

    /// Writes `value & mask` into `regs` during a restore.
    ///
    /// Nothing is saved: this is for registers that have to be put into a known
    /// state rather than returned to the state they had — clearing an interrupt
    /// after a domain came back reset, for instance.
    ///
    /// The node is skipped when backing up. A written register is one whose
    /// state is *replaced* on the way back, and the same write on the way in
    /// would land on state the list has not copied yet (the clear of an
    /// access-fail flag would be harmless, a cache sync request would not).
    /// ESP-IDF's `REGDMA_LINK_WRITE_INIT` sets `skip_b` for the same reason.
    pub fn write(&mut self, regs: u32, value: u32, mask: u32) -> &mut Self {
        let node = self.reserve(NODE_WORDS);
        self.words[node + HEAD] |= MODE_WRITE << HEAD_MODE_SHIFT | HEAD_SKIP_B;
        self.words[node + BACKUP] = regs;
        self.words[node + RESTORE] = value;
        self.words[node + MEM] = mask;
        self
    }

    /// Waits during a restore until `regs & mask == value & mask`.
    ///
    /// A restore that starts a block (an invalidate, a calibration) and returns
    /// before it settles needs one of these before the CPU is let go. Like
    /// [`write`](Self::write) the node is skipped when backing up: it waits for
    /// something only the restore started.
    pub fn wait(&mut self, regs: u32, value: u32, mask: u32) -> &mut Self {
        let node = self.reserve(NODE_WORDS);
        self.words[node + HEAD] |= MODE_WAIT << HEAD_MODE_SHIFT | HEAD_SKIP_B;
        self.words[node + BACKUP] = regs;
        self.words[node + RESTORE] = value;
        self.words[node + MEM] = mask;
        self
    }

    /// Skips this node when backing up, or when restoring.
    ///
    /// Applies to the node added last.
    pub fn skip(&mut self, backup: bool, restore: bool) -> &mut Self {
        let node = self
            .last
            .expect("a retention list needs a node before it can be skipped");
        if backup {
            self.words[node + HEAD] |= HEAD_SKIP_B;
        }
        if restore {
            self.words[node + HEAD] |= HEAD_SKIP_R;
        }
        self
    }

    /// The number of nodes in the list.
    #[inline]
    pub fn nodes(&self) -> usize {
        match (self.first, self.last) {
            (Some(_), _) => {
                // Counted from the chain rather than kept as a field: the list is
                // built once and the count is only used for diagnostics.
                let mut count = 0;
                let mut node = self.first;
                while let Some(index) = node {
                    count += 1;
                    node = match self.words[index + NEXT] {
                        0 => None,
                        address => Some(self.index(address)),
                    };
                }
                count
            }
            _ => 0,
        }
    }

    /// Whether the list is empty.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.first.is_none()
    }

    /// Address of the first node, which is what the hardware is given.
    ///
    /// Panics when the list is empty.
    pub fn head(&self) -> u32 {
        let first = self
            .first
            .expect("an empty retention list has no head to hand over");
        self.address(first)
    }

    /// The buffer a node's backup went into.
    ///
    /// `node` counts from the head of the list. The slice has the length the
    /// node was built with, and holds whatever the block copied out of the
    /// registers — which is how a backup can be checked without putting the
    /// registers back.
    ///
    /// # Panics
    ///
    /// Panics when the list has no such node, or when the node is a `write` or
    /// `wait` one and has no buffer.
    pub fn buffer(&self, node: usize) -> &[u32] {
        let mut index = self.first.expect("the list is empty");
        for _ in 0..node {
            index = self.index(self.words[index + NEXT]);
        }
        let head = self.words[index + HEAD];
        let len = ((head >> HEAD_LENGTH_SHIFT) & 0x3ff) as usize;
        let mode = (head >> HEAD_MODE_SHIFT) & 0xf;
        assert!(
            mode == MODE_CONTINUOUS || mode == MODE_ADDR_MAP,
            "node {node} has no buffer"
        );
        let start = index + NODE_WORDS + if mode == MODE_ADDR_MAP { MAP_WORDS } else { 0 };
        &self.words[start..start + len]
    }

    /// Writes the area back to L2MEM, which is what the block reads.
    ///
    /// The CPU's stores stop in the L1 data cache, and the register DMA is not
    /// behind it: a list built just before a sleep is invisible to the block
    /// until this runs. Callers never need it directly — the sleep and the
    /// software triggers do it themselves.
    pub fn writeback(&self) {
        crate::cache::writeback(self.words.as_ptr().cast(), self.bytes());
    }

    /// Drops whatever the CPU still has cached from the area.
    pub fn invalidate(&self) {
        crate::cache::invalidate(self.words.as_ptr().cast(), self.bytes());
    }

    /// Runs the list in the backup direction from software.
    pub fn backup(&mut self) -> Result<(), Error> {
        software_transfer(self.words, true)
    }

    /// Runs the list in the restore direction from software.
    pub fn restore(&mut self) -> Result<(), Error> {
        software_transfer(self.words, false)
    }

    /// Claims `count` words and links the node in, without filling it in.
    fn reserve(&mut self, count: usize) -> usize {
        let node = self.used;
        assert!(
            node + count <= self.words.len(),
            "the retention scratch area is {} words short",
            node + count - self.words.len()
        );
        self.used += count;
        // The previous node stops being the end of the list, and points here.
        if let Some(previous) = self.last {
            self.words[previous + HEAD] &= !HEAD_EOF;
            self.words[previous + NEXT] = self.address(node);
        }
        self.words[node + HEAD] = 0;
        self.words[node + NEXT] = 0;
        self.words[node + HEAD] |= HEAD_EOF;
        self.first.get_or_insert(node);
        self.last = Some(node);
        node
    }

    /// The size of the whole area, in bytes.
    fn bytes(&self) -> usize {
        core::mem::size_of_val(self.words)
    }

    /// The address of the word at `index`.
    fn address(&self, index: usize) -> u32 {
        // SAFETY: `index` is inside the slice, so the pointer arithmetic stays
        // within the allocation the caller lent us.
        unsafe { self.words.as_ptr().add(index) as u32 }
    }

    /// The reverse of [`address`](Self::address), for walking the chain.
    fn index(&self, address: u32) -> usize {
        (address as usize - self.words.as_ptr() as usize) / 4
    }
}

/// Adds the entries a `PD_TOP` power-down is expected to need.
///
/// # Measured: this list does not make a `PD_TOP` light sleep come back
///
/// Three lists — [`retain_cache`] alone, [`retain_peripherals`] alone, and both
/// together — were each handed to a 200 ms light sleep with
/// `HP_SLEEP_PD_TOP_PD_EN` set (example `pd_top_sleep`, with the RTC watchdog
/// left counting). None of them returned; every one ended in a watchdog reset
/// and the record in LP SRAM shows no round ever finishing.
///
/// The list is not the reason. It is what ESP-IDF copies, range for range, and
/// its two halves are individually verified: the peripheral half is a pure copy
/// that returns a sleep keeping the domain untouched, and the cache half is
/// destructive on such a sleep for the reason in [`retain_cache`]. What the
/// silicon needs is more than a list: on this die (rev3) ESP-IDF's option for a
/// `PD_TOP` light sleep also powers the CPU down and comes back through the HP
/// ROM with an MSPI repair routine it keeps in RTC memory. See the roadmap's
/// `pmu` backlog for the details.
///
/// The domain comes back reset, so the list has to cover everything the core
/// touches before it can reach the code that would fix anything up:
///
/// - the **cache configuration** (which caches are on, their sizes and ways) and
///   an invalidate of the L1, because what was in it is gone;
/// - the **flash controller** on both MSPI instances — its timing is what makes
///   an instruction fetch work at all;
/// - the **HP system** registers and both **interrupt matrices**;
/// - the **pads**: IO_MUX, the MSPI pins, the GPIO output/enable/status/func
///   words.
///
/// The ranges and the two bitmaps are ESP-IDF's (`system_periph_retention.c`),
/// including its careful choice to skip the MMU item registers — writing those
/// back would undo the mapping the wake needs.
///
/// This is the *minimum*; a program that had another peripheral configured adds
/// its registers itself, and one whose console is the USB Serial/JTAG has to
/// initialise that console again after the wake (it lives in the domain that
/// just went down).
///
/// The four ranges that end at a register rather than at a length are written as
/// `base` plus the count ESP-IDF computes from the register map: interrupt
/// matrix 139 words, HP system 101, IO_MUX 56, GPIO pins 57, GPIO function
/// selects 312.
pub fn retain_system(retention: &mut Retention<'_>) {
    // The cache comes first: it is what the first instruction after the wake
    // runs out of, and it is the one block that has to be *working* before the
    // flash controller restored later in the list can even be used.
    retain_cache(retention);
    retain_peripherals(retention);
}

/// The cache half of [`retain_system`].
///
/// Two things happen here. The configuration words are saved and put back —
/// which caches are on, their sizes, their way widths, the access-fail interrupt
/// enables — and then the L1 is invalidated: what was in it cannot be trusted
/// after the domain it lives in has been reset, and the invalidate is what makes
/// the first fetch after the wake a miss.
///
/// # This is not safe on a domain that stayed powered
///
/// Measured (`pd_top_sleep`): wiring these nodes to a sleep that keeps `PD_TOP`
/// up never comes back. The L1 data cache holds dirty lines of the stack, and the
/// invalidate drops them. A list is for a domain that went down; for one that
/// did not, it is destruction.
pub fn retain_cache(retention: &mut Retention<'_>) {
    // The two clears lead because of a v3 change ESP-IDF calls out: the
    // automatic clock gating added to the cache makes its access-fail detector
    // fire when the block is reset, so a fail latched by the power-down would be
    // waiting as soon as the domain comes back.
    retention.write(
        CACHE_L1_ACS_FAIL_INT_CLR,
        CACHE_L1_ACS_FAIL_CLR,
        CACHE_L1_ACS_FAIL_CLR,
    );
    retention.write(
        CACHE_L2_ACS_FAIL_INT_CLR,
        CACHE_L2_ACS_FAIL_CLR,
        CACHE_L2_ACS_FAIL_CLR,
    );
    // The maps select the control words of each cache — which caches are
    // enabled, their size, their way width — plus the access-fail interrupt
    // enables, and leave the tag/data arrays to the invalidate below.
    retention.addr_map(0x3ff1_0000, [0x7, 0, 0x0c00_0000, 0], 5);
    retention.addr_map(0x3ff1_0270, [0xc000_000f, 0, 0, 0], 6);
    // Invalidate the L1: address 0, size 0 and the map say "everything", and
    // the sync engine needs a moment to finish.
    retention.write(0x3ff1_00a0, 0, u32::MAX);
    retention.write(0x3ff1_00a4, 0, 0x0fff_ffff);
    retention.write(0x3ff1_009c, CACHE_MAP_L1, 0x3f);
    retention.write(0x3ff1_0098, 0, 0xf << 5);
    retention.write(0x3ff1_0098, 1, 1);
    retention.wait(0x3ff1_0098, 1 << 4, 1 << 4);
    // The L2's sync engine has its own reset, which has to be pulsed.
    retention.write(0x3ff1_03ac, 1 << 5, 1 << 5);
    retention.write(0x3ff1_03ac, 0, 1 << 5);
}

/// The peripheral half of [`retain_system`]: everything except the cache.
///
/// Every node here copies registers back and nothing else, which makes a list of
/// just these a no-op when the domain stayed powered. Measured that way (an
/// earlier table in `pd_top_sleep`): the sleep returns with everything intact,
/// which is what says the ranges and the two bitmaps are right.
pub fn retain_peripherals(retention: &mut Retention<'_>) {
    // Interrupt matrices: core 0 and core 1, in full.
    retention.continuous(0x500d_6000, 139);
    retention.continuous(0x500d_6800, 139);

    // HP system registers.
    retention.continuous(0x500e_5000, 101);

    // Pads: IO_MUX, the MSPI pins, then the GPIO words that carry the output,
    // enable and status of every pad, the pad configuration and the matrix.
    retention.continuous(0x500e_1000, 56);
    retention.continuous(0x500e_1204, 27);
    retention.addr_map(0x500e_0004, [0x0009_0489, 0, 0, 0], 6);
    retention.addr_map(0x500e_064c, [0x1, 0x006f_a000, 0, 0], 9);
    retention.continuous(0x500e_0074, 57);
    retention.continuous(0x500e_015c, 312);

    // Flash controllers: everything up to the timing registers, then the two
    // timing words of each instance, then the "apply" strobe.
    retention.continuous(0x5008_d000, 42);
    retention.continuous(0x5008_d0c0, 6);
    retention.continuous(0x5008_d180, 1);
    retention.continuous(0x5008_c000, 55);
    retention.continuous(0x5008_c100, 41);
    retention.continuous(0x5008_c200, 1);
    retention.continuous(0x5008_c384, 2);
    retention.write(0x5008_c180, SPI_MEM_TIMING_CALI_UPDATE, SPI_MEM_TIMING_CALI_UPDATE);
}

/// `CACHE_MAP_L1_CACHE_MASK`: the two L1 instruction caches and the L1 data
/// cache (ROM `cache.h`).
const CACHE_MAP_L1: u32 = 0x13;
/// `SPI_MEM_C_TIMING_CALI_UPDATE`: re-applies the timing words just restored.
const SPI_MEM_TIMING_CALI_UPDATE: u32 = 1 << 4;
/// `CACHE_L1_CACHE_ACS_FAIL_INT_CLR`.
const CACHE_L1_ACS_FAIL_INT_CLR: u32 = 0x3ff1_0170;
/// The five `CACHE_L1_*_FAIL_INT_CLR` bits, all of them: the four instruction
/// caches and the data cache.
const CACHE_L1_ACS_FAIL_CLR: u32 = 0x1f;
/// `CACHE_L2_CACHE_ACS_FAIL_INT_CLR`.
const CACHE_L2_ACS_FAIL_INT_CLR: u32 = 0x3ff1_02f0;
/// `CACHE_L2_CACHE_FAIL_INT_CLR`.
const CACHE_L2_ACS_FAIL_CLR: u32 = 0x20;

/// Turns the block's clock on and takes it out of reset.
///
/// Both transfers and the state machine's own use of the list need it; the PMU
/// path calls this as well, so a caller that only sleeps does not have to.
pub fn enable() {
    // SAFETY: `HP_SYS_CLKRST` is a fixed register block and this only touches
    // the register DMA's own gate and reset line.
    let clkrst = unsafe { &*HP_SYS_CLKRST::PTR };
    clkrst.soc_clk_ctrl1.set_reg_regdma_sys_clk_en();
    clkrst.hp_rst_en0.clr_reg_rst_en_regdma();
}

/// Points entry `entry` at `head` and configures a sleep around it.
///
/// `head` has to stay valid until the restore has run.
pub fn configure_for_sleep(head: u32) {
    enable();

    // The state machine reads the link address of entry 0 while the PAU is
    // still powered; the always-on copy is what the wake path reads, because
    // the PAU itself goes down with `PD_TOP`.
    // SAFETY: fixed register blocks, one word each.
    unsafe {
        let pau = &*PAU::PTR;
        pau.regdma_link0_addr.write_link_addr_0(head);
        let lp_sys = &*LP_SYS::PTR;
        lp_sys.backup_dma_cfg2.write_link_addr_aon(head);
        // The vendor code's values for the always-on side: without them a
        // restore that has to wait for the bus reports a timeout instead of
        // waiting.
        lp_sys.backup_dma_cfg1.modify_bits(|v| {
            v | esp32p4_pac::lp_sys::BackupDmaCfg1::AON_BYPASS
        });
        lp_sys
            .backup_dma_cfg0
            .write_link_backup_tout_thres_aon(300);
        lp_sys.backup_dma_cfg0.write_link_tout_thres_aon(200);
        lp_sys.backup_dma_cfg0.write_read_interval_aon(50);
    }
}

/// Triggers a transfer from software through entry 3 and waits for it.
///
/// `scratch` is the area `head` points into: the DMA reads the descriptors from
/// memory and cannot see the CPU's caches, so the list is written back before
/// the transfer starts and invalidated afterwards (the DMA has overwritten the
/// buffers in the meantime).
fn software_transfer(scratch: &mut [u32], to_mem: bool) -> Result<(), Error> {
    enable();
    // SAFETY: fixed MMIO block; the start bit is a write trigger.
    let pau = unsafe { &*PAU::PTR };
    let head = scratch.as_ptr() as u32;
    let bytes = core::mem::size_of_val(scratch);
    crate::cache::writeback(scratch.as_ptr().cast(), bytes);

    // Entry 0 is the one the always-on copy describes, and with the AON bypass
    // set the block ignores the link registers altogether — which is what a
    // sleep wants and what a software trigger must step out of.
    // SAFETY: the always-on block is a fixed one and this only toggles the bit.
    let lp_sys = unsafe { &*LP_SYS::PTR };
    let aon_bypass = lp_sys.backup_dma_cfg1.read_bits() & esp32p4_pac::lp_sys::BackupDmaCfg1::AON_BYPASS;
    lp_sys
        .backup_dma_cfg1
        .modify_bits(|v| v & !esp32p4_pac::lp_sys::BackupDmaCfg1::AON_BYPASS);

    pau.regdma_link3_addr.write_link_addr_3(head);
    pau.int_clr.write_bits(u32::MAX);
    pau.regdma_conf.write_link_sel(ENTRY_SOFTWARE);
    if to_mem {
        pau.regdma_conf.set_to_mem();
    } else {
        pau.regdma_conf.clr_to_mem();
    }
    pau.regdma_conf.trigger_start();

    let done = esp32p4_pac::pau::IntRaw::DONE_INT_RAW;
    let error = esp32p4_pac::pau::IntRaw::ERROR_INT_RAW;
    let mut spins = 0u32;
    let result = loop {
        let raw = pau.int_raw.read_bits();
        if raw & error != 0 {
            break Err(Error::Flow(pau.regdma_conf.flow_err()));
        }
        if raw & done != 0 {
            break Ok(());
        }
        if spins >= SPIN_LIMIT {
            break Err(Error::Stuck);
        }
        spins += 1;
        core::hint::spin_loop();
    };

    pau.regdma_conf.write_link_sel(ENTRY_SLEEP);
    pau.int_clr.write_bits(u32::MAX);
    lp_sys.backup_dma_cfg1.modify_bits(|v| v | aon_bypass);
    crate::cache::invalidate(scratch.as_ptr().cast(), bytes);
    result
}

/// How long a software transfer may take before it is declared stuck.
///
/// A transfer is a handful of words over the peripheral bus; this is orders of
/// magnitude more than it needs, and only exists so a broken descriptor list
/// cannot hang the caller forever.
const SPIN_LIMIT: u32 = 2_000_000;
