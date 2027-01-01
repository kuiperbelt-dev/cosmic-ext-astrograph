//! Which encoded pictures and which sound reach the file, and at what time. Shut before the start and during a
//! pause; the time that passes meanwhile is taken out.

const SECOND: u64 = 1_000_000_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum State {
    #[default]
    Shut,
    /// Opens with the first key picture, because a player cannot begin with any other.
    Opening,
    /// Since this time of the pipeline.
    Open(u64),
}

/// Times are nanoseconds: of the pipeline on the way in, of the file on the way out.
#[derive(Debug, Default)]
pub struct Gate {
    state: State,
    /// Pipeline time minus file time.
    shift: u64,
    /// The end of what the file holds.
    end: u64,
    last_picture: Option<u64>,
}

impl Gate {
    pub fn open(&mut self) {
        if self.state == State::Shut {
            self.state = State::Opening;
        }
    }

    pub fn shut(&mut self) {
        self.state = State::Shut;
    }

    pub fn is_open(&self) -> bool {
        matches!(self.state, State::Open(_))
    }

    /// The length of the file so far.
    pub fn length(&self) -> u64 {
        self.end
    }

    /// The time in the file of a picture, `None` to leave it out.
    pub fn picture(&mut self, at: u64, key: bool) -> Option<u64> {
        if self.state == State::Opening && key {
            self.shift = at.saturating_sub(self.end);
            self.state = State::Open(at);
        }
        let State::Open(since) = self.state else {
            return None;
        };
        if at < since {
            return None;
        }
        let out = at - self.shift;
        if self.last_picture.is_some_and(|last| out <= last) {
            return None;
        }
        self.last_picture = Some(out);
        self.end = self.end.max(out + SECOND / 60);
        Some(out)
    }

    /// The time in the file of a piece of sound, `None` to leave it out.
    pub fn sound(&mut self, at: u64, length: u64) -> Option<u64> {
        let State::Open(since) = self.state else {
            return None;
        };
        if at < since {
            return None;
        }
        let out = at - self.shift;
        self.end = self.end.max(out + length);
        Some(out)
    }
}
