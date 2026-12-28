//! The control protocol: one request line, one reply line, then the connection closes.
//!
//! Requests: `region`, `window`, `screen [NAME]`, `desktop`, `window active`, `cancel`, `status`, `version`, `quit`,
//! `hold SIZE`. The five captures may end in `other`, `copy` or `save` (see [`Place`]). Replies start with `ok` or `error` followed by a plain sentence. `hold SIZE` is
//! followed, after its newline, by SIZE bytes of PNG that the service puts on the clipboard and keeps there. A request
//! line is at most [`MAX_LINE`] bytes and must arrive within
//! [`READ_TIME`] in total, however slowly it is sent.

use std::io::{self, Read};
use std::os::unix::net::UnixStream;
use std::time::{Duration, Instant};

use crate::place::Place;

pub const MAX_LINE: usize = 256;
pub const READ_TIME: Duration = Duration::from_secs(2);
pub const WRITE_TIME: Duration = Duration::from_secs(2);
/// The longest screen name accepted.
pub const MAX_NAME: usize = 64;
/// The largest picture `hold` accepts, in bytes.
pub const MAX_HOLD: usize = 64 << 20;
/// How long the whole picture of a `hold` has to arrive.
pub const HOLD_READ_TIME: Duration = Duration::from_secs(10);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    Region(Place),
    Window(Place),
    /// The named screen, or the default one.
    Screen(Option<String>, Place),
    /// Every screen in one picture, taken at once.
    Desktop(Place),
    /// The window that has the focus, taken at once.
    ActiveWindow(Place),
    Cancel,
    Status,
    /// The version of the program the service runs.
    Version,
    /// Stop the service after answering.
    Quit,
    /// Keep the PNG of this many bytes, sent after the request line, on the clipboard.
    Hold(usize),
    /// Keep the UTF-8 text of this many bytes, sent after the request line, on the clipboard.
    HoldText(usize),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ParseError {
    Empty,
    Unknown,
    BadName,
    ExtraWords,
    BadSize,
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            ParseError::Empty => "empty request",
            ParseError::Unknown => "unknown request",
            ParseError::BadName => "not a screen name",
            ParseError::ExtraWords => "too many words",
            ParseError::BadSize => "not a picture size",
        })
    }
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_NAME
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':' | '+'))
}

pub fn parse(line: &str) -> Result<Request, ParseError> {
    let words: Vec<&str> = line.split_whitespace().collect();
    let (verb, rest) = words.split_first().ok_or(ParseError::Empty)?;
    let no_arg = |r: Request| {
        if rest.is_empty() {
            Ok(r)
        } else {
            Err(ParseError::ExtraWords)
        }
    };
    let place = |rest: &[&str]| match rest {
        [] => Ok(Place::Usual),
        [word] => Place::from_word(word).ok_or(ParseError::Unknown),
        _ => Err(ParseError::ExtraWords),
    };
    // Words after `region` and `window` that are no place are too many.
    let plain_place = |rest: &[&str]| place(rest).map_err(|_| ParseError::ExtraWords);
    match *verb {
        "region" => Ok(Request::Region(plain_place(rest)?)),
        "window" => match rest {
            ["active", tail @ ..] => Ok(Request::ActiveWindow(place(tail)?)),
            _ => Ok(Request::Window(plain_place(rest)?)),
        },
        "desktop" => Ok(Request::Desktop(place(rest)?)),
        "cancel" => no_arg(Request::Cancel),
        "status" => no_arg(Request::Status),
        "version" => no_arg(Request::Version),
        "quit" => no_arg(Request::Quit),
        "hold" => hold_size(rest).map(Request::Hold),
        "holdtext" => hold_size(rest).map(Request::HoldText),
        "screen" => {
            // The last word is the place when it is one; no screen is called by these words.
            let (rest, at) = match rest.split_last() {
                Some((last, head)) => match Place::from_word(last) {
                    Some(at) => (head, at),
                    None => (rest, Place::Usual),
                },
                None => (rest, Place::Usual),
            };
            match rest {
                [] => Ok(Request::Screen(None, at)),
                [n] if valid_name(n) => Ok(Request::Screen(Some((*n).to_owned()), at)),
                [_] => Err(ParseError::BadName),
                _ => Err(ParseError::ExtraWords),
            }
        }
        _ => Err(ParseError::Unknown),
    }
}

impl Request {
    pub fn to_line(&self) -> String {
        let placed = |verb: String, place: &Place| match place.word() {
            Some(word) => format!("{verb} {word}\n"),
            None => format!("{verb}\n"),
        };
        match self {
            Request::Region(p) => placed("region".into(), p),
            Request::Window(p) => placed("window".into(), p),
            Request::Screen(None, p) => placed("screen".into(), p),
            Request::Screen(Some(n), p) => placed(format!("screen {n}"), p),
            Request::Desktop(p) => placed("desktop".into(), p),
            Request::ActiveWindow(p) => placed("window active".into(), p),
            Request::Cancel => "cancel\n".into(),
            Request::Status => "status\n".into(),
            Request::Version => "version\n".into(),
            Request::Quit => "quit\n".into(),
            Request::Hold(n) => format!("hold {n}\n"),
            Request::HoldText(n) => format!("holdtext {n}\n"),
        }
    }
}

