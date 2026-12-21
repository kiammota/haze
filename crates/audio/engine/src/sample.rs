// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Sample loading: decode an audio file to stereo `f32` frames.
//!
// spec: flp/sample-paths.md (placeholders, formats), audio/sample-formats.md (Vorbis in WAV, MP3, AIFF)

use std::collections::{HashMap, VecDeque};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::codecs::registry::CodecRegistry;
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::probe::{Hint, Probe};
use symphonia::core::formats::{FormatOptions, SeekMode, SeekTo, TrackType};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::units::Timestamp;

mod wave_compat;

/// Decoded audio, always stereo (mono is duplicated, extra channels are dropped).
#[derive(Debug, Clone, PartialEq)]
pub struct Sample {
    pub rate: u32,
    pub left: Vec<f32>,
    pub right: Vec<f32>,
}

/// Compact waveform data decoded without retaining the audio sample.
#[derive(Debug, Clone, PartialEq)]
pub struct Peaks {
    pub rate: u32,
    pub frames: usize,
    pub per: usize,
    pub values: Vec<(f32, f32)>,
}

pub const WAVEFORM_PEAK_FRAMES: usize = 64;
// The bounded decoder and header probe must not read an arbitrary file into
// memory just because an MP4 declares a very large movie metadata atom.
const MAX_BOUNDED_MOOV_BYTES: u64 = 64 * 1024 * 1024;

type LiveSamples = HashMap<PathBuf, (std::sync::Weak<Sample>, Stamp)>;
/// Reads the frame count and sample rate for a path without decoding it.
pub type SampleLengthReader = fn(&Path) -> Option<(usize, u32)>;

impl Sample {
    pub fn frames(&self) -> usize {
        self.left.len()
    }

    /// Reserved payload of the two PCM buffers, excluding allocator metadata.
    pub fn decoded_bytes(&self) -> usize {
        (self.left.capacity() + self.right.capacity()) * size_of::<f32>()
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SampleError {
    #[error("{path}: {source}")]
    Io { path: PathBuf, source: std::io::Error },
    #[error("{path}: {message}")]
    Decode { path: PathBuf, message: String },
}

fn codecs() -> &'static CodecRegistry {
    static REG: OnceLock<CodecRegistry> = OnceLock::new();
    REG.get_or_init(|| {
        let mut r = CodecRegistry::new();
        symphonia::default::register_enabled_codecs(&mut r);
        r.register_audio_decoder::<symphonia_codec_wavpack::WavPackDecoder>();
        r
    })
}

fn probe() -> &'static Probe {
    static PROBE: OnceLock<Probe> = OnceLock::new();
    PROBE.get_or_init(|| {
        let mut p = Probe::default();
        symphonia::default::register_enabled_formats(&mut p);
        p.register_format::<symphonia_codec_wavpack::WavPackReader<'_>>();
        p
    })
}

/// Size and modification time of a file: a cached decode is reused only while both match.
type Stamp = (u64, Option<std::time::SystemTime>);

fn stamp(path: &Path) -> Option<Stamp> {
    std::fs::metadata(path).ok().map(|m| (m.len(), m.modified().ok()))
}

/// The decodes `load_shared` handed out, by file, with the stamp of the file they were made from.
fn live() -> &'static std::sync::Mutex<LiveSamples> {
    static LIVE: OnceLock<std::sync::Mutex<LiveSamples>> = OnceLock::new();
    LIVE.get_or_init(Default::default)
}

/// Optional diagnostic snapshot. Weak entries do not count as audio retained by the process.
pub fn shared_decode_usage() -> (usize, usize) {
    let Ok(map) = live().lock() else { return (0, 0) };
    map.values()
        .filter_map(|(weak, _)| weak.upgrade())
        .fold((0, 0usize), |(count, bytes), sample| (count + 1, bytes.saturating_add(sample.decoded_bytes())))
}

/// Whether the last decode `load_shared` made of the file at `path` is still held anywhere (a sampler, the engine's
/// library, a project loading).
pub fn held(path: &Path) -> bool {
    live().lock().is_ok_and(|map| map.get(path).is_some_and(|(w, _)| w.strong_count() > 0))
}

/// `load`, shared: while any holder keeps a decoded file alive, loading the same unchanged file again returns that
/// copy instead of decoding it again. Project loading decodes samples on worker threads this way so that the plugin
/// instances made afterwards on the UI thread find them ready (spec: ui/project-loading.md).
pub fn load_shared(path: &Path) -> Result<Arc<Sample>, SampleError> {
    let live = live();
    let st = stamp(path);
    if let (Some(st), Ok(map)) = (st, live.lock())
        && let Some(s) = map.get(path).filter(|(_, s)| *s == st).and_then(|(w, _)| w.upgrade())
    {
        return Ok(s);
    }
    let s = Arc::new(load(path)?);
    if let (Some(st), Ok(mut map)) = (st, live.lock()) {
        if let Some(existing) = map.get(path).filter(|(_, version)| *version == st).and_then(|(w, _)| w.upgrade()) {
            return Ok(existing);
        }
        map.retain(|_, (w, _)| w.strong_count() > 0);
        map.insert(path.to_owned(), (Arc::downgrade(&s), st));
    }
    Ok(s)
}

/// Decodes a WAV (PCM or Vorbis-in-WAV) / FLAC / Ogg Vorbis / WavPack / MP3 / AIFF / M4A (AAC or ALAC) file.
pub fn load(path: &Path) -> Result<Sample, SampleError> {
    load_with_limit(path, None)
}

/// Decode at most `max_frames` of playable stereo audio. Returns an error if the
/// decoded stream exceeds the limit, even when its header omits or misstates its
/// length. Encoder priming and padding removed by `load` do not count toward the limit.
pub fn load_bounded(path: &Path, max_frames: usize) -> Result<Sample, SampleError> {
    load_with_limit(path, Some(max_frames))
}

/// Decode a bounded window of playable frames without retaining the preceding audio.
///
/// Some compressed formats must decode preceding packets to preserve decoder state. Call this off the
/// UI and audio threads. Container trimming is applied before the window's frame offset.
pub fn load_window(path: &Path, start: usize, frames: usize) -> Result<Sample, SampleError> {
    let source = DecodeSource::open(path, Some(MAX_BOUNDED_MOOV_BYTES))?;
    decode(source, path, Some(frames), Some((start, frames)))
        .map_err(|message| SampleError::Decode { path: path.to_owned(), message })
}

fn load_with_limit(path: &Path, max_frames: Option<usize>) -> Result<Sample, SampleError> {
    let source = DecodeSource::open(path, max_frames.map(|_| MAX_BOUNDED_MOOV_BYTES))?;
    let audio = decode(source, path, max_frames, None)
        .map_err(|message| SampleError::Decode { path: path.to_owned(), message })?;
    Ok(audio)
}

/// The frames of a WavPack packet whose blocks all have magnitude 0 (flag bits 18 to 22): digital silence, which
/// the WavPack decoder refuses in some encoders' files, kept as that many frames of silence. `None` for any other.
fn wavpack_quiet_frames(p: &[u8]) -> Option<usize> {
    let (mut pos, mut frames) = (0, None);
    while pos < p.len() {
        if p.get(pos..pos + 4)? != b"wvpk" {
            return None;
        }
        let word = |at: usize| p.get(pos + at..pos + at + 4).and_then(|b| b.try_into().ok()).map(u32::from_le_bytes);
        if (word(24)? >> 18) & 0x1f != 0 {
            return None;
        }
        frames = Some(word(20)? as usize);
        pos += word(4)? as usize + 8;
    }
    frames.filter(|&n| n > 0)
}

/// Common packet source for PCM decoding and waveform-only scans. File sections skip a WavPack
/// header-only prefix or expose the Ogg stream stored in a Vorbis-in-WAV data chunk.
struct DecodeSource {
    mss: MediaSourceStream<'static>,
    hint: Hint,
    moov: Option<Vec<u8>>,
    fact_frames: Option<usize>,
}

impl DecodeSource {
    fn open(path: &Path, max_moov_bytes: Option<u64>) -> Result<Self, SampleError> {
        let io = |source| SampleError::Io { path: path.to_owned(), source };
        let mut file = std::fs::File::open(path).map_err(io)?;
        let len = file.metadata().map_err(io)?.len();
        let mut magic = [0; 4];
        let ogg = file.read_exact(&mut magic).is_ok() && magic == *b"OggS";
        let moov = mp4_moov(&mut file, max_moov_bytes)
            .map_err(|message| SampleError::Decode { path: path.to_owned(), message: message.into() })?;
        let vorbis = vorbis_in_wav(&mut file, len);
        let (start, limit, fact_frames) = if let Some((start, len, frames)) = vorbis {
            (start, len, frames)
        } else {
            let start = wavpack_audio_start(&mut file).unwrap_or(0);
            (start, len.saturating_sub(start), None)
        };
        file.seek(SeekFrom::Start(start)).map_err(io)?;
        let file: Box<dyn MediaSource> = if start == 0 {
            wave_compat::source(file, len).map_err(io)?
        } else {
            Box::new(FileSection { file, start, len: limit })
        };
        let mut hint = Hint::new();
        if ogg || vorbis.is_some() {
            hint.with_extension("ogg");
        } else if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            hint.with_extension(ext);
        }
        Ok(Self { mss: MediaSourceStream::new(file, Default::default()), hint, moov, fact_frames })
    }
}

