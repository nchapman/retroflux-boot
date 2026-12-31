use super::*;
use std::cell::Cell;
use std::rc::Rc;

#[derive(Default)]
struct Fake {
    busy: Cell<bool>,
    playing: Cell<bool>,
    xrun: Cell<bool>,
    gain: Cell<u8>,
    writes: Cell<u8>,
    ignore: bool,
    switch_on_write: bool,
}

impl Mixer for Rc<Fake> {
    fn route(&self, player: Option<u32>) -> Option<Route> {
        if self.busy.get() {
            None
        } else if self.playing.get() {
            let state = if self.xrun.get() { "XRUN" } else { "RUNNING" };
            pcm_route(&format!("state: {state}\nowner_pid : 53"), |tid| {
                player == Some(42) && tid == 53
            })
        } else {
            Some(Route::Idle)
        }
    }
    fn read(&self) -> Option<u8> {
        Some(self.gain.get())
    }
    fn write(&self, native: u8) -> bool {
        assert!(native <= 6);
        self.writes.set(self.writes.get() + 1);
        if !self.ignore {
            self.gain.set(native);
        }
        self.busy.set(self.switch_on_write);
        true
    }
}

#[test]
fn speaker_steps_continue_across_owned_playback_but_muted_and_foreign_sessions_refuse() {
    for (mode, child, allowed) in [
        (Playback::Muted, 42, false),
        (Playback::Speaker, 42, true),
        (Playback::Speaker, 43, false),
    ] {
        let mixer = Rc::new(Fake::default());
        let lease = Lease::acquire(provider(Box::new(mixer.clone()), mode)).unwrap();
        let mut adjust = lease.controller(child);
        mixer.playing.set(true);
        assert_eq!(adjust(Some(1)).is_some(), allowed);
        assert_eq!(mixer.writes.get(), u8::from(allowed));
        mixer.playing.set(false);
        assert_eq!(adjust(Some(0)).is_some(), allowed);
    }
}

#[test]
fn owned_xrun_refuses_a_step_without_losing_the_confirmed_gain() {
    let mixer = Rc::new(Fake::default());
    let lease = Lease::acquire(provider(Box::new(mixer.clone()), Playback::Speaker)).unwrap();
    let mut adjust = lease.controller(42);
    mixer.playing.set(true);
    assert_eq!(adjust(Some(1)), Some(Playback::Speaker.reading(1)));

    mixer.xrun.set(true);
    assert_eq!(adjust(Some(0)), None);
    assert_eq!(mixer.writes.get(), 1);
    mixer.xrun.set(false);
    assert_eq!(adjust(None), Some(Playback::Speaker.reading(1)));
    assert_eq!(adjust(Some(0)), Some(Playback::Speaker.reading(0)));
    assert_eq!(mixer.gain.get(), 0);
}

#[test]
fn only_a_known_pcm_state_and_owned_thread_can_use_the_active_route() {
    for (status, expected) in [
        ("closed\n", Some(Route::Idle)),
        (
            "state: RUNNING\nowner_pid   : 53\ntrigger_time: 3",
            Some(Route::Speaker(53)),
        ),
        ("state: RUNNING\nowner_pid : 17", None),
        ("state: RUNNING", None),
        ("state: XRUN\nowner_pid : 53", Some(Route::Xrun)),
        ("state: XRUN\nowner_pid : 17", None),
        ("state: DISCONNECTED\nowner_pid : 53", None),
        ("state: RUNNING\nowner_pid : -1", None),
    ] {
        assert_eq!(pcm_route(status, |tid| tid == 53), expected);
    }
}

#[test]
fn session_retains_the_gain_lock_after_status_disconnect() {
    use std::os::unix::net::UnixStream;
    let mixer = Rc::new(Fake::default());
    let lock = Rc::downgrade(&mixer);
    let lease = Lease::acquire(provider(Box::new(mixer), Playback::Muted)).unwrap();
    let speaker = lease.controller(42);
    let (server, client) = UnixStream::pair().unwrap();
    drop(client);
    crate::protocol::serve(server, || None, Some(|_| None), Some(speaker));
    assert!(lock.upgrade().is_some());
    drop(lease);
    assert!(lock.upgrade().is_none());
}

fn idle(mixer: Rc<Fake>, mode: Playback) -> impl FnMut(Option<u8>) -> Option<Volume> {
    let mut adjust = provider(Box::new(mixer), mode);
    move |target| adjust(None, target)
}

#[test]
fn steps_to_the_probe_ceiling_and_back_without_unmuting() {
    let mixer = Rc::new(Fake::default());
    let mut adjust = idle(mixer.clone(), Playback::Muted);
    assert_eq!(adjust(None), Some(Playback::Muted.reading(0)));
    for level in (1..=6).chain((0..6).rev()) {
        assert_eq!(
            adjust(Some(level)),
            Some(Volume {
                output: "speaker",
                level,
                max: 6,
                muted: true
            })
        );
        assert_eq!(mixer.gain.get(), level);
    }
    assert_eq!(mixer.writes.get(), 12);
}

#[test]
fn listening_starts_silent_and_skips_the_second_codec_mute_code() {
    let mixer = Rc::new(Fake::default());
    let mut adjust = idle(mixer.clone(), Playback::Speaker);
    for (request, level, gain) in [(None, 0, 0), (Some(1), 1, 2), (Some(0), 0, 0)] {
        let reply = adjust(request).unwrap();
        assert_eq!((reply.level, reply.max, reply.muted), (level, 5, false));
        assert_eq!(mixer.gain.get(), gain);
    }
    for next in 1..=5 {
        assert_eq!(adjust(Some(next)).unwrap().level, next);
        assert_eq!(mixer.gain.get(), next + 1);
    }
    assert_eq!(adjust(Some(6)), None);
    assert_eq!(mixer.gain.get(), 6);
}

#[test]
fn refuses_skips_excess_gain_route_changes_and_foreign_values() {
    for bad in [0, 2, 6, 7, 255] {
        let mixer = Rc::new(Fake::default());
        let mut adjust = idle(mixer.clone(), Playback::Muted);
        assert_eq!(adjust(Some(bad)), None);
        assert_eq!(mixer.writes.get(), 0);
    }
    for (busy, gain) in [(true, 0), (false, 1), (false, 31)] {
        let mixer = Rc::new(Fake::default());
        let mut adjust = idle(mixer.clone(), Playback::Muted);
        assert!(adjust(None).is_some());
        mixer.busy.set(busy);
        mixer.gain.set(gain);
        assert_eq!(adjust(Some(1)), None);
        assert_eq!(mixer.writes.get(), 0);
    }
    let mixer = Rc::new(Fake::default());
    let mut adjust = idle(mixer.clone(), Playback::Muted);
    for level in 1..=6 {
        assert!(adjust(Some(level)).is_some());
    }
    assert_eq!(adjust(Some(7)), None);
    assert_eq!(mixer.writes.get(), 6);
}

#[test]
fn unconfirmed_gain_or_lost_route_disables_further_writes() {
    for ignore in [true, false] {
        let mixer = Rc::new(Fake {
            ignore,
            switch_on_write: !ignore,
            ..Default::default()
        });
        let mut adjust = idle(mixer.clone(), Playback::Muted);
        assert_eq!(adjust(Some(1)), None);
        mixer.busy.set(false);
        assert_eq!(adjust(None), None);
        assert_eq!(adjust(Some(1)), None);
        assert_eq!(mixer.writes.get(), 1);
    }
}
