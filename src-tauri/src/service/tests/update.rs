//! The optional update check at the service level: consent first, silent failures, a fixed page.

use super::*;
use crate::service::update::{DOWNLOAD_PAGE_URL, UpdateConsent};

fn latest(h: &Harness, tag: &str, notes: &str) {
    let json =
        serde_json::json!({"tag_name": tag, "body": notes, "draft": false, "prerelease": false});
    *h.releases.answer.lock().expect("releases") = Some(json.to_string());
}

fn asked(h: &Harness) -> usize {
    h.releases.asked.load(Ordering::SeqCst)
}

#[test]
fn the_first_launch_has_no_answer_and_never_connects() {
    let h = plain();
    latest(&h, "v9.0.0", "");
    assert_eq!(h.service.update_consent(), UpdateConsent::Unanswered);
    assert_eq!(h.service.check_for_update(), None);
    assert_eq!(asked(&h), 0, "no consent, no connection");
}

#[test]
fn a_no_never_connects() {
    let h = plain();
    latest(&h, "v9.0.0", "");
    h.service.set_update_consent(false).expect("save");
    assert_eq!(h.service.update_consent(), UpdateConsent::Disabled);
    assert_eq!(h.service.check_for_update(), None);
    assert_eq!(asked(&h), 0);
}

#[test]
fn a_yes_finds_a_newer_version_with_its_notes() {
    let h = plain(); // runs 1.2.3
    latest(&h, "v1.3.0", "Faster export.");
    h.service.set_update_consent(true).expect("save");
    assert_eq!(h.service.update_consent(), UpdateConsent::Enabled);
    let notice = h.service.check_for_update().expect("notice");
    assert_eq!(
        (notice.version.as_str(), notice.notes.as_str()),
        ("1.3.0", "Faster export.")
    );
    assert_eq!(asked(&h), 1);
}

#[test]
fn nothing_newer_means_no_notice() {
    let h = plain();
    h.service.set_update_consent(true).expect("save");
    latest(&h, "v1.2.3", "");
    assert_eq!(h.service.check_for_update(), None);
}

#[test]
fn a_failed_request_is_silent() {
    let h = plain();
    h.service.set_update_consent(true).expect("save");
    // The fake answers nothing: offline, timeout or rate limit.
    assert_eq!(h.service.check_for_update(), None);
    assert_eq!(asked(&h), 1);
}

#[test]
fn turning_it_off_again_stops_the_checks() {
    let h = plain();
    latest(&h, "v1.3.0", "");
    h.service.set_update_consent(true).expect("save");
    h.service.set_update_consent(false).expect("save");
    assert_eq!(h.service.check_for_update(), None);
    assert_eq!(asked(&h), 0);
}

#[test]
fn the_update_button_opens_only_the_fixed_download_page() {
    let h = plain();
    h.service.open_download_page().expect("open");
    let opened = h.browser.opened.lock().expect("browser").clone();
    assert_eq!(opened, [DOWNLOAD_PAGE_URL]);
    assert_eq!(DOWNLOAD_PAGE_URL, "https://lumen.orixdevs.com/descargar/");
}
