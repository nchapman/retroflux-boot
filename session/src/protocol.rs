//! A single request at a time on a private, connected stream.
use crate::{battery::Battery, panel::Brightness, volume::Volume};
use serde::{Deserialize, Serialize};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;

const MAX_LINE: u64 = 256;

#[derive(Deserialize)]
struct Request {
    v: u8,
    get: Option<String>,
    set: Option<String>,
    id: Option<u64>,
    level: Option<u8>,
    output: Option<String>,
}

#[derive(Serialize)]
struct Snapshot {
    v: u8,
    battery: Option<Battery>,
}

#[derive(Serialize)]
struct PanelReply {
    v: u8,
    id: u64,
    brightness: Option<Brightness>,
}

#[derive(Serialize)]
struct VolumeReply {
    v: u8,
    id: u64,
    volume: Option<Volume>,
}

// A read of one control must never authorize a write to another.
#[derive(Default)]
struct Sequence {
    last_id: u64,
    confirmed: bool,
}

impl Sequence {
    fn apply<T>(
        &mut self,
        id: u64,
        level: Option<u8>,
        provider: &mut impl FnMut(Option<u8>) -> Option<T>,
    ) -> io::Result<Option<T>> {
        if self.last_id.checked_add(1) != Some(id) || (level.is_some() && !self.confirmed) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        self.last_id = id;
        let result = provider(level);
        self.confirmed = result.is_some();
        Ok(result)
    }
}

pub fn serve(
    stream: UnixStream,
    read: fn() -> Option<Battery>,
    mut panel: Option<impl FnMut(Option<u8>) -> Option<Brightness>>,
    mut speaker: Option<impl FnMut(Option<u8>) -> Option<Volume>>,
) {
    // No retries or resynchronization after a transport or framing error.
    // EOF is not a lifecycle event: only the supervisor reaps the frontend.
    if let Err(error) = exchange(
        BufReader::new(&stream),
        &stream,
        read,
        |level| panel.as_mut().and_then(|adjust| adjust(level)),
        |level| speaker.as_mut().and_then(|adjust| adjust(level)),
    ) {
        eprintln!("session: status stream closed: {}", error.kind());
    }
}

