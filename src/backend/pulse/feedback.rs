//! Volume-change feedback sounds, played from the server's sample cache.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

use libpulse_binding::context::Context;
use libpulse_binding::proplist::Proplist;
use libpulse_binding::proplist::properties::{EVENT_ID, MEDIA_ROLE};
use libpulse_binding::sample::{Format, Spec};
use libpulse_binding::stream::{SeekMode, State, Stream};

use super::session::app_proplist;

/// Drag and wheel bursts sound at most once per this interval on each sink. About twice
/// the length of the built-in blip and the default event sound, so playback jitter
/// cannot make successive sounds run into each other.
const MIN_INTERVAL: Duration = Duration::from_millis(150);
/// Sample cache name of the built-in fallback sound.
const BLIP_NAME: &str = "allmix-blip";

/// The feedback player of one connection.
#[derive(Default)]
pub struct Feedback {
    limit: RateLimit,
    blip: Blip,
    /// Sinks whose requested sound failed to play, reported by server replies.
    missed: Rc<RefCell<Vec<String>>>,
    /// Sinks waiting for the blip to reach the sample cache.
    waiting: Vec<String>,
}

#[derive(Default)]
enum Blip {
    #[default]
    Missing,
    Uploading {
        stream: Stream,
        written: bool,
    },
    Cached,
    Failed,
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
        let missed = Rc::downgrade(&self.missed);
        let sink_name = sink.to_owned();
        let on_reply = Box::new(move |result: Result<u32, ()>| {
            if result.is_err()
                && let Some(missed) = missed.upgrade()
            {
                missed.borrow_mut().push(sink_name.clone());
            }
        });
        drop(context.play_sample_with_proplist(sound, Some(sink), None, &props, Some(on_reply)));
    }

    /// Plays the blip where the requested sound was missing, uploading it first if needed.
    pub fn service(&mut self, context: &mut Context) {
        self.waiting.append(&mut self.missed.borrow_mut());
        if self.waiting.is_empty() {
            return;
        }
        self.advance_upload(context);
        match self.blip {
            Blip::Cached => {
                let Some(props) = event_proplist(BLIP_NAME) else {
                    return;
                };
                for sink in self.waiting.drain(..) {
                    drop(context.play_sample_with_proplist(
                        BLIP_NAME,
                        Some(&sink),
                        None,
                        &props,
                        None,
                    ));
                }
            }
            Blip::Failed => self.waiting.clear(),
            Blip::Missing | Blip::Uploading { .. } => {}
        }
    }

    fn advance_upload(&mut self, context: &mut Context) {
        let next = match &mut self.blip {
            Blip::Missing => match start_upload(context) {
                Some(stream) => Blip::Uploading {
                    stream,
                    written: false,
                },
                None => Blip::Failed,
            },
            Blip::Uploading { stream, written } => match stream.get_state() {
                State::Ready if !*written => {
                    *written = true;
                    match write_blip(stream) {
                        Some(()) => return,
                        None => Blip::Failed,
                    }
                }
                State::Terminated if *written => Blip::Cached,
                State::Failed | State::Terminated => Blip::Failed,
                _ => return,
            },
            Blip::Cached | Blip::Failed => return,
        };
        if matches!(next, Blip::Failed) {
            eprintln!("allmix: cannot upload the feedback blip");
        }
        self.blip = next;
    }
}

fn start_upload(context: &mut Context) -> Option<Stream> {
    let spec = Spec {
        format: Format::FLOAT32NE,
        channels: 1,
        rate: BLIP_RATE,
    };
    // pipewire-pulse plays a sample with the properties it was uploaded with.
    let mut props = event_proplist(BLIP_NAME)?;
    let mut stream = Stream::new_with_proplist(context, BLIP_NAME, &spec, None, &mut props)?;
    stream.connect_upload(blip_bytes().len()).ok()?;
    Some(stream)
}

fn write_blip(stream: &mut Stream) -> Option<()> {
    stream
        .write_copy(&blip_bytes(), 0, SeekMode::Relative)
        .ok()?;
    stream.finish_upload().ok()
}

fn blip_bytes() -> Vec<u8> {
    blip().iter().flat_map(|s| s.to_ne_bytes()).collect()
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

pub const BLIP_RATE: u32 = 48_000;

/// A short sine tone for servers without the requested event sound.
pub fn blip() -> Vec<f32> {
    const SECONDS: f32 = 0.06;
    const FADE_SECONDS: f32 = 0.015;
    const HZ: f32 = 1000.0;
    const DBFS: f32 = -12.0;
    let rate = BLIP_RATE as f32;
    let len = (SECONDS * rate) as usize;
    let fade = FADE_SECONDS * rate;
    let amplitude = 10f32.powf(DBFS / 20.0);
    (0..len)
        .map(|i| {
            let from_edge = i.min(len - 1 - i) as f32;
            // Raised-cosine fades keep the tone free of clicks.
            let envelope = 0.5 - 0.5 * (std::f32::consts::PI * (from_edge / fade).min(1.0)).cos();
            let phase = std::f32::consts::TAU * HZ * i as f32 / rate;
            amplitude * envelope * phase.sin()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blip_lasts_about_sixty_milliseconds() {
        let seconds = blip().len() as f32 / BLIP_RATE as f32;
        assert!((0.05..=0.07).contains(&seconds), "{seconds} s");
    }

    #[test]
    fn blip_peaks_near_minus_twelve_dbfs() {
        let peak = blip().iter().fold(0.0f32, |p, s| p.max(s.abs()));
        let dbfs = 20.0 * peak.log10();
        assert!((-13.0..=-11.0).contains(&dbfs), "{dbfs} dBFS");
    }

    #[test]
    fn blip_starts_and_ends_silently() {
        let samples = blip();
        let edge = BLIP_RATE as usize / 1000;
        let loudest = |s: &[f32]| s.iter().fold(0.0f32, |p, s| p.max(s.abs()));
        assert!(samples.len() > 2 * edge);
        assert!(loudest(&samples[..edge]) < 0.01);
        assert!(loudest(&samples[samples.len() - edge..]) < 0.01);
    }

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
