//! Shared-memory ABI between the HP core and the LP core.
//!
//! Both sides map the same 1 KB window at [`LP_SHARED_ADDR`] and exchange
//! fixed-width words through it. Every field has a **single writer**:
//!
//! | Field | Writer |
//! |-------|--------|
//! | `magic`, `version`, `state`, `heartbeat`, `wake_count`, `fault_cause`, `fault_pc`, `result`, `slot0..19` | LP core |
//! | `cmd`, `arg0`, `arg1` | HP core |
//!
//! The ESP32-P4 only guarantees cross-core *atomic* accesses on L2 SRAM, not on
//! LP SRAM, so this window is a set of single-writer words rather than a lock
//! or a queue. Bulk data belongs in L2 SRAM with cache maintenance around the
//! hand-off; see `docs/lp-core.md` §7.

/// Base of the LP image in LP SRAM.
pub const LP_IMAGE_BASE: usize = 0x5010_8000;
/// Bytes reserved for the vector table at the start of the image.
pub const LP_IMAGE_VECTOR_SIZE: usize = 0x80;
/// Address of the reset vector (`image base + 0x80`).
pub const LP_IMAGE_RESET_VECTOR: usize = LP_IMAGE_BASE + LP_IMAGE_VECTOR_SIZE;
/// Size of LP SRAM.
pub const LP_SRAM_SIZE: usize = 0x8000;
/// Start of the shared window (also the stack top of the LP image).
pub const LP_SHARED_ADDR: usize = 0x5010_FC00;
/// Size of the shared window.
pub const LP_SHARED_LEN: usize = 0x400;
/// Largest image the loader accepts: everything below the shared window.
pub const LP_MAX_IMAGE_LEN: usize = LP_SHARED_ADDR - LP_IMAGE_BASE;
/// Version written by the LP image into [`LpShared`].
pub const LP_ABI_VERSION: u32 = 1;
/// Number of diagnostic slots an LP image can leave for the HP side.
pub const LP_SHARED_SLOTS: usize = 20;
/// Offset of the first diagnostic slot.
const SLOTS_OFFSET: usize = 48;
/// Written by the LP image once it reaches its `main`.
pub const LP_MAGIC: u32 = 0x4c50_4142; // "LPAB"

/// Lifecycle state reported by the LP core.
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u32)]
pub enum LpState {
    /// The image has not reached `main` yet.
    Boot = 0,
    /// The image is running its main loop.
    Running = 1,
    /// The image asked the PMU to put the LP core to sleep.
    Sleeping = 2,
    /// The image raised an exception; `fault_cause`/`fault_pc` are valid.
    Fault = 3,
}

impl LpState {
    /// Decode a raw state word.
    pub const fn from_raw(raw: u32) -> Option<Self> {
        match raw {
            0 => Some(Self::Boot),
            1 => Some(Self::Running),
            2 => Some(Self::Sleeping),
            3 => Some(Self::Fault),
            _ => None,
        }
    }
}

/// A handle on the shared window.
///
/// The handle is `Copy` and holds no borrow: it is a typed view over the fixed
/// address, usable from either core.
#[derive(Clone, Copy)]
pub struct LpShared {
    addr: usize,
}

impl LpShared {
    /// View the window at `addr`.
    ///
    /// # Safety
    ///
    /// `addr` must point to the shared window the other core uses, and the
    /// caller must uphold the single-writer rule above.
    #[inline]
    pub const unsafe fn at(addr: usize) -> Self {
        Self { addr }
    }

    /// The default window at [`LP_SHARED_ADDR`].
    #[inline]
    pub const fn handle() -> Self {
        Self {
            addr: LP_SHARED_ADDR,
        }
    }

    /// Address of the window.
    #[inline]
    pub const fn addr(self) -> usize {
        self.addr
    }

    #[inline]
    fn read(self, offset: usize) -> u32 {
        // SAFETY: the window is memory-mapped SRAM, and every field lives
        // inside it. Volatile keeps the compiler from caching across cores.
        unsafe { core::ptr::read_volatile((self.addr + offset) as *const u32) }
    }

    #[inline]
    fn write(self, offset: usize, value: u32) {
        // SAFETY: see `read`.
        unsafe { core::ptr::write_volatile((self.addr + offset) as *mut u32, value) }
    }

    /// ABI magic, written by the LP image.
    #[inline]
    pub fn magic(self) -> u32 {
        self.read(0)
    }

    /// ABI magic setter, for the LP image.
    #[inline]
    pub fn set_magic(self, value: u32) {
        self.write(0, value)
    }

