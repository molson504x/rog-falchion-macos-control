//! Interactive hardware test for the wireless power settings (sleep timeout,
//! low-battery alert, power-saving mode). Needs a connected ROG Falchion and a
//! person at it, so it is `#[ignore]`d by `cargo test`.
//!
//! Run: `make hw-test` (optionally `FALCHION_CASES=power-sleep-1min`). Each
//! case changes a setting, checks the read-back, asks for confirmation, then
//! restores the values read at the start. Nothing is saved to the keyboard.

use falchion_cli::hwtest::{filter_names, run_power_cases, summary, StdioTester, POWER_CASES};
use falchion_hid::HidProvider;

#[test]
#[ignore = "needs a ROG Falchion and a person at it; run `make hw-test`"]
fn power_settings_on_hardware() {
    let filter = std::env::var("FALCHION_CASES").ok();
    if filter_names(&POWER_CASES, filter.as_deref()).is_empty() {
        eprintln!("FALCHION_CASES selects no power cases; skipping");
        return;
    }
    let stdin = std::io::stdin();
    let mut tester = StdioTester::new(stdin.lock(), std::io::stderr());
    let outcomes = run_power_cases(&HidProvider, &mut tester, filter.as_deref()).expect("test run");
    let report = summary(&outcomes);
    eprintln!("\n{report}");
    assert!(outcomes.iter().all(|o| o.passed), "{report}");
}
