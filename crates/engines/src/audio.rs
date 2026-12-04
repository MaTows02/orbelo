//! Son : décodage (Symphonia, Rust pur) et écriture WAV PCM 16 bits.
//!
//! Formats lus : MP3, AAC/ALAC (M4A, MP4, MOV), FLAC, Ogg Vorbis, WAV, AIFF,
//! CAF. La piste son d'une vidéo MP4/MOV est extraite de la même façon.

use crate::{Error, Result};
use std::io::{Seek, SeekFrom, Write};
use std::path::Path;
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;

/// Taille maximale d'un WAV (limite du format : 4 Go).
const MAX_WAV: u64 = u32::MAX as u64 - 64;

/// Décode `input` et écrit un WAV 16 bits dans `w`. Renvoie la durée en
/// secondes.
pub fn to_wav<W: Write + Seek>(input: &Path, w: &mut W, cancel: &dyn Fn() -> bool) -> Result<f64> {
    let file = std::fs::File::open(input)?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(e) = input.extension().and_then(|e| e.to_str()) {
        hint.with_extension(e);
    }
    let mut format = symphonia::default::get_probe()
        .probe(
            &hint,
            mss,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(|e| Error(format!("son illisible : {}", sym_msg(&e))))?;
    let track = format
        .default_track(TrackType::Audio)
        .ok_or_else(|| Error("aucune piste son dans ce fichier".into()))?;
    let track_id = track.id;
    let params = track
        .codec_params
        .as_ref()
        .and_then(|p| p.audio())
        .ok_or_else(|| Error("aucune piste son dans ce fichier".into()))?
        .clone();
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(&params, &AudioDecoderOptions::default())
        .map_err(|e| Error(format!("codec son non pris en charge : {}", sym_msg(&e))))?;

    // En-tête provisoire, complété à la fin.
    let start = w.stream_position()?;
    w.write_all(&[0u8; 44])?;
    let mut spec: Option<(u32, u16)> = None;
    let mut data_len: u64 = 0;
    let mut samples: Vec<i16> = Vec::new();
    let mut bytes: Vec<u8> = Vec::new();
    loop {
        if cancel() {
            return Err(Error("annulé".into()));
        }
        let packet = match format.next_packet() {
            Ok(Some(p)) => p,
            Ok(None) => break,
            Err(SymError::ResetRequired) => break,
            Err(SymError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(Error(format!("son illisible : {}", sym_msg(&e)))),
        };
        if packet.track_id != track_id {
            continue;
        }
        let buf = match decoder.decode(&packet) {
            Ok(b) => b,
            // Paquet abîmé : ignoré, comme le font les lecteurs.
            Err(SymError::DecodeError(_)) => continue,
            Err(e) => return Err(Error(format!("son illisible : {}", sym_msg(&e)))),
        };
        let rate = buf.spec().rate();
        let channels = buf.spec().channels().count() as u16;
        match spec {
            None => spec = Some((rate, channels)),
            Some(s) if s != (rate, channels) => {
                return Err(Error(
                    "le format du son change en cours de fichier : non pris en charge".into(),
                ))
            }
            _ => {}
        }
        samples.resize(buf.samples_interleaved(), 0);
        buf.copy_to_slice_interleaved(&mut samples);
        bytes.clear();
        bytes.extend(samples.iter().flat_map(|s| s.to_le_bytes()));
        data_len += bytes.len() as u64;
        if data_len > MAX_WAV {
            return Err(Error(
                "son trop long pour un fichier WAV (4 Go au plus)".into(),
            ));
        }
        w.write_all(&bytes)?;
    }
    let (rate, channels) = spec.ok_or_else(|| Error("aucun son décodé".into()))?;
    let end = w.stream_position()?;
    w.seek(SeekFrom::Start(start))?;
    w.write_all(&wav_header(rate, channels, data_len as u32))?;
    w.seek(SeekFrom::Start(end))?;
    let frames = data_len / (2 * channels.max(1) as u64);
    Ok(frames as f64 / rate.max(1) as f64)
}

fn sym_msg(e: &SymError) -> String {
    e.to_string().chars().take(120).collect()
}

/// En-tête RIFF/WAVE PCM 16 bits.
pub fn wav_header(rate: u32, channels: u16, data_len: u32) -> [u8; 44] {
    let mut h = [0u8; 44];
    let block = channels * 2;
    h[0..4].copy_from_slice(b"RIFF");
    h[4..8].copy_from_slice(&data_len.saturating_add(36).to_le_bytes());
    h[8..12].copy_from_slice(b"WAVE");
    h[12..16].copy_from_slice(b"fmt ");
    h[16..20].copy_from_slice(&16u32.to_le_bytes());
    h[20..22].copy_from_slice(&1u16.to_le_bytes());
    h[22..24].copy_from_slice(&channels.to_le_bytes());
    h[24..28].copy_from_slice(&rate.to_le_bytes());
    h[28..32].copy_from_slice(&(rate * block as u32).to_le_bytes());
    h[32..34].copy_from_slice(&block.to_le_bytes());
    h[34..36].copy_from_slice(&16u16.to_le_bytes());
    h[36..40].copy_from_slice(b"data");
    h[40..44].copy_from_slice(&data_len.to_le_bytes());
    h
}