/// Reads a waveform summary with bounded memory, without keeping the decoded sample.
pub fn peaks(path: &Path) -> Result<Peaks, SampleError> {
    let decode_err = |message: String| SampleError::Decode { path: path.to_owned(), message };
    let DecodeSource { mss, hint, moov, fact_frames } = DecodeSource::open(path, None)?;
    let mut format = probe()
        .probe(&hint, mss, FormatOptions::default(), MetadataOptions::default())
        .map_err(|e| decode_err(e.to_string()))?;
    let track = format.default_track(TrackType::Audio).ok_or_else(|| decode_err("no audio track".into()))?;
    let track_id = track.id;
    let params = track
        .codec_params
        .as_ref()
        .and_then(|p| p.audio())
        .ok_or_else(|| decode_err("no audio codec parameters".into()))?;
    let mp3 = format.format_info().short_name == "mp3";
    let wavpack = format.format_info().short_name == "wavpack";
    let silence = if mp3 { mp3_info_frame_file(path).unwrap_or(0) } else { 0 };
    let mut decoder = codecs()
        .make_audio_decoder(params, &AudioDecoderOptions::default().gapless(!mp3))
        .map_err(|e| decode_err(e.to_string()))?;

    let mut rate = 0;
    let (mut skip, mut limit) = (0usize, None);
    let mut source_frames = 0usize;
    let mut pending_silence = 0usize;
    let mut builder = PeakBuilder::new(WAVEFORM_PEAK_FRAMES);
    let mut buf: Vec<f32> = Vec::new();
    'packets: loop {
        let packet = match format.next_packet() {
            Ok(Some(p)) => p,
            Ok(None) => break,
            Err(SymError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(decode_err(e.to_string())),
        };
        if packet.track_id != track_id {
            continue;
        }
        let audio = match decoder.decode(&packet) {
            Ok(a) => a,
            Err(SymError::DecodeError(_)) => {
                if let Some(n) = wavpack.then(|| wavpack_quiet_frames(&packet.data)).flatten() {
                    if rate == 0 {
                        pending_silence = pending_silence.saturating_add(n);
                    } else {
                        for _ in 0..n {
                            push_source_frame(&mut builder, &mut source_frames, skip, limit, (0.0, 0.0));
                        }
                    }
                }
                continue;
            }
            Err(e) => return Err(decode_err(e.to_string())),
        };
        if rate == 0 {
            rate = audio.spec().rate();
            if rate == 0 {
                return Err(decode_err("invalid sample rate".into()));
            }
            (skip, limit) = moov.as_deref().and_then(|m| mp4_trim(m, rate)).unwrap_or((0, fact_frames));
            for _ in 0..silence.saturating_add(pending_silence) {
                push_source_frame(&mut builder, &mut source_frames, skip, limit, (0.0, 0.0));
            }
            pending_silence = 0;
        }
        let channels = audio.spec().channels().count().max(1);
        buf.resize(audio.samples_interleaved(), 0.0);
        audio.copy_to_slice_interleaved(&mut buf);
        for frame in buf.chunks_exact(channels) {
            if limit.is_some_and(|n| source_frames >= skip.saturating_add(n)) {
                break 'packets;
            }
            let right = if channels > 1 { frame[1] } else { frame[0] };
            push_source_frame(
                &mut builder,
                &mut source_frames,
                skip,
                limit,
                (frame[0].min(right), frame[0].max(right)),
            );
        }
    }
    if rate == 0 {
        return Err(decode_err("no audio decoded".into()));
    }
    let (frames, values) = builder.finish();
    Ok(Peaks { rate, frames, per: WAVEFORM_PEAK_FRAMES, values })
}

struct PeakBuilder {
    per: usize,
    frames: usize,
    in_peak: usize,
    low: f32,
    high: f32,
    values: Vec<(f32, f32)>,
}

impl PeakBuilder {
    fn new(per: usize) -> Self {
        Self { per: per.max(1), frames: 0, in_peak: 0, low: f32::MAX, high: f32::MIN, values: Vec::new() }
    }

    fn push(&mut self, (low, high): (f32, f32)) {
        self.frames = self.frames.saturating_add(1);
        self.in_peak += 1;
        self.low = self.low.min(low);
        self.high = self.high.max(high);
        if self.in_peak == self.per {
            self.values.push((self.low, self.high));
            self.in_peak = 0;
            self.low = f32::MAX;
            self.high = f32::MIN;
        }
    }

    fn finish(mut self) -> (usize, Vec<(f32, f32)>) {
        if self.in_peak > 0 {
            self.values.push((self.low, self.high));
        }
        (self.frames, self.values)
    }
}

fn push_source_frame(
    builder: &mut PeakBuilder,
    source_frames: &mut usize,
    skip: usize,
    limit: Option<usize>,
    value: (f32, f32),
) {
    if *source_frames >= skip && limit.is_none_or(|n| *source_frames < skip.saturating_add(n)) {
        builder.push(value);
    }
    *source_frames = source_frames.saturating_add(1);
}

fn mp3_info_frame_file(path: &Path) -> Option<usize> {
    let mut file = std::fs::File::open(path).ok()?;
    let mut head = [0; 10];
    let mut start = 0u64;
    if file.read_exact(&mut head).is_ok() && &head[..3] == b"ID3" {
        let size = head[6..10].iter().fold(0u64, |n, &x| n << 7 | u64::from(x & 0x7f));
        start = 10 + size + if head[5] & 0x10 != 0 { 10 } else { 0 };
    }
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut frame = [0; 64];
    let n = file.read(&mut frame).ok()?;
    mp3_info_frame(&frame[..n])
}

fn wavpack_audio_start(file: &mut std::fs::File) -> Option<u64> {
    file.seek(SeekFrom::Start(0)).ok()?;
    let mut pos = 0u64;
    let mut header = [0; 24];
    loop {
        file.read_exact(&mut header[..8]).ok()?;
        if &header[..4] != b"wvpk" {
            return None;
        }
        let size = u64::from(u32::from_le_bytes(header[4..8].try_into().ok()?)).checked_add(8)?;
        file.read_exact(&mut header[8..]).ok()?;
        if u32::from_le_bytes(header[20..24].try_into().ok()?) != 0 {
            return (pos > 0).then_some(pos);
        }
        pos = pos.checked_add(size)?;
        file.seek(SeekFrom::Start(pos)).ok()?;
    }
}

struct FileSection {
    file: std::fs::File,
    start: u64,
    len: u64,
}

impl std::io::Read for FileSection {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let position = self.file.stream_position()?.saturating_sub(self.start);
        if position >= self.len {
            return Ok(0);
        }
        let size = usize::try_from((self.len - position).min(buf.len() as u64)).unwrap_or(buf.len());
        self.file.read(&mut buf[..size])
    }
}

impl Seek for FileSection {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        let current = self.file.stream_position()?.saturating_sub(self.start);
        let target = match pos {
            SeekFrom::Start(position) => i128::from(position),
            SeekFrom::Current(offset) => i128::from(current) + i128::from(offset),
            SeekFrom::End(offset) => i128::from(self.len) + i128::from(offset),
        };
        if target < 0 {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "seek before file section"));
        }
        let target = u64::try_from(target)
            .map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidInput, "seek past file section"))?;
        self.file.seek(SeekFrom::Start(self.start.saturating_add(target)))?;
        Ok(target)
    }
}

impl MediaSource for FileSection {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        Some(self.len)
    }
}

/// The length of the audio file at `path`: its frames and their rate. Read from the file's headers where they give it
/// (WAV, AIFF, FLAC, most MP3s), else found by decoding the file. `None` when it can't be read.
pub fn length(path: &Path) -> Option<(u64, u32)> {
    if let Some(n) = header_length(path) {
        return Some(n);
    }
    let s = load_shared(path).ok()?;
    Some((s.frames() as u64, s.rate))
}

/// The length the file's headers give, without decoding it.
fn header_length(path: &Path) -> Option<(u64, u32)> {
    let mut file = std::fs::File::open(path).ok()?;
    // A WavPack file that starts with a block without audio: that block's format is not the stream's.
    let mut head = [0u8; 24];
    if file.read_exact(&mut head).is_ok() && &head[..4] == b"wvpk" && head[20..24] == [0; 4] {
        return None;
    }
    // An M4A's track counts the encoder's priming and padding: its length is the one its edit list or tag gives
    // (`mp4_trim`), else it is found by decoding it.
    let moov = mp4_moov(&mut file, Some(MAX_BOUNDED_MOOV_BYTES)).ok()?;
    file.rewind().ok()?;
    let length = file.metadata().ok()?.len();
    let mss = MediaSourceStream::new(wave_compat::source(file, length).ok()?, Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let format = probe().probe(&hint, mss, FormatOptions::default(), MetadataOptions::default()).ok()?;
    let track = format.default_track(TrackType::Audio)?;
    let rate = track.codec_params.as_ref()?.audio()?.sample_rate.filter(|&r| r > 0)?;
    if let Some(moov) = moov {
        return Some((mp4_trim(&moov, rate)?.1? as u64, rate));
    }
    Some((track.num_frames?, rate))
}

/// The length in the file's headers, without decoding it into memory.
pub fn length_from_header(path: &Path) -> Option<(u64, u32)> {
    header_length(path)
}

/// A WAV file whose `fmt ` tag is one of the Vorbis-ACM tags: the `data` chunk holds a
/// complete Ogg Vorbis stream, and `fact` holds the true length in frames.
fn vorbis_in_wav(r: &mut (impl Read + Seek), file_len: u64) -> Option<(u64, u64, Option<usize>)> {
    r.seek(SeekFrom::Start(0)).ok()?;
    let mut header = [0; 12];
    r.read_exact(&mut header).ok()?;
    if &header[..4] != b"RIFF" || &header[8..] != b"WAVE" {
        return None;
    }
    let (mut tag, mut data, mut fact) = (None, None, None);
    let mut chunk = [0; 8];
    while r.read_exact(&mut chunk).is_ok() {
        let len = u64::from(u32::from_le_bytes(chunk[4..].try_into().ok()?));
        let start = r.stream_position().ok()?;
        match &chunk[..4] {
            b"fmt " if len >= 2 => {
                let mut bytes = [0; 2];
                r.read_exact(&mut bytes).ok()?;
                tag = Some(u16::from_le_bytes(bytes));
            }
            b"data" => data = Some((start, len.min(file_len.saturating_sub(start)))),
            b"fact" if len >= 4 => {
                let mut bytes = [0; 4];
                r.read_exact(&mut bytes).ok()?;
                fact = Some(u32::from_le_bytes(bytes) as usize);
            }
            _ => {}
        }
        r.seek(SeekFrom::Start(start.checked_add(len + (len & 1))?)).ok()?;
    }
    match tag? {
        0x674F | 0x6750 | 0x6751 | 0x676F | 0x6770 | 0x6771 => {
            let (start, len) = data?;
            Some((start, len, fact))
        }
        _ => None,
    }
}

/// What a WAV file's sampler and loop chunks say about playing it (spec: ui/settings-choices.md "Advanced: Read sample
/// root note and Read sample tempo information"): `smpl`'s MIDI unity note, the sample's root key, and `acid`'s beat
/// count.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WavTags {
    /// The first `smpl` chunk's MIDI unity note (the 4th u32 of its body), when it is a key (0..=127).
    pub unity_note: Option<u8>,
    /// The first `acid` chunk's beat count (the u32 at body offset 12, after the flags u32, the root note u16, a u16
    /// and a float), when it is above 0 and the flags don't mark the file a one-shot (bit 0): a one-shot's beat count
    /// is not a length to fit it to.
    pub beats: Option<u32>,
}

