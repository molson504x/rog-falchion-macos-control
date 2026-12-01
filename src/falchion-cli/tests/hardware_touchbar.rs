//! Interactive hardware test for the touch bar display mode (`51 0A`). Needs a
//! connected ROG Falchion and a person at it, so it is `#[ignore]`d by
//! `cargo test`.
//!
//! Run: `make hw-test` (optionally `FALCHION_CASES=touchbar-lighting`). The mode
//! cannot be read back, so the battery gauge (the default) is restored at the
//! end. Nothing is saved to the keyboard.

use falchion_cli::hwtest::{
    filter_names, run_touchbar_cases, summary, StdioTester, TOUCHBAR_CASES,
};
use falchion_hid::HidProvider;

#[test]
#[ignore = "needs a ROG Falchion and a person at it; run `make hw-test`"]
fn touchbar_display_on_hardware() {
    let filter = std::env::var("FALCHION_CASES").ok();
    if filter_names(&TOUCHBAR_CASES, filter.as_deref()).is_empty() {
        eprintln!("FALCHION_CASES selects no touch bar cases; skipping");
        return;
    }
    let stdin = std::io::stdin();
    let mut tester = StdioTester::new(stdin.lock(), std::io::stderr());
    let outcomes =
        run_touchbar_cases(&HidProvider, &mut tester, filter.as_deref()).expect("test run");
    let report = summary(&outcomes);
    eprintln!("\n{report}");
    assert!(outcomes.iter().all(|o| o.passed), "{report}");
}
