//! Stream multiplexing over a single tunnel connection.
//!
//! The tunnel protocol already provides multiplexing via `StreamFrame`
//! (stream_id + flags). This module provides higher-level multiplexer
//! that manages stream creation, teardown, and fair scheduling.
//!
//! P1: stream prioritisation, back-pressure, and flow control.
//! P0: thin wrapper over the framing layer.

use crate::session::StreamState;

/// High-level multiplexer over a tunnel session.
///
/// Manages the lifecycle of multiplexed streams.
#[derive(Debug)]
pub struct Multiplexer {
    next_stream_id: u16,
    /// Placeholder for active stream tracking.
    stream_count: usize,
}

impl Multiplexer {
    pub fn new() -> Self {
        Self {
            next_stream_id: 1,
            stream_count: 0,
        }
    }

    /// Allocate the next available stream ID.
    pub fn alloc_stream_id(&mut self) -> u16 {
        let id = self.next_stream_id;
        self.next_stream_id = self.next_stream_id.wrapping_add(1);
        self.stream_count += 1;
        id
    }

    /// Reclaim a stream ID (called on FIN/RST).
    pub fn free_stream(&mut self) {
        self.stream_count = self.stream_count.saturating_sub(1);
    }

    /// Number of currently active streams.
    pub fn active_count(&self) -> usize {
        self.stream_count
    }

    /// Check if a stream state allows sending data.
    pub fn can_send(state: StreamState) -> bool {
        matches!(state, StreamState::Opening | StreamState::Open)
    }

    /// Check if a stream state allows receiving data.
    pub fn can_recv(state: StreamState) -> bool {
        matches!(
            state,
            StreamState::Opening | StreamState::Open | StreamState::HalfClosedRemote
        )
    }
}

impl Default for Multiplexer {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alloc_stream_id_increments() {
        let mut mux = Multiplexer::new();
        let id1 = mux.alloc_stream_id();
        let id2 = mux.alloc_stream_id();
        assert_eq!(id1, 1);
        assert_eq!(id2, 2);
        assert_eq!(mux.active_count(), 2);
    }

    #[test]
    fn free_stream_decrements_count() {
        let mut mux = Multiplexer::new();
        mux.alloc_stream_id();
        mux.alloc_stream_id();
        mux.free_stream();
        assert_eq!(mux.active_count(), 1);
    }

    #[test]
    fn can_send_accepts_opening_and_open() {
        assert!(Multiplexer::can_send(StreamState::Opening));
        assert!(Multiplexer::can_send(StreamState::Open));
        assert!(!Multiplexer::can_send(StreamState::HalfClosedLocal));
        assert!(!Multiplexer::can_send(StreamState::Closed));
    }
}
