//! Wire messages between the two diggers of a race.
//!
//! Both race the same cave from the same seed. Nothing is shown of the rival
//! that the rival's own machine did not decide: each side sends the commands
//! it played, tick by tick, and the other runs them on its own copy of the
//! rival's cave (the engine gives the same cave for the same commands on any
//! machine; `Check` catches it if not). The race clock is counted in ticks, so
//! who got out first does not depend on either machine's clock or the network.
//!
//! Encoding is postcard (serde) inside u32-length-prefixed frames, as in SIGPIPE,
//! Panzer and Tetrix.

use serde::{Deserialize, Serialize};

/// Bumped on any incompatible change; the host rejects mismatched guests.
pub const VERSION: u32 = 1;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub enum Msg {
    /// Guest's first message.
    Hello { name: String, version: u32 },
    Reject { reason: String },
    /// Host: the host's name, once the guest is in.
    Welcome { name: String },
    /// Host: a new race. `wins` are the host's and the guest's so far.
    Start { round: u32, cave: u32, level: u32, seed: u64, wins: [u32; 2] },
    /// Read the card, ready to dig.
    Ready,
    /// Host: both are ready, the race clock starts now.
    Go,
    /// The commands played since the last `Moves`, one byte a tick
    /// (`race::encode_cmd`), with `race::RESTART` where the cave began again.
    Moves(Vec<u8>),
    /// The sender's cave after `tick` race ticks, as `World::digest`.
    Check { tick: u64, digest: u64 },
    /// Out through the exit after this many race ticks.
    Out { ticks: u64 },
    /// Keeps a quiet connection from timing out.
    Ping,
}

pub fn encode(m: &Msg) -> Vec<u8> {
    postcard::to_allocvec(m).expect("postcard encoding of an owned message cannot fail")
}

pub fn decode(b: &[u8]) -> Option<Msg> {
    postcard::from_bytes(b).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_round_trip_and_moves_are_small() {
        for m in [
            Msg::Hello { name: "dåvid".into(), version: VERSION },
            Msg::Start { round: 2, cave: 7, level: 3, seed: u64::MAX, wins: [1, 0] },
            Msg::Moves(vec![0, 1, 2, 12, 255]),
            Msg::Check { tick: 99, digest: 0xDEAD_BEEF },
            Msg::Out { ticks: 1234 },
        ] {
            assert_eq!(decode(&encode(&m)), Some(m));
        }
        // a twentieth of a second of moves at the fastest level is a few bytes
        assert!(encode(&Msg::Moves(vec![3; 10])).len() < 16);
        assert!(decode(&[0xff, 0xff]).is_none());
    }
}
