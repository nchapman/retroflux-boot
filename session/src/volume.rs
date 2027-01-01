//! Playback policy is fixed at launch. Only listen can step the child's active route.
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const LINEOUT_MAX: u8 = 31;
const DIAGNOSTIC_MAX: u8 = 6;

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
    fn max(self) -> u8 {
        match self {
            Self::Muted => DIAGNOSTIC_MAX,
            Self::Speaker => LINEOUT_MAX - 1,
        }
    }

    fn gain(self, level: u8) -> u8 {
        debug_assert!(level <= self.max());
        match self {
            Self::Speaker if level != 0 => level + 1,
            _ => level,
        }
    }

    pub fn reading(self, level: u8) -> Volume {
        Volume {
            output: "speaker",
            level,
            max: self.max(),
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
    let ram = matches!(playback, Playback::Speaker).then(|| PathBuf::from("/tmp/retroflux-trial"));
    Lease::acquire(Box::new(provider(open(playback)?, playback, ram)))
}

// Two bytes in the versioned preference: step and its complement. Don't
// promote a truncated, corrupt or old trial value to a loud startup level.
fn saved_level(ram: &Path) -> Option<u8> {
    let limited = ram.join("speaker.limited");
    let (path, ceiling) = if limited.try_exists().ok()? {
        (limited, 6)
    } else {
        (ram.join("speaker.saved"), Playback::Speaker.max())
    };
    let record = std::fs::read(path).ok()?;
    let [level, check] = record.as_slice() else {
        return None;
    };
    (*level <= Playback::Speaker.max() && *check == !*level).then_some((*level).min(ceiling))
}

fn remember(ram: &Path, level: u8) -> std::io::Result<()> {
    // Publish in tmpfs. The shell copies the last complete change to TF2
    // once, after restoring the mixer, even on a session timeout.
    let pending = ram.join("speaker.pending");
    std::fs::write(&pending, [level, !level])?;
    std::fs::rename(pending, ram.join("speaker.changed"))
}

fn provider(
    mixer: Box<impl Mixer + ?Sized>,
    playback: Playback,
    ram: Option<PathBuf>,
) -> impl FnMut(Option<u32>, Option<u8>) -> Option<Volume> {
    let mut restore = ram
        .as_deref()
        .and_then(saved_level)
        .filter(|&level| level != 0);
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
        if mixer.read()? != playback.gain(current) {
            return None;
        }
        if route == Route::Xrun {
            // No write attempted. Recheck ownership, switches and gain on
            // the next request; never replay the interrupted step.
            expected = Some(current);
            return None;
        }
        // Only the lease's initial read may restore a non-adjacent level,
        // before launching the frontend and with every route still off.
        let saved = restore.take();
        if saved.is_some() && (player.is_some() || target.is_some() || route != Route::Idle) {
            return None;
        }
        let level = target.or(saved).unwrap_or(current);
        if target.is_some() && (level > playback.max() || level.abs_diff(current) != 1) {
            return None;
        }
        if level != current {
            let native = playback.gain(level);
            if !mixer.write(native) {
                return None;
            }
            if mixer.read()? != native || mixer.route(owner)? != route {
                return None;
            }
        }
        if let (Some(ram), Some(next)) = (&ram, target)
            && let Err(error) = remember(ram, next)
        {
            // Never let the shell publish a stale, potentially louder step.
            // Unlinking the marker needs no new space on a full tmpfs.
            let _ = std::fs::remove_file(ram.join("speaker.changed"));
            eprintln!("session: cannot stage speaker preference: {error}");
        }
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
    use super::{DIAGNOSTIC_MAX, LINEOUT_MAX, Mixer, Playback, Route, pcm_route};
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
        if ctl.convert_to_db(&gain, DIAGNOSTIC_MAX.into()).ok()?.0 > -3600 {
            return None;
        }
        if matches!(playback, Playback::Speaker) {
            // ALSA control.h SND_CTL_TLV_DB_GAIN_MUTE. Reject a different
            // codec curve rather than guessing what zero or a step means.
            for value in 0..=i64::from(LINEOUT_MAX) {
                let expected = if value < 2 {
                    -9_999_999
                } else {
                    -4200 + 150 * (value - 2)
                };
                if ctl.convert_to_db(&gain, value).ok()?.0 != expected {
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
            native <= LINEOUT_MAX
                && value.set_integer(0, native.into()).is_some()
                && self.ctl.elem_write(&value).is_ok()
        }
    }
}

#[cfg(test)]
mod tests;
