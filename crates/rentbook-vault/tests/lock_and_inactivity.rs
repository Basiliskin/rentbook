use std::path::Path;
use std::time::Duration;

use rentbook_core::shared::Currency;
use rentbook_vault::{
    begin_setup, confirm_setup, unlock_with_password, unlock_with_recovery_words, Argon2Params,
    BackupKey, BlobsKey, DbKey, FakeActivityClock, LockOutcome, LockedVault, MasterKey,
    PasswordKek, RecoveryKey, UnlockedVault, DEFAULT_INACTIVITY_TIMEOUT,
};
use tempfile::TempDir;
use zeroize::{ZeroizeOnDrop, Zeroizing};

const PASSWORD: &str = "invented-password-for-tests";
const TIMEOUT: Duration = Duration::from_secs(60);
const ONE_SECOND: Duration = Duration::from_secs(1);

fn ils() -> Currency {
    Currency::new("ILS").unwrap()
}

fn set_up(dir: &Path) -> (UnlockedVault, String) {
    let pending = begin_setup(dir, ils(), PASSWORD, Argon2Params::insecure_for_tests()).unwrap();
    let words = pending.recovery_words().join(" ");
    let vault = confirm_setup(&pending, &words).unwrap();
    (vault, words)
}

fn set_up_with_fake_clock(dir: &Path) -> (UnlockedVault, FakeActivityClock) {
    let clock = FakeActivityClock::new();
    let (vault, _) = set_up(dir);
    (vault.with_clock(clock.clone()), clock)
}

fn expect_unlocked(outcome: LockOutcome) -> UnlockedVault {
    match outcome {
        LockOutcome::Unlocked(vault) => vault,
        LockOutcome::Locked(_) => panic!("vault locked before its timeout"),
    }
}

fn expect_locked(outcome: LockOutcome) -> LockedVault {
    match outcome {
        LockOutcome::Locked(locked) => locked,
        LockOutcome::Unlocked(_) => panic!("vault stayed unlocked after its timeout"),
    }
}

fn assert_wiped_on_drop<T: ZeroizeOnDrop>() {}

#[test]
fn inv_s10_every_key_holder_is_wiped_on_drop() {
    assert_wiped_on_drop::<MasterKey>();
    assert_wiped_on_drop::<RecoveryKey>();
    assert_wiped_on_drop::<PasswordKek>();
    assert_wiped_on_drop::<DbKey>();
    assert_wiped_on_drop::<BlobsKey>();
    assert_wiped_on_drop::<BackupKey>();
    assert_wiped_on_drop::<Zeroizing<String>>();
}

#[test]
fn inv_s10_default_timeout_is_fifteen_minutes() {
    assert_eq!(DEFAULT_INACTIVITY_TIMEOUT, Duration::from_secs(15 * 60));
}

#[test]
fn inv_s10_lock_then_password_unlock_reopens_the_database() {
    let dir = TempDir::new().unwrap();
    let (vault, _) = set_up(dir.path());

    let locked = vault.lock();
    assert_eq!(locked.dir(), dir.path());

    let reopened = unlock_with_password(locked.dir(), PASSWORD).unwrap();
    assert_eq!(reopened.installation_currency(), ils());
}

#[test]
fn inv_s10_lock_then_recovery_words_unlock_reopens_the_database() {
    let dir = TempDir::new().unwrap();
    let (vault, words) = set_up(dir.path());

    let locked = vault.lock();

    let reopened = unlock_with_recovery_words(locked.dir(), &words).unwrap();
    assert_eq!(reopened.installation_currency(), ils());
}

#[test]
fn inv_s10_stays_unlocked_just_before_the_timeout() {
    let dir = TempDir::new().unwrap();
    let (vault, clock) = set_up_with_fake_clock(dir.path());

    clock.advance(TIMEOUT - ONE_SECOND);
    let vault = expect_unlocked(vault.lock_if_inactive(TIMEOUT));

    assert_eq!(vault.installation_currency(), ils());
}

#[test]
fn inv_s10_locks_exactly_at_the_timeout() {
    let dir = TempDir::new().unwrap();
    let (vault, clock) = set_up_with_fake_clock(dir.path());

    clock.advance(TIMEOUT);

    expect_locked(vault.lock_if_inactive(TIMEOUT));
}

#[test]
fn inv_s10_locks_just_after_the_timeout_and_unlocks_again() {
    let dir = TempDir::new().unwrap();
    let (vault, clock) = set_up_with_fake_clock(dir.path());

    clock.advance(TIMEOUT + ONE_SECOND);
    let locked = expect_locked(vault.lock_if_inactive(TIMEOUT));

    let reopened = unlock_with_password(locked.dir(), PASSWORD).unwrap();
    assert_eq!(reopened.installation_currency(), ils());
}

#[test]
fn inv_s10_recorded_activity_restarts_the_timer() {
    let dir = TempDir::new().unwrap();
    let (mut vault, clock) = set_up_with_fake_clock(dir.path());

    clock.advance(TIMEOUT - ONE_SECOND);
    vault.record_activity();
    clock.advance(TIMEOUT - ONE_SECOND);
    let vault = expect_unlocked(vault.lock_if_inactive(TIMEOUT));

    clock.advance(ONE_SECOND);
    expect_locked(vault.lock_if_inactive(TIMEOUT));
}

#[test]
fn inv_s10_checking_for_inactivity_is_not_activity() {
    let dir = TempDir::new().unwrap();
    let (vault, clock) = set_up_with_fake_clock(dir.path());

    clock.advance(TIMEOUT - ONE_SECOND);
    let vault = expect_unlocked(vault.lock_if_inactive(TIMEOUT));
    clock.advance(ONE_SECOND);

    expect_locked(vault.lock_if_inactive(TIMEOUT));
}

#[test]
fn inv_s10_vault_stays_movable_between_threads() {
    fn assert_send<T: Send>() {}
    assert_send::<UnlockedVault>();
    assert_send::<LockedVault>();
}
