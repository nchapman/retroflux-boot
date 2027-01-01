//! A reversible LCD lease shared by brightness and Power on the RG40XX V.
use serde::Serialize;
use std::fs::{self, File};
use std::io::{self, Write};
use std::os::fd::AsRawFd;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

// UI adjustments only dim, never blank or exceed startup brightness.
const FLOOR: u8 = 10;
const START: u8 = 50;
const STEP: u8 = 4;
const MAX: u8 = (START - FLOOR) / STEP;
// One LCD per supervisor. Power holds this lock from blank through
// confirmed relight; UI requests never queue behind a sleeping device.
static LEVEL: Mutex<u8> = Mutex::new(START);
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
    controller(Lcd::open().ok()?, Path::new(LEASE), &LEVEL)
}

fn controller<'a>(
    lcd: impl Display + 'a,
    lease: &'a Path,
    level: &'a Mutex<u8>,
) -> Option<impl FnMut(Option<u8>) -> Option<Brightness> + 'a> {
    let _guard = level.try_lock().ok()?;
    if lcd.read().ok()? != START || lease.try_exists().ok()? {
        return None;
    }
    let mut active = true;
    Some(move |target| {
        if !active {
            return None;
        }
        let mut expected = level.try_lock().ok()?;
        let result = adjust(&lcd, lease, *expected, target);
        match result {
            Ok(level) => {
                *expected = FLOOR + STEP * level;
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

pub fn blank() -> io::Result<Blackout<'static>> {
    blackout(Lcd::open()?, Path::new(LEASE), &LEVEL)
}

#[must_use = "dropping the guard restores the backlight"]
pub struct Blackout<'a> {
    display: Box<dyn Display>,
    lease: &'a Path,
    level: Option<MutexGuard<'a, u8>>,
}

fn blackout<'a>(
    display: impl Display + 'static,
    lease: &'a Path,
    level: &'a Mutex<u8>,
) -> io::Result<Blackout<'a>> {
    let level = level
        .lock()
        .map_err(|_| io::Error::other("LCD worker failed"))?;
    let current = display.read()?;
    if current != *level || !on_scale(current) {
        return Err(io::Error::other("LCD not at the confirmed brightness"));
    }
    // Never take over an ambiguous adjustment or a missing dimming lease.
    if (current != START || lease.try_exists()?) && fs::read(lease)? != [current, current] {
        return Err(io::Error::other("LCD adjustment not confirmed"));
    }
    publish(lease, [current, 0])?;
    // Arm Drop before the ioctl: even a failed write may have blanked the LCD.
    let guard = Blackout {
        display: Box::new(display),
        lease,
        level: Some(level),
    };
    guard.display.write(0)?;
    if guard.display.read()? != 0 {
        return Err(io::Error::other("LCD did not confirm blackout"));
    }
    Ok(guard)
}

impl Blackout<'_> {
    // Keep the LCD dark through game teardown. The shell owns final recovery.
    pub fn leave_for_shutdown(mut self) {
        self.level = None;
    }

    pub fn restore(&mut self) -> io::Result<()> {
        if let Some(level) = self.level.as_deref().copied() {
            let levels = [level, 0];
            if fs::read(self.lease)? != levels {
                return Err(io::Error::other("LCD blackout lease changed"));
            }
            // Wake resumes the chosen level. Only final shell recovery
            // releases the session's dimming lease back to firmware.
            restore_level(self.display.as_ref(), &levels, level)?;
            if level == START {
                fs::remove_file(self.lease)?;
            } else {
                publish(self.lease, [level, level])?;
            }
            self.level = None;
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
    if !on_scale(*before) || (*after != 0 && (!on_scale(*after) || before.abs_diff(*after) > STEP))
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    restore_level(display, &levels, START)?;
    fs::remove_file(lease)
}

fn restore_level(display: &dyn Display, levels: &[u8], target: u8) -> io::Result<()> {
    let current = display.read()?;
    if current != target {
        if !levels.contains(&current) {
            return Err(io::Error::other(
                "LCD level no longer belongs to this trial",
            ));
        }
        display.set(target)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
