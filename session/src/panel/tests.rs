use super::*;
use std::cell::Cell;
use std::rc::Rc;

struct Fake {
    level: Mutex<u8>,
    value: Cell<u8>,
    fail_write: Cell<bool>,
    fail_read: Cell<bool>,
    fail_readback: Cell<bool>,
    lease: std::path::PathBuf,
    ignore: Cell<bool>,
    writes: Cell<u8>,
}

impl Display for Rc<Fake> {
    fn read(&self) -> io::Result<u8> {
        if self.fail_read.replace(false) {
            return Err(io::Error::other("read failed"));
        }
        Ok(self.value.get())
    }
    fn write(&self, value: u8) -> io::Result<()> {
        if value == 0 {
            assert_eq!(fs::read(&self.lease).unwrap(), [self.value.get(), 0]);
        } else {
            assert!(on_scale(value));
        }
        self.writes.set(self.writes.get() + 1);
        if !self.ignore.get() {
            self.value.set(value);
        }
        self.fail_read.set(self.fail_readback.replace(false));
        if self.fail_write.replace(false) {
            return Err(io::Error::other("write failed after applying"));
        }
        Ok(())
    }
}

fn trial(test: impl FnOnce(&Rc<Fake>, &Path)) {
    let dir = std::env::temp_dir().join(format!(
        "panel-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    fs::create_dir(&dir).unwrap();
    let lcd = Rc::new(Fake {
        level: Mutex::new(START),
        value: Cell::new(50),
        lease: dir.join("lease"),
        fail_write: Cell::new(false),
        fail_read: Cell::new(false),
        fail_readback: Cell::new(false),
        ignore: Cell::new(false),
        writes: Cell::new(0),
    });
    test(&lcd, &lcd.lease);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn only_adjacent_levels_and_zero_is_not_off() {
    trial(|lcd, lease| {
        assert_eq!(adjust(lcd, lease, 50, None).unwrap(), 10);
        for bad in [0, 8, 10, 11, 255] {
            assert!(adjust(lcd, lease, 50, Some(bad)).is_err());
        }
        assert_eq!(lcd.writes.get(), 0);
        assert!(!lease.exists());
        let mut control = controller(lcd.clone(), lease, &lcd.level).unwrap();
        assert_eq!(control(None), Some(Brightness { level: 10, max: 10 }));
        for level in (0..10).rev().chain(1..=10).chain([9]) {
            assert_eq!(control(Some(level)), Some(Brightness { level, max: 10 }));
            assert_eq!(control(None), Some(Brightness { level, max: 10 }));
            assert_eq!(lcd.value.get(), 10 + 4 * level);
        }
        release(lcd, lease).unwrap();
        assert_eq!(lcd.value.get(), 50);
        assert!(!lease.exists());
    });
}

#[test]
fn wake_restores_the_selected_level_and_returns_control_to_the_ui() {
    trial(|lcd, lease| {
        let mut control = controller(lcd.clone(), lease, &lcd.level).unwrap();
        for level in (0..10).rev().chain(1..=10) {
            let expected = Brightness { level, max: 10 };
            assert_eq!(control(Some(level)), Some(expected));
            let native = lcd.value.get();
            let mut guard = blackout(lcd.clone(), lease, &lcd.level).unwrap();
            assert_eq!(lcd.value.get(), 0);
            assert_eq!(fs::read(lease).unwrap(), [native, 0]);
            assert_eq!(control(None), None);
            assert_eq!(control(Some(level.abs_diff(1))), None);
            assert_eq!(lcd.value.get(), 0);
            guard.restore().unwrap();
            assert_eq!(lcd.value.get(), native);
            assert_eq!(control(None), Some(Brightness { level, max: 10 }));
        }
    });
}

#[test]
fn dark_shutdown_leaves_the_panel_for_shell_recovery_after_teardown() {
    trial(|lcd, lease| {
        let guard = blackout(lcd.clone(), lease, &lcd.level).unwrap();
        guard.leave_for_shutdown();
        assert_eq!(lcd.value.get(), 0);
        release(lcd, lease).unwrap();
        assert_eq!(lcd.value.get(), START);
    });
}

#[test]
fn recovery_covers_either_side_of_an_interrupted_ioctl() {
    trial(|lcd, lease| {
        for state in [14, 10] {
            fs::write(lease, [14, 10]).unwrap();
            lcd.value.set(state);
            release(lcd, lease).unwrap();
            assert_eq!(lcd.value.get(), 50);
        }
    });
}

#[test]
fn missing_recovery_or_an_external_change_prevents_writes() {
    trial(|lcd, lease| {
        assert!(adjust(lcd, &lease.join("missing"), 50, Some(9)).is_err());
        lcd.value.set(46);
        assert!(adjust(lcd, lease, 50, Some(9)).is_err());
        for invalid in [
            vec![],
            vec![46],
            vec![46, 38],
            vec![46, 45],
            vec![46, 255],
            vec![42, 38],
        ] {
            fs::write(lease, invalid).unwrap();
            assert!(release(lcd, lease).is_err());
        }
        assert_eq!(lcd.writes.get(), 0);
    });
}

#[test]
fn confirmed_steps_do_not_retain_ownership_of_the_previous_level() {
    trial(|lcd, lease| {
        adjust(lcd, lease, 50, Some(9)).unwrap();
        adjust(lcd, lease, 46, Some(8)).unwrap();
        lcd.value.set(46);
        assert!(release(lcd, lease).is_err());
        assert_eq!(lcd.value.get(), 46);
    });
}

#[test]
fn successful_ioctl_without_readback_is_not_success() {
    trial(|lcd, lease| {
        adjust(lcd, lease, 50, Some(9)).unwrap();
        lcd.ignore.set(true);
        assert!(adjust(lcd, lease, 46, Some(8)).is_err());
        assert!(release(lcd, lease).is_err());
        assert!(lease.exists());
        lcd.ignore.set(false);
        release(lcd, lease).unwrap();
        assert_eq!(lcd.value.get(), 50);
    });
}

#[test]
fn interrupted_blackout_recovers_only_the_exact_transition() {
    trial(|lcd, lease| {
        for state in [50, 0] {
            fs::write(lease, [50, 0]).unwrap();
            lcd.value.set(state);
            release(lcd, lease).unwrap();
            assert_eq!(lcd.value.get(), 50);
            assert!(!lease.exists());
        }
        lcd.value.set(0);
        for invalid in [[0, 0], [0, 50], [45, 0], [50, 1]] {
            fs::write(lease, invalid).unwrap();
            assert!(release(lcd, lease).is_err());
        }
        assert_eq!(lcd.writes.get(), 1);
    });
}

#[test]
fn blackout_requires_confirmed_brightness() {
    trial(|lcd, lease| {
        assert!(lcd.set(0).is_err());
        lcd.fail_read.set(true);
        assert!(blackout(lcd.clone(), lease, &lcd.level).is_err());
        for value in [0, 46, 51] {
            lcd.value.set(value);
            assert!(blackout(lcd.clone(), lease, &lcd.level).is_err());
        }
        assert!(!lease.exists());
        lcd.value.set(50);
        fs::write(lease, [50, 46]).unwrap();
        assert!(blackout(lcd.clone(), lease, &lcd.level).is_err());
        assert_eq!(fs::read(lease).unwrap(), [50, 46]);
        assert_eq!(lcd.writes.get(), 0);
    });
}

#[test]
fn dimmed_blackout_requires_ownership_and_preserves_external_changes() {
    trial(|lcd, lease| {
        let mut control = controller(lcd.clone(), lease, &lcd.level).unwrap();
        assert!(control(Some(9)).is_some());
        fs::remove_file(lease).unwrap();
        assert!(blackout(lcd.clone(), lease, &lcd.level).is_err());
        fs::write(lease, [50, 46]).unwrap();
        assert!(blackout(lcd.clone(), lease, &lcd.level).is_err());
        assert_eq!(lcd.writes.get(), 1);

        fs::write(lease, [46, 46]).unwrap();
        let mut guard = blackout(lcd.clone(), lease, &lcd.level).unwrap();
        lcd.value.set(42);
        assert!(guard.restore().is_err());
        drop(guard);
        assert!(release(lcd, lease).is_err());
        assert_eq!(lcd.value.get(), 42);
        assert_eq!(fs::read(lease).unwrap(), [46, 0]);
    });
}

#[test]
fn interrupted_dimmed_blackout_releases_to_start_not_the_wake_level() {
    trial(|lcd, lease| {
        for state in [46, 0] {
            fs::write(lease, [46, 0]).unwrap();
            lcd.value.set(state);
            release(lcd, lease).unwrap();
            assert_eq!(lcd.value.get(), START);
            assert!(!lease.exists());
        }
    });
}

#[test]
fn failed_blank_returns_the_dimmed_panel_to_the_ui() {
    trial(|lcd, lease| {
        let mut control = controller(lcd.clone(), lease, &lcd.level).unwrap();
        let dim = control(Some(9)).unwrap();
        lcd.fail_write.set(true);
        assert!(blackout(lcd.clone(), lease, &lcd.level).is_err());
        assert_eq!(fs::read(lease).unwrap(), [46, 46]);
        assert_eq!(control(None), Some(dim));
        assert_eq!(lcd.value.get(), 46);
        release(lcd, lease).unwrap();
        assert_eq!(lcd.value.get(), START);
    });
}

#[test]
fn blackout_restores_on_drop_and_retries_failed_restore() {
    trial(|lcd, lease| {
        let mut guard = blackout(lcd.clone(), lease, &lcd.level).unwrap();
        assert_eq!(lcd.value.get(), 0);
        lcd.ignore.set(true);
        assert!(guard.restore().is_err());
        assert!(lease.exists());
        lcd.ignore.set(false);
        drop(guard);
        assert_eq!(lcd.value.get(), 50);
        assert!(!lease.exists());
        let mut guard = blackout(lcd.clone(), lease, &lcd.level).unwrap();
        guard.restore().unwrap();
        guard.restore().unwrap();
        assert_eq!(lcd.value.get(), 50);
        assert!(!lease.exists());
    });
}

#[test]
fn ambiguous_blank_is_recovered_before_returning_error() {
    trial(|lcd, lease| {
        lcd.fail_write.set(true);
        assert!(blackout(lcd.clone(), lease, &lcd.level).is_err());
        assert_eq!(lcd.value.get(), 50);
        assert!(!lease.exists());
        lcd.fail_readback.set(true);
        assert!(blackout(lcd.clone(), lease, &lcd.level).is_err());
        assert_eq!(lcd.value.get(), 50);
        assert_eq!(lcd.writes.get(), 4);
        assert!(!lease.exists());
        lcd.ignore.set(true);
        assert!(blackout(lcd.clone(), lease, &lcd.level).is_err());
        assert!(!lease.exists());
    });
}

#[test]
fn blackout_does_not_raise_an_external_level() {
    trial(|lcd, lease| {
        let mut guard = blackout(lcd.clone(), lease, &lcd.level).unwrap();
        lcd.value.set(46);
        assert!(guard.restore().is_err());
        drop(guard);
        assert!(release(lcd, lease).is_err());
        assert_eq!(lcd.value.get(), 46);
        assert_eq!(fs::read(lease).unwrap(), [50, 0]);
        assert_eq!(lcd.writes.get(), 1);
    });
}

#[test]
fn failed_drop_leaves_recovery_to_the_shell() {
    trial(|lcd, lease| {
        let guard = blackout(lcd.clone(), lease, &lcd.level).unwrap();
        lcd.fail_read.set(true);
        drop(guard);
        assert_eq!(lcd.value.get(), 0);
        release(lcd, lease).unwrap();
        assert_eq!(lcd.value.get(), 50);
        assert!(!lease.exists());
    });
}
