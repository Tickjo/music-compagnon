//! Encodage d'un fichier audio en Ogg/Opus (48 kHz stéréo, 128 kbit/s) avant son envoi au serveur du bot Discord.
//!
//! Décodage : symphonia (mp3, flac, ogg, wav, m4a…) ; rééchantillonnage : rubato ; encodage : libopus ; conteneur : Ogg. Le résultat
//! pèse environ 1 Mo par minute, ce qui permet d'envoyer la piste entière avant de la lire (aucune coupure possible pendant l'écoute).

use ogg::writing::{PacketWriteEndInfo, PacketWriter};
use opus2::{Application, Bitrate, Channels, Encoder};
use rubato::{FftFixedInOut, Resampler};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::DecoderOptions;
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

pub const RATE: usize = 48_000;
/// 20 ms par paquet Opus.
const FRAME: usize = 960;
const BITRATE: i32 = 128_000;

pub struct Encoded {
    pub bytes: Vec<u8>,
    pub seconds: f64,
}

struct Sink {
    enc: Encoder,
    writer: PacketWriter<'static, Vec<u8>>,
    serial: u32,
    resampler: Option<FftFixedInOut<f32>>,
    /// Entrée en attente de rééchantillonnage (planaire, 2 canaux).
    pending_in: [Vec<f32>; 2],
    /// PCM 48 kHz stéréo entrelacé en attente d'encodage.
    pcm: Vec<f32>,
    pre_skip: u64,
    /// Échantillons (par canal) déjà confiés à l'encodeur.
    fed: u64,
    packet: Vec<u8>,
    /// Fréquence d'entrée et nombre d'échantillons (par canal) reçus : la durée finale en est déduite (le rééchantillonneur complète sa dernière tranche par du silence).
    in_rate: usize,
    total_in: u64,
    /// Dernier paquet encodé, gardé pour pouvoir marquer le dernier d'un flux.
    held: Option<(Vec<u8>, u64)>,
}

fn opus_head(pre_skip: u16, input_rate: u32) -> Vec<u8> {
    let mut h = Vec::with_capacity(19);
    h.extend_from_slice(b"OpusHead");
    h.push(1); // version
    h.push(2); // canaux
    h.extend_from_slice(&pre_skip.to_le_bytes());
    h.extend_from_slice(&input_rate.to_le_bytes());
    h.extend_from_slice(&0i16.to_le_bytes()); // gain de sortie
    h.push(0); // correspondance des canaux : stéréo simple
    h
}

fn opus_tags() -> Vec<u8> {
    let vendor = b"Music Compagnon";
    let mut t = Vec::new();
    t.extend_from_slice(b"OpusTags");
    t.extend_from_slice(&(vendor.len() as u32).to_le_bytes());
    t.extend_from_slice(vendor);
    t.extend_from_slice(&0u32.to_le_bytes()); // aucun commentaire
    t
}

impl Sink {
    fn new(input_rate: usize) -> Result<Sink, String> {
        let mut enc = Encoder::new(RATE as u32, Channels::Stereo, Application::Audio).map_err(|e| format!("encodeur Opus : {e}"))?;
        enc.set_bitrate(Bitrate::Bits(BITRATE)).map_err(|e| format!("encodeur Opus : {e}"))?;
        let pre_skip = enc.get_lookahead().unwrap_or(312).max(0) as u64;
        let resampler = if input_rate == RATE {
            None
        } else {
            Some(FftFixedInOut::<f32>::new(input_rate, RATE, 1024, 2).map_err(|e| format!("rééchantillonnage : {e}"))?)
        };
        let serial = rand::random::<u32>();
        let mut writer = PacketWriter::new(Vec::new());
        writer.write_packet(opus_head(pre_skip as u16, input_rate as u32), serial, PacketWriteEndInfo::EndPage, 0).map_err(|e| e.to_string())?;
        writer.write_packet(opus_tags(), serial, PacketWriteEndInfo::EndPage, 0).map_err(|e| e.to_string())?;
        Ok(Sink { enc, writer, serial, resampler, pending_in: [Vec::new(), Vec::new()], pcm: Vec::new(), pre_skip, fed: 0, in_rate: input_rate, total_in: 0, packet: vec![0u8; 4000], held: None })
    }

    /// PCM stéréo entrelacé à la fréquence d'entrée.
    fn push(&mut self, interleaved_stereo: &[f32]) -> Result<(), String> {
        self.total_in += (interleaved_stereo.len() / 2) as u64;
        if self.resampler.is_none() {
            self.pcm.extend_from_slice(interleaved_stereo);
        } else {
            for f in interleaved_stereo.as_chunks::<2>().0 {
                self.pending_in[0].push(f[0]);
                self.pending_in[1].push(f[1]);
            }
            self.resample(false)?;
        }
        self.encode_ready(false)
    }

