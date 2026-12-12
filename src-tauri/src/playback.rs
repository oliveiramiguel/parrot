//! Speech audio as one track. Synthesis appends to it at normal speed while it
//! plays (streaming). The speed is applied as it plays, with a pitch-preserving
//! time stretch (WSOLA), so it can change mid-speech. Playback can move to any
//! point of the speech: past the audio synthesized so far, it waits in
//! silence until synthesis gets there.

use rodio::{ChannelCount, Sample, SampleRate, Source};
use std::num::{NonZeroU16, NonZeroU32};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

/// Samples the source copies out of the track at a time (about 40 ms at
/// 24 kHz), so the audio thread rarely takes the lock.
const READ_SAMPLES: usize = 1024;
/// Silence output at a time while synthesis catches up (10 ms at 24 kHz).
const SILENCE_SAMPLES: usize = 240;

/// Samples per block of the track (about 2.7 s at 24 kHz).
const SEGMENT_SAMPLES: usize = 1 << 16;

/// Samples in fixed-size blocks. Appending never moves what's stored, so
/// it stays quick under the lock the audio thread waits on, unlike a single
/// `Vec` that copies all of a long speech each time it grows.
#[derive(Default)]
struct Track {
    segments: Vec<Vec<f32>>,
    len: usize,
}

impl Track {
    fn len(&self) -> usize {
        self.len
    }

    fn extend(&mut self, mut samples: &[f32]) {
        while !samples.is_empty() {
            if self
                .segments
                .last()
                .is_none_or(|segment| segment.len() == SEGMENT_SAMPLES)
            {
                self.segments.push(Vec::with_capacity(SEGMENT_SAMPLES));
            }
            let segment = self
                .segments
                .last_mut()
                .expect("a segment was just ensured");
            let n = (SEGMENT_SAMPLES - segment.len()).min(samples.len());
            segment.extend_from_slice(&samples[..n]);
            self.len += n;
            samples = &samples[n..];
        }
    }

    /// Appends samples `from..to` to `out`.
    fn copy_range(&self, from: usize, to: usize, out: &mut Vec<f32>) {
        let mut pos = from;
        while pos < to {
            let segment = &self.segments[pos / SEGMENT_SAMPLES];
            let offset = pos % SEGMENT_SAMPLES;
            let n = (SEGMENT_SAMPLES - offset).min(to - pos);
            out.extend_from_slice(&segment[offset..offset + n]);
            pos += n;
        }
    }
}

/// One text chunk's place in the track.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChunkSpan {
    pub index: usize,
    pub start: usize,
    pub end: usize,
}

#[derive(Default)]
struct State {
    samples: Track,
    chunks: Vec<ChunkSpan>,
    /// No more samples will be appended.
    finished: bool,
    /// Where the source should continue after a seek.
    pending_seek: Option<usize>,
}

/// What [`PlaybackBuffer::read`] found.
#[derive(Debug, PartialEq, Eq)]
enum Read {
    Samples(usize),
    /// Synthesis hasn't reached this point yet.
    Waiting,
    /// Everything has been read.
    End,
}

/// Mono speech audio, at normal speed, shared by the synthesis loop, which
/// appends to it, and the [`BufferSource`] that plays it.
pub struct PlaybackBuffer {
    state: Mutex<State>,
    /// Bumped on every seek, so the source drops what it already prepared.
    seek_epoch: AtomicU64,
    /// The sample being heard, published by the source.
    played: AtomicUsize,
    speed: AtomicU32,
    ended: AtomicBool,
    sample_rate: u32,
    /// Characters of the text up to the end of each chunk, to estimate the
    /// length of the speech before all of it is synthesized.
    chars_through: Vec<usize>,
}

