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
use crate::domain::model::Sound;

/// Drag and wheel bursts sound at most once per this interval on each sink. About twice
/// the length of the built-in sound, so playback jitter cannot make successive sounds
/// run into each other.
const MIN_INTERVAL: Duration = Duration::from_millis(150);
/// Sample cache name of the built-in sound.
const BUILTIN_NAME: &str = "darkfader-volume-change";
/// freedesktop's `audio-volume-change`, decoded by `assets/extract-feedback-sound.sh`.
const BUILTIN_WAV: &[u8] = include_bytes!("../../../assets/audio-volume-change.wav");
/// ffmpeg writes the canonical 44-byte header; a test checks it against `builtin_spec()`.
const WAV_HEADER_LEN: usize = 44;

/// The feedback player of one connection.
#[derive(Default)]
pub struct Feedback {
    limit: RateLimit,
    builtin: BuiltinUpload,
    /// Sinks whose requested sound failed to play, reported by server replies.
    missed: Rc<RefCell<Vec<String>>>,
    /// Sinks waiting for the built-in sound to reach the sample cache.
    waiting: Vec<String>,
}

#[derive(Default)]
enum BuiltinUpload {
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
    pub fn play(&mut self, context: &mut Context, sink: &str, sound: &Sound) {
        if !self.limit.allow(sink, Instant::now()) {
            return;
        }
        let sound = match sound {
            Sound::Builtin => {
                self.waiting.push(sink.to_owned());
                return;
            }
            Sound::Event(name) => name,
        };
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

    /// Plays the built-in sound where it was requested or where the requested sound was
    /// missing, uploading it first if needed.
    pub fn service(&mut self, context: &mut Context) {
        self.waiting.append(&mut self.missed.borrow_mut());
        if self.waiting.is_empty() {
            return;
        }
        self.advance_upload(context);
        match self.builtin {
            BuiltinUpload::Cached => {
                let Some(props) = event_proplist(BUILTIN_NAME) else {
                    return;
                };
                for sink in self.waiting.drain(..) {
                    drop(context.play_sample_with_proplist(
                        BUILTIN_NAME,
                        Some(&sink),
                        None,
                        &props,
                        None,
                    ));
                }
            }
            BuiltinUpload::Failed => self.waiting.clear(),
            BuiltinUpload::Missing | BuiltinUpload::Uploading { .. } => {}
        }
    }

    fn advance_upload(&mut self, context: &mut Context) {
        let next = match &mut self.builtin {
            BuiltinUpload::Missing => match start_upload(context) {
                Some(stream) => BuiltinUpload::Uploading {
                    stream,
                    written: false,
                },
                None => BuiltinUpload::Failed,
            },
            BuiltinUpload::Uploading { stream, written } => match stream.get_state() {
                State::Ready if !*written => {
                    *written = true;
                    match write_builtin(stream) {
                        Some(()) => return,
                        None => BuiltinUpload::Failed,
                    }
                }
                State::Terminated if *written => BuiltinUpload::Cached,
                State::Failed | State::Terminated => BuiltinUpload::Failed,
                _ => return,
            },
            BuiltinUpload::Cached | BuiltinUpload::Failed => return,
        };
        if matches!(next, BuiltinUpload::Failed) {
            eprintln!("darkfader: cannot upload the built-in feedback sound");
        }
        self.builtin = next;
    }
}

fn start_upload(context: &mut Context) -> Option<Stream> {
    // pipewire-pulse plays a sample with the properties it was uploaded with.
    let mut props = event_proplist(BUILTIN_NAME)?;
    let mut stream =
        Stream::new_with_proplist(context, BUILTIN_NAME, &builtin_spec(), None, &mut props)?;
    stream.connect_upload(builtin_pcm().len()).ok()?;
    Some(stream)
}

fn write_builtin(stream: &mut Stream) -> Option<()> {
    stream
        .write_copy(builtin_pcm(), 0, SeekMode::Relative)
        .ok()?;
    stream.finish_upload().ok()
}

fn builtin_spec() -> Spec {
    Spec {
        format: Format::S16le,
        channels: 2,
        rate: 44_100,
    }
}

fn builtin_pcm() -> &'static [u8] {
    BUILTIN_WAV.get(WAV_HEADER_LEN..).unwrap_or_default()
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

    fn u16_at(offset: usize) -> u16 {
        u16::from_le_bytes([BUILTIN_WAV[offset], BUILTIN_WAV[offset + 1]])
    }

    fn u32_at(offset: usize) -> u32 {
        let bytes = &BUILTIN_WAV[offset..offset + 4];
        u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
    }

    #[test]
    fn embedded_header_matches_the_upload_spec() {
        let spec = builtin_spec();
        assert_eq!(spec.format, Format::S16le);
        assert_eq!(&BUILTIN_WAV[0..4], b"RIFF");
        assert_eq!(&BUILTIN_WAV[8..12], b"WAVE");
        assert_eq!(&BUILTIN_WAV[12..16], b"fmt ");
        assert_eq!(u16_at(20), 1, "PCM");
        assert_eq!(u16_at(22), u16::from(spec.channels));
        assert_eq!(u32_at(24), spec.rate);
        assert_eq!(usize::from(u16_at(34)), spec.sample_size() * 8);
        assert_eq!(&BUILTIN_WAV[36..40], b"data");
        assert_eq!(u32_at(40) as usize, BUILTIN_WAV.len() - WAV_HEADER_LEN);
    }

    #[test]
    fn builtin_sound_lasts_about_sixty_milliseconds() {
        let spec = builtin_spec();
        let frames = builtin_pcm().len() / spec.frame_size();
        let seconds = frames as f32 / spec.rate as f32;
        assert!((0.055..=0.075).contains(&seconds), "{seconds} s");
    }

    #[test]
    fn builtin_sound_is_audible() {
        let peak = builtin_pcm()
            .as_chunks::<2>()
            .0
            .iter()
            .map(|s| i16::from_le_bytes(*s).unsigned_abs())
            .max()
            .unwrap_or(0);
        let dbfs = 20.0 * (f32::from(peak) / 32768.0).log10();
        assert!(dbfs > -30.0, "{dbfs} dBFS");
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
