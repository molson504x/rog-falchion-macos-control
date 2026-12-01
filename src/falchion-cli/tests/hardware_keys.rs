//! Interactive hardware test for per-key colours (`C0 81`). Needs a connected
//! ROG Falchion and a person at it, so it is `#[ignore]`d by `cargo test`.
//!
//! Run: `make hw-test` (optionally `FALCHION_CASES=keys-wasd` and
//! `FALCHION_BASELINE="--effect static --color red"`). Per-key colours cannot be
//! read back, so the previous effect is re-applied afterwards (or all keys are
//! blanked if the keyboard started in per-key mode). Nothing is saved.

use falchion_cli::hwtest::KEYS_CASES;
use falchion_cli::hwtest::{filter_names, parse_baseline, run_keys_cases, summary, StdioTester};
use falchion_hid::HidProvider;

#[test]
#[ignore = "needs a ROG Falchion and a person at it; run `make hw-test`"]
fn per_key_colors_on_hardware() {
    let filter = std::env::var("FALCHION_CASES").ok();
    if filter_names(&KEYS_CASES, filter.as_deref()).is_empty() {
        eprintln!("FALCHION_CASES selects no per-key cases; skipping");
        return;
    }
    let baseline = std::env::var("FALCHION_BASELINE")
        .ok()
        .map(|spec| parse_baseline(&spec).expect("valid FALCHION_BASELINE"));
    let stdin = std::io::stdin();
    let mut tester = StdioTester::new(stdin.lock(), std::io::stderr());
    let outcomes =
        run_keys_cases(&HidProvider, &mut tester, filter.as_deref(), baseline).expect("test run");
    let report = summary(&outcomes);
    eprintln!("\n{report}");
    assert!(outcomes.iter().all(|o| o.passed), "{report}");
}
