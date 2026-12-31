//! A reversible display lease for the supervised RG40XX V library trial.
use serde::Serialize;
use std::fs::{self, File};
use std::io::{self, Write};
use std::os::fd::AsRawFd;
use std::path::Path;

// UI adjustments only dim, never blank or exceed startup brightness.
const FLOOR: u8 = 10;
const START: u8 = 50;
const STEP: u8 = 4;
const MAX: u8 = (START - FLOOR) / STEP;
const BLACKOUT: [u8; 2] = [START, 0];
const LEASE: &str = "/tmp/retroflux-trial/panel-lease";

fn on_scale(value: u8) -> bool {
    (FLOOR..=START).contains(&value) && (value - FLOOR).is_multiple_of(STEP)
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Brightness {
    pub level: u8,
    pub max: u8,
}

trait Display {
    fn read(&self) -> io::Result<u8>;
    fn write(&self, value: u8) -> io::Result<()>;

    fn set(&self, value: u8) -> io::Result<()> {
        if !on_scale(value) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        self.write(value)?;
        if self.read()? != value {
            return Err(io::Error::other("LCD did not confirm the requested level"));
        }
        Ok(())
    }
}

struct Lcd(File);

impl Lcd {
    fn open() -> io::Result<Self> {
        crate::verify_trial_device()?;
        if fs::read_to_string("/sys/class/graphics/fb0/virtual_size")?.trim() != "640,960" {
            return Err(io::ErrorKind::Unsupported.into());
        }
        Ok(Self(
            File::options().read(true).write(true).open("/dev/disp")?,
        ))
    }

    fn ioctl(&self, value: Option<u8>) -> io::Result<i32> {
        if fs::read_to_string("/sys/class/switch/hdmi/state")?.trim() != "HDMI=0" {
            return Err(io::ErrorKind::Unsupported.into());
        }
        // BaseOS v1.7.2 rootfs/src/charger-wait.c: disp2 LCD 0, four
        // unsigned longs. GET returns the native level, not an out parameter.
        let request = if value.is_some() { 0x102 } else { 0x103 };
        let mut args = [0 as libc::c_ulong, value.unwrap_or(0).into(), 0, 0];
        // SAFETY: the display file is live and the aligned argument block
        // covers the full vendor ABI for both synchronous calls.
        let rc = unsafe { libc::ioctl(self.0.as_raw_fd(), request, args.as_mut_ptr()) };
        if rc < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(rc)
        }
    }
}

impl Display for Lcd {
    fn read(&self) -> io::Result<u8> {
        self.ioctl(None)?
            .try_into()
            .map_err(|_| io::ErrorKind::InvalidData.into())
    }

    fn write(&self, value: u8) -> io::Result<()> {
        self.ioctl(Some(value)).map(|_| ())
    }
}

pub fn baseos() -> Option<impl FnMut(Option<u8>) -> Option<Brightness>> {
    controller(Lcd::open().ok()?, Path::new(LEASE))
}

fn controller(
    lcd: impl Display,
    lease: &Path,
) -> Option<impl FnMut(Option<u8>) -> Option<Brightness>> {
    if lcd.read().ok()? != START || lease.try_exists().ok()? {
        return None;
    }
    let mut expected = START;
    let mut active = true;
    Some(move |target| {
        if !active {
            return None;
        }
        let result = adjust(&lcd, lease, expected, target);
        match result {
            Ok(level) => {
                expected = FLOOR + STEP * level;
                Some(Brightness { level, max: MAX })
            }
            Err(error) => {
                active = false;
                eprintln!("session: disabling brightness: {error}");
                None
            }
        }
    })
}

fn adjust(
    display: &impl Display,
    lease: &Path,
    expected: u8,
    target: Option<u8>,
) -> io::Result<u8> {
    let current = display.read()?;
    if current != expected || !on_scale(current) {
        return Err(io::Error::other("LCD level changed outside the session"));
    }
    let level = (current - FLOOR) / STEP;
    let Some(next) = target else { return Ok(level) };
    if next > MAX || next.abs_diff(level) != 1 {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    // Publish both sides before the ioctl. If killed, the shell can restore
    // either state, but must not overwrite a third party's different value.
    let native = FLOOR + STEP * next;
    publish(lease, [current, native])?;
    display.set(native)?;
    // Once confirmed we no longer own the old level.
    publish(lease, [native, native])?;
    Ok(next)
}

fn publish(lease: &Path, levels: [u8; 2]) -> io::Result<()> {
    let pending = lease.with_extension("next");
    File::create_new(&pending)?.write_all(&levels)?;
    fs::rename(pending, lease)
}

/// Only for the physical-button trial, with the UI brightness worker disabled.
pub fn blank() -> io::Result<Blackout<'static>> {
    blackout(Lcd::open()?, Path::new(LEASE))
}

#[must_use = "dropping the guard restores the backlight"]
pub struct Blackout<'a> {
    display: Box<dyn Display>,
    lease: Option<&'a Path>,
}

fn blackout(display: impl Display + 'static, lease: &Path) -> io::Result<Blackout<'_>> {
    if display.read()? != START {
        return Err(io::Error::other("LCD not at startup brightness"));
    }
    File::create_new(lease)?.write_all(&BLACKOUT)?;
    // Arm Drop before the ioctl: even a failed write may have blanked the LCD.
    let guard = Blackout {
        display: Box::new(display),
        lease: Some(lease),
    };
    guard.display.write(0)?;
    if guard.display.read()? != 0 {
        return Err(io::Error::other("LCD did not confirm blackout"));
    }
    Ok(guard)
}

impl Blackout<'_> {
    pub fn restore(&mut self) -> io::Result<()> {
        if let Some(lease) = self.lease {
            if fs::read(lease)? != BLACKOUT {
                return Err(io::Error::other("LCD blackout lease changed"));
            }
            restore_levels(self.display.as_ref(), lease, &BLACKOUT)?;
            self.lease = None;
        }
        Ok(())
    }
}

impl Drop for Blackout<'_> {
    fn drop(&mut self) {
        let _ = self.restore();
    }
}

pub fn restore() -> io::Result<()> {
    release(&Lcd::open()?, Path::new(LEASE))
}

fn release(display: &impl Display, lease: &Path) -> io::Result<()> {
    let levels = fs::read(lease)?;
    let [before, after] = levels.as_slice() else {
        return Err(io::ErrorKind::InvalidData.into());
    };
    if levels != BLACKOUT
        && (before.abs_diff(*after) > STEP || !levels.iter().copied().all(on_scale))
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    restore_levels(display, lease, &levels)
}

fn restore_levels(display: &dyn Display, lease: &Path, levels: &[u8]) -> io::Result<()> {
    let current = display.read()?;
    if current != START {
        if !levels.contains(&current) {
            return Err(io::Error::other(
                "LCD level no longer belongs to this trial",
            ));
        }
        display.set(START)?;
    }
    fs::remove_file(lease)
}

#[cfg(test)]
mod tests;
