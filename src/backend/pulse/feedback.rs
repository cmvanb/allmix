//! Volume-change feedback sounds, played from the server's sample cache.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use libpulse_binding::context::Context;
use libpulse_binding::proplist::Proplist;
use libpulse_binding::proplist::properties::{EVENT_ID, MEDIA_ROLE};

use super::session::app_proplist;

/// Wheel bursts sound at most once per this interval on each sink.
const MIN_INTERVAL: Duration = Duration::from_millis(90);

/// The feedback player of one connection.
#[derive(Default)]
pub struct Feedback {
    limit: RateLimit,
}

impl Feedback {
    /// The sample plays at its own level through the sink, so the sink's volume applies.
    pub fn play(&mut self, context: &mut Context, sink: &str, sound: &str) {
        if !self.limit.allow(sink, Instant::now()) {
            return;
        }
        let Some(props) = event_proplist(sound) else {
            return;
        };
        drop(context.play_sample_with_proplist(sound, Some(sink), None, &props, None));
    }
}

/// `application.id` hides the playback from mixers; `media.role` marks it as an event sound.
fn event_proplist(sound: &str) -> Option<Proplist> {
    let mut props = app_proplist()?;
    props.set_str(MEDIA_ROLE, "event").ok()?;
    props.set_str(EVENT_ID, sound).ok()?;
    Some(props)
}

#[derive(Default)]
pub struct RateLimit {
    last: HashMap<String, Instant>,
}

impl RateLimit {
    pub fn allow(&mut self, sink: &str, now: Instant) -> bool {
        if let Some(last) = self.last.get(sink)
            && now.saturating_duration_since(*last) < MIN_INTERVAL
        {
            return false;
        }
        self.last.insert(sink.to_owned(), now);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_request_within_the_interval_is_dropped() {
        let mut limit = RateLimit::default();
        let start = Instant::now();
        assert!(limit.allow("speakers", start));
        assert!(!limit.allow("speakers", start + MIN_INTERVAL / 2));
    }

    #[test]
    fn request_after_the_interval_passes() {
        let mut limit = RateLimit::default();
        let start = Instant::now();
        assert!(limit.allow("speakers", start));
        assert!(limit.allow("speakers", start + MIN_INTERVAL));
    }

    #[test]
    fn sinks_are_limited_independently() {
        let mut limit = RateLimit::default();
        let start = Instant::now();
        assert!(limit.allow("speakers", start));
        assert!(limit.allow("headset", start));
    }
}
