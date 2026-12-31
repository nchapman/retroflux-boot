//! Playback policy is fixed at launch. Only listen can step the child's active route.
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

#[derive(Clone, Copy)]
pub enum Playback {
    Muted,
    Speaker,
}

impl Playback {
    // The codec marks both 0 and 1 as mute. In the listening trial the
    // first positive step must reach a non-muted setting.
    fn gains(self) -> &'static [u8] {
        match self {
            Self::Muted => &[0, 1, 2, 3, 4, 5, MAX],
            Self::Speaker => &[0, 2, 3, 4, 5, MAX],
        }
    }

    pub fn reading(self, level: u8) -> Volume {
        Volume {
            output: "speaker",
            level,
            max: (self.gains().len() - 1) as u8,
            // This flag describes an independent mute, not zero gain.
            muted: matches!(self, Self::Muted),
        }
    }
}

#[cfg_attr(not(any(target_arch = "aarch64", test)), expect(dead_code))]
#[derive(Debug, PartialEq, Eq)]
enum Route {
    Idle,
    Speaker(u32),
    Xrun,
}

#[cfg(any(target_arch = "aarch64", test))]
fn pcm_route(status: &str, owns: impl FnOnce(u32) -> bool) -> Option<Route> {
    if status.trim() == "closed" {
        return Some(Route::Idle);
    }
    let mut lines = status.lines();
    let state = lines.next()?.strip_prefix("state:")?.trim();
    let (key, value) = lines.next()?.split_once(':')?;
    let tid = value.trim().parse::<u32>().ok()?;
    if key.trim() != "owner_pid" || tid == 0 || !owns(tid) {
        return None;
    }
    match state {
        "RUNNING" | "PREPARED" | "PAUSED" => Some(Route::Speaker(tid)),
        "XRUN" => Some(Route::Xrun),
        _ => None,
    }
}

trait Mixer {
    fn route(&self, player: Option<u32>) -> Option<Route>;
    fn read(&self) -> Option<u8>;
    fn write(&self, native: u8) -> bool;
}

// The supervisor retains this handle through child exit. The protocol
// worker gets a controller, not exclusive ownership of the ALSA lock.
pub struct Lease<F>(Arc<Mutex<F>>);

impl<F: FnMut(Option<u32>, Option<u8>) -> Option<Volume>> Lease<F> {
    fn acquire(mut adjust: F) -> Option<Self> {
        adjust(None, None)?;
        Some(Self(Arc::new(Mutex::new(adjust))))
    }

    pub fn controller(&self, player: u32) -> impl FnMut(Option<u8>) -> Option<Volume> + use<F> {
        let adjust = Arc::clone(&self.0);
        move |target| adjust.lock().ok()?(Some(player), target)
    }
}

type Adjustment = Box<dyn FnMut(Option<u32>, Option<u8>) -> Option<Volume> + Send>;

pub fn baseos(playback: Playback) -> Option<Lease<Adjustment>> {
    crate::verify_trial_device().ok()?;
    Lease::acquire(Box::new(provider(open(playback)?, playback)))
}

fn provider(
    mixer: Box<impl Mixer + ?Sized>,
    playback: Playback,
) -> impl FnMut(Option<u32>, Option<u8>) -> Option<Volume> {
    let gains = playback.gains();
    // The shell establishes zero before launch. Never adopt an unexpected
    // value or trust a failed write, even if the UI asks for another read.
    let mut expected = Some(0);
    move |player, target| {
        let current = expected.take()?;
        let owner = match playback {
            Playback::Speaker => player,
            Playback::Muted => None,
        };
        let route = mixer.route(owner)?;
        if mixer.read()? != gains[current as usize] {
            return None;
        }
        if route == Route::Xrun {
            // No write attempted. Recheck ownership, switches and gain on
            // the next request; never replay the interrupted step.
            expected = Some(current);
            return None;
        }
        if let Some(next) = target {
            let native = *gains.get(next as usize)?;
            if next.abs_diff(current) != 1 || !mixer.write(native) {
                return None;
            }
            if mixer.read()? != native || mixer.route(owner)? != route {
                return None;
            }
        }
        let level = target.unwrap_or(current);
        expected = Some(level);
        Some(playback.reading(level))
    }
}

#[cfg(not(target_arch = "aarch64"))]
fn open(_: Playback) -> Option<Box<dyn Mixer + Send>> {
    None
}

#[cfg(target_arch = "aarch64")]
use native::open;

#[cfg(target_arch = "aarch64")]
mod native {
    use super::{MAX, Mixer, Playback, Route, pcm_route};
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

    pub(super) fn open(playback: Playback) -> Option<Box<dyn Mixer + Send>> {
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
        // output routes. The kernel releases the lock on exit, even SIGKILL.
        ctl.elem_lock(&gain).ok()?;
        if ctl.convert_to_db(&gain, MAX.into()).ok()?.0 > -3600 {
            return None;
        }
        if matches!(playback, Playback::Speaker) {
            // ALSA control.h SND_CTL_TLV_DB_GAIN_MUTE. Reject a different
            // codec curve rather than guessing what zero or a step means.
            for (value, expected) in [-9_999_999, -9_999_999, -4200, -4050, -3900, -3750, -3600]
                .into_iter()
                .enumerate()
            {
                if ctl.convert_to_db(&gain, value as i64).ok()?.0 != expected {
                    return None;
                }
            }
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
        fn route(&self, player: Option<u32>) -> Option<Route> {
            if fs::read_to_string("/sys/class/switch/extcon0/state")
                .ok()?
                .trim()
                != "HEADPHONE=0"
                || fs::read_to_string("/sys/class/switch/hdmi/state")
                    .ok()?
                    .trim()
                    != "HDMI=0"
            {
                return None;
            }
            // ALSA reports the opening thread, which need not be the main thread.
            let status = fs::read_to_string("/proc/asound/card0/pcm0p/sub0/status").ok()?;
            let route = pcm_route(&status, |tid| {
                player.is_some_and(|pid| {
                    std::path::Path::new(&format!("/proc/{pid}/task/{tid}")).is_dir()
                })
            })?;
            let off = route == Route::Idle;
            for name in [
                c"SPK Switch",
                c"LINEOUT Switch",
                c"OutputL Mixer DACL Switch",
                c"OutputR Mixer DACR Switch",
            ] {
                if self.switch_off(name)? != off {
                    return None;
                }
            }
            Some(route)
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