    /// ABI version, written by the LP image.
    #[inline]
    pub fn version(self) -> u32 {
        self.read(4)
    }

    /// ABI version setter, for the LP image.
    #[inline]
    pub fn set_version(self, value: u32) {
        self.write(4, value)
    }

    /// Raw lifecycle state.
    #[inline]
    pub fn state(self) -> u32 {
        self.read(8)
    }

    /// Decoded lifecycle state.
    #[inline]
    pub fn decoded_state(self) -> Option<LpState> {
        LpState::from_raw(self.state())
    }

    /// State setter, for the LP image.
    #[inline]
    pub fn set_state(self, state: LpState) {
        self.write(8, state as u32)
    }

    /// Free-running counter, written by the LP image.
    #[inline]
    pub fn heartbeat(self) -> u32 {
        self.read(12)
    }

    /// Heartbeat setter, for the LP image.
    #[inline]
    pub fn set_heartbeat(self, value: u32) {
        self.write(12, value)
    }

    /// Number of times the LP core has been woken, written by the LP image.
    #[inline]
    pub fn wake_count(self) -> u32 {
        self.read(16)
    }

    /// Wake counter setter, for the LP image.
    #[inline]
    pub fn set_wake_count(self, value: u32) {
        self.write(16, value)
    }

    /// Exception cause of the last fault, written by the LP trap handler.
    #[inline]
    pub fn fault_cause(self) -> u32 {
        self.read(20)
    }

    /// Fault cause setter.
    #[inline]
    pub fn set_fault_cause(self, value: u32) {
        self.write(20, value)
    }

    /// Program counter of the last fault.
    #[inline]
    pub fn fault_pc(self) -> u32 {
        self.read(24)
    }

    /// Fault PC setter.
    #[inline]
    pub fn set_fault_pc(self, value: u32) {
        self.write(24, value)
    }

    /// Command word, written by the HP core.
    #[inline]
    pub fn cmd(self) -> u32 {
        self.read(28)
    }

    /// Command setter, for the HP core.
    #[inline]
    pub fn set_cmd(self, value: u32) {
        self.write(28, value)
    }

    /// First command argument, written by the HP core.
    #[inline]
    pub fn arg0(self) -> u32 {
        self.read(32)
    }

    /// First argument setter.
    #[inline]
    pub fn set_arg0(self, value: u32) {
        self.write(32, value)
    }

    /// Second command argument, written by the HP core.
    #[inline]
    pub fn arg1(self) -> u32 {
        self.read(36)
    }

    /// Second argument setter.
    #[inline]
    pub fn set_arg1(self, value: u32) {
        self.write(36, value)
    }

    /// Command result, written by the LP image.
    #[inline]
    pub fn result(self) -> u32 {
        self.read(40)
    }

    /// Result setter, for the LP image.
    #[inline]
    pub fn set_result(self, value: u32) {
        self.write(40, value)
    }

    /// Enter the `Running` state and publish the ABI version.
    ///
    /// Called once from the LP image's `main`.
    #[inline]
    pub fn publish_running(self) {
        self.set_version(LP_ABI_VERSION);
        self.set_fault_cause(0);
        self.set_fault_pc(0);
        self.set_state(LpState::Running);
        self.set_magic(LP_MAGIC);
    }

    /// Record an exception and park the state in `Fault`.
    ///
    /// Called from the default LP trap handler.
    #[inline]
    pub fn publish_fault(self, cause: u32, pc: u32) {
        self.set_fault_cause(cause);
        self.set_fault_pc(pc);
        self.set_state(LpState::Fault);
    }

    /// Diagnostic slot `index`, written by the LP image.
    ///
    /// Slots carry whatever a test image wants to report — a measured count, a
    /// bitmask of checks or a captured byte — and the HP side decides how to
    /// read them. Keeping them separate from `result` means an image can leave
    /// several measurements behind instead of one summary word.
    #[inline]
    pub fn slot(self, index: usize) -> u32 {
        assert!(index < LP_SHARED_SLOTS, "only 20 diagnostic slots exist");
        self.read(SLOTS_OFFSET + 4 * index)
    }

    /// Diagnostic slot setter, for the LP image.
    #[inline]
    pub fn set_slot(self, index: usize, value: u32) {
        assert!(index < LP_SHARED_SLOTS, "only 20 diagnostic slots exist");
        self.write(SLOTS_OFFSET + 4 * index, value)
    }

    /// Whether the LP image has handed control to `main`.
    #[inline]
    pub fn is_ready(self) -> bool {
        self.magic() == LP_MAGIC && self.state() == LpState::Running as u32
    }
}
