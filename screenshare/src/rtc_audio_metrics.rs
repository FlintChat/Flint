//! Numeric receiver diagnostics. Decoded PCM is never persisted.
use super::*;
use libwebrtc::audio_stream::native::NativeAudioStream;
use serde::Serialize;
use std::time::Instant;

#[derive(Clone, Default, Serialize)]
pub struct Snapshot {
    pub frames: u64,
    pub samples: u64,
    pub channels: u32,
    pub nonzero_frames: u64,
    pub energy: f64,
    pub enabled: bool,
    pub publisher_muted: bool,
    #[cfg(feature = "synthetic-media-tests")]
    pub crossings: u64,
    #[cfg(feature = "synthetic-media-tests")]
    #[serde(skip)]
    negative: bool,
}
impl Snapshot {
    fn observe(&mut self, data: &[i16], channels: u32, enabled: bool, muted: bool) {
        self.frames = self.frames.saturating_add(1);
        self.samples = self.samples.saturating_add(data.len() as u64);
        self.enabled = enabled;
        self.publisher_muted = muted;
        self.channels = channels.max(1);
        let mut peak = 0u16;
        for frame in data.chunks_exact(self.channels as usize) {
            for sample in frame {
                peak = peak.max(sample.unsigned_abs());
                self.energy += f64::from(*sample).powi(2);
            }
            #[cfg(feature = "synthetic-media-tests")]
            {
                // Count one channel only; interleaving unrelated L/R signals
                // would create false crossings and a meaningless frequency.
                let sample = &frame[0];
                if *sample < -128 {
                    self.negative = true;
                }
                if *sample > 128 && self.negative {
                    self.crossings = self.crossings.saturating_add(1);
                    self.negative = false;
                }
            }
        }
        if peak > 128 {
            self.nonzero_frames = self.nonzero_frames.saturating_add(1);
        }
    }

    fn diagnostic_fields(
        &self,
        previous: &Self,
        connection: u64,
        source: TrackSource,
    ) -> [(&'static str, Diagnostic); 7] {
        let samples = self.samples.saturating_sub(previous.samples);
        let energy = (self.energy - previous.energy).max(0.0);
        let rms = (energy / samples.max(1) as f64).sqrt() as u64;
        [
            ("connection", Diagnostic::Count(connection)),
            ("source", Diagnostic::Code(source_name(source))),
            (
                "frames",
                Diagnostic::Count(self.frames.saturating_sub(previous.frames)),
            ),
            (
                "nonzero_frames",
                Diagnostic::Count(self.nonzero_frames.saturating_sub(previous.nonzero_frames)),
            ),
            ("rms_s16", Diagnostic::Count(rms)),
            ("enabled", Diagnostic::Bool(self.enabled)),
            ("publisher_muted", Diagnostic::Bool(self.publisher_muted)),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stereo_metrics_preserve_channel_count_and_energy() {
        let mut snapshot = Snapshot::default();
        let stereo: Vec<_> = (0..4800)
            .flat_map(|i| {
                [
                    if i % 48 < 24 { 1000 } else { -1000 },
                    if i % 32 < 16 { 2000 } else { -2000 },
                ]
            })
            .collect();
        snapshot.observe(&stereo, 2, true, false);
        assert_eq!(snapshot.channels, 2);
        assert_eq!(snapshot.samples, 9600);
        assert_eq!(
            snapshot.energy,
            4800.0 * (1000.0f64.powi(2) + 2000.0f64.powi(2))
        );
        #[cfg(feature = "synthetic-media-tests")]
        assert_eq!(snapshot.crossings, 99);
    }
}
pub(super) fn source_name(source: TrackSource) -> &'static str {
    match source {
        TrackSource::Microphone => "microphone",
        TrackSource::ScreenshareAudio => "screen_audio",
        _ => "other_audio",
    }
}
/// The reporting window belongs to a single subscription, even if another
/// subscription updates the same source's cumulative counters.
struct AudioLog {
    logged: Instant,
    previous: Snapshot,
}

impl AudioLog {
    fn new(start: Instant) -> Self {
        Self {
            logged: start,
            previous: Snapshot::default(),
        }
    }

    fn report_if_due(
        &mut self,
        current: Snapshot,
        connection: u64,
        source: TrackSource,
        now: impl Fn() -> Instant,
        emit: impl FnOnce(&'static str, &[(&'static str, Diagnostic)]),
    ) {
        if now().duration_since(self.logged) >= Duration::from_secs(5) {
            emit(
                "media_audio_received",
                &current.diagnostic_fields(&self.previous, connection, source),
            );
            self.previous = current;
            self.logged = now();
        }
    }
}

