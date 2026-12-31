//! A reversible display lease for the supervised RG40XX V library trial.
use serde::Serialize;
use std::fs::{self, File};
use std::io::{self, Write};
use std::os::fd::AsRawFd;
use std::path::Path;

// Only the steps actually exercised on this panel. Zero is NOT backlight off.
const FLOOR: u8 = 40;
const START: u8 = 50;
const MAX: u8 = START - FLOOR;
const LEASE: &str = "/tmp/retroflux-trial/panel-lease";

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Brightness {
    pub level: u8,
    pub max: u8,
}

trait Display {
    fn read(&self) -> io::Result<u8>;
    fn write(&self, value: u8) -> io::Result<()>;

    fn set(&self, value: u8) -> io::Result<()> {
        if !(FLOOR..=START).contains(&value) {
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
        let release = fs::read_to_string("/etc/baseos-release")?;
        if !cfg!(target_arch = "aarch64")
            || ![
                "BASEOS=1",
                "BASEOS_VERSION=1.7.2",
                "BASEOS_TARGET=rg40xxv",
                "BASEOS_PANEL_ROTATION_CCW=0",
            ]
            .iter()
            .all(|expected| release.lines().any(|line| line == *expected))
            || fs::read_to_string("/sys/class/graphics/fb0/virtual_size")?.trim() != "640,960"
        {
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
    let lcd = Lcd::open().ok()?;
    if lcd.read().ok()? != START || Path::new(LEASE).try_exists().ok()? {
        return None;
    }
    let mut expected = START;
    let mut active = true;
    Some(move |target| {
        if !active {
            return None;
        }
        let result = adjust(&lcd, Path::new(LEASE), expected, target);
        match result {
            Ok(level) => {
                expected = FLOOR + level;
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
    if current != expected || !(FLOOR..=START).contains(&current) {
        return Err(io::Error::other("LCD level changed outside the session"));
    }
    let level = current - FLOOR;
    let Some(next) = target else { return Ok(level) };
    if next > MAX || next.abs_diff(level) != 1 {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    // Publish both sides before the ioctl. If killed, the shell can restore
    // either state, but must not overwrite a third party's different value.
    let native = FLOOR + next;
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

pub fn restore() -> io::Result<()> {
    release(&Lcd::open()?, Path::new(LEASE))
}

fn release(display: &impl Display, lease: &Path) -> io::Result<()> {
    let bytes = fs::read(lease)?;
    let [before, after] = bytes.as_slice() else {
        return Err(io::ErrorKind::InvalidData.into());
    };
    if before.abs_diff(*after) > 1 || !bytes.iter().all(|v| (FLOOR..=START).contains(v)) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let current = display.read()?;
    if current != START {
        if !bytes.contains(&current) {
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
