//! A speaker gain trial, not an unmute or output switching API.
use serde::Serialize;
use std::sync::{Arc, Mutex};

// Never exceed the earlier attenuated Pulse probe, even with the speaker off.
const MAX: u8 = 6;

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Volume {
    output: &'static str,
    level: u8,
    max: u8,
    muted: bool,
}

impl Volume {
    pub fn muted(level: u8) -> Self {
        Self {
            output: "speaker",
            level,
            max: MAX,
            muted: true,
        }
    }
}

trait Mixer {
    fn muted_and_idle(&self) -> bool;
    fn read(&self) -> Option<u8>;
    fn write(&self, native: u8) -> bool;
}

// The supervisor retains this handle through child exit. The protocol
// worker gets a controller, not exclusive ownership of the ALSA lock.
pub struct Lease<F>(Arc<Mutex<F>>);

impl<F: FnMut(Option<u8>) -> Option<Volume>> Lease<F> {
    fn acquire(mut adjust: F) -> Option<Self> {
        adjust(None)?;
        Some(Self(Arc::new(Mutex::new(adjust))))
    }

    pub fn controller(&self) -> impl FnMut(Option<u8>) -> Option<Volume> + use<F> {
        let adjust = Arc::clone(&self.0);
        move |target| adjust.lock().ok()?(target)
    }
}

pub fn baseos() -> Option<Lease<impl FnMut(Option<u8>) -> Option<Volume> + Send>> {
    crate::verify_trial_device().ok()?;
    Lease::acquire(provider(open()?))
}

fn provider(mixer: Box<impl Mixer + ?Sized>) -> impl FnMut(Option<u8>) -> Option<Volume> {
    // The shell establishes zero before launch. Never adopt an unexpected
    // value or trust a failed write, even if the UI asks for another read.
    let mut expected = Some(0);
    move |target| {
        let current = expected.take()?;
        if !mixer.muted_and_idle() || mixer.read()? != current {
            return None;
        }
        if let Some(next) = target {
            if next > MAX || next.abs_diff(current) != 1 || !mixer.write(next) {
                return None;
            }
            if mixer.read()? != next || !mixer.muted_and_idle() {
                return None;
            }
        }
        let level = target.unwrap_or(current);
        expected = Some(level);
        Some(Volume::muted(level))
    }
}

#[cfg(not(target_arch = "aarch64"))]
fn open() -> Option<Box<dyn Mixer + Send>> {
    None
}

#[cfg(target_arch = "aarch64")]
use native::open;

#[cfg(target_arch = "aarch64")]
mod native {
    use super::{MAX, Mixer};
    use alsa::ctl::{Ctl, ElemId, ElemIface, ElemType, ElemValue};
    use alsa::poll::Descriptors;
    use std::{ffi::CStr, fs};

    struct Codec {
        ctl: Ctl,
        gain: ElemId,
    }

    fn id(name: &CStr) -> ElemId {
        let mut id = ElemId::new(ElemIface::Mixer);
        id.set_name(name);
        id
    }

    pub(super) fn open() -> Option<Box<dyn Mixer + Send>> {
        let ctl = Ctl::open(c"hw:0", true).ok()?;
        if ctl.card_info().ok()?.get_id().ok()? != "audiocodec" {
            return None;
        }
        // This hardware handle is opened before fork. Only the session
        // socket, never the mixer descriptor, may reach the frontend.
        let descriptors = ctl.get().ok()?;
        let [control] = descriptors.as_slice() else {
            return None;
        };
        // SAFETY: ctl owns the live hw descriptor; F_SETFD takes an integer.
        if unsafe { libc::fcntl(control.fd, libc::F_SETFD, libc::FD_CLOEXEC) } == -1 {
            return None;
        }
        let gain = id(c"lineout volume");
        // Only the supervisor owns analogue gain; the PCM still owns its
        // muted routes. The kernel releases the lock on exit, even SIGKILL.
        ctl.elem_lock(&gain).ok()?;
        if ctl.convert_to_db(&gain, MAX.into()).ok()?.0 > -3600 {
            return None;
        }
        Some(Box::new(Codec { ctl, gain }))
    }

    impl Codec {
        fn switch_off(&self, name: &CStr) -> Option<bool> {
            let mut value = ElemValue::new(ElemType::Boolean).ok()?;
            value.set_id(&id(name));
            self.ctl.elem_read(&mut value).ok()?;
            Some(!value.get_boolean(0)?)
        }
    }

    impl Mixer for Codec {
        fn muted_and_idle(&self) -> bool {
            [
                ("/sys/class/switch/extcon0/state", "HEADPHONE=0"),
                ("/sys/class/switch/hdmi/state", "HDMI=0"),
                ("/proc/asound/card0/pcm0p/sub0/status", "closed"),
            ]
            .iter()
            .all(|(path, expected)| fs::read_to_string(path).is_ok_and(|s| s.trim() == *expected))
                && self.switch_off(c"SPK Switch") == Some(true)
                && self.switch_off(c"LINEOUT Switch") == Some(true)
        }

        fn read(&self) -> Option<u8> {
            let mut value = ElemValue::new(ElemType::Integer).ok()?;
            value.set_id(&self.gain);
            self.ctl.elem_read(&mut value).ok()?;
            value.get_integer(0)?.try_into().ok()
        }

        fn write(&self, native: u8) -> bool {
            let Ok(mut value) = ElemValue::new(ElemType::Integer) else {
                return false;
            };
            value.set_id(&self.gain);
            native <= MAX
                && value.set_integer(0, native.into()).is_some()
                && self.ctl.elem_write(&value).is_ok()
        }
    }
}

#[cfg(test)]
mod tests;