/// The `smpl` and `acid` chunks of the file at `path`. A file that isn't a RIFF WAV, or can't be read, has neither.
/// Only the chunk headers and those two bodies are read.
pub fn wav_tags(path: &Path) -> WavTags {
    std::fs::File::open(path).ok().and_then(|f| tags_of(std::io::BufReader::new(f))).unwrap_or_default()
}

fn tags_of(mut r: impl Read + Seek) -> Option<WavTags> {
    let mut head = [0u8; 12];
    r.read_exact(&mut head).ok()?;
    if &head[0..4] != b"RIFF" || &head[8..12] != b"WAVE" {
        return None;
    }
    let mut tags = WavTags::default();
    let mut acid_seen = false;
    let mut chunk = [0u8; 8];
    while r.read_exact(&mut chunk).is_ok() {
        let len = u64::from(u32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]));
        let mut skip = len + (len & 1);
        if matches!(&chunk[0..4], b"smpl" | b"acid") && len >= 16 {
            let mut body = [0u8; 16];
            if r.read_exact(&mut body).is_err() {
                break;
            }
            skip -= 16;
            let v = u32::from_le_bytes([body[12], body[13], body[14], body[15]]);
            if &chunk[0..4] == b"smpl" {
                tags.unity_note = tags.unity_note.or(u8::try_from(v).ok().filter(|&k| k <= 127));
            } else if !acid_seen {
                acid_seen = true;
                let one_shot = body[0] & 1 != 0;
                tags.beats = (v > 0 && !one_shot).then_some(v);
            }
        }
        if r.seek(SeekFrom::Current(i64::try_from(skip).ok()?)).is_err() {
            break;
        }
    }
    Some(tags)
}

/// The length in frames of an MP3 stream's leading info frame (a Xing / Info / VBRI tag in the first MPEG frame, after
/// any ID3v2 tag), when it has one: 1152 for MPEG-1, 576 for MPEG-2 and 2.5. The tag is recognised as the decoder
/// recognises it (Layer III, the side information before it all zero).
fn mp3_info_frame(b: &[u8]) -> Option<usize> {
    let mut pos = 0;
    if b.len() >= 10 && &b[..3] == b"ID3" {
        let size = b[6..10].iter().fold(0usize, |n, &x| n << 7 | usize::from(x & 0x7F));
        pos = 10 + size + if b[5] & 0x10 != 0 { 10 } else { 0 };
    }
    // The first frame header: sync, a valid version, Layer III, a valid bitrate and sample rate.
    let h = b.get(pos..pos + 4)?;
    let version = (h[1] >> 3) & 3;
    if h[0] != 0xFF
        || h[1] & 0xE0 != 0xE0
        || version == 1
        || (h[1] >> 1) & 3 != 1
        || h[2] >> 4 == 0xF
        || (h[2] >> 2) & 3 == 3
    {
        return None;
    }
    let (mpeg1, mono) = (version == 3, h[3] >> 6 == 3);
    let side = match (mpeg1, mono) {
        (true, true) => 17,
        (true, false) => 32,
        (false, true) => 9,
        (false, false) => 17,
    };
    let header = if h[1] & 1 == 0 { 6 } else { 4 };
    let zero = |a: usize, z: usize| b.get(pos + a..pos + z).is_some_and(|s| s.iter().all(|&x| x == 0));
    let id = |at: usize| b.get(pos + at..pos + at + 4);
    let xing = matches!(id(4 + side), Some(b"Xing" | b"Info")) && zero(header, 4 + side);
    let vbri = id(36) == Some(b"VBRI") && zero(header, 36);
    (xing || vbri).then_some(if mpeg1 { 1152 } else { 576 })
}

/// The atoms of an MP4 (ISO/QuickTime) atom body, as (type, body). Iteration stops at the first atom that doesn't fit.
fn mp4_atoms(b: &[u8]) -> impl Iterator<Item = (&[u8], &[u8])> {
    let mut pos = 0;
    std::iter::from_fn(move || {
        let size = u32::from_be_bytes(b.get(pos..pos + 4)?.try_into().ok()?) as usize;
        let id = b.get(pos + 4..pos + 8)?;
        let (head, size) = match size {
            0 => (8, b.len() - pos),
            1 => (16, usize::try_from(u64::from_be_bytes(b.get(pos + 8..pos + 16)?.try_into().ok()?)).ok()?),
            n => (8, n),
        };
        let body = b.get(pos + head..pos.checked_add(size)?)?;
        pos += size;
        Some((id, body))
    })
}

/// The first atom of type `id` in `b`, an atom body.
fn mp4_child<'a>(b: &'a [u8], id: &[u8]) -> Option<&'a [u8]> {
    mp4_atoms(b).find(|(i, _)| *i == id).map(|(_, body)| body)
}

/// The body of an MP4 (M4A) file's `moov` atom, reading only the top-level atom headers and that atom: `None` for a
/// file that doesn't start with `ftyp`.
fn mp4_moov(mut r: impl Read + Seek, max_bytes: Option<u64>) -> Result<Option<Vec<u8>>, &'static str> {
    // A missing or malformed atom has historically meant no trim metadata. Keep
    // that behavior while distinguishing an explicitly oversized atom.
    let mut scan = || -> Option<Result<Vec<u8>, &'static str>> {
        let mut head = [0u8; 16];
        let mut pos = 0u64;
        loop {
            r.seek(SeekFrom::Start(pos)).ok()?;
            r.read_exact(&mut head[..8]).ok()?;
            if pos == 0 && &head[4..8] != b"ftyp" {
                return None;
            }
            let (mut size, mut len) = (u64::from(u32::from_be_bytes(head[..4].try_into().ok()?)), 8);
            if size == 1 {
                r.read_exact(&mut head[8..16]).ok()?;
                (size, len) = (u64::from_be_bytes(head[8..16].try_into().ok()?), 16);
            }
            if &head[4..8] == b"moov" {
                let want = if size == 0 { u64::MAX } else { size.checked_sub(len)? };
                if size != 0 && max_bytes.is_some_and(|max| want > max) {
                    return Some(Err("MP4 movie metadata exceeds the size limit"));
                }
                let read = max_bytes.map_or(want, |max| want.min(max.saturating_add(1)));
                let mut body = Vec::new();
                r.by_ref().take(read).read_to_end(&mut body).ok()?;
                if max_bytes.is_some_and(|max| body.len() as u64 > max) {
                    return Some(Err("MP4 movie metadata exceeds the size limit"));
                }
                return (size == 0 || body.len() as u64 == want).then_some(Ok(body));
            }
            if size < len {
                return None;
            }
            pos = pos.checked_add(size)?;
        }
    };
    scan().transpose()
}

/// Where the audio lies among the frames an MP4 (M4A) file's audio track decodes to, at `rate`: the encoder's priming
/// to skip, then the audio's length when the file gives it. From the track's edit list (ffmpeg's encoders), else the
/// iTunes `iTunSMPB` tag (Apple's), whose length is used rather than its padding (Apple's ALAC files give a padding
/// that isn't there). Symphonia's MP4 reader reads neither, so an AAC file would start with the encoder's 1024 or
/// 2112 frames of priming and end with its padding to a whole AAC frame.
fn mp4_trim(moov: &[u8], rate: u32) -> Option<(usize, Option<usize>)> {
    // A time in `scale` units as frames at `rate`.
    let frames = |t: u64, scale: u32| usize::try_from(u128::from(t) * u128::from(rate) / u128::from(scale).max(1)).ok();
    // `mvhd` and `mdhd` keep their timescale after the version, flags and times (32 or 64 bits each).
    let timescale = |b: &[u8]| {
        let at = if b.first() == Some(&1) { 20 } else { 12 };
        Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?))
    };
    let movie = timescale(mp4_child(moov, b"mvhd")?)?;
    // The first sound track, as Symphonia's default track.
    let (trak, mdia) = mp4_atoms(moov).filter(|(id, _)| *id == b"trak").find_map(|(_, trak)| {
        let mdia = mp4_child(trak, b"mdia")?;
        (mp4_child(mdia, b"hdlr")?.get(8..12)? == b"soun").then_some((trak, mdia))
    })?;
    let media = timescale(mp4_child(mdia, b"mdhd")?)?;
    // One edit, of media: its start in the media's time, its length in the movie's (0: the whole media).
    if let Some(elst) = mp4_child(trak, b"edts").and_then(|e| mp4_child(e, b"elst")) {
        let v1 = elst.first() == Some(&1);
        let count = u32::from_be_bytes(elst.get(4..8)?.try_into().ok()?);
        let e = elst.get(8..if v1 { 24 } else { 16 })?;
        let (length, start) = if v1 {
            (u64::from_be_bytes(e[..8].try_into().ok()?), i64::from_be_bytes(e[8..16].try_into().ok()?))
        } else {
            (
                u64::from(u32::from_be_bytes(e[..4].try_into().ok()?)),
                i64::from(i32::from_be_bytes(e[4..8].try_into().ok()?)),
            )
        };
        if count == 1 && start >= 0 {
            return Some((frames(start as u64, media)?, (length > 0).then(|| frames(length, movie)).flatten()));
        }
    }
    // `iTunSMPB`: hex words, the second the priming, the fourth the length, in frames.
    let meta = mp4_child(mp4_child(moov, b"udta")?, b"meta")?;
    // A full atom in MP4 files (version and flags first), a plain one in QuickTime files.
    let meta = if meta.get(4..8) == Some(b"hdlr") { meta } else { meta.get(4..)? };
    let smpb = mp4_atoms(mp4_child(meta, b"ilst")?).filter(|(id, _)| *id == b"----").find_map(|(_, tag)| {
        (mp4_child(tag, b"name")?.get(4..)? == b"iTunSMPB").then(|| mp4_child(tag, b"data")?.get(8..)).flatten()
    })?;
    let words: Vec<u64> =
        std::str::from_utf8(smpb).ok()?.split_whitespace().map_while(|w| u64::from_str_radix(w, 16).ok()).collect();
    Some((usize::try_from(*words.get(1)?).ok()?, usize::try_from(*words.get(3)?).ok().filter(|&n| n > 0)))
}

/// Collects playable frames while applying container trim without buffering priming
/// or padding. The bound is checked before every packet, including silent packets.
struct StereoCollector {
    left: Vec<f32>,
    right: Vec<f32>,
    skip: usize,
    trim: Option<usize>,
    max: Option<usize>,
}

impl StereoCollector {
    fn new(max: Option<usize>, trim: Option<usize>) -> Self {
        Self { left: Vec::new(), right: Vec::new(), skip: 0, trim, max }
    }

    fn set_mp4_trim(&mut self, skip: usize, length: Option<usize>) {
        self.skip = skip;
        self.trim = match (self.trim, length) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
    }

