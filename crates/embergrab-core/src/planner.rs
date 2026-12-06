//! EmberGrab's format planner.
//!
//! Turns a user's choice ("1080p MP4", "MP3 192 kbps", "smallest") into an exact
//! download plan: which streams to fetch, how they're merged, whether a
//! conversion is needed (and whether it costs quality), and how big the result
//! will roughly be. The UI shows the plan *before* anything is downloaded so
//! there are no surprise re-encodes.

use crate::media::{AudioCodec, AudioFormat, Container, MediaFormat, MediaInfo, VideoCodec};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum OutputKind {
    /// Video with audio.
    Video,
    /// Video stream without audio.
    VideoOnly,
    /// Audio only.
    Audio,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum VideoQuality {
    Best,
    Smallest,
    /// Exact quality ("p" value). For constraint plans: at most this.
    P(u32),
}

impl VideoQuality {
    pub fn label(self) -> String {
        match self {
            Self::Best => "Best".into(),
            Self::Smallest => "Smallest".into(),
            Self::P(p) => quality_label(p),
        }
    }
}

/// "1080p", "4K", "8K".
pub fn quality_label(p: u32) -> String {
    match p {
        4320.. => format!("8K ({p}p)"),
        2160..4320 => format!("4K ({p}p)"),
        1440..2160 => format!("{p}p (2K)"),
        _ => format!("{p}p"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AudioQuality {
    Best,
    Smallest,
    /// Target bitrate in kbit/s for lossy encodes.
    Kbps(u32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SubtitleFormat {
    Original,
    Srt,
    Vtt,
    Ass,
}

impl SubtitleFormat {
    pub fn label(self) -> &'static str {
        match self {
            Self::Original => "Original",
            Self::Srt => "SRT",
            Self::Vtt => "VTT",
            Self::Ass => "ASS",
        }
    }
    pub fn convert_arg(self) -> Option<&'static str> {
        match self {
            Self::Original => None,
            Self::Srt => Some("srt"),
            Self::Vtt => Some("vtt"),
            Self::Ass => Some("ass"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubtitleChoice {
    /// Language codes to fetch (as listed by the source).
    pub langs: Vec<String>,
    pub format: SubtitleFormat,
    /// Embed into the video file (where the container supports it).
    pub embed: bool,
    /// Keep separate subtitle files next to the media.
    pub keep_files: bool,
}

impl Default for SubtitleChoice {
    fn default() -> Self {
        Self {
            langs: Vec::new(),
            format: SubtitleFormat::Srt,
            embed: false,
            keep_files: true,
        }
    }
}

/// What the user asked for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Selection {
    pub kind: OutputKind,
    pub video_quality: VideoQuality,
    pub container: Container,
    pub audio_format: AudioFormat,
    pub audio_quality: AudioQuality,
    /// Preferred audio-track language for multi-language sources.
    pub audio_language: Option<String>,
    pub subtitles: SubtitleChoice,
    pub embed_metadata: bool,
    pub embed_thumbnail: bool,
}

impl Default for Selection {
    fn default() -> Self {
        Self {
            kind: OutputKind::Video,
            video_quality: VideoQuality::Best,
            container: Container::Mp4,
            audio_format: AudioFormat::Mp3,
            audio_quality: AudioQuality::Kbps(192),
            audio_language: None,
            subtitles: SubtitleChoice::default(),
            embed_metadata: true,
            embed_thumbnail: true,
        }
    }
}

/// How the downloaded file must be post-processed by EmberGrab's converter.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Conversion {
    /// Nothing to do: the download is already the final file.
    None,
    /// Put the streams into `container`; copy compatible streams, encode the rest.
    Video { container: Container, video_only: bool },
    /// Extract/convert audio. `bitrate_kbps` applies to lossy encodes.
    Audio {
        format: AudioFormat,
        bitrate_kbps: Option<u32>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum QualityImpact {
    /// Streams are copied as-is.
    Lossless,
    /// Some stream is re-encoded with a lossy codec.
    Reencode,
    /// Lossy source stored in a lossless/uncompressed format: no further loss, larger file.
    LosslessFromLossy,
}

/// A summary of one chosen stream, for display.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StreamChoice {
    pub format_id: String,
    pub description: String,
}

/// The plan EmberGrab will execute.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Plan {
    /// yt-dlp `-f` selector (exact IDs with a constraint fallback).
    pub format_selector: String,
    /// yt-dlp `--merge-output-format`, when merging separate streams.
    pub merge_format: Option<String>,
    pub video: Option<StreamChoice>,
    pub audio: Option<StreamChoice>,
    pub conversion: Conversion,
    pub impact: QualityImpact,
    /// Extension of the final file.
    pub final_ext: String,
    pub estimated_size: Option<u64>,
    /// Plain-language notes shown before downloading (conversion warnings etc.).
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PlanError {
    #[error("This media is DRM-protected. EmberGrab does not circumvent DRM.")]
    DrmOnly,
    #[error("No downloadable video streams were found.")]
    NoVideo,
    #[error("No downloadable audio streams were found.")]
    NoAudio,
    #[error("Live streams can't be downloaded yet.")]
    Live,
}

// ---------------------------------------------------------------------------
// Exact plans (single analysed media)
// ---------------------------------------------------------------------------

fn video_rank(f: &MediaFormat, container: Container) -> usize {
    let pref = container.video_preference();
    f.video_codec()
        .and_then(|c| pref.iter().position(|p| *p == c))
        .unwrap_or(pref.len())
}

fn audio_rank(codec: Option<AudioCodec>, pref: &[AudioCodec]) -> usize {
    codec
        .and_then(|c| pref.iter().position(|p| *p == c))
        .unwrap_or(pref.len())
}

fn bitrate(f: &MediaFormat) -> f32 {
    f.tbr.or(f.vbr).or(f.abr).unwrap_or(0.0)
}

/// Picks the video stream. Prefers separate video streams (best quality), then
/// container-compatible codecs, then SDR, then frame rate, then bitrate.
fn pick_video(info: &MediaInfo, q: VideoQuality, container: Container) -> Option<&MediaFormat> {
    let candidates: Vec<&MediaFormat> = info.usable_formats().filter(|f| f.has_video()).collect();
    if candidates.is_empty() {
        return None;
    }
    let qualities: Vec<u32> = candidates.iter().filter_map(|f| f.quality_p()).collect();
    let target_p: Option<u32> = match q {
        VideoQuality::Best => qualities.iter().copied().max(),
        VideoQuality::Smallest => qualities.iter().copied().min(),
        VideoQuality::P(p) => {
            // exact if present, else the closest below, else the smallest above
            qualities
                .iter()
                .copied()
                .filter(|x| *x <= p)
                .max()
                .or_else(|| qualities.iter().copied().min())
        }
    };
    let pool: Vec<&MediaFormat> = match target_p {
        Some(p) => candidates
            .iter()
            .copied()
            .filter(|f| f.quality_p() == Some(p))
            .collect(),
        None => candidates.clone(),
    };
    let smallest = q == VideoQuality::Smallest;
    pool.into_iter().min_by(|a, b| {
        let key = |f: &MediaFormat| {
            (
                // separate video stream first (muxed are usually lower quality), unless video-only
                // is impossible — handled by caller
                f.has_audio() as u8,
                video_rank(f, container),
                f.is_hdr() as u8,
            )
        };
        key(a).cmp(&key(b)).then_with(|| {
            let fa = a.fps.unwrap_or(0.0);
            let fb = b.fps.unwrap_or(0.0);
            let (ba, bb) = (bitrate(a), bitrate(b));
            if smallest {
                fa.total_cmp(&fb).then(ba.total_cmp(&bb))
            } else {
                fb.total_cmp(&fa).then(bb.total_cmp(&ba))
            }
        })
    })
}

fn pick_audio<'a>(
    info: &'a MediaInfo,
    pref: &[AudioCodec],
    quality: AudioQuality,
    language: Option<&str>,
) -> Option<&'a MediaFormat> {
    let mut pool: Vec<&MediaFormat> = info
        .usable_formats()
        .filter(|f| f.has_audio() && !f.has_video())
        .collect();
    if let Some(lang) = language {
        let matching: Vec<&MediaFormat> = pool
            .iter()
            .copied()
            .filter(|f| f.language.as_deref() == Some(lang))
            .collect();
        if !matching.is_empty() {
            pool = matching;
        }
    } else {
        // Original track first: highest language_preference.
        if let Some(max) = pool.iter().filter_map(|f| f.language_preference).max() {
            pool.retain(|f| {
                f.language_preference.unwrap_or(i32::MIN) == max || f.language_preference.is_none()
            });
        }
    }
    let smallest = quality == AudioQuality::Smallest;
    pool.into_iter().min_by(|a, b| {
        let ra = audio_rank(a.audio_codec(), pref);
        let rb = audio_rank(b.audio_codec(), pref);
        let (ba, bb) = (a.abr.or(a.tbr).unwrap_or(0.0), b.abr.or(b.tbr).unwrap_or(0.0));
        if smallest {
            ba.total_cmp(&bb).then(ra.cmp(&rb))
        } else {
            // Within ~10% bitrate prefer the container-friendly codec; otherwise higher bitrate wins.
            if ra != rb && (ba - bb).abs() <= 0.1 * ba.max(bb) {
                ra.cmp(&rb)
            } else {
                bb.total_cmp(&ba).then(ra.cmp(&rb))
            }
        }
    })
}

fn describe_video(f: &MediaFormat) -> String {
    let mut parts = Vec::new();
    if let Some(p) = f.quality_p() {
        parts.push(quality_label(p));
    }
    if let Some(fps) = f.fps.filter(|x| *x > 0.0) {
        parts.push(format!("{} fps", fps.round() as u32));
    }
    if let Some(c) = f.video_codec().filter(|c| *c != VideoCodec::Other) {
        parts.push(c.label().into());
    }
    if f.is_hdr() {
        parts.push(f.dynamic_range.clone().unwrap_or_else(|| "HDR".into()));
    }
    if parts.is_empty() {
        parts.push(f.ext.to_uppercase());
    }
    parts.join(" · ")
}

fn describe_audio(f: &MediaFormat) -> String {
    let mut parts = Vec::new();
    if let Some(c) = f.audio_codec().filter(|c| *c != AudioCodec::Other) {
        parts.push(c.label().to_string());
    }
    if let Some(abr) = f.abr.filter(|x| *x > 0.0) {
        parts.push(format!("{} kbps", abr.round() as u32));
    }
    if let Some(l) = &f.language {
        parts.push(l.clone());
    }
    if parts.is_empty() {
        parts.push(f.ext.to_uppercase());
    }
    parts.join(" · ")
}

/// Builds the exact plan for an analysed item.
pub fn plan(info: &MediaInfo, sel: &Selection) -> Result<Plan, PlanError> {
    if info.is_live {
        return Err(PlanError::Live);
    }
    if info.has_drm_only() {
        return Err(PlanError::DrmOnly);
    }
    match sel.kind {
        OutputKind::Audio => plan_audio(info, sel),
        OutputKind::Video | OutputKind::VideoOnly => plan_video(info, sel),
    }
}

fn plan_video(info: &MediaInfo, sel: &Selection) -> Result<Plan, PlanError> {
    let container = sel.container;
    let video_only = sel.kind == OutputKind::VideoOnly;
    let v = pick_video(info, sel.video_quality, container).ok_or(PlanError::NoVideo)?;
    let mut notes = Vec::new();
    let duration = info.duration;

    let a = if video_only || v.has_audio() {
        None
    } else {
        let a = pick_audio(
            info,
            container.audio_preference(),
            AudioQuality::Best,
            sel.audio_language.as_deref(),
        );
        if a.is_none() {
            notes.push(
                "No separate audio stream is offered for this quality; the video may be silent.".into(),
            );
        }
        a
    };

    let vcodec = v.video_codec();
    let acodec = a
        .and_then(|a| a.audio_codec())
        .or_else(|| v.audio_codec().filter(|_| !video_only));
    let video_fits = vcodec.is_some_and(|c| c != VideoCodec::Other && container.accepts_video(c));
    let audio_fits =
        video_only || acodec.is_none_or(|c| c != AudioCodec::Other && container.accepts_audio(c));
    let codecs_unknown = vcodec == Some(VideoCodec::Other) || acodec == Some(AudioCodec::Other);

    let mut impact = QualityImpact::Lossless;
    if !video_fits && !codecs_unknown {
        impact = QualityImpact::Reencode;
        notes.push(format!(
            "{} video can't be stored in {} without converting. EmberGrab will re-encode it — slower, and slightly lower quality. Choose MKV to keep the original.",
            vcodec.map(|c| c.label()).unwrap_or("This"),
            container.label()
        ));
    } else if !audio_fits && !codecs_unknown {
        impact = QualityImpact::Reencode;
        notes.push(format!(
            "The audio ({}) will be converted to fit {}; the video is copied untouched.",
            acodec.map(|c| c.label()).unwrap_or("unknown"),
            container.label()
        ));
    } else if codecs_unknown {
        notes.push("The source doesn't report its codecs. EmberGrab will check the file after downloading and only convert if needed.".into());
    }
    if v.is_hdr() && matches!(container, Container::Mp4 | Container::Mov) {
        notes.push("HDR video may look washed out in players without HDR support.".into());
    }

    let (selector, merge_format) = match a {
        Some(a) => {
            let fallback = fallback_video_selector(sel.video_quality, container, video_only);
            let merge = if video_fits && audio_fits {
                container.ext()
            } else {
                "mkv"
            };
            (format!("{}+{}/{fallback}", v.id, a.id), Some(merge.to_string()))
        }
        None => {
            let fallback = fallback_video_selector(sel.video_quality, container, video_only);
            (format!("{}/{fallback}", v.id), None)
        }
    };

    // Conversion is needed when the downloaded container differs from the target
    // or when the codecs don't fit — the converter copies whatever it can.
    let downloaded_ext = merge_format.clone().unwrap_or_else(|| v.ext.clone());
    let needs_conversion = downloaded_ext != container.ext()
        || !video_fits
        || !audio_fits
        || codecs_unknown
        || (video_only && v.has_audio());
    let conversion = if needs_conversion {
        Conversion::Video {
            container,
            video_only,
        }
    } else {
        Conversion::None
    };

    let size = match (v.size_estimate(duration), a.map(|a| a.size_estimate(duration))) {
        (Some(vs), Some(Some(asz))) => Some(vs + asz),
        (Some(vs), None) => Some(vs),
        _ => None,
    };
    let size = if impact == QualityImpact::Reencode && !video_fits {
        None
    } else {
        size
    };

    if !sel.subtitles.langs.is_empty() && sel.subtitles.embed && container.subtitle_codec().is_none() {
        notes.push(format!(
            "{} can't hold subtitles; they'll be saved as separate files.",
            container.label()
        ));
    }

    Ok(Plan {
        format_selector: selector,
        merge_format,
        video: Some(StreamChoice {
            format_id: v.id.clone(),
            description: describe_video(v),
        }),
        audio: a.map(|a| StreamChoice {
            format_id: a.id.clone(),
            description: describe_audio(a),
        }),
        conversion,
        impact,
        final_ext: container.ext().into(),
        estimated_size: size,
        notes,
    })
}

fn plan_audio(info: &MediaInfo, sel: &Selection) -> Result<Plan, PlanError> {
    let target = sel.audio_format;
    let pref: Vec<AudioCodec> = match target.codec() {
        Some(c) if !target.is_lossless() => vec![c, AudioCodec::Aac, AudioCodec::Opus],
        // Lossless targets and "Original": highest quality source regardless of codec.
        _ => vec![],
    };
    let a = pick_audio(info, &pref, sel.audio_quality, sel.audio_language.as_deref());
    let mut notes = Vec::new();
    // Fall back to a muxed (video+audio) stream when the site has no audio-only streams.
    let (chosen, from_muxed) = match a {
        Some(a) => (a, false),
        None => {
            let muxed = info
                .usable_formats()
                .filter(|f| f.has_audio())
                .min_by(|x, y| {
                    x.quality_p()
                        .unwrap_or(0)
                        .cmp(&y.quality_p().unwrap_or(0))
                        .then(bitrate(x).total_cmp(&bitrate(y)))
                })
                .ok_or(PlanError::NoAudio)?;
            notes.push("This source has no audio-only stream, so EmberGrab downloads the smallest video and extracts its audio.".into());
            (muxed, true)
        }
    };
    let src_codec = chosen.audio_codec();
    let bitrate_kbps = match (target.has_bitrate(), sel.audio_quality) {
        (true, AudioQuality::Kbps(k)) => Some(k.clamp(32, 512)),
        (true, AudioQuality::Smallest) => Some(96),
        (true, AudioQuality::Best) => None,
        (false, _) => None,
    };

    let (conversion, impact, final_ext) = match target {
        AudioFormat::Original => {
            // Keep the codec; only remux out of a video container if needed.
            let ext = original_audio_ext(src_codec, &chosen.ext);
            let conv = if from_muxed || ext != chosen.ext {
                Conversion::Audio {
                    format: AudioFormat::Original,
                    bitrate_kbps: None,
                }
            } else {
                Conversion::None
            };
            (conv, QualityImpact::Lossless, ext)
        }
        t => {
            let same_codec = src_codec.is_some() && src_codec == t.codec();
            // Copy only when codecs match and no specific bitrate was requested
            // (or the source already is at/below it).
            let bitrate_ok = match bitrate_kbps {
                None => true,
                Some(k) => chosen.abr.is_some_and(|abr| abr <= k as f32 * 1.1),
            };
            let impact = if same_codec && bitrate_ok {
                QualityImpact::Lossless
            } else if t.is_lossless() {
                if src_codec.is_some_and(|c| c.is_lossless()) {
                    QualityImpact::Lossless
                } else {
                    QualityImpact::LosslessFromLossy
                }
            } else {
                QualityImpact::Reencode
            };
            match impact {
                QualityImpact::Reencode => notes.push(format!(
                    "The source audio is {}; converting to {} re-encodes it, which slightly lowers quality. Choose \"Original\" to keep it untouched.",
                    src_codec.map(|c| c.label()).unwrap_or("in another format"),
                    t.label()
                )),
                QualityImpact::LosslessFromLossy => notes.push(format!(
                    "{} is lossless, but it can't restore quality the source ({}) already lost. The file will be much larger.",
                    t.label(),
                    src_codec.map(|c| c.label()).unwrap_or("lossy")
                )),
                QualityImpact::Lossless => {}
            }
            (
                Conversion::Audio {
                    format: t,
                    bitrate_kbps: if impact == QualityImpact::Reencode {
                        bitrate_kbps
                    } else {
                        None
                    },
                },
                impact,
                t.ext().unwrap_or("m4a").to_string(),
            )
        }
    };
    if sel.embed_thumbnail && !target.supports_cover() && target != AudioFormat::Original {
        notes.push(format!(
            "{} files can't hold cover art; it won't be embedded.",
            target.label()
        ));
    }

    let duration = info.duration;
    let estimated_size = match (&conversion, impact) {
        (
            Conversion::Audio {
                bitrate_kbps: Some(k),
                ..
            },
            QualityImpact::Reencode,
        ) => duration.map(|d| (*k as f64 * 1000.0 / 8.0 * d) as u64),
        (
            Conversion::Audio {
                format: AudioFormat::Wav,
                ..
            },
            _,
        ) => duration.map(|d| (d * 44_100.0 * 4.0) as u64),
        (
            Conversion::Audio {
                format: AudioFormat::Flac,
                ..
            },
            _,
        ) => duration.map(|d| (d * 44_100.0 * 4.0 * 0.6) as u64),
        (
            Conversion::Audio {
                format: AudioFormat::Mp3,
                bitrate_kbps: None,
            },
            QualityImpact::Reencode,
        ) => duration.map(|d| (320.0 * 1000.0 / 8.0 * d) as u64),
        _ if !from_muxed => chosen.size_estimate(duration),
        _ => None,
    };

    let fallback = match target.codec() {
        Some(AudioCodec::Aac) | Some(AudioCodec::Mp3) => "ba[ext=m4a]/ba/b",
        Some(AudioCodec::Opus) => "ba[acodec=opus]/ba/b",
        _ => "ba/b",
    };
    Ok(Plan {
        format_selector: format!("{}/{fallback}", chosen.id),
        merge_format: None,
        video: None,
        audio: Some(StreamChoice {
            format_id: chosen.id.clone(),
            description: describe_audio(chosen),
        }),
        conversion,
        impact,
        final_ext,
        estimated_size,
        notes,
    })
}

/// Natural file extension for an audio codec when keeping it as-is.
pub fn original_audio_ext(codec: Option<AudioCodec>, source_ext: &str) -> String {
    match codec {
        Some(AudioCodec::Aac) | Some(AudioCodec::Alac) => "m4a".into(),
        Some(AudioCodec::Opus) => "opus".into(),
        Some(AudioCodec::Vorbis) => "ogg".into(),
        Some(AudioCodec::Mp3) => "mp3".into(),
        Some(AudioCodec::Flac) => "flac".into(),
        Some(AudioCodec::Pcm) => "wav".into(),
        Some(AudioCodec::Ac3) => "ac3".into(),
        Some(AudioCodec::Eac3) => "eac3".into(),
        _ => match source_ext {
            "mp3" | "m4a" | "opus" | "ogg" | "flac" | "wav" | "aac" => source_ext.into(),
            _ => "mka".into(),
        },
    }
}

// ---------------------------------------------------------------------------
// Constraint plans (playlist items, batch presets — no per-item analysis)
// ---------------------------------------------------------------------------

fn fallback_video_selector(q: VideoQuality, container: Container, video_only: bool) -> String {
    let h = match q {
        VideoQuality::P(p) => format!("[height<={p}]"),
        _ => String::new(),
    };
    if q == VideoQuality::Smallest {
        return if video_only {
            "wv*/w".into()
        } else {
            "wv*+wa/w".into()
        };
    }
    let (vext, aext) = match container {
        Container::Mp4 | Container::Mov => ("[ext=mp4]", "[ext=m4a]"),
        Container::Webm => ("[ext=webm]", "[ext=webm]"),
        Container::Mkv | Container::Avi => ("", ""),
    };
    let alternatives: Vec<String> = if video_only {
        vec![
            format!("bv{h}{vext}"),
            format!("bv{h}"),
            format!("bv*{h}"),
            format!("b{h}"),
            "b".into(),
        ]
    } else {
        vec![
            format!("bv*{h}{vext}+ba{aext}"),
            format!("bv*{h}+ba"),
            format!("b{h}"),
            "bv*+ba".into(),
            "b".into(),
        ]
    };
    let mut out: Vec<String> = Vec::with_capacity(alternatives.len());
    for a in alternatives {
        if !out.contains(&a) {
            out.push(a);
        }
    }
    out.join("/")
}

/// A plan for an item that hasn't been analysed individually (playlist entries,
/// batch presets). Uses selectors instead of exact IDs; the converter decides
/// copy vs. encode after probing the real file.
pub fn constraint_plan(sel: &Selection) -> Plan {
    match sel.kind {
        OutputKind::Audio => {
            let fallback = match sel.audio_format.codec() {
                Some(AudioCodec::Aac) | Some(AudioCodec::Mp3) => "ba[ext=m4a]/ba/b",
                Some(AudioCodec::Opus) => "ba[acodec=opus]/ba/b",
                _ => "ba/b",
            };
            let bitrate_kbps = match (sel.audio_format.has_bitrate(), sel.audio_quality) {
                (true, AudioQuality::Kbps(k)) => Some(k.clamp(32, 512)),
                (true, AudioQuality::Smallest) => Some(96),
                _ => None,
            };
            Plan {
                format_selector: if sel.audio_quality == AudioQuality::Smallest {
                    "wa/w".into()
                } else {
                    fallback.into()
                },
                merge_format: None,
                video: None,
                audio: None,
                conversion: Conversion::Audio {
                    format: sel.audio_format,
                    bitrate_kbps,
                },
                impact: if sel.audio_format == AudioFormat::Original {
                    QualityImpact::Lossless
                } else {
                    QualityImpact::Reencode
                },
                final_ext: sel.audio_format.ext().unwrap_or("m4a").into(),
                estimated_size: None,
                notes: Vec::new(),
            }
        }
        OutputKind::Video | OutputKind::VideoOnly => {
            let video_only = sel.kind == OutputKind::VideoOnly;
            Plan {
                format_selector: fallback_video_selector(sel.video_quality, sel.container, video_only),
                merge_format: (!video_only).then(|| "mkv".to_string()),
                video: None,
                audio: None,
                conversion: Conversion::Video {
                    container: sel.container,
                    video_only,
                },
                impact: QualityImpact::Lossless,
                final_ext: sel.container.ext().into(),
                estimated_size: None,
                notes: Vec::new(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::Analysis;
    use crate::ytdlp::parse_analysis;

    fn bunny() -> MediaInfo {
        match parse_analysis(include_str!("../tests/fixtures/ytdlp_video.json")).expect("fixture") {
            Analysis::Media(m) => *m,
            Analysis::Playlist(_) => panic!("fixture is a video"),
        }
    }

    fn sel(kind: OutputKind, q: VideoQuality, c: Container) -> Selection {
        Selection {
            kind,
            video_quality: q,
            container: c,
            ..Selection::default()
        }
    }

    #[test]
    fn best_mp4_prefers_compatible_codec_at_top_quality() {
        let p = plan(
            &bunny(),
            &sel(OutputKind::Video, VideoQuality::Best, Container::Mp4),
        )
        .expect("plan");
        // 2160p: AV1 (mp4-compatible, preferred over VP9 for MP4)
        assert_eq!(p.video.as_ref().map(|v| v.format_id.as_str()), Some("401"));
        assert_eq!(p.audio.as_ref().map(|a| a.format_id.as_str()), Some("140"));
        assert_eq!(p.merge_format.as_deref(), Some("mp4"));
        assert_eq!(p.conversion, Conversion::None);
        assert_eq!(p.impact, QualityImpact::Lossless);
        assert_eq!(p.estimated_size, Some(950_000_000 + 10_300_000));
        assert!(p.format_selector.starts_with("401+140/"));
    }

    #[test]
    fn exact_1080_mp4_picks_h264() {
        let p = plan(
            &bunny(),
            &sel(OutputKind::Video, VideoQuality::P(1080), Container::Mp4),
        )
        .expect("plan");
        assert_eq!(p.video.as_ref().map(|v| v.format_id.as_str()), Some("137"));
        assert!(p.format_selector.contains("[height<=1080]"));
    }

    #[test]
    fn webm_prefers_vp9_and_opus() {
        let p = plan(
            &bunny(),
            &sel(OutputKind::Video, VideoQuality::P(1080), Container::Webm),
        )
        .expect("plan");
        assert_eq!(p.video.as_ref().map(|v| v.format_id.as_str()), Some("248"));
        assert_eq!(p.audio.as_ref().map(|a| a.format_id.as_str()), Some("251"));
        assert_eq!(p.conversion, Conversion::None);
    }

    #[test]
    fn mov_4k_needs_reencode_with_warning() {
        let p = plan(
            &bunny(),
            &sel(OutputKind::Video, VideoQuality::P(2160), Container::Mov),
        )
        .expect("plan");
        assert_eq!(p.impact, QualityImpact::Reencode);
        assert_eq!(p.merge_format.as_deref(), Some("mkv"));
        assert!(matches!(
            p.conversion,
            Conversion::Video {
                container: Container::Mov,
                ..
            }
        ));
        assert!(p.notes.iter().any(|n| n.contains("re-encode")));
        assert_eq!(p.estimated_size, None);
    }

    #[test]
    fn mkv_best_keeps_everything() {
        let p = plan(
            &bunny(),
            &sel(OutputKind::Video, VideoQuality::Best, Container::Mkv),
        )
        .expect("plan");
        assert_eq!(p.impact, QualityImpact::Lossless);
        assert_eq!(p.merge_format.as_deref(), Some("mkv"));
        assert_eq!(p.conversion, Conversion::None);
    }

    #[test]
    fn smallest_picks_lowest_quality() {
        let p = plan(
            &bunny(),
            &sel(OutputKind::Video, VideoQuality::Smallest, Container::Mp4),
        )
        .expect("plan");
        // only 360p is the muxed format 18
        assert_eq!(p.video.as_ref().map(|v| v.format_id.as_str()), Some("18"));
        assert!(p.audio.is_none());
    }

    #[test]
    fn missing_quality_falls_back_below() {
        let p = plan(
            &bunny(),
            &sel(OutputKind::Video, VideoQuality::P(1440), Container::Mkv),
        )
        .expect("plan");
        // 1440p only exists as DRM → closest below is 1080p
        assert!(
            p.video
                .as_ref()
                .is_some_and(|v| v.description.starts_with("1080p"))
        );
    }

    #[test]
    fn video_only_has_no_audio() {
        let p = plan(
            &bunny(),
            &sel(OutputKind::VideoOnly, VideoQuality::P(720), Container::Mp4),
        )
        .expect("plan");
        assert!(p.audio.is_none());
        assert_eq!(p.video.as_ref().map(|v| v.format_id.as_str()), Some("298")); // 60fps preferred
        assert!(!p.format_selector.contains('+'));
    }

    #[test]
    fn audio_mp3_reencodes_with_note() {
        let s = Selection {
            kind: OutputKind::Audio,
            audio_format: AudioFormat::Mp3,
            audio_quality: AudioQuality::Kbps(192),
            ..Selection::default()
        };
        let p = plan(&bunny(), &s).expect("plan");
        assert_eq!(p.impact, QualityImpact::Reencode);
        assert_eq!(p.final_ext, "mp3");
        assert_eq!(
            p.conversion,
            Conversion::Audio {
                format: AudioFormat::Mp3,
                bitrate_kbps: Some(192)
            }
        );
        assert_eq!(p.estimated_size, Some((192.0 * 1000.0 / 8.0 * 635.0) as u64));
        assert!(!p.notes.is_empty());
    }

    #[test]
    fn audio_m4a_best_is_a_copy() {
        let s = Selection {
            kind: OutputKind::Audio,
            audio_format: AudioFormat::M4a,
            audio_quality: AudioQuality::Best,
            ..Selection::default()
        };
        let p = plan(&bunny(), &s).expect("plan");
        assert_eq!(p.audio.as_ref().map(|a| a.format_id.as_str()), Some("140"));
        assert_eq!(p.impact, QualityImpact::Lossless);
    }

    #[test]
    fn audio_opus_original() {
        let s = Selection {
            kind: OutputKind::Audio,
            audio_format: AudioFormat::Original,
            audio_quality: AudioQuality::Best,
            ..Selection::default()
        };
        let p = plan(&bunny(), &s).expect("plan");
        // best bitrate is opus 251 (135 kbps) vs aac 140 (129.5) — within 10%, no preference → higher bitrate
        assert_eq!(p.audio.as_ref().map(|a| a.format_id.as_str()), Some("251"));
        assert_eq!(p.final_ext, "opus");
        assert!(matches!(
            p.conversion,
            Conversion::Audio {
                format: AudioFormat::Original,
                ..
            }
        ));
    }

    #[test]
    fn flac_from_lossy_is_flagged() {
        let s = Selection {
            kind: OutputKind::Audio,
            audio_format: AudioFormat::Flac,
            ..Selection::default()
        };
        let p = plan(&bunny(), &s).expect("plan");
        assert_eq!(p.impact, QualityImpact::LosslessFromLossy);
        assert!(p.notes.iter().any(|n| n.contains("can't restore")));
    }

    #[test]
    fn live_and_drm_rejected() {
        let mut m = bunny();
        m.is_live = true;
        assert_eq!(plan(&m, &Selection::default()), Err(PlanError::Live));
        let mut m = bunny();
        m.formats.iter_mut().for_each(|f| f.drm = true);
        assert_eq!(plan(&m, &Selection::default()), Err(PlanError::DrmOnly));
    }

    #[test]
    fn audio_from_muxed_only_source() {
        let m = match parse_analysis(include_str!("../tests/fixtures/ytdlp_generic_single.json"))
            .expect("fixture")
        {
            Analysis::Media(m) => *m,
            Analysis::Playlist(_) => panic!(),
        };
        let s = Selection {
            kind: OutputKind::Audio,
            audio_format: AudioFormat::Mp3,
            ..Selection::default()
        };
        let p = plan(&m, &s).expect("plan");
        assert!(p.notes.iter().any(|n| n.contains("extracts its audio")));
        let v = plan(&m, &sel(OutputKind::Video, VideoQuality::Best, Container::Mp4)).expect("plan");
        // codecs unknown → converter decides after probing
        assert!(matches!(v.conversion, Conversion::Video { .. }));
    }

    #[test]
    fn constraint_plans() {
        let p = constraint_plan(&sel(OutputKind::Video, VideoQuality::P(720), Container::Mp4));
        assert_eq!(
            p.format_selector,
            "bv*[height<=720][ext=mp4]+ba[ext=m4a]/bv*[height<=720]+ba/b[height<=720]/bv*+ba/b"
        );
        let p = constraint_plan(&sel(OutputKind::Video, VideoQuality::Best, Container::Mkv));
        assert_eq!(p.format_selector, "bv*+ba/b");
        let a = constraint_plan(&Selection {
            kind: OutputKind::Audio,
            audio_format: AudioFormat::Opus,
            ..Selection::default()
        });
        assert_eq!(a.format_selector, "ba[acodec=opus]/ba/b");
    }

    #[test]
    fn labels() {
        assert_eq!(quality_label(1080), "1080p");
        assert_eq!(quality_label(2160), "4K (2160p)");
        assert_eq!(quality_label(1440), "1440p (2K)");
    }
}