/// The size word of `hold` and `holdtext`.
fn hold_size(rest: &[&str]) -> Result<usize, ParseError> {
    match rest {
        [n] => match n.parse::<usize>() {
            Ok(n) if (1..=MAX_HOLD).contains(&n) => Ok(n),
            _ => Err(ParseError::BadSize),
        },
        [] => Err(ParseError::BadSize),
        _ => Err(ParseError::ExtraWords),
    }
}

/// Whether `bytes` start like a PNG file.
pub fn is_png(bytes: &[u8]) -> bool {
    bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a])
}

/// Reads exactly `size` bytes within `limit` in total.
pub fn read_payload(
    stream: &mut UnixStream,
    size: usize,
    limit: Duration,
) -> Result<Vec<u8>, ReadError> {
    let deadline = Instant::now() + limit;
    let mut out = vec![0u8; size];
    let mut got = 0;
    while got < size {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(ReadError::TooSlow);
        }
        stream.set_read_timeout(Some(left)).map_err(ReadError::Io)?;
        match stream.read(&mut out[got..]) {
            Ok(0) => return Err(ReadError::Closed),
            Ok(n) => got += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) =>
            {
                return Err(ReadError::TooSlow);
            }
            Err(e) => return Err(ReadError::Io(e)),
        }
    }
    Ok(out)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reply {
    Ok(String),
    Error(String),
}

impl Reply {
    pub fn to_line(&self) -> String {
        match self {
            Reply::Ok(t) if t.is_empty() => "ok\n".into(),
            Reply::Ok(t) => format!("ok {}\n", one_line(t)),
            Reply::Error(t) => format!("error {}\n", one_line(t)),
        }
    }

    /// Reads a reply line. Anything that is not `ok ...` is an error.
    pub fn from_line(line: &str) -> Reply {
        let line = line.trim_end();
        if line == "ok" {
            Reply::Ok(String::new())
        } else if let Some(t) = line.strip_prefix("ok ") {
            Reply::Ok(t.to_owned())
        } else if let Some(t) = line.strip_prefix("error ") {
            Reply::Error(t.to_owned())
        } else {
            Reply::Error(format!("unexpected reply {line:?}"))
        }
    }
}

fn one_line(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

#[derive(Debug)]
pub enum ReadError {
    /// More than [`MAX_LINE`] bytes without a newline.
    TooLong,
    /// The peer closed before finishing a line.
    Closed,
    /// No complete line within the time allowed.
    TooSlow,
    Io(io::Error),
}

/// Reads one line, at most [`MAX_LINE`] bytes, within `limit` in total. Bytes after the newline stay unread.
pub fn read_line(stream: &mut UnixStream, limit: Duration) -> Result<String, ReadError> {
    let deadline = Instant::now() + limit;
    let mut line = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(ReadError::TooSlow);
        }
        stream.set_read_timeout(Some(left)).map_err(ReadError::Io)?;
        match stream.read(&mut byte) {
            Ok(0) => return Err(ReadError::Closed),
            Ok(_) if byte[0] == b'\n' => {
                return String::from_utf8(line)
                    .map_err(|_| ReadError::Io(io::Error::from(io::ErrorKind::InvalidData)));
            }
            Ok(_) => {
                if line.len() == MAX_LINE {
                    return Err(ReadError::TooLong);
                }
                line.push(byte[0]);
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) =>
            {
                return Err(ReadError::TooSlow);
            }
            Err(e) => return Err(ReadError::Io(e)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn requests_round_trip_through_their_line() {
        for r in [
            Request::Region(Place::Usual),
            Request::Window(Place::Other),
            Request::Screen(None, Place::Copy),
            Request::Screen(Some("eDP-1".into()), Place::Save),
            Request::Desktop(Place::Usual),
            Request::Desktop(Place::Other),
            Request::ActiveWindow(Place::Usual),
            Request::ActiveWindow(Place::Save),
            Request::Version,
            Request::Cancel,
            Request::Status,
        ] {
            assert_eq!(parse(&r.to_line()), Ok(r));
        }
    }

    #[test]
    fn an_oversized_line_is_refused_at_the_limit() {
        let (mut a, mut b) = UnixStream::pair().unwrap();
        b.write_all(&vec![b'x'; MAX_LINE]).unwrap();
        b.write_all(b"\n").unwrap();
        assert_eq!(
            read_line(&mut a, Duration::from_secs(1)).unwrap().len(),
            MAX_LINE
        );
        let (mut a, mut b) = UnixStream::pair().unwrap();
        b.write_all(&vec![b'x'; MAX_LINE + 1]).unwrap();
        assert!(matches!(
            read_line(&mut a, Duration::from_secs(1)),
            Err(ReadError::TooLong)
        ));
    }

    #[test]
    fn silence_times_out() {
        let (mut a, _b) = UnixStream::pair().unwrap();
        let begun = Instant::now();
        assert!(matches!(
            read_line(&mut a, Duration::from_millis(100)),
            Err(ReadError::TooSlow)
        ));
        assert!(begun.elapsed() < Duration::from_secs(1));
    }
}