    fn finished(&self) -> bool {
        self.trim.is_some_and(|n| self.left.len() >= n)
    }

    /// Returns the source offset and number of playable frames to append.
    fn take(&mut self, frames: usize) -> Result<(usize, usize), String> {
        let skip = frames.min(self.skip);
        self.skip -= skip;
        let count = (frames - skip).min(self.trim.map_or(usize::MAX, |n| n.saturating_sub(self.left.len())));
        let end = self.left.len().checked_add(count).ok_or("decoded audio is too long")?;
        if self.max.is_some_and(|max| end > max) {
            return Err("decoded audio exceeds the frame limit".into());
        }
        Ok((skip, count))
    }

    fn silence(&mut self, frames: usize) -> Result<(), String> {
        let (_, count) = self.take(frames)?;
        let end = self.left.len() + count;
        self.left.resize(end, 0.0);
        self.right.resize(end, 0.0);
        Ok(())
    }

    fn samples(&mut self, data: &[f32], channels: usize) {
        for frame in data.chunks_exact(channels) {
            self.left.push(frame[0]);
            self.right.push(if channels > 1 { frame[1] } else { frame[0] });
        }
    }
}

fn decode(
    source: DecodeSource,
    path: &Path,
    max_frames: Option<usize>,
    window: Option<(usize, usize)>,
) -> Result<Sample, String> {
    let DecodeSource { mss, hint, moov, fact_frames } = source;
    let mut format =
        probe().probe(&hint, mss, FormatOptions::default(), MetadataOptions::default()).map_err(|e| e.to_string())?;
    let track = format.default_track(TrackType::Audio).ok_or("no audio track")?;
    let track_id = track.id;
    let params = track.codec_params.as_ref().and_then(|p| p.audio()).ok_or("no audio codec parameters")?;
    let mp3 = format.format_info().short_name == "mp3";
    let wavpack = format.format_info().short_name == "wavpack";
    let mut decoder = codecs()
        .make_audio_decoder(params, &AudioDecoderOptions::default().gapless(!mp3))
        .map_err(|e| e.to_string())?;

    // PCM WAVE packets can be decoded independently. Seek to the preceding packet instead of
    // scanning hours of audio for each zoomed window. Other codecs keep the sequential path.
    let mut window_start = window.map_or(0, |(start, _)| start);
    use symphonia::core::codecs::audio::well_known::{
        CODEC_ID_PCM_F32LE, CODEC_ID_PCM_S16LE, CODEC_ID_PCM_S24LE, CODEC_ID_PCM_S32LE,
    };
    let pcm_wave = format.format_info().short_name == "wave"
        && matches!(params.codec, CODEC_ID_PCM_F32LE | CODEC_ID_PCM_S16LE | CODEC_ID_PCM_S24LE | CODEC_ID_PCM_S32LE);
    // Seeking exactly to the end produces no packet from which to discover the
    // sample rate. A window beyond a known PCM length is already empty.
    if pcm_wave
        && window.is_some()
        && track.num_frames.is_some_and(|n| window_start as u64 >= n)
        && let Some(rate) = params.sample_rate
    {
        return Ok(Sample { rate, left: Vec::new(), right: Vec::new() });
    }
    if window_start > 0
        && pcm_wave
        && track.num_frames.is_none_or(|n| window_start as u64 <= n)
        && let Ok(timestamp) = i64::try_from(window_start)
    {
        let seek = format
            .seek(SeekMode::Accurate, SeekTo::Timestamp { ts: Timestamp::new(timestamp), track_id })
            .map_err(|e| e.to_string())?;
        window_start = window_start.saturating_sub(usize::try_from(seek.actual_ts.get()).map_err(|e| e.to_string())?);
    }

    let mut rate = 0;
    let silence = if mp3 { mp3_info_frame_file(path).unwrap_or(0) } else { 0 };
    let mut output = StereoCollector::new(max_frames, fact_frames);
    if let Some((start, frames)) = window {
        output.skip = window_start;
        output.trim = Some(fact_frames.map_or(frames, |n| frames.min(n.saturating_sub(start))));
    }
    output.silence(silence)?;
    let mut buf: Vec<f32> = Vec::new();
    loop {
        if max_frames.is_some() && rate != 0 && output.finished() {
            break;
        }
        let packet = match format.next_packet() {
            Ok(Some(p)) => p,
            Ok(None) => break,
            Err(SymError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(e.to_string()),
        };
        if packet.track_id != track_id {
            continue;
        }
        let audio = match decoder.decode(&packet) {
            Ok(a) => a,
            Err(SymError::DecodeError(_)) => {
                if let Some(n) = wavpack.then(|| wavpack_quiet_frames(&packet.data)).flatten() {
                    output.silence(n)?;
                }
                continue;
            }
            Err(e) => return Err(e.to_string()),
        };
        if rate == 0
            && let Some((skip, length)) = moov.as_deref().and_then(|m| mp4_trim(m, audio.spec().rate()))
        {
            let (offset, window_length) = window.unwrap_or((0, usize::MAX));
            output
                .set_mp4_trim(skip.saturating_add(offset), length.map(|n| n.saturating_sub(offset).min(window_length)));
        }
        rate = audio.spec().rate();
        let ch = audio.spec().channels().count().max(1);
        let (skip, count) = output.take(audio.frames())?;
        if count == 0 {
            continue;
        }
        buf.resize(audio.samples_interleaved(), 0.0);
        audio.copy_to_slice_interleaved(&mut buf);
        output.samples(&buf[skip * ch..(skip + count) * ch], ch);
    }
    if rate == 0 {
        return Err("no audio decoded".into());
    }
    Ok(Sample { rate, left: output.left, right: output.right })
}

#[cfg(test)]
mod window_tests;

/// The placeholders of sample paths: the FL Studio install folder and its `Data` folder (spec: flp/sample-paths.md).
/// `%NAME%` placeholders read from the environment (FL writes files in the user's folder as `%USERPROFILE%\...`); a
/// name the environment does not have, and the rest of the path from it on, is kept as written.
pub fn expand_env(path: &str) -> String {
    let mut out = String::new();
    let mut rest = path;
    while let Some(a) = rest.find('%') {
        let Some(b) = rest[a + 1..].find('%') else { break };
        let name = &rest[a + 1..a + 1 + b];
        match std::env::var(name) {
            Ok(v) if !name.is_empty() && !v.is_empty() => {
                out.push_str(&rest[..a]);
                out.push_str(&v);
                rest = &rest[a + 2 + b..];
            }
            _ => break,
        }
    }
    out.push_str(rest);
    out
}

const FACTORY: &str = "%FLStudioFactoryData%";
const DATA: &str = "%FLStudioData%";

/// `text` without `prefix`, compared without regard to ASCII case.
fn strip_prefix_ignoring_case<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix).then(|| &text[prefix.len()..])
}

/// `path` as it is on disk when its parts match existing ones without regard to case (an exact match first): `None`
/// when a part is not found.
fn match_case(path: &Path) -> Option<PathBuf> {
    use std::path::Component;
    let mut out = PathBuf::new();
    for part in path.components() {
        let Component::Normal(name) = part else {
            out.push(part.as_os_str());
            continue;
        };
        let want = name.to_string_lossy().to_lowercase();
        let mut found = None;
        let dir = if out.as_os_str().is_empty() { Path::new(".") } else { &out };
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let n = e.file_name();
            if n == name {
                found = Some(n);
                break;
            }
            if found.is_none() && n.to_string_lossy().to_lowercase() == want {
                found = Some(n);
            }
        }
        // A name the folder's listing does not show (a short 8.3 name on Windows) that opens all the same.
        let found = found.or_else(|| out.join(name).exists().then(|| name.to_os_string()))?;
        out.push(found);
    }
    Some(out)
}

/// The folders a missing sample is looked for in by its file name (spec: flp/sample-paths.md "Missing samples"): the
/// opened project's folder and data folder, then the folders the user picked for this project.
fn search() -> &'static std::sync::RwLock<Vec<PathBuf>> {
    static SEARCH: OnceLock<std::sync::RwLock<Vec<PathBuf>>> = OnceLock::new();
    SEARCH.get_or_init(Default::default)
}

thread_local! {
    /// The folders as the thread that set them last gave them: a host that opens several projects at once on threads
    /// of their own (tests) keeps each thread's.
    static SEARCH_HERE: std::cell::RefCell<Option<Vec<PathBuf>>> = const { std::cell::RefCell::new(None) };
}

/// The folders missing samples are looked for in, in order (`SampleLibrary::resolve`), for every thread.
pub fn set_search_folders(dirs: Vec<PathBuf>) {
    SEARCH_HERE.with(|h| *h.borrow_mut() = Some(dirs.clone()));
    if let Ok(mut s) = search().write() {
        *s = dirs;
    }
}

/// The folders for this thread only (other threads keep theirs): a test starts its own empty.
pub fn set_thread_search_folders(dirs: Vec<PathBuf>) {
    SEARCH_HERE.with(|h| *h.borrow_mut() = Some(dirs));
}

/// The search folders: this thread's own when it set them, else the last ones set.
pub fn search_folders() -> Vec<PathBuf> {
    if let Some(d) = SEARCH_HERE.with(|h| h.borrow().clone()) {
        return d;
    }
    search().read().map(|s| s.clone()).unwrap_or_default()
}

/// The file of `path`'s name in the first search folder that has one (its name matched without regard to case). A
/// Windows path's name is found off Windows too, where `\` does not separate folders.
fn by_name(path: &Path) -> Option<PathBuf> {
    let name = path.to_str().map_or(path.file_name(), |p| p.rsplit(['\\', '/']).next().map(std::ffi::OsStr::new))?;
    if name.is_empty() {
        return None;
    }
    search_folders().iter().filter(|d| reachable(d)).find_map(|d| {
        let p = d.join(name);
        if p.is_file() {
            return Some(p);
        }
        match_case(&p).filter(|p| p.is_file())
    })
}

/// How long the first look at a drive or network share may take before its samples count as missing.
pub const REACH_TIMEOUT: std::time::Duration = std::time::Duration::from_millis(1500);
/// How long a drive or share that did not answer in time is skipped before it is tried again.
const UNREACHABLE_FOR: std::time::Duration = std::time::Duration::from_secs(60);

/// The drive or network share a path is on (`C:\`, `\\server\share\`), or `/` off Windows; `None` for a relative path.
fn root_of(path: &Path) -> Option<PathBuf> {
    use std::path::Component;
    let mut root = PathBuf::new();
    for c in path.components() {
        match c {
            Component::Prefix(_) | Component::RootDir => root.push(c.as_os_str()),
            _ => break,
        }
    }
    (!root.as_os_str().is_empty()).then_some(root)
}