    fn resample(&mut self, last: bool) -> Result<(), String> {
        let Some(r) = self.resampler.as_mut() else { return Ok(()) };
        loop {
            let need = r.input_frames_next();
            if self.pending_in[0].len() < need {
                break;
            }
            let chunk = [self.pending_in[0][..need].to_vec(), self.pending_in[1][..need].to_vec()];
            self.pending_in[0].drain(..need);
            self.pending_in[1].drain(..need);
            let out = r.process(&chunk, None).map_err(|e| format!("rééchantillonnage : {e}"))?;
            for (l, rr) in out[0].iter().zip(&out[1]) {
                self.pcm.push(*l);
                self.pcm.push(*rr);
            }
        }
        if last && !self.pending_in[0].is_empty() {
            let rest = [std::mem::take(&mut self.pending_in[0]), std::mem::take(&mut self.pending_in[1])];
            let out = r.process_partial(Some(&rest), None).map_err(|e| format!("rééchantillonnage : {e}"))?;
            for (l, rr) in out[0].iter().zip(&out[1]) {
                self.pcm.push(*l);
                self.pcm.push(*rr);
            }
        }
        Ok(())
    }

    fn write_held(&mut self, end: PacketWriteEndInfo) -> Result<(), String> {
        if let Some((data, granule)) = self.held.take() {
            self.writer.write_packet(data, self.serial, end, granule).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// Encode tous les paquets complets ; à la fin (`last`), le reste est complété par du silence.
    fn encode_ready(&mut self, last: bool) -> Result<(), String> {
        while self.pcm.len() >= FRAME * 2 || (last && !self.pcm.is_empty()) {
            let real = (self.pcm.len() / 2).min(FRAME);
            let mut frame = [0f32; FRAME * 2];
            frame[..real * 2].copy_from_slice(&self.pcm[..real * 2]);
            self.pcm.drain(..real * 2);
            let n = self.enc.encode_float(&frame, &mut self.packet).map_err(|e| format!("encodage Opus : {e}"))?;
            self.fed += real as u64;
            // la position (« granule ») d'un paquet = échantillons joués après lui, pré-décalage compris : le dernier est tronqué au réel
            let granule = self.pre_skip + self.fed;
            self.write_held(PacketWriteEndInfo::NormalPacket)?;
            self.held = Some((self.packet[..n].to_vec(), granule));
        }
        Ok(())
    }

    fn finish(mut self) -> Result<Encoded, String> {
        self.resample(true)?;
        let expected = (self.total_in * RATE as u64).div_ceil(self.in_rate as u64);
        let produced = self.fed + (self.pcm.len() / 2) as u64;
        if produced > expected {
            self.pcm.truncate(2 * expected.saturating_sub(self.fed) as usize);
        }
        self.encode_ready(true)?;
        self.write_held(PacketWriteEndInfo::EndStream)?;
        let seconds = self.fed as f64 / RATE as f64;
        Ok(Encoded { bytes: self.writer.into_inner(), seconds })
    }
}

/// Encode `path` en Ogg/Opus. `cancel` interrompt le travail (retourne une erreur).
pub fn encode_file(path: &Path, cancel: &AtomicBool) -> Result<Encoded, String> {
    let mut bytes = Vec::new();
    let seconds = encode_stream(path, cancel, &mut |part, _| {
        bytes.extend_from_slice(&part);
        Ok(())
    })?;
    Ok(Encoded { bytes, seconds })
}

/// Comme `encode_file`, mais remet le flux à `out` morceau par morceau, au fil de l'encodage, avec la durée annoncée par le fichier
/// (si elle l'est). Rend la durée réellement encodée.
pub fn encode_stream(path: &Path, cancel: &AtomicBool, out: &mut dyn FnMut(Vec<u8>, Option<f64>) -> Result<(), String>) -> Result<f64, String> {
    let file = std::fs::File::open(path).map_err(|_| "fichier illisible".to_string())?;
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|x| x.to_str()) {
        hint.with_extension(ext);
    }
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut probed = symphonia::default::get_probe()
        .format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default())
        .map_err(|_| "format audio non reconnu".to_string())?;
    let track = probed.format.default_track().ok_or("aucune piste audio")?.clone();
    let mut decoder = symphonia::default::get_codecs().make(&track.codec_params, &DecoderOptions::default()).map_err(|_| "codec audio non pris en charge".to_string())?;
    let announced = track.codec_params.n_frames.zip(track.codec_params.sample_rate).filter(|(n, r)| *n > 0 && *r > 0).map(|(n, r)| n as f64 / f64::from(r));
    let mut size = 0usize;
    let mut emit = |part: Vec<u8>| {
        size += part.len();
        if size > mc_bot::proto::MAX_TRACK {
            return Err("fichier trop long pour être envoyé".to_string());
        }
        if part.is_empty() { Ok(()) } else { out(part, announced) }
    };
    let mut sink: Option<Sink> = None;
    let mut buf: Option<SampleBuffer<f32>> = None;
    let mut stereo: Vec<f32> = Vec::new();
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("annulé".into());
        }
        let packet = match probed.format.next_packet() {
            Ok(p) => p,
            Err(SymError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(SymError::ResetRequired) => break,
            Err(_) => break,
        };
        if packet.track_id() != track.id {
            continue;
        }
        let decoded = match decoder.decode(&packet) {
            Ok(d) => d,
            Err(SymError::DecodeError(_)) => continue, // une trame abîmée est sautée
            Err(_) => break,
        };
        let spec = *decoded.spec();
        let channels = spec.channels.count().max(1);
        if sink.is_none() {
            sink = Some(Sink::new(spec.rate as usize)?);
        }
        if buf.as_ref().is_none_or(|b| b.capacity() < decoded.capacity() * channels) {
            buf = Some(SampleBuffer::<f32>::new(decoded.capacity() as u64, spec));
        }
        let Some(b) = buf.as_mut() else { continue };
        b.copy_interleaved_ref(decoded);
        stereo.clear();
        match channels {
            1 => b.samples().iter().for_each(|s| stereo.extend_from_slice(&[*s, *s])),
            2 => stereo.extend_from_slice(b.samples()),
            n => b.samples().chunks_exact(n).for_each(|f| stereo.extend_from_slice(&[f[0], f[1]])), // surround : avant gauche / droite
        }
        if let Some(s) = sink.as_mut() {
            s.push(&stereo)?;
            emit(std::mem::take(s.writer.inner_mut()))?;
        }
    }
    let last = sink.ok_or("fichier audio vide")?.finish()?;
    emit(last.bytes)?;
    if last.seconds <= 0.0 {
        return Err("fichier audio vide".into());
    }
    Ok(last.seconds)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audiolib::tests::{tmp_dir, write_wav};

    #[test]
    fn a_wav_becomes_a_valid_ogg_opus_stream_of_the_right_length() {
        let dir = tmp_dir("encode-wav");
        let p = dir.join("a.wav");
        write_wav(&p, 3, None);
        let out = encode_file(&p, &AtomicBool::new(false)).unwrap();
        assert!(out.bytes.starts_with(b"OggS"));
        assert!(out.bytes.windows(8).any(|w| w == b"OpusHead") && out.bytes.windows(8).any(|w| w == b"OpusTags"));
        assert!((out.seconds - 3.0).abs() < 0.05, "{}", out.seconds);
        assert!(out.bytes.len() < 3 * 128_000 / 8 + 20_000, "taille {}", out.bytes.len());
    }

    /// WAV PCM 16 bits stéréo à `rate` Hz contenant un la 440 Hz.
    fn write_sine(path: &Path, rate: u32, secs: u32) {
        let frames = rate * secs;
        let mut data = Vec::new();
        for i in 0..frames {
            let v = ((i as f32 / rate as f32 * 440.0 * std::f32::consts::TAU).sin() * 12000.0) as i16;
            data.extend_from_slice(&v.to_le_bytes());
            data.extend_from_slice(&v.to_le_bytes());
        }
        let mut f = Vec::new();
        f.extend_from_slice(b"RIFF");
        f.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
        f.extend_from_slice(b"WAVEfmt ");
        f.extend_from_slice(&16u32.to_le_bytes());
        f.extend_from_slice(&1u16.to_le_bytes());
        f.extend_from_slice(&2u16.to_le_bytes());
        f.extend_from_slice(&rate.to_le_bytes());
        f.extend_from_slice(&(rate * 4).to_le_bytes());
        f.extend_from_slice(&4u16.to_le_bytes());
        f.extend_from_slice(&16u16.to_le_bytes());
        f.extend_from_slice(b"data");
        f.extend_from_slice(&(data.len() as u32).to_le_bytes());
        f.extend_from_slice(&data);
        std::fs::write(path, f).unwrap();
    }

    /// Décode l'Ogg/Opus produit avec libopus : le son doit être là, à la bonne fréquence et à la bonne durée.
    #[test]
    fn the_stream_decodes_back_to_the_same_tone_after_resampling() {
        for rate in [44_100u32, 48_000, 22_050] {
            let dir = tmp_dir(&format!("encode-sine-{rate}"));
            let p = dir.join("sine.wav");
            write_sine(&p, rate, 2);
            let out = encode_file(&p, &AtomicBool::new(false)).unwrap();
            let mut reader = ogg::reading::PacketReader::new(std::io::Cursor::new(out.bytes));
            let head = reader.read_packet().unwrap().unwrap();
            assert_eq!(&head.data[..8], b"OpusHead");
            let pre_skip = u16::from_le_bytes([head.data[10], head.data[11]]) as usize;
            assert_eq!(u32::from_le_bytes([head.data[12], head.data[13], head.data[14], head.data[15]]), rate);
            assert_eq!(&reader.read_packet().unwrap().unwrap().data[..8], b"OpusTags");
            let mut dec = opus2::Decoder::new(48_000, Channels::Stereo).unwrap();
            let mut pcm: Vec<f32> = Vec::new();
            let mut last_granule = 0;
            while let Some(pk) = reader.read_packet().unwrap() {
                let mut frame = vec![0f32; FRAME * 2];
                let n = dec.decode_float(&pk.data, &mut frame, false).unwrap();
                pcm.extend_from_slice(&frame[..n * 2]);
                last_granule = pk.absgp_page();
            }
            let frames = pcm.len() / 2;
            // durée annoncée par la dernière position, une fois le pré-décalage retiré : 2 s (à 20 ms près)
            let playable = last_granule as usize - pre_skip;
            assert!((playable as f64 / 48_000.0 - 2.0).abs() < 0.03, "{rate} Hz : {playable} échantillons");
            // fréquence : passages par zéro sur la partie centrale (hors début d'encodage)
            let mid: Vec<f32> = pcm[2 * 12_000..2 * (frames - 12_000)].iter().step_by(2).copied().collect();
            let crossings = mid.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count();
            let hz = crossings as f64 / (mid.len() as f64 / 48_000.0);
            assert!((hz - 440.0).abs() < 8.0, "{rate} Hz : {hz} Hz mesurés");
            let rms = (mid.iter().map(|v| v * v).sum::<f32>() / mid.len() as f32).sqrt();
            assert!((0.2..0.5).contains(&rms), "{rate} Hz : niveau {rms}");
        }
    }

    /// Ce que le serveur fera de la piste : songbird (le moteur voix de Discord) doit la reconnaître comme Ogg/Opus et la décoder.
    #[tokio::test]
    async fn the_servers_voice_engine_can_decode_the_track() {
        use songbird::input::codecs::{get_codec_registry, get_probe};
        use songbird::input::{Input, LiveInput};
        use symphonia::core::audio::{AudioBufferRef, Signal};
        let dir = tmp_dir("encode-songbird");
        let p = dir.join("sine.wav");
        write_sine(&p, 44_100, 2);
        let bytes = encode_file(&p, &AtomicBool::new(false)).unwrap().bytes;
        let input = songbird::input::Input::from(bytes);
        let playable = input.make_playable_async(get_codec_registry(), get_probe()).await.expect("songbird reconnaît le flux");
        let Input::Live(LiveInput::Parsed(mut parsed), _) = playable else { panic!("flux non analysé") };
        let (mut frames, mut peak) = (0usize, 0f32);
        while let Ok(packet) = parsed.format.next_packet() {
            if let Ok(AudioBufferRef::F32(buf)) = parsed.decoder.decode(&packet) {
                frames += buf.frames();
                peak = peak.max(buf.chan(0).iter().fold(0f32, |m, v| m.max(v.abs())));
            }
        }
        assert!((frames as f64 / 48_000.0 - 2.0).abs() < 0.1, "{frames} échantillons décodés");
        assert!(peak > 0.3, "son décodé : crête {peak}");
    }

    #[test]
    fn cancel_and_garbage_are_errors_not_panics() {
        let dir = tmp_dir("encode-bad");
        let p = dir.join("a.wav");
        write_wav(&p, 2, None);
        assert_eq!(encode_file(&p, &AtomicBool::new(true)).err().as_deref(), Some("annulé"));
        let bad = dir.join("b.mp3");
        std::fs::write(&bad, b"ceci n'est pas de l'audio").unwrap();
        assert!(encode_file(&bad, &AtomicBool::new(false)).is_err());
        assert!(encode_file(&dir.join("absent.mp3"), &AtomicBool::new(false)).is_err());
    }
}
