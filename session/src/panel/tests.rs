use super::*;
use std::cell::Cell;

struct Fake {
    value: Cell<u8>,
    ignore: Cell<bool>,
    writes: Cell<u8>,
}

impl Display for Fake {
    fn read(&self) -> io::Result<u8> {
        Ok(self.value.get())
    }
    fn write(&self, value: u8) -> io::Result<()> {
        assert!((40..=50).contains(&value));
        self.writes.set(self.writes.get() + 1);
        if !self.ignore.get() {
            self.value.set(value);
        }
        Ok(())
    }
}

fn trial(test: impl FnOnce(&Fake, &Path)) {
    let dir = std::env::temp_dir().join(format!(
        "panel-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    fs::create_dir(&dir).unwrap();
    let lcd = Fake {
        value: Cell::new(50),
        ignore: Cell::new(false),
        writes: Cell::new(0),
    };
    test(&lcd, &dir.join("lease"));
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
        for step in (0..10).rev() {
            assert_eq!(adjust(lcd, lease, 41 + step, Some(step)).unwrap(), step);
        }
        assert_eq!(lcd.value.get(), 40);
        assert_eq!(adjust(lcd, lease, 40, Some(1)).unwrap(), 1);
        release(lcd, lease).unwrap();
        assert_eq!(lcd.value.get(), 50);
        assert!(!lease.exists());
    });
}

#[test]
fn recovery_covers_either_side_of_an_interrupted_ioctl() {
    trial(|lcd, lease| {
        for state in [47, 48] {
            fs::write(lease, [47, 48]).unwrap();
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
        for invalid in [vec![], vec![46], vec![46, 42], vec![46, 255], vec![49, 48]] {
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
        adjust(lcd, lease, 49, Some(8)).unwrap();
        lcd.value.set(49);
        assert!(release(lcd, lease).is_err());
        assert_eq!(lcd.value.get(), 49);
    });
}

#[test]
fn successful_ioctl_without_readback_is_not_success() {
    trial(|lcd, lease| {
        adjust(lcd, lease, 50, Some(9)).unwrap();
        lcd.ignore.set(true);
        assert!(adjust(lcd, lease, 49, Some(8)).is_err());
        assert!(release(lcd, lease).is_err());
        assert!(lease.exists());
        lcd.ignore.set(false);
        release(lcd, lease).unwrap();
        assert_eq!(lcd.value.get(), 50);
    });
}
