//! The PMU as the LP core sees it.
//!
//! Both cores share the always-on block, so the LP core can reach the PMU while
//! the HP core is asleep — which is what makes an LP-side wake possible at all.
//! `PMU_HP_LP_CPU_COMM.LP_TRIGGER_HP` (bit 30, write-triggered) is the signal the
//! HP core waits for when it arms `Wakeup::LP_CORE_WAKEUP`
//! (`PMU_SLP_WAKEUP_CNTL2[1]` on the HP side).
//!
//! ESP-IDF pokes the same bit from the ULP:
//! `WRITE_PERI_REG(PMU_HP_LP_CPU_COMM_REG, PMU_LP_TRIGGER_HP)`.

/// The PMU, at `LP_AON_BASE + 0x5000`.
const PMU: usize = 0x5011_5000;
/// `PMU_HP_LP_CPU_COMM`: the HP/LP hand-shake register.
const HP_LP_CPU_COMM: usize = PMU + 0x19c;
/// `PMU_LP_TRIGGER_HP`, write 1 to trigger.
const LP_TRIGGER_HP: u32 = 1 << 30;

/// Asks the HP core to wake up.
///
/// The bit is a trigger, not a level: writing it wakes the HP core once, and a
/// core that is not yet asleep records the request and wakes on it. The HP side
/// has to have armed `Wakeup::LP_CORE_WAKEUP` before its request went out, or
/// the wake-up source is not sampled at all.
pub fn trigger_hp() {
    // SAFETY: a fixed register in the always-on block, write-triggered.
    unsafe { (HP_LP_CPU_COMM as *mut u32).write_volatile(LP_TRIGGER_HP) };
}

/// Reads back the hand-shake register, for an image that wants to report what it
/// wrote.
pub fn hp_lp_cpu_comm() -> u32 {
    // SAFETY: as above.
    unsafe { (HP_LP_CPU_COMM as *const u32).read_volatile() }
}
