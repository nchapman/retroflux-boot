//! Reuse the standalone launcher's one-shot cold boot hint while asleep.
use std::{
    fs::{self, File},
    io::{self, Write},
    os::fd::AsRawFd,
    path::Path,
};

const NAME: &str = "rg40xxv-resume-v1";

pub(super) struct SleepMarker<'a> {
    dir: &'a Path,
    sync: fn(&Path) -> io::Result<()>,
    owned: Option<String>,
}

impl<'a> SleepMarker<'a> {
    pub(super) fn new(dir: &'a Path, sync: fn(&Path) -> io::Result<()>) -> Self {
        Self {
            dir,
            sync,
            owned: None,
        }
    }

    pub(super) fn tf2() -> Self {
        // session.sh pins .retroflux/h700 in a private mount namespace.
        Self::new(Path::new(".."), sync_card)
    }

    pub(super) fn arm(&mut self, receipt: Option<&str>) -> io::Result<()> {
        let receipt = receipt.ok_or(io::ErrorKind::InvalidData)?;
        // Verify TF2 and flush game data before exposing a cold boot hint.
        (self.sync)(self.dir)?;
        let marker = self.dir.join(NAME);
        // The launcher consumed any boot hint before starting this sole
        // writer. Retry a previous failed cleanup, even for library sleep.
        if marker.try_exists()? {
            let old = fs::read_to_string(&marker)?;
            if !old.strip_suffix('\n').is_some_and(valid_selection) {
                return Err(io::ErrorKind::AlreadyExists.into());
            }
            self.owned = Some(old);
            self.retire()?;
        }
        if receipt == "library" {
            return Ok(());
        }
        if !valid_selection(receipt) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let pending = marker.with_extension("new");
        let hint = format!("{receipt}\n");
        let mut file = File::create(&pending)?;
        file.write_all(hint.as_bytes())?;
        file.sync_all()?;
        fs::rename(pending, marker)?;
        self.owned = Some(hint);
        (self.sync)(self.dir)?;
        eprintln!("session: sleep marker armed");
        Ok(())
    }

    // Keep the synced hint across shutdown. The launcher requires a
    // matching clean-exit receipt before handing off to BaseOS.
    pub(super) fn keep_for_shutdown(mut self) {
        self.owned = None;
    }

    pub(super) fn retire(&mut self) -> io::Result<()> {
        if let Some(hint) = &self.owned {
            let marker = self.dir.join(NAME);
            if fs::read(&marker)? != hint.as_bytes() {
                return Err(io::Error::other("sleep marker changed"));
            }
            fs::remove_file(marker)?;
            self.owned = None;
            (self.sync)(self.dir)?;
            eprintln!("session: sleep marker cleared");
        }
        Ok(())
    }
}

impl Drop for SleepMarker<'_> {
    fn drop(&mut self) {
        // Protocol error or lost peer before the ordinary wake/cancel path.
        if let Err(error) = self.retire() {
            eprintln!("session: sleep marker cleanup failed: {error}");
        }
    }
}

fn valid_selection(receipt: &str) -> bool {
    receipt.strip_prefix("pause-v1:").is_some_and(|id| {
        id.len() == 64 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    })
}

fn sync_card(dir: &Path) -> io::Result<()> {
    if std::env::current_dir()? != Path::new("/mnt/sdcard/.retroflux/h700")
        || !tf2(&fs::read_to_string("/proc/mounts")?)
        || Path::new("/run/baseos-shutting-down").try_exists()?
        || Path::new("/run/usb-storage-device").try_exists()?
    {
        return Err(io::Error::other("standalone TF2 unavailable"));
    }
    let card = File::open(dir)?;
    // SAFETY: the directory descriptor stays open for the synchronous flush.
    if unsafe { libc::syncfs(card.as_raw_fd()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn tf2(mounts: &str) -> bool {
    let mut card = mounts.lines().filter(|line| {
        line.split_whitespace()
            .nth(1)
            .is_some_and(|path| Path::new(path).starts_with("/mnt/sdcard"))
    });
    card.next()
        .is_some_and(|line| line.starts_with("/dev/mmcblk1p1 /mnt/sdcard vfat rw,"))
        && card.next().is_none()
}

#[test]
fn only_an_unshadowed_writable_tf2_mount_is_valid() {
    let card = "/dev/mmcblk1p1 /mnt/sdcard vfat rw,noatime 0 0\n";
    assert!(tf2(card));
    assert!(!tf2(&card.replace("rw,", "ro,")));
    assert!(!tf2(&card.replace("mmcblk1", "mmcblk0")));
    assert!(!tf2(&card.repeat(2)));
    assert!(!tf2(&format!("{card}tmpfs /mnt/sdcard/Saves tmpfs rw 0 0")));
}

#[test]
fn a_failed_flush_after_rename_rolls_back_only_our_hint() {
    let dir = std::env::temp_dir().join(format!("sleep-flush-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let marker = dir.join(NAME);
    let receipt = format!("pause-v1:{}", "a".repeat(64));
    let mut sleep = SleepMarker::new(&dir, |dir| {
        if dir.join(NAME).exists() {
            return Err(io::Error::other("sync failed"));
        }
        Ok(())
    });
    assert!(sleep.arm(Some(&receipt)).is_err());
    assert!(marker.exists());
    sleep.retire().unwrap();
    assert!(!marker.exists());
    fs::write(&marker, "other").unwrap();
    let mut next = SleepMarker::new(&dir, |_| Ok(()));
    assert!(next.arm(Some(&receipt)).is_err());
    next.retire().unwrap();
    assert_eq!(fs::read_to_string(marker).unwrap(), "other");
    fs::remove_dir_all(&dir).unwrap();
}
