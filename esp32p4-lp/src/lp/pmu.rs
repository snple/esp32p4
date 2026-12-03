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
/// `PMU_LP_CPU_PWR1`: the LP core's own power control.
const LP_CPU_PWR1: usize = PMU + 0x188;
/// `PMU_LP_CPU_SLEEP_REQ`, write 1 to ask the PMU to stop this core.
const LP_CPU_SLEEP_REQ: u32 = 1 << 31;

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

/// Puts the LP core to sleep from its own code.
///
/// The PMU stops the core after the write retires; execution resumes on the
/// instruction after it once a wake source fires, so a call to this function is
/// where an image can tell "I slept and came back" from "I never slept" — the
/// line after it runs only after a wake.
///
/// Which sources may wake the core is the HP side's business: `LpCore::start`
/// enables the HP-trigger bit, and `Pmu::wakeup_lp_core` can add others (the RTC
/// timer, a GPIO, ...). A core that sleeps with no source enabled never wakes.
pub fn sleep_lp() {
    // SAFETY: a fixed register in the always-on block, write-triggered.
    unsafe { (LP_CPU_PWR1 as *mut u32).write_volatile(LP_CPU_SLEEP_REQ) };
}

/// Reads back the hand-shake register, for an image that wants to report what it
/// wrote.
pub fn hp_lp_cpu_comm() -> u32 {
    // SAFETY: as above.
    unsafe { (HP_LP_CPU_COMM as *const u32).read_volatile() }
}
