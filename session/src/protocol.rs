//! A single read-only request at a time on a private, connected stream.
use crate::battery::Battery;
use serde::{Deserialize, Serialize};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;

const MAX_LINE: u64 = 256;

#[derive(Deserialize)]
struct Request {
    v: u8,
    get: String,
}

#[derive(Serialize)]
struct Snapshot {
    v: u8,
    battery: Option<Battery>,
}

pub fn serve(stream: UnixStream, read: fn() -> Option<Battery>) {
    // No retries or resynchronization after a transport or framing error.
    // EOF is not a lifecycle event: only the supervisor reaps the frontend.
    if let Err(error) = exchange(BufReader::new(&stream), &stream, read) {
        eprintln!("session: status stream closed: {}", error.kind());
    }
}

fn exchange(
    mut input: impl BufRead,
    mut output: impl Write,
    mut read: impl FnMut() -> Option<Battery>,
) -> io::Result<()> {
    let mut line = Vec::new();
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
        let request: Request = serde_json::from_slice(&line)?;
        if request.v != 1 || request.get != "battery" {
            return Err(io::ErrorKind::Unsupported.into());
        }
        let snapshot = Snapshot {
            v: 1,
            battery: read(),
        };
        let mut reply = serde_json::to_vec(&snapshot)?;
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
        exchange(request.repeat(2).as_bytes(), &mut output, || battery.take()).unwrap();
        assert_eq!(output, lines.collect::<String>().as_bytes());
    }

    #[test]
    fn accepts_additive_fields_at_the_size_limit() {
        let mut line = br#"{"get":"battery","future":42,"v":1}"#.to_vec();
        line.resize(MAX_LINE as usize - 1, b' ');
        line.push(b'\n');
        let mut output = Vec::new();
        exchange(&line[..], &mut output, || None).unwrap();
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
            assert!(exchange(line.as_bytes(), io::sink(), || panic!()).is_err());
        }
    }
}
