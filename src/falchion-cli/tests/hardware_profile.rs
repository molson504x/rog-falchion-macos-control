//! Interactive hardware test for onboard profile selection and hotkey
//! detection. Needs a connected ROG Falchion and a person at it, so it is
//! `#[ignore]`d by `cargo test`.
//!
//! Run: `make hw-test` (optionally `FALCHION_CASES=profile-select`). Each case
//! switches profile, asks for confirmation, then restores the starting
//! profile. Nothing is saved to the keyboard.

use falchion_cli::hwtest::{filter_names, run_profile_cases, summary, StdioTester, PROFILE_CASES};
use falchion_hid::HidProvider;

#[test]
#[ignore = "needs a ROG Falchion and a person at it; run `make hw-test`"]
fn profile_select_on_hardware() {
    let filter = std::env::var("FALCHION_CASES").ok();
    if filter_names(&PROFILE_CASES, filter.as_deref()).is_empty() {
        eprintln!("FALCHION_CASES selects no profile cases; skipping");
        return;
    }
    let stdin = std::io::stdin();
    let mut tester = StdioTester::new(stdin.lock(), std::io::stderr());
    let outcomes =
        run_profile_cases(&HidProvider, &mut tester, filter.as_deref()).expect("test run");
    let report = summary(&outcomes);
    eprintln!("\n{report}");
    assert!(outcomes.iter().all(|o| o.passed), "{report}");
}