/// Whether the drive or share `path` is on answers (spec: flp/sample-paths.md "Missing samples"). A sample path names
/// a drive or share of the machine the project was made on, which here can be a network location that is gone or a
/// drive that blocks every look at it for many seconds. Each root is looked at once, on a thread of its own, for at
/// most `REACH_TIMEOUT`; one that did not answer counts as missing for `UNREACHABLE_FOR`, without waiting again.
pub fn reachable(path: &Path) -> bool {
    use std::sync::mpsc;
    use std::time::Instant;
    /// A root's last look: when, and whether it answered (`None`: still looking).
    type Roots = HashMap<PathBuf, (Instant, Option<bool>)>;
    static ROOTS: OnceLock<std::sync::Mutex<Roots>> = OnceLock::new();
    let Some(root) = root_of(path) else { return true };
    let roots = ROOTS.get_or_init(Default::default);
    if let Some(&(at, answer)) = roots.lock().ok().as_ref().and_then(|r| r.get(&root)) {
        match answer {
            Some(true) => return true,
            Some(false) if at.elapsed() < UNREACHABLE_FOR => return false,
            // A look still running from before: the root has not answered for that long.
            None if at.elapsed() >= REACH_TIMEOUT => return false,
            _ => {}
        }
    }
    let (tx, rx) = mpsc::channel();
    let probe = root.clone();
    if std::thread::Builder::new().name("sample-root".into()).spawn(move || tx.send(probe.exists()).ok()).is_err() {
        return true;
    }
    if let Ok(mut r) = roots.lock() {
        r.insert(root.clone(), (Instant::now(), None));
    }
    // A root that does not exist answers at once (false): its paths are simply missing, not slow.
    let answer = rx.recv_timeout(REACH_TIMEOUT).ok();
    if let Ok(mut r) = roots.lock() {
        r.insert(root, (Instant::now(), Some(answer.is_some())));
    }
    answer.is_some()
}

/// Resolves project sample paths (with `%FLStudioFactoryData%` / `%FLStudioData%`
/// placeholders) and caches decoded samples.
#[derive(Debug, Default)]
pub struct SampleLibrary {
    /// The user's FL Studio install folder; `None` = placeholder paths can't be resolved.
    pub factory_dir: Option<PathBuf>,
    cache: HashMap<String, Option<Decoded>>,
    decoded_order: VecDeque<String>,
    decoded_bytes: usize,
    /// Built-in tones by output rate (the engine's empty-sampler fallback), built once.
    pub(crate) tones: HashMap<u32, Arc<Sample>>,
    /// Paths that couldn't be resolved or decoded, with the reason.
    pub failures: Vec<(String, String)>,
    /// Recently prepared copies, oldest first. Playing engines retain their own Arcs.
    prepared: VecDeque<PreparedSample>,
    prepared_bytes: usize,
    /// Engines built from this library play every stretch method by resampling, at the stretched length: for a host
    /// whose sampler plugin stretches for itself (spec: audio/time-stretch.md "Haze").
    pub resample_stretches: bool,
    /// Reads a file's length in frames and its rate from its headers, the frames exactly those decoding gives, for the
    /// files it knows (`None` for the others): for a host whose sampler plugin plays the channels' samples itself
    /// (Haze gives Lemon Sampler's, which knows the files it can play from disk). Engines built with hosted
    /// instruments then keep only that of a sample one of them plays, not its decoded frames (`length`,
    /// `Engine::with_instruments`).
    pub length_reader: Option<SampleLengthReader>,
    /// Lengths read so far, by project path, with the stamp of the file they were read from.
    lengths: HashMap<String, (Stamp, Option<(usize, u32)>)>,
    /// Tells whether the host's sampler plugin plays a file with a sustain loop of its own (a WAV `smpl` loop), for a
    /// host whose sampler plays the channels' samples itself (Haze gives Lemon Sampler's): such a channel's
    /// voices sound until their notes end, so the note rules must hand them their note ends (`file_loops`).
    pub loop_reader: Option<fn(&Path) -> bool>,
    /// Loops read so far, by project path, with the stamp of the file they were read from.
    loops: HashMap<String, (Stamp, bool)>,
}

#[derive(Debug, PartialEq, Eq)]
enum Preparation {
    Stretch(usize, u64),
    Reverse,
}

#[derive(Debug)]
struct PreparedSample {
    source: std::sync::Weak<Sample>,
    preparation: Preparation,
    sample: Arc<Sample>,
}

const PREPARED_SAMPLE_BUDGET: usize = 64 * 1024 * 1024;
const DECODED_CACHE_BUDGET: usize = 64 * 1024 * 1024;

/// A bounded second-chance queue. Each hit buys another pass, and each pass ages
/// untouched entries. Even a formerly popular sample expires within four passes.
#[derive(Debug)]
struct Decoded {
    sample: Arc<Sample>,
    chances: u8,
}

impl Decoded {
    fn new(sample: Arc<Sample>, elapsed: std::time::Duration) -> Self {
        // Protect slow decodes (>= 5 ms/MiB). Ignore sub-millisecond timing noise.
        let units = sample.decoded_bytes().div_ceil(1024 * 1024).max(1);
        let chances = u8::from(elapsed.as_millis() >= 5 * units as u128);
        Self { sample, chances }
    }

    fn hit(&mut self) -> Arc<Sample> {
        self.chances = (self.chances + 1).min(3);
        self.sample.clone()
    }
}

impl SampleLibrary {
    pub fn new(factory_dir: Option<PathBuf>) -> Self {
        SampleLibrary { factory_dir, ..Default::default() }
    }

    /// The FL Studio install folder on this machine, if one is found: the folder named by the environment
    /// variable `HAZE_FACTORY`, else the default install location (on macOS the newest
    /// `/Applications/FL Studio ....app`, whose install folder is `Contents/Resources/FL`), else (off Windows)
    /// the newest "FL Studio ..." folder in the Wine prefix (`WINEPREFIX`, or `~/.wine`).
    pub fn default_factory_dir() -> Option<PathBuf> {
        if let Some(p) = std::env::var_os("HAZE_FACTORY").map(PathBuf::from) {
            return p.is_dir().then_some(p);
        }
        let p = PathBuf::from(r"C:\Program Files\Image-Line\FL Studio 2026");
        if p.is_dir() {
            return Some(p);
        }
        #[cfg(windows)]
        if let Some(p) = Self::win_factory_dir() {
            return Some(p);
        }
        #[cfg(target_os = "macos")]
        if let Some(p) = Self::mac_factory_dir() {
            return Some(p);
        }
        Self::wine_factory_dir()
    }