impl PlaybackBuffer {
    /// `chunk_chars` is the length in characters of each text chunk, in order.
    pub fn new(sample_rate: u32, speed: f32, chunk_chars: &[usize]) -> Arc<Self> {
        let chars_through = chunk_chars
            .iter()
            .scan(0, |total, chars| {
                *total += chars;
                Some(*total)
            })
            .collect();
        Arc::new(Self {
            state: Mutex::new(State::default()),
            seek_epoch: AtomicU64::new(0),
            played: AtomicUsize::new(0),
            speed: AtomicU32::new(speed.to_bits()),
            ended: AtomicBool::new(false),
            sample_rate: sample_rate.max(1),
            chars_through,
        })
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub fn speed(&self) -> f32 {
        f32::from_bits(self.speed.load(Ordering::SeqCst))
    }

    /// Changes the playback speed; the source picks it up within ~40 ms.
    pub fn set_speed(&self, speed: f32) {
        self.speed.store(speed.to_bits(), Ordering::SeqCst);
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Appends one chunk's samples. `index` is the text chunk they speak.
    pub fn append_chunk(&self, index: usize, samples: &[f32]) {
        if samples.is_empty() {
            return;
        }
        let mut state = self.lock();
        let start = state.samples.len();
        state.samples.extend(samples);
        let end = state.samples.len();
        state.chunks.push(ChunkSpan { index, start, end });
    }

    /// Appends samples that belong to the last chunk, such as a held-back
    /// crossfade tail.
    pub fn extend_last_chunk(&self, samples: &[f32]) {
        let mut state = self.lock();
        state.samples.extend(samples);
        let end = state.samples.len();
        if let Some(last) = state.chunks.last_mut() {
            last.end = end;
        }
    }

    /// Marks the track complete: the source ends once it plays the last sample.
    pub fn finish(&self) {
        self.lock().finished = true;
    }

    /// The sample being heard, counted at normal speed.
    pub fn played(&self) -> usize {
        self.played.load(Ordering::SeqCst)
    }

    /// Whether the source has played everything and ended.
    pub fn has_ended(&self) -> bool {
        self.ended.load(Ordering::SeqCst)
    }

    /// Samples synthesized so far, and the estimated length of the whole
    /// speech in samples: exact once synthesis is finished, else scaled from
    /// the characters synthesized so far.
    pub fn progress(&self) -> (usize, usize) {
        let state = self.lock();
        (state.samples.len(), self.estimated_len(&state))
    }

    fn estimated_len(&self, state: &State) -> usize {
        let len = state.samples.len();
        if state.finished {
            return len;
        }
        let synthesized_chars = state
            .chunks
            .last()
            .and_then(|span| self.chars_through.get(span.index))
            .copied()
            .unwrap_or(0);
        let total_chars = self.chars_through.last().copied().unwrap_or(0);
        if synthesized_chars == 0 || total_chars <= synthesized_chars {
            return len;
        }
        (len as f64 * total_chars as f64 / synthesized_chars as f64).round() as usize
    }

    /// The chunk playing at `position`, and how far into it playback is (0..1).
    pub fn chunk_at(&self, position: usize) -> Option<(usize, f32)> {
        chunk_at(&self.lock().chunks, position)
    }

    /// Moves playback by `delta` samples (at normal speed), within the
    /// estimated length of the speech. Past the audio synthesized so far,
    /// playback waits for synthesis to get there. Returns the new position.
    pub fn seek_by(&self, delta: i64) -> usize {
        let mut state = self.lock();
        let end = self.estimated_len(&state) as i64;
        let target = (self.played() as i64).saturating_add(delta).clamp(0, end) as usize;
        state.pending_seek = Some(target);
        self.played.store(target, Ordering::SeqCst);
        self.seek_epoch.fetch_add(1, Ordering::SeqCst);
        target
    }

    fn take_seek(&self) -> Option<usize> {
        self.lock().pending_seek.take()
    }

    /// Publishes the position heard, unless a seek arrived since the source
    /// last looked: the seek already published its target. Checked under the
    /// lock `seek_by` holds, so a seek can't be overwritten.
    fn publish_played(&self, epoch: u64, position: usize) {
        let _state = self.lock();
        if self.seek_epoch.load(Ordering::SeqCst) == epoch {
            self.played.store(position, Ordering::SeqCst);
        }
    }

    /// Replaces `out` with up to `max` samples starting at `from`.
    fn read(&self, from: usize, out: &mut Vec<f32>, max: usize) -> Read {
        let state = self.lock();
        out.clear();
        let end = from.saturating_add(max).min(state.samples.len());
        if from >= end {
            return if state.finished {
                Read::End
            } else {
                Read::Waiting
            };
        }
        state.samples.copy_range(from, end, out);
        Read::Samples(end - from)
    }
}

fn chunk_at(chunks: &[ChunkSpan], position: usize) -> Option<(usize, f32)> {
    let span = chunks.iter().rev().find(|span| span.start <= position)?;
    let length = span.end.saturating_sub(span.start).max(1);
    let progress = (position.saturating_sub(span.start) as f32 / length as f32).min(1.0);
    Some((span.index, progress))
}

/// Plays a [`PlaybackBuffer`] at its current speed. Outputs silence while
/// waiting for synthesis and ends once the track is finished and played.
pub struct BufferSource {
    buffer: Arc<PlaybackBuffer>,
    /// `None` if it couldn't be created; then audio plays at normal speed.
    stretcher: Option<wsola::TimeStretch>,
    /// The speed in use. At 1.0 samples bypass the stretcher.
    tempo: f32,
    epoch: u64,
    /// The next sample to read from the track.
    read_pos: usize,
    /// The track position (at normal speed) of the next sample output.
    heard: f64,
    /// The stretcher was told the track ended.
    drained: bool,
    input: Vec<f32>,
    out: Vec<f32>,
    out_pos: usize,
    /// Track samples each sample of `out` covers: the speed it was made at,
    /// or 0 for silence.
    out_tempo: f32,
}

impl BufferSource {
    pub fn new(buffer: Arc<PlaybackBuffer>) -> Self {
        let tempo = buffer.speed();
        let stretcher = NonZeroU32::new(buffer.sample_rate)
            .and_then(|rate| wsola::TimeStretch::new(rate, NonZeroU16::MIN).ok())
            .map(|mut stretcher| {
                stretcher.set_tempo(tempo);
                stretcher
            });
        let epoch = buffer.seek_epoch.load(Ordering::SeqCst);
        let heard = buffer.played() as f64;
        Self {
            buffer,
            stretcher,
            tempo,
            epoch,
            read_pos: heard as usize,
            heard,
            drained: false,
            input: Vec::with_capacity(READ_SAMPLES),
            out: Vec::with_capacity(READ_SAMPLES),
            out_pos: 0,
            out_tempo: 0.0,
        }
    }

    fn stretching(&self) -> bool {
        self.tempo != 1.0 && self.stretcher.is_some()
    }

    /// Continues playback from track sample `position`.
    fn restart_at(&mut self, position: usize) {
        self.read_pos = position;
        self.heard = position as f64;
        self.drained = false;
        if let Some(stretcher) = self.stretcher.as_mut() {
            stretcher.reset();
        }
    }

    /// Prepares the next block of output in `out`. Returns false at the end.
    fn refill(&mut self) -> bool {
        // Account for the block just played.
        self.heard += self.out.len() as f64 * self.out_tempo as f64;
        self.out.clear();
        self.out_pos = 0;

        let epoch = self.buffer.seek_epoch.load(Ordering::SeqCst);
        if epoch != self.epoch {
            self.epoch = epoch;
            if let Some(target) = self.buffer.take_seek() {
                self.restart_at(target);
            }
        }
        self.buffer
            .publish_played(self.epoch, self.heard.round() as usize);

        let speed = self.buffer.speed();
        if speed != self.tempo {
            let was_stretching = self.stretching();
            self.tempo = speed;
            if let Some(stretcher) = self.stretcher.as_mut() {
                stretcher.set_tempo(speed);
            }
            // The stretcher reads ahead of what is heard, so switching it on
            // or off restarts from the sample being heard.
            if was_stretching != self.stretching() {
                self.restart_at(self.heard.round() as usize);
            }
        }

        if self.stretching() {
            self.refill_stretched()
        } else {
            self.refill_direct()
        }
    }

    fn refill_direct(&mut self) -> bool {
        match self.buffer.read(self.read_pos, &mut self.out, READ_SAMPLES) {
            Read::Samples(n) => {
                self.read_pos += n;
                self.out_tempo = 1.0;
                true
            }
            Read::Waiting => {
                self.output_silence();
                true
            }
            Read::End => false,
        }
    }

    fn refill_stretched(&mut self) -> bool {
        let Some(stretcher) = self.stretcher.as_mut() else {
            return self.refill_direct();
        };
        let block = stretcher.min_output_buff_size();
        loop {
            self.out.resize(block, 0.0);
            match stretcher.pull(&mut self.out) {
                Ok(n) if n > 0 => {
                    self.out.truncate(n);
                    self.out_tempo = self.tempo;
                    return true;
                }
                _ => self.out.clear(),
            }
            match self
                .buffer
                .read(self.read_pos, &mut self.input, READ_SAMPLES)
            {
                Read::Samples(n) => {
                    self.read_pos += n;
                    stretcher.push(&self.input);
                }
                Read::Waiting => {
                    self.output_silence();
                    return true;
                }
                Read::End if !self.drained => {
                    self.drained = true;
                    stretcher.set_draining();
                }
                Read::End => return false,
            }
        }
    }

    fn output_silence(&mut self) {
        self.out.clear();
        self.out.resize(SILENCE_SAMPLES, 0.0);
        self.out_tempo = 0.0;
    }
}

impl Iterator for BufferSource {
    type Item = Sample;

    fn next(&mut self) -> Option<Sample> {
        if self.out_pos >= self.out.len() && !self.refill() {
            self.buffer.ended.store(true, Ordering::SeqCst);
            return None;
        }
        let sample = self.out[self.out_pos];
        self.out_pos += 1;
        Some(sample)
    }
}

impl Source for BufferSource {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        ChannelCount::new(1).expect("one channel")
    }

    fn sample_rate(&self) -> SampleRate {
        SampleRate::new(self.buffer.sample_rate).expect("non-zero sample rate")
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 24_000;

    fn drain(source: &mut BufferSource, n: usize) -> Vec<f32> {
        (0..n).map_while(|_| source.next()).collect()
    }

    fn sine(len: usize) -> Vec<f32> {
        (0..len)
            .map(|i| (i as f32 * 220.0 * std::f32::consts::TAU / RATE as f32).sin())
            .collect()
    }

    #[test]
    fn plays_appended_samples_then_ends_when_finished() {
        let buffer = PlaybackBuffer::new(RATE, 1.0, &[]);
        buffer.append_chunk(0, &[1.0, 2.0, 3.0]);
        buffer.finish();
        let mut source = BufferSource::new(buffer.clone());
        assert_eq!(drain(&mut source, 10), vec![1.0, 2.0, 3.0]);
        assert!(buffer.has_ended());
    }

    #[test]
    fn outputs_silence_while_waiting_for_synthesis() {
        let buffer = PlaybackBuffer::new(RATE, 1.0, &[]);
        let mut source = BufferSource::new(buffer.clone());
        assert_eq!(
            drain(&mut source, SILENCE_SAMPLES),
            vec![0.0; SILENCE_SAMPLES]
        );
        buffer.append_chunk(0, &[5.0]);
        buffer.finish();
        assert_eq!(drain(&mut source, 10), vec![5.0]);
    }

    #[test]
    fn seeks_back_and_forward_within_synthesized_audio() {
        let buffer = PlaybackBuffer::new(RATE, 1.0, &[]);
        let samples: Vec<f32> = (0..5000).map(|i| i as f32).collect();
        buffer.append_chunk(0, &samples);
        buffer.finish();
        let mut source = BufferSource::new(buffer.clone());
        drain(&mut source, READ_SAMPLES + 1);
        assert_eq!(buffer.played(), READ_SAMPLES);

        assert_eq!(buffer.seek_by(-100), READ_SAMPLES - 100);
        // The block already prepared plays out first.
        drain(&mut source, READ_SAMPLES - 1);
        assert_eq!(source.next(), Some((READ_SAMPLES - 100) as f32));

        buffer.seek_by(-100_000);
        drain(&mut source, READ_SAMPLES - 1);
        assert_eq!(source.next(), Some(0.0));

        assert_eq!(buffer.seek_by(100_000), 5000);
        drain(&mut source, READ_SAMPLES - 1);
        assert_eq!(source.next(), None);
    }

    #[test]
    fn seeking_past_the_synthesized_audio_waits_for_it() {
        let buffer = PlaybackBuffer::new(RATE, 1.0, &[10, 10]);
        let first: Vec<f32> = (0..2000).map(|i| i as f32).collect();
        buffer.append_chunk(0, &first);
        let mut source = BufferSource::new(buffer.clone());
        drain(&mut source, 1);

        // The speech is estimated at 4000 samples, so this can go to 3000.
        assert_eq!(buffer.seek_by(3000), 3000);
        drain(&mut source, READ_SAMPLES - 1);
        assert_eq!(
            drain(&mut source, SILENCE_SAMPLES),
            vec![0.0; SILENCE_SAMPLES]
        );

        // Once synthesis gets there, playback continues from that point.
        let second: Vec<f32> = (2000..4000).map(|i| i as f32).collect();
        buffer.append_chunk(1, &second);
        buffer.finish();
        assert_eq!(source.next(), Some(3000.0));
    }

    #[test]
    fn speed_shortens_playback_and_can_change_mid_track() {
        let buffer = PlaybackBuffer::new(RATE, 2.0, &[]);
        buffer.append_chunk(0, &sine(RATE as usize * 2));
        buffer.finish();
        let mut source = BufferSource::new(buffer.clone());
        // One second of track at 2x is about half a second of output.
        let first = drain(&mut source, RATE as usize / 2);
        assert_eq!(first.len(), RATE as usize / 2);
        let played = buffer.played() as f32 / RATE as f32;
        assert!((played - 1.0).abs() < 0.05, "played {played}s");

        // The second second at 1x plays in about a second.
        buffer.set_speed(1.0);
        let rest = drain(&mut source, RATE as usize * 3).len() as f32 / RATE as f32;
        assert!((rest - 1.0).abs() < 0.05, "rest took {rest}s");
        assert!(buffer.has_ended());
    }

    #[test]
    fn track_reads_across_segments() {
        let mut track = Track::default();
        let samples: Vec<f32> = (0..SEGMENT_SAMPLES * 2 + 10).map(|i| i as f32).collect();
        // Appended in pieces that straddle segment boundaries.
        for piece in samples.chunks(SEGMENT_SAMPLES / 3 + 7) {
            track.extend(piece);
        }
        assert_eq!(track.len(), samples.len());
        let mut out = Vec::new();
        let from = SEGMENT_SAMPLES - 5;
        let to = SEGMENT_SAMPLES * 2 + 3;
        track.copy_range(from, to, &mut out);
        assert_eq!(out, samples[from..to]);
    }

    #[test]
    fn a_seek_is_not_overwritten_by_the_position_published_before_it() {
        let buffer = PlaybackBuffer::new(RATE, 1.0, &[]);
        buffer.append_chunk(0, &[0.0; 5000]);
        let epoch = buffer.seek_epoch.load(Ordering::SeqCst);
        assert_eq!(buffer.seek_by(3000), 3000);
        // The source publishes what it heard before it saw the seek.
        buffer.publish_played(epoch, 100);
        assert_eq!(buffer.played(), 3000);
    }

    #[test]
    fn finds_the_chunk_playing_at_a_position() {
        let buffer = PlaybackBuffer::new(RATE, 1.0, &[]);
        buffer.append_chunk(0, &[0.0; 100]);
        buffer.append_chunk(2, &[0.0; 100]);
        buffer.extend_last_chunk(&[0.0; 100]);
        assert_eq!(buffer.chunk_at(0), Some((0, 0.0)));
        assert_eq!(buffer.chunk_at(50), Some((0, 0.5)));
        assert_eq!(buffer.chunk_at(100), Some((2, 0.0)));
        assert_eq!(buffer.chunk_at(250), Some((2, 0.75)));
        assert_eq!(buffer.chunk_at(400), Some((2, 1.0)));
    }

    #[test]
    fn estimates_the_length_from_the_characters_synthesized() {
        // Three chunks of 10, 30 and 60 characters; the first two synthesized.
        let buffer = PlaybackBuffer::new(RATE, 1.0, &[10, 30, 60]);
        buffer.append_chunk(0, &[0.0; 100]);
        buffer.append_chunk(1, &[0.0; 300]);
        assert_eq!(buffer.progress(), (400, 1000));
        buffer.append_chunk(2, &[0.0; 500]);
        buffer.finish();
        assert_eq!(buffer.progress(), (900, 900));
    }
}