/// Retain the output buffer and failure state for one subscribed track.
struct Playback {
    source: TrackSource,
    pcm: Vec<u8>,
    failed: bool,
}

enum Delivery {
    Cancelled,
    Failed,
    Played(Vec<i16>),
}

impl Playback {
    fn new(source: TrackSource) -> Self {
        Self {
            source,
            pcm: Vec::new(),
            failed: false,
        }
    }

    async fn deliver(
        &mut self,
        data: &[i16],
        gains: (f32, f32),
        stop: &CancellationToken,
        error: &Mutex<String>,
        write: impl AsyncFnOnce(&[u8]) -> std::io::Result<()>,
    ) -> Delivery {
        const PLAYBACK_ERROR: &str =
            "Call playback stopped. Select an available audio output in Settings.";
        let gain = if self.source == TrackSource::ScreenshareAudio {
            gains.0
        } else {
            gains.1
        };
        crate::audio_playback::scale_pcm(data, gain, &mut self.pcm);
        let written = tokio::select! { biased;
            _ = stop.cancelled() => return Delivery::Cancelled,
            result = write(&self.pcm) => result,
        };
        if written.is_err() {
            if !self.failed {
                *error.lock().unwrap() = PLAYBACK_ERROR.into();
                self.failed = true;
            }
            return Delivery::Failed;
        }
        if self.failed {
            let mut error = error.lock().unwrap();
            if *error == PLAYBACK_ERROR {
                error.clear();
            }
            self.failed = false;
        }
        Delivery::Played(
            self.pcm
                .as_chunks::<2>()
                .0
                .iter()
                .map(|b| i16::from_le_bytes(*b))
                .collect(),
        )
    }
}

fn subscribe_playback(
    active: &Mutex<std::collections::HashMap<livekit::id::TrackSid, CancellationToken>>,
    sid: livekit::id::TrackSid,
    call: &CancellationToken,
) -> CancellationToken {
    let stop = call.child_token();
    if let Some(previous) = active.lock().unwrap().insert(sid, stop.clone()) {
        previous.cancel();
    }
    stop
}

#[cfg(test)]
#[path = "../tests/support/rtc_playback.rs"]
mod playback_tests;

impl Rtc {
    pub(super) fn monitor_audio(
        self: &Arc<Self>,
        track: RemoteAudioTrack,
        source: TrackSource,
        publication: RemoteTrackPublication,
    ) {
        let weak = Arc::downgrade(self);
        let stop = subscribe_playback(&self.audio_playback_cancel, track.sid(), &self.cancel);
        tokio::spawn(async move {
            if stop.is_cancelled() {
                return;
            }
            let mut stream =
                NativeAudioStream::new(track.rtc_track(), 48_000, crate::audio_playback::CHANNELS);
            // Synthetic transport tests must never open an output device.
            let synthetic = weak.upgrade().is_none_or(|rtc| rtc.synthetic_mode());
            let mut player = (!synthetic).then(crate::audio_playback::Player::new);
            let mut playback = Playback::new(source);
            let mut log = AudioLog::new(Instant::now());
            loop {
                let frame = tokio::select! {biased;
                    _=stop.cancelled()=>break,
                    frame=stream.next()=>match frame {Some(frame)=>frame,None=>break}
                };
                let Some(rtc) = weak.upgrade() else { break };
                if stop.is_cancelled() {
                    break;
                }
                if let Some(player) = player.as_mut() {
                    let gains = *rtc.receive_gains.lock().unwrap();
                    let write = async |pcm: &[u8]| player.write(pcm).await;
                    let reference = match playback
                        .deliver(&frame.data, gains, &stop, &rtc.error, write)
                        .await
                    {
                        Delivery::Cancelled => break,
                        Delivery::Failed => continue,
                        Delivery::Played(reference) => reference,
                    };
                    if let Some(microphone) = rtc.raw_microphone.lock().unwrap().as_ref() {
                        microphone.playback_reference(&track.sid().to_string(), &reference);
                    }
                }
                let current = {
                    let mut metrics = rtc.audio_metrics.lock().unwrap();
                    let current = metrics.entry(source_name(source)).or_default();
                    current.observe(
                        &frame.data,
                        frame.num_channels,
                        track.is_enabled(),
                        publication.is_muted(),
                    );
                    current.clone()
                };
                log.report_if_due(current, rtc.connection, source, Instant::now, record);
            }
            stream.close();
        });
    }
}