    #[cfg(windows)]
    fn win_factory_dir() -> Option<PathBuf> {
        let mut bases = Vec::new();
        for env in ["ProgramFiles", "ProgramFiles(x86)"] {
            if let Some(v) = std::env::var_os(env) {
                let p = PathBuf::from(v).join("Image-Line");
                if !bases.contains(&p) {
                    bases.push(p);
                }
            }
        }
        for fallback in [r"C:\Program Files\Image-Line", r"C:\Program Files (x86)\Image-Line"] {
            let p = PathBuf::from(fallback);
            if !bases.contains(&p) {
                bases.push(p);
            }
        }
        let mut found: Vec<PathBuf> = bases
            .into_iter()
            .filter_map(|b| std::fs::read_dir(b).ok())
            .flatten()
            .flatten()
            .map(|e| e.path())
            // (Image-Line's ASIO driver installs to "FL Studio ASIO": an install has the factory data.)
            .filter(|p| {
                p.join("Data").join("Patches").is_dir()
                    && p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("FL Studio"))
            })
            .collect();
        found.sort();
        found.pop()
    }

    #[cfg(target_os = "macos")]
    fn mac_factory_dir() -> Option<PathBuf> {
        let mut found: Vec<PathBuf> = std::fs::read_dir("/Applications")
            .ok()?
            .flatten()
            .filter(|e| e.file_name().to_str().is_some_and(|n| n.starts_with("FL Studio") && n.ends_with(".app")))
            .map(|e| e.path().join("Contents/Resources/FL"))
            .filter(|p| p.join("Data/Patches").is_dir())
            .collect();
        found.sort();
        found.pop()
    }

    #[cfg(windows)]
    fn wine_factory_dir() -> Option<PathBuf> {
        None
    }
    #[cfg(not(windows))]
    fn wine_factory_dir() -> Option<PathBuf> {
        let prefix = std::env::var_os("WINEPREFIX")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".wine")))?;
        let mut found: Vec<PathBuf> = std::fs::read_dir(prefix.join("drive_c/Program Files/Image-Line"))
            .ok()?
            .flatten()
            .map(|e| e.path())
            // (Image-Line's ASIO driver installs to "FL Studio ASIO": an install has the factory data.)
            .filter(|p| {
                p.join("Data/Patches").is_dir()
                    && p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("FL Studio"))
            })
            .collect();
        found.sort();
        found.pop()
    }

    /// The file a project's sample path names: a placeholder resolved against the install folder (`None` while it is
    /// not set), else the path itself. Paths are matched without regard to case and take either slash as a separator
    /// (spec: flp/layouts.md "Older files", flp/sample-paths.md): where the path as written does not exist, each part
    /// is looked for ignoring case.
    pub fn resolve(&self, project_path: &str) -> Option<PathBuf> {
        let rel = |rest: &str| rest.trim_start_matches(['\\', '/']).replace(['\\', '/'], std::path::MAIN_SEPARATOR_STR);
        let path = if let Some(rest) = strip_prefix_ignoring_case(project_path, FACTORY) {
            self.factory_dir.as_ref()?.join(rel(rest))
        } else if let Some(rest) = strip_prefix_ignoring_case(project_path, DATA) {
            self.factory_dir.as_ref()?.join("Data").join(rel(rest))
        } else {
            Self::local_path(&expand_env(project_path))
        };
        if !reachable(&path) {
            return Some(by_name(&path).unwrap_or(path));
        }
        if path.exists() {
            return Some(path);
        }
        if let Some(factory) = &self.factory_dir {
            let lower = project_path.to_ascii_lowercase();
            if let Some(pos) = lower.find("\\data\\patches\\").or_else(|| lower.find("/data/patches/")) {
                let mapped = factory.join("Data").join(rel(&project_path[pos + 6..]));
                if mapped.exists() {
                    return Some(mapped);
                }
                if let Some(m) = match_case(&mapped) {
                    return Some(m);
                }
            }
        }
        Some(match_case(&path).or_else(|| by_name(&path)).unwrap_or(path))
    }

    /// Whether a project's sample path starts with one of the install folder's placeholders (in any case).
    pub fn has_placeholder(project_path: &str) -> bool {
        [FACTORY, DATA].iter().any(|p| strip_prefix_ignoring_case(project_path, p).is_some())
    }

    /// The install folder becomes `dir`: samples found through the old one are looked for again.
    pub fn set_factory_dir(&mut self, dir: Option<PathBuf>) {
        if dir == self.factory_dir {
            return;
        }
        self.factory_dir = dir;
        self.cache.retain(|k, _| !Self::has_placeholder(k));
        self.decoded_order.retain(|k| self.cache.contains_key(k));
        self.decoded_bytes = self.cache.values().flatten().map(|s| s.sample.decoded_bytes()).sum();
        self.failures.retain(|(k, _)| !Self::has_placeholder(k));
    }

    /// An absolute path as stored in a project. Projects store Windows paths; off Windows a path on drive Z:
    /// (where Wine shows the whole file system) is the same path from the root, with forward slashes.
    #[cfg(windows)]
    fn local_path(project_path: &str) -> PathBuf {
        PathBuf::from(project_path)
    }
    #[cfg(not(windows))]
    fn local_path(project_path: &str) -> PathBuf {
        let b = project_path.as_bytes();
        if b.len() >= 3 && b[0].eq_ignore_ascii_case(&b'z') && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/') {
            return PathBuf::from(project_path[2..].replace('\\', "/"));
        }
        PathBuf::from(project_path)
    }

    /// Prepared project audio is released when the transport replaces its project. Retain only
    /// library configuration and generic fallback tones, never old per-project paths or buffers.
    pub fn clear_project(&mut self) {
        self.cache = HashMap::new();
        self.decoded_order = VecDeque::new();
        self.decoded_bytes = 0;
        self.prepared = VecDeque::new();
        self.prepared_bytes = 0;
        self.lengths = HashMap::new();
        self.loops = HashMap::new();
        self.failures = Vec::new();
    }

    pub fn get(&mut self, project_path: &str) -> Option<Arc<Sample>> {
        if let Some(s) = self.cache.get_mut(project_path) {
            return s.as_mut().map(Decoded::hit);
        }
        let started = std::time::Instant::now();
        let loaded = match self.resolve(project_path) {
            None => {
                self.failures.push((project_path.into(), "factory folder not set".into()));
                None
            }
            // Shared with the other users of the file (plugin instances, playlist waveforms).
            Some(p) => match load_shared(&p) {
                Ok(s) => Some(s),
                Err(e) => {
                    self.failures.push((project_path.into(), e.to_string()));
                    None
                }
            },
        };
        if let Some(sample) = &loaded {
            let bytes = sample.decoded_bytes();
            if bytes <= DECODED_CACHE_BUDGET {
                let entry = Decoded::new(sample.clone(), started.elapsed());
                self.trim_decodes(DECODED_CACHE_BUDGET - bytes);
                self.decoded_bytes += bytes;
                self.decoded_order.push_back(project_path.into());
                self.cache.insert(project_path.into(), Some(entry));
            }
        } else {
            self.cache.insert(project_path.into(), None);
        }
        loaded
    }

    fn trim_decodes(&mut self, budget: usize) {
        while self.decoded_bytes > budget {
            let Some(key) = self.decoded_order.pop_front() else { break };
            if let Some(Some(entry)) = self.cache.get_mut(&key)
                && entry.chances > 0
            {
                entry.chances -= 1;
                self.decoded_order.push_back(key);
            } else {
                self.drop_decode(&key);
            }
        }
    }

    fn drop_decode(&mut self, path: &str) {
        if let Some(Some(sample)) = self.cache.remove(path) {
            self.decoded_bytes -= sample.sample.decoded_bytes();
        }
    }

    /// Drop stale decoded and prepared audio after playback tails finish. Voice engines and
    /// plugin instances own their hot buffers independently of this library.
    pub fn cool(&mut self) {
        while let Some(key) = self.decoded_order.pop_front() {
            self.drop_decode(&key);
        }
        self.prepared.clear();
        self.prepared_bytes = 0;
    }

    /// The length in frames and the rate of the sample at `project_path`, read by `length_reader` without decoding
    /// the file: all an engine needs of a sample a hosted instrument plays (spec: plugins/lemon-sampler.md "Keep on
    /// disk (Haze)"). The library lets go of its own decode of the file, if it made one (an engine that still
    /// plays it keeps its copy until it goes). `None` without a reader, or for a file the reader does not know: the
    /// file is decoded then (`get`).
    pub fn length(&mut self, project_path: &str) -> Option<(usize, u32)> {
        let read = self.length_reader?;
        let path = self.resolve(project_path)?;
        let st = stamp(&path)?;
        let n = match self.lengths.get(project_path) {
            Some(&(s, n)) if s == st => n,
            _ => {
                let n = read(&path);
                self.lengths.insert(project_path.into(), (st, n));
                n
            }
        };
        if n.is_some() {
            self.decoded_order.retain(|key| key != project_path);
            self.drop_decode(project_path);
        }
        n
    }

    /// Whether the sample at `project_path` has a loop of its own the host's sampler plugin plays (`loop_reader`, read
    /// once per version of the file). False without a reader, or for a file that is not found.
    pub fn file_loops(&mut self, project_path: &str) -> bool {
        let Some(read) = self.loop_reader else { return false };
        let Some(path) = self.resolve(project_path) else { return false };
        let Some(st) = stamp(&path) else { return false };
        match self.loops.get(project_path) {
            Some(&(s, l)) if s == st => l,
            _ => {
                let l = read(&path);
                self.loops.insert(project_path.into(), (st, l));
                l
            }
        }
    }

    /// `raw` stretched to `frames` frames with its pitch multiplied by `transpose` (spec: audio/time-stretch.md).
    pub fn stretched(&mut self, raw: &Arc<Sample>, frames: usize, transpose: f64) -> Arc<Sample> {
        self.prepare(raw, Preparation::Stretch(frames, transpose.to_bits()))
    }

    /// `raw` played backwards.
    pub fn reversed(&mut self, raw: &Arc<Sample>) -> Arc<Sample> {
        self.prepare(raw, Preparation::Reverse)
    }

    fn prepare(&mut self, raw: &Arc<Sample>, preparation: Preparation) -> Arc<Sample> {
        let source = Arc::downgrade(raw);
        if let Some(index) =
            self.prepared.iter().position(|entry| entry.source.ptr_eq(&source) && entry.preparation == preparation)
        {
            let entry = self.prepared.remove(index).expect("located prepared sample");
            let result = entry.sample.clone();
            self.prepared.push_back(entry);
            return result;
        }
        let (left, right) = match preparation {
            Preparation::Stretch(frames, ratio) => {
                dsp::stretch::whole(&raw.left, &raw.right, raw.rate, frames, f64::from_bits(ratio))
            }
            Preparation::Reverse => {
                (raw.left.iter().rev().copied().collect(), raw.right.iter().rev().copied().collect())
            }
        };
        let sample = Arc::new(Sample { rate: raw.rate, left, right });
        let bytes = sample.decoded_bytes();
        if bytes <= PREPARED_SAMPLE_BUDGET {
            while self.prepared_bytes > PREPARED_SAMPLE_BUDGET - bytes {
                let Some(evicted) = self.prepared.pop_front() else { break };
                self.prepared_bytes -= evicted.sample.decoded_bytes();
            }
            self.prepared_bytes += bytes;
            self.prepared.push_back(PreparedSample { source, preparation, sample: sample.clone() });
        }
        sample
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_mp4_metadata_rejects_declared_and_to_eof_sizes() {
        let mut bytes = b"\0\0\0\x08ftyp".to_vec();
        bytes.extend_from_slice(b"\0\0\0\x29moov");
        bytes.extend_from_slice(&[0; 33]);
        let parse = |bytes: &[u8], max| mp4_moov(std::io::Cursor::new(bytes), max);
        assert!(parse(&bytes, Some(32)).is_err());
        assert_eq!(parse(&bytes, None).unwrap().unwrap().len(), 33);
        bytes[8..12].fill(0); // A zero size extends through the end of the file.
        assert!(parse(&bytes, Some(32)).is_err());
        assert_eq!(parse(&bytes, Some(33)).unwrap().unwrap().len(), 33);

        // A forged size is rejected before reading, even if the file is short.
        bytes.truncate(16);
        bytes[8..12].copy_from_slice(&((MAX_BOUNDED_MOOV_BYTES + 9) as u32).to_be_bytes());
        let path = std::env::temp_dir().join(format!("haze-bounded-moov-{}.m4a", std::process::id()));
        std::fs::write(&path, bytes).unwrap();
        assert!(length_from_header(&path).is_none());
        let err = load_bounded(&path, 1024).unwrap_err();
        assert!(err.to_string().contains("movie metadata exceeds"), "{err}");
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn bounded_load_matches_playable_audio_and_rejects_long_streams() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
        for name in [
            "click_sine.mp3",
            "sine_aac.m4a",
            "sine_alac.m4a",
            "sine_aac_itunes.m4a",
            "sine_alac_itunes.m4a",
            "empty_first_block.wv",
            "quiet_tail.wv",
        ] {
            let path = root.join(name);
            let expected = load(&path).unwrap_or_else(|e| panic!("{name}: {e}"));
            let actual = load_bounded(&path, expected.frames()).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(actual, expected, "{name}");
            for max in [0, expected.frames() - 1] {
                assert!(load_bounded(&path, max).is_err(), "{name}: accepted {max} frames");
            }
        }
    }

    #[test]
    fn collector_checks_silent_packets_and_trims_without_allocating_priming() {
        let mut out = StereoCollector::new(Some(3), Some(4));
        out.set_mp4_trim(usize::MAX - 1, Some(3));
        out.silence(usize::MAX - 2).unwrap();
        assert!(out.left.is_empty());
        assert_eq!(out.take(3).unwrap(), (1, 2));
        out.samples(&[0.25, 0.5], 1);
        out.silence(100).unwrap();
        assert_eq!(out.left, [0.25, 0.5, 0.0]);
        assert_eq!(out.left, out.right);
        assert!(out.finished());

        let mut too_long = StereoCollector::new(Some(2), None);
        assert!(too_long.silence(usize::MAX).is_err());
        assert!(too_long.left.is_empty());
    }

    #[test]
    fn expensive_and_frequent_decodes_survive_a_scan_but_age_out() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/empty_first_block.wv");
        let voice = Arc::new(load(&path).unwrap());
        let bytes = voice.decoded_bytes();
        let mut lib = SampleLibrary::default();
        for (key, ms) in [("slow", 10), ("popular", 0), ("once", 0)] {
            let entry = Decoded::new(voice.clone(), std::time::Duration::from_millis(ms));
            lib.cache.insert(key.into(), Some(entry));
            lib.decoded_order.push_back(key.into());
            lib.decoded_bytes += bytes;
        }
        for _ in 0..10 {
            assert!(Arc::ptr_eq(&lib.get("popular").unwrap(), &voice));
        }
        lib.trim_decodes(2 * bytes);
        assert!(!lib.cache.contains_key("once"));
        lib.trim_decodes(bytes);
        assert!(lib.cache.contains_key("popular"));
        lib.trim_decodes(0);
        assert_eq!(lib.decoded_bytes, 0);
        assert!(lib.cache.is_empty());
        assert_eq!(voice.frames(), 4410);
    }

    /// `tests/data/empty_first_block.wv`: 0.1 s of a 441 Hz sine at 44.1 kHz, mono 16-bit (made with ffmpeg), behind a
    /// first block that holds only a RIFF header, its flags all 0, as in many sample packs' WavPack files.
    #[test]
    fn wavpack_with_an_empty_first_block_decodes() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/empty_first_block.wv");
        let s = load(&path).expect("decodes");
        assert_eq!((s.frames(), s.rate), (4410, 44100));
        let peak = s.left.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(peak > 0.1, "peak {peak}");
        let crossings = s.left.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count();
        assert!((43..=45).contains(&crossings), "{crossings} upward zero crossings");
        assert_eq!(length(&path), Some((4410, 44100)));
    }

    /// `tests/data/quiet_tail.wv`: 0.1 s of a 441 Hz sine at 44.1 kHz, mono 16-bit (made with ffmpeg), then a block of
    /// 0.1 s of silence (magnitude 0) that the WavPack decoder refuses: it stays, as silence.
    #[test]
    fn wavpack_silence_the_decoder_refuses_stays() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/quiet_tail.wv");
        let s = load(&path).expect("decodes");
        assert_eq!((s.frames(), s.rate), (8820, 44100));
        assert!(s.left[..4410].iter().any(|v| v.abs() > 0.1));
        assert!(s.left[4410..].iter().chain(&s.right[4410..]).all(|&v| v == 0.0));
    }

    /// `tests/data/click_sine.mp3` (made with ffmpeg + LAME, 64 kbit/s mono, ID3v2 tag, LAME info frame): 0.3 s at
    /// 44.1 kHz, a 10-frame click of 0.9 at frame 4410, then a 440 Hz sine of 0.25 from frame 8820.
    #[test]
    fn mp3_decodes_in_time_and_level() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/click_sine.mp3");
        assert_eq!(mp3_info_frame(&std::fs::read(&path).unwrap()), Some(1152));
        let s = load(&path).expect("mp3 decodes");
        assert_eq!(s.rate, 44100);
        assert_eq!(s.left, s.right, "mono is duplicated");
        let peak = (0..s.frames()).max_by(|&a, &b| s.left[a].abs().total_cmp(&s.left[b].abs())).unwrap();
        eprintln!("frames {} click at {peak}", s.frames());
        // Every decoded frame plays: the info frame's 1152 frames of silence, then the encoder delay (576) and the
        // decoder's own (529) before the click, and whole MPEG frames to the end.
        assert!(s.left[..1152].iter().all(|&v| v == 0.0));
        assert!((4410 + 1152 + 1105 - 5..4410 + 1152 + 1105 + 10).contains(&peak), "click at {peak}");
        assert_eq!(s.frames() % 1152, 0, "length {}", s.frames());
        assert!(s.frames() >= 1152 + 1105 + 13230, "length {}", s.frames());
        let tail = &s.left[9000 + 2257..12000 + 2257];
        let rms = (tail.iter().map(|v| v * v).sum::<f32>() / tail.len() as f32).sqrt();
        assert!((rms - 0.25 / 2f32.sqrt()).abs() < 0.02, "sine rms {rms}");
    }

    #[test]
    fn streamed_peaks_match_decoded_audio() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
        for name in ["click_sine.mp3", "sine_aac.m4a", "sine_alac.m4a", "empty_first_block.wv", "quiet_tail.wv"] {
            let path = root.join(name);
            let sample = load(&path).unwrap_or_else(|e| panic!("{name}: {e}"));
            let peaks = peaks(&path).unwrap_or_else(|e| panic!("{name}: {e}"));
            let expected: Vec<_> = sample
                .left
                .chunks(WAVEFORM_PEAK_FRAMES)
                .zip(sample.right.chunks(WAVEFORM_PEAK_FRAMES))
                .map(|(left, right)| {
                    left.iter().zip(right).fold((f32::MAX, f32::MIN), |(low, high), (&left, &right)| {
                        (low.min(left.min(right)), high.max(left.max(right)))
                    })
                })
                .collect();
            assert_eq!(peaks.rate, sample.rate, "{name}");
            assert_eq!(peaks.frames, sample.frames(), "{name}");
            assert_eq!(peaks.values, expected, "{name}");
        }
    }

    #[test]
    fn bounded_windows_match_playable_frames_in_each_container() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
        for name in [
            "click_sine.mp3",
            "sine_aac.m4a",
            "sine_alac.m4a",
            "sine_aac_itunes.m4a",
            "empty_first_block.wv",
            "quiet_tail.wv",
        ] {
            let path = root.join(name);
            let full = load(&path).unwrap_or_else(|e| panic!("{name}: {e}"));
            for start in [0, 17, 1151, full.frames() / 2, full.frames().saturating_sub(3), full.frames() + 5] {
                let window = load_window(&path, start, 137).unwrap_or_else(|e| panic!("{name}: {e}"));
                let first = start.min(full.frames());
                let end = first.saturating_add(137).min(full.frames());
                assert_eq!(window.rate, full.rate, "{name}");
                assert_eq!(window.left, full.left[first..end], "{name} at {start}");
                assert_eq!(window.right, full.right[first..end], "{name} at {start}");
            }
        }
    }

    /// `tests/data/sine_*.m4a`: 0.1 s of a 441 Hz sine of 0.5 at 44.1 kHz, mono, in AAC-LC (64 kbit/s) and ALAC
    /// (16-bit), made with ffmpeg (an edit list skips the AAC encoder's 1024 frames of priming) and with macOS's
    /// `afconvert` (`_itunes`: an `iTunSMPB` tag gives 2112 frames of priming and the length). Each decodes to just the
    /// sine, a length the header gives as well.
    #[test]
    fn m4a_aac_and_alac_decode() {
        for name in ["sine_aac.m4a", "sine_alac.m4a", "sine_aac_itunes.m4a", "sine_alac_itunes.m4a"] {
            let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(name);
            let s = load(&path).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!((s.frames(), s.rate), (4410, 44100), "{name}");
            assert_eq!(s.left, s.right, "{name}: mono is duplicated");
            let peak = s.left.iter().fold(0.0f32, |m, v| m.max(v.abs()));
            assert!((0.4..0.6).contains(&peak), "{name}: peak {peak}");
            let crossings = s.left.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count();
            assert!((43..=45).contains(&crossings), "{name}: {crossings} upward zero crossings");
            // In phase with the sine that was encoded: the priming skipped is the encoder's, no more and no less.
            let sine = |i: usize| 0.5 * (std::f32::consts::TAU * 441.0 * i as f32 / 44100.0).sin();
            let err = (500..3900).map(|i| (s.left[i] - sine(i)).powi(2)).sum::<f32>() / 3400.0;
            assert!(err.sqrt() < 0.02, "{name}: rms error {}", err.sqrt());
            assert_eq!(length(&path), Some((4410, 44100)), "{name}");
        }
    }

    /// A kept decode is handed out again; once every holder dropped it, or the file changed, the file is decoded anew.
    #[test]
    fn shared_loads_reuse_a_live_decode() {
        let path = std::env::temp_dir().join(format!("os_engine_shared_{}.wav", std::process::id()));
        crate::wav::write_f32_stereo(&mut std::fs::File::create(&path).unwrap(), 48000, &[0.25; 960]).unwrap();
        let a = load_shared(&path).unwrap();
        let b = load_shared(&path).unwrap();
        assert!(Arc::ptr_eq(&a, &b), "the live decode is shared");
        drop((a, b));
        let c = load_shared(&path).unwrap();
        crate::wav::write_f32_stereo(&mut std::fs::File::create(&path).unwrap(), 48000, &[0.5; 1920]).unwrap();
        let d = load_shared(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert!(!Arc::ptr_eq(&c, &d), "a changed file is decoded again");
        assert_eq!(d.frames(), 960);
    }

    // spec: ui/settings-choices.md "Advanced: Fast sample preview, Auto keep long audio on disk, Threaded project
    // sample loading (2026-10-16)"
    /// A file's length is its frames and their rate, from the header (16-bit mono at 22.05 kHz, float stereo at
    /// 96 kHz) or by decoding it (the MP3); a file that can't be read has none.
    #[test]
    fn lengths_in_frames_and_rate() {
        let dir = std::env::temp_dir();
        let mono = dir.join(format!("os_engine_length_mono_{}.wav", std::process::id()));
        let mut fmt = vec![1, 0, 1, 0];
        fmt.extend(22050u32.to_le_bytes());
        fmt.extend(44100u32.to_le_bytes());
        fmt.extend([2, 0, 16, 0]);
        let mut body = b"WAVE".to_vec();
        body.extend(chunk(b"fmt ", &fmt));
        body.extend(chunk(b"data", &vec![0; 2 * 661_500]));
        let mut b = b"RIFF".to_vec();
        b.extend((body.len() as u32).to_le_bytes());
        b.extend(body);
        std::fs::write(&mono, b).unwrap();
        assert_eq!(length(&mono), Some((661_500, 22050)), "30 s at 22.05 kHz");
        let stereo = dir.join(format!("os_engine_length_stereo_{}.wav", std::process::id()));
        crate::wav::write_f32_stereo(&mut std::fs::File::create(&stereo).unwrap(), 96000, &vec![0.1; 2 * 96_000])
            .unwrap();
        assert_eq!(length(&stereo), Some((96_000, 96000)), "1 s at 96 kHz");
        for p in [mono, stereo] {
            let _ = std::fs::remove_file(p);
        }
        let mp3 = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/click_sine.mp3");
        let (frames, rate) = length(&mp3).expect("the mp3's length");
        assert_eq!(rate, 44100);
        assert!((13230..=13230 + 2 * 1152).contains(&frames), "about 0.3 s: {frames}");
        assert_eq!(length(Path::new("Z:/no such folder/none.wav")), None);
    }

    /// A RIFF chunk: id, little-endian length, body, a pad byte after an odd length.
    fn chunk(id: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut c = id.to_vec();
        c.extend((body.len() as u32).to_le_bytes());
        c.extend(body);
        if body.len() % 2 == 1 {
            c.push(0);
        }
        c
    }

    /// A WAV of 4 silent 16-bit mono frames with `extra` chunks before `data`.
    fn wav(extra: &[Vec<u8>]) -> Vec<u8> {
        let mut fmt = vec![1, 0, 1, 0];
        fmt.extend(44100u32.to_le_bytes());
        fmt.extend(88200u32.to_le_bytes());
        fmt.extend([2, 0, 16, 0]);
        let mut body = b"WAVE".to_vec();
        body.extend(chunk(b"fmt ", &fmt));
        extra.iter().for_each(|c| body.extend(c));
        body.extend(chunk(b"data", &[0; 8]));
        let mut b = b"RIFF".to_vec();
        b.extend((body.len() as u32).to_le_bytes());
        b.extend(body);
        b
    }

    /// `smpl` with MIDI unity note `note`: manufacturer, product, sample period, unity note, pitch fraction, SMPTE
    /// format and offset, no loops, no sampler data.
    fn smpl(note: u32) -> Vec<u8> {
        let mut b = Vec::new();
        for v in [0, 0, 22675, note, 0, 0, 0, 0, 0] {
            b.extend(u32::to_le_bytes(v));
        }
        chunk(b"smpl", &b)
    }

    /// `acid` with `beats` beats: flags (root note set), root note, two unused fields, beats, meter 4/4, tempo.
    fn acid(beats: u32, root: u16, bpm: f32) -> Vec<u8> {
        acid_flags(2, beats, root, bpm)
    }

    fn acid_flags(flags: u32, beats: u32, root: u16, bpm: f32) -> Vec<u8> {
        let mut b = flags.to_le_bytes().to_vec();
        b.extend(root.to_le_bytes());
        b.extend(0x8000u16.to_le_bytes());
        b.extend(0f32.to_le_bytes());
        b.extend(beats.to_le_bytes());
        b.extend(4u16.to_le_bytes());
        b.extend(4u16.to_le_bytes());
        b.extend(bpm.to_le_bytes());
        chunk(b"acid", &b)
    }

    fn tags(b: Vec<u8>) -> Option<WavTags> {
        tags_of(std::io::Cursor::new(b))
    }

    /// The chunk combinations of the measured table (spec: ui/settings-choices.md "Advanced: Read sample root note and
    /// Read sample tempo information"), each read back.
    #[test]
    fn wav_tags_read_the_sampler_and_loop_chunks() {
        let none = WavTags::default();
        assert_eq!(tags(wav(&[])), Some(none), "no chunks");
        assert_eq!(tags(wav(&[smpl(72)])), Some(WavTags { unity_note: Some(72), beats: None }));
        assert_eq!(
            tags(wav(&[acid(4, 64, 120.0)])),
            Some(WavTags { unity_note: None, beats: Some(4) }),
            "acid's root is not read"
        );
        assert_eq!(tags(wav(&[smpl(67), acid(4, 60, 95.0)])), Some(WavTags { unity_note: Some(67), beats: Some(4) }));
        assert_eq!(
            tags(wav(&[acid(8, 60, 120.0)])),
            Some(WavTags { unity_note: None, beats: Some(8) }),
            "the tempo is not used"
        );
        // After `data`, and behind an odd-length chunk with its pad byte.
        let mut b = wav(&[chunk(b"LIST", b"INFOx")]);
        let extra = [smpl(48), acid(16, 0, 0.0)].concat();
        b.extend(&extra);
        let riff = (b.len() - 8) as u32;
        b[4..8].copy_from_slice(&riff.to_le_bytes());
        assert_eq!(tags(b), Some(WavTags { unity_note: Some(48), beats: Some(16) }));
        // Unusable values count as no chunk: 0 beats, a unity note above 127; a body too short is skipped.
        assert_eq!(tags(wav(&[acid(0, 60, 120.0), smpl(200)])), Some(none));
        assert_eq!(tags(wav(&[chunk(b"smpl", &[0; 12])])), Some(none));
        // A one-shot (flags bit 0) has no length to fit: its beats are not read (user report 2026-10-19: short
        // one-shots stretched to a beat sounded like a feedback loop on every hit).
        assert_eq!(tags(wav(&[acid_flags(1, 4, 60, 120.0)])), Some(none));
        assert_eq!(tags(wav(&[acid_flags(0x13, 2, 60, 120.0)])), Some(none));
        assert_eq!(tags(wav(&[acid_flags(0, 2, 60, 120.0)])).unwrap().beats, Some(2));
        // The first chunk of each kind counts.
        assert_eq!(tags(wav(&[smpl(50), smpl(70)])).unwrap().unity_note, Some(50));
        // Not a WAV.
        assert_eq!(tags(b"fLaC\0\0\0\x22".to_vec()), None);
        assert_eq!(tags(b"RIFF".to_vec()), None);
        // A cut-off file keeps what it read before the cut.
        let mut b = wav(&[smpl(61), acid(2, 0, 0.0)]);
        b.truncate(b.len() - 20);
        assert_eq!(tags(b).unwrap().unity_note, Some(61));
        // From a file; a missing file has none.
        let path = std::env::temp_dir().join(format!("os_engine_wav_tags_{}.wav", std::process::id()));
        std::fs::write(&path, wav(&[smpl(67), acid(4, 60, 95.0)])).unwrap();
        assert_eq!(wav_tags(&path), WavTags { unity_note: Some(67), beats: Some(4) });
        let _ = std::fs::remove_file(&path);
        assert_eq!(wav_tags(&path), none);
    }

    /// FL writes a file in the user's folder as `%USERPROFILE%\...`: the placeholder is read from the environment; an
    /// unknown one is kept as written.
    #[test]
    fn environment_placeholders_are_read() {
        let (name, home) =
            if cfg!(windows) { ("USERPROFILE", std::env::var("USERPROFILE")) } else { ("HOME", std::env::var("HOME")) };
        let home = home.expect("a home folder");
        assert_eq!(expand_env(&format!(r"%{name}%\Downloads\kik.wav")), format!(r"{home}\Downloads\kik.wav"));
        assert_eq!(expand_env(r"%NO_SUCH_VARIABLE_HERE%\a.wav"), r"%NO_SUCH_VARIABLE_HERE%\a.wav");
        assert_eq!(expand_env(r"C:\50% off\a.wav"), r"C:\50% off\a.wav");
        #[cfg(windows)]
        {
            let dir = std::env::temp_dir();
            let file = format!("os_engine_env_{}.wav", std::process::id());
            std::fs::write(dir.join(&file), wav(&[])).unwrap();
            let var = if std::env::var("TEMP").is_ok_and(|t| dir.starts_with(&t)) { "TEMP" } else { "TMP" };
            let lib = SampleLibrary::new(None);
            let got = lib.resolve(&format!(r"%{var}%\{file}")).unwrap();
            assert!(got.exists(), "{got:?}");
            let _ = std::fs::remove_file(dir.join(&file));
        }
    }

    /// Sample paths are matched without regard to case, placeholders included, and take either slash (spec:
    /// flp/layouts.md "Older files", flp/sample-paths.md); a changed install folder finds its samples again.
    #[test]
    fn sample_paths_ignore_case() {
        let root = std::env::temp_dir().join(format!("os_engine_case_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (one, two) = (root.join("FL One"), root.join("FL Two"));
        for d in [&one, &two] {
            std::fs::create_dir_all(d.join("Data").join("Patches").join("Packs")).unwrap();
            std::fs::write(d.join("Data").join("Patches").join("Packs").join("Kick.WAV"), wav(&[])).unwrap();
        }
        let file = one.join("Data").join("Patches").join("Packs").join("Kick.WAV");
        // Each part found as it is on disk, the exact name first.
        let asked = one.join("data").join("PATCHES").join("packs").join("kick.wav");
        let tail = Path::new("FL One").join("Data").join("Patches").join("Packs").join("Kick.WAV");
        assert!(match_case(&asked).is_some_and(|p| p.ends_with(&tail)), "{:?}", match_case(&asked));
        assert_eq!(match_case(&one.join("Data").join("nothing.wav")), None);
        let mut lib = SampleLibrary::new(Some(one.clone()));
        for path in [
            r"%FLStudioFactoryData%\Data\Patches\Packs\Kick.wav",
            r"%flstudiofactorydata%\data\patches\packs\KICK.WAV",
            "%FLStudioFactoryData%/Data/Patches/Packs/Kick.WAV",
            r"%FLSTUDIODATA%\Patches\packs\kick.wav",
        ] {
            assert!(SampleLibrary::has_placeholder(path), "{path}");
            assert!(lib.resolve(path).is_some_and(|p| p.is_file()), "{path}");
        }
        assert!(!SampleLibrary::has_placeholder(&file.to_string_lossy()));
        let asked = asked.to_string_lossy().into_owned();
        assert!(lib.resolve(&asked).is_some_and(|p| p.is_file()), "an absolute path too");
        // A missing file keeps the path as written, for the message that names it.
        assert_eq!(lib.resolve("%FLStudioFactoryData%/Data/x.wav"), Some(one.join("Data").join("x.wav")));
        // Another install folder: the placeholders' samples are looked for there, the other paths stay cached.
        let placeholder = r"%FLStudioFactoryData%\Data\Patches\Packs\Kick.wav";
        let first = lib.get(placeholder).unwrap();
        let direct = lib.get(&asked).unwrap();
        lib.set_factory_dir(Some(two.clone()));
        assert_eq!(
            lib.resolve(placeholder).and_then(|p| p.parent().map(Path::to_path_buf)),
            Some(two.join("Data").join("Patches").join("Packs"))
        );
        assert!(Arc::ptr_eq(&lib.get(&asked).unwrap(), &direct), "kept");
        assert!(lib.get(placeholder).is_some());
        assert!(lib.cache.contains_key(placeholder));
        lib.set_factory_dir(None);
        assert!(
            lib.get(placeholder).is_none() && lib.failures.iter().any(|(k, _)| k == placeholder),
            "no folder: not found"
        );
        drop(first);
        let _ = std::fs::remove_dir_all(&root);
    }
}