fn exchange(
    mut input: impl BufRead,
    mut output: impl Write,
    mut read: impl FnMut() -> Option<Battery>,
    mut panel: impl FnMut(Option<u8>) -> Option<Brightness>,
    mut speaker: impl FnMut(Option<u8>) -> Option<Volume>,
) -> io::Result<()> {
    let mut line = Vec::new();
    let mut display = Sequence::default();
    let mut audio = Sequence::default();
    loop {
        line.clear();
        if input.by_ref().take(MAX_LINE).read_until(b'\n', &mut line)? == 0 {
            return Ok(());
        }
        // Serde can also decode structs from positional arrays. Only named
        // fields can evolve compatibly across independently built peers.
        if !line.ends_with(b"\n") || !line.trim_ascii_start().starts_with(b"{") {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let Request {
            v,
            get,
            set,
            id,
            level,
            output: route,
        } = serde_json::from_slice(&line)?;
        if v != 1 {
            return Err(io::ErrorKind::Unsupported.into());
        }
        let mut reply = match (get.as_deref(), set.as_deref(), id, level, route.as_deref()) {
            (Some("battery"), None, None, None, None) => {
                serde_json::to_vec(&Snapshot { v, battery: read() })?
            }
            (Some("brightness"), None, Some(id), None, None)
            | (None, Some("brightness"), Some(id), Some(_), None) => {
                let brightness = display.apply(id, level, &mut panel)?;
                serde_json::to_vec(&PanelReply { v, id, brightness })?
            }
            (Some("volume"), None, Some(id), None, Some("speaker"))
            | (None, Some("volume"), Some(id), Some(_), Some("speaker")) => {
                let volume = audio.apply(id, level, &mut speaker)?;
                serde_json::to_vec(&VolumeReply { v, id, volume })?
            }
            _ => return Err(io::ErrorKind::InvalidInput.into()),
        };
        reply.push(b'\n');
        output.write_all(&reply)?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transcript_refreshes_and_clears_a_missing_battery() {
        let mut lines = include_str!("../tests/fixtures/battery-v1.jsonl").split_inclusive('\n');
        let request = lines.next().unwrap();
        let mut battery = Some(Battery {
            percent: 73,
            charging: true,
        });
        let mut output = Vec::new();
        exchange(
            request.repeat(2).as_bytes(),
            &mut output,
            || battery.take(),
            |_| panic!(),
            |_| panic!(),
        )
        .unwrap();
        assert_eq!(output, lines.collect::<String>().as_bytes());
    }

    #[test]
    fn brightness_transcript_confirms_reads_and_writes() {
        let lines: Vec<_> = include_str!("../tests/fixtures/brightness-v1.jsonl")
            .split_inclusive('\n')
            .collect();
        let battery: Vec<_> = include_str!("../tests/fixtures/battery-v1.jsonl")
            .split_inclusive('\n')
            .collect();
        let requests = [battery[0], lines[0], battery[0], lines[2], lines[4]].concat();
        let mut output = Vec::new();
        let mut calls = vec![];
        exchange(
            requests.as_bytes(),
            &mut output,
            || None,
            |target| {
                calls.push(target);
                (calls.len() < 3).then_some(Brightness {
                    level: target.unwrap_or(10),
                    max: 10,
                })
            },
            |_| panic!(),
        )
        .unwrap();
        assert_eq!(calls, [None, Some(9), None]);
        let replies = [battery[2], lines[1], battery[2], lines[3], lines[5]].concat();
        assert_eq!(output, replies.as_bytes());
    }

    #[test]
    fn volume_and_brightness_have_independent_sequences() {
        let audio: Vec<_> = include_str!("../tests/fixtures/volume-v1.jsonl")
            .split_inclusive('\n')
            .collect();
        let lcd: Vec<_> = include_str!("../tests/fixtures/brightness-v1.jsonl")
            .split_inclusive('\n')
            .collect();
        let mut calls = Vec::new();
        let mut output = Vec::new();
        let requests = [audio[0], lcd[0], audio[2], lcd[2], audio[4]].concat();
        exchange(
            requests.as_bytes(),
            &mut output,
            || panic!(),
            |level| {
                Some(Brightness {
                    level: level.unwrap_or(10),
                    max: 10,
                })
            },
            |level| {
                calls.push(level);
                (calls.len() < 3)
                    .then(|| crate::volume::Playback::Muted.reading(level.unwrap_or(0)))
            },
        )
        .unwrap();
        assert_eq!(calls, [None, Some(1), None]);
        let replies = [audio[1], lcd[1], audio[3], lcd[3], audio[5]].concat();
        assert_eq!(output, replies.as_bytes());
    }

    #[test]
    fn volume_set_requires_the_speaker_route_and_its_own_read() {
        let lines: Vec<_> = include_str!("../tests/fixtures/volume-v1.jsonl")
            .split_inclusive('\n')
            .collect();
        let lcd = include_str!("../tests/fixtures/brightness-v1.jsonl")
            .split_inclusive('\n')
            .next()
            .unwrap();
        for requests in [
            [lcd, &lines[2].replace("\"id\":2", "\"id\":1")].concat(),
            [lines[0], &lines[2].replace("speaker", "headphones")].concat(),
            [lines[0], &lines[2].replace("\"output\":\"speaker\",", "")].concat(),
        ] {
            assert!(
                exchange(
                    requests.as_bytes(),
                    io::sink(),
                    || panic!(),
                    |_| Some(Brightness { level: 10, max: 10 }),
                    |target| {
                        assert!(target.is_none());
                        Some(crate::volume::Playback::Muted.reading(0))
                    }
                )
                .is_err()
            );
        }
    }

    #[test]
    fn requires_a_confirmed_read_and_never_replays_a_set() {
        let lines: Vec<_> = include_str!("../tests/fixtures/brightness-v1.jsonl")
            .split_inclusive('\n')
            .collect();
        let mut writes = 0;
        for (requests, available, expected) in [
            (lines[2].replace("\"id\":2", "\"id\":1"), true, 0),
            ([lines[0], lines[2]].concat(), false, 0),
            ([lines[0], lines[2], lines[2]].concat(), true, 1),
        ] {
            assert!(
                exchange(
                    requests.as_bytes(),
                    io::sink(),
                    || panic!(),
                    |target| {
                        if target.is_some() {
                            writes += 1;
                        }
                        available.then_some(Brightness {
                            level: target.unwrap_or(10),
                            max: 10,
                        })
                    },
                    |_| panic!(),
                )
                .is_err()
            );
            assert_eq!(writes, expected);
        }
    }

    #[test]
    fn accepts_additive_fields_at_the_size_limit() {
        let mut line = br#"{"get":"battery","future":42,"v":1}"#.to_vec();
        line.resize(MAX_LINE as usize - 1, b' ');
        line.push(b'\n');
        let mut output = Vec::new();
        exchange(&line[..], &mut output, || None, |_| panic!(), |_| panic!()).unwrap();
        assert_eq!(output, b"{\"v\":1,\"battery\":null}\n");
    }

    #[test]
    fn bad_frames_close_the_stream_without_sampling() {
        for line in [
            "{\"v\":1,\"get\":\"battery\"}",
            "{\"v\":2,\"get\":\"battery\"}\n",
            "{\"v\":1,\"get\":\"other\"}\n",
            "{\"v\":1,\"get\":\"battery\",\"get\":\"other\"}\n",
            "[1,\"battery\"]\n",
            "not json\n",
            &format!("{}\n", " ".repeat(MAX_LINE as usize)),
        ] {
            assert!(
                exchange(
                    line.as_bytes(),
                    io::sink(),
                    || panic!(),
                    |_| panic!(),
                    |_| panic!()
                )
                .is_err()
            );
        }
    }
}
