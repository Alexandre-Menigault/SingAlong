use lofty::id3::v2::{Frame, Id3v2Tag, PopularimeterFrame};
use lofty::iff::wav::WavFile;
use lofty::tag::{Accessor, TagExt, TagType};

use super::*;
use crate::replaygain;
use crate::test_support::write_wav;

/// WAV PCM 48 kHz mono 16 bits : sinusoïde à 1 kHz d'amplitude `amplitude`, 2 secondes.
fn write_sine(path: &Path, amplitude: f64) {
    let rate: u32 = 48_000;
    let samples = rate * 2;
    let mut b = Vec::new();
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + samples * 2).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&rate.to_le_bytes());
    b.extend_from_slice(&(rate * 2).to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&(samples * 2).to_le_bytes());
    for i in 0..samples {
        let phase = f64::from(i) * 1000.0 / f64::from(rate) * std::f64::consts::TAU;
        b.extend_from_slice(&((phase.sin() * amplitude * 32767.0) as i16).to_le_bytes());
    }
    fs::write(path, b).unwrap();
}

fn track(id: i64, path: &Path, album: &str) -> Track {
    Track {
        id,
        path: path.to_owned(),
        title: String::new(),
        artist: "A".into(),
        album_artist: "A".into(),
        album: album.into(),
        track_no: None,
        disc_no: None,
        year: None,
        duration_ms: 2000,
        has_cover: false,
        has_lyrics: false,
        available: true,
    }
}

fn run(tracks: &[Track]) -> Report {
    analyze(tracks, &AtomicBool::new(false), &|_, _| {})
}

#[test]
fn fills_track_and_album_values_once() {
    let dir = tempfile::tempdir().unwrap();
    let (loud, quiet) = (dir.path().join("loud.wav"), dir.path().join("quiet.wav"));
    write_sine(&loud, 0.5);
    write_sine(&quiet, 0.05);
    let tracks = [track(1, &loud, "X"), track(2, &quiet, "X")];

    let report = run(&tracks);
    assert_eq!((report.updated, report.errors.len()), (2, 0), "{:?}", report.errors);
    let (l, q) = (replaygain::read(&loud), replaygain::read(&quiet));
    // Sinusoïde de crête -6 dBFS sur un canal : environ -9 LUFS, soit -9 dB.
    assert!((l.track_gain.unwrap() + 9.0).abs() < 0.2, "{l:?}");
    assert!((q.track_gain.unwrap() - l.track_gain.unwrap() - 20.0).abs() < 0.1);
    assert!((l.track_peak.unwrap() - 0.5).abs() < 0.001);
    assert_eq!(l.album_gain, q.album_gain);
    assert_eq!(q.album_peak, l.track_peak);

    let again = run(&tracks);
    assert_eq!(again.updated, 0);
}

#[test]
fn keeps_existing_values_and_other_tags_and_fills_empty_ones() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("t.wav");
    write_sine(&path, 0.5);
    let mut tag = Tag::new(TagType::Id3v2);
    tag.set_title("Titre".into());
    tag.insert_text(ItemKey::ReplayGainTrackGain, "-1.50 dB".into());
    tag.insert_text(ItemKey::ReplayGainAlbumGain, "  ".into());
    let mut id3 = Id3v2Tag::from(tag);
    // Trame que le tag générique de lofty ne sait pas représenter.
    let rating = Frame::Popularimeter(PopularimeterFrame::new("a@b.c".into(), 200, 7));
    id3.insert(rating.clone());
    id3.save_to_path(&path, WriteOptions::default()).unwrap();

    assert_eq!(run(&[track(1, &path, "X")]).updated, 1);
    let read = replaygain::read(&path);
    assert_eq!(read.track_gain, Some(-1.5), "valeur existante conservée");
    assert!(read.album_gain.is_some() && read.track_peak.is_some());
    assert_eq!(crate::tags::read_meta(&path).unwrap().title.as_deref(), Some("Titre"));
    let mut file = File::open(&path).unwrap();
    let wav = WavFile::read_from(&mut file, ParseOptions::new()).unwrap();
    assert!(wav.id3v2().unwrap().clone().into_iter().any(|f| f == rating), "notation conservée");
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1, "pas de fichier temporaire oublié");
}

#[test]
fn silence_and_broken_files_are_left_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let (silent, broken) = (dir.path().join("s.wav"), dir.path().join("b.wav"));
    write_wav(&silent);
    fs::write(&broken, b"pas un fichier audio").unwrap();
    let before = fs::read(&silent).unwrap();
    let report = run(&[track(1, &silent, ""), track(2, &broken, "")]);
    assert_eq!((report.updated, report.unmeasurable, report.errors.len()), (0, 1, 1));
    assert_eq!(fs::read(&silent).unwrap(), before);
}
