//! Conversion des données du cœur vers les structures affichées.

use std::path::Path;

use singalong_core::i18n::tr;
use singalong_core::i18n::trf;
use singalong_core::library::SortKey;
use singalong_core::queue::RepeatMode;
use singalong_core::tags::TrackDetails;

use super::format::dec;
use super::format::fmt_khz;
use super::format::fmt_secs;
use super::format::fmt_size;
use super::types::Item;
use crate::{KeyValue, TrackRow};

pub(super) fn sort_index(s: SortKey) -> i32 {
    match s {
        SortKey::Artist => 0,
        SortKey::Album => 1,
        SortKey::Title => 2,
        SortKey::TrackNo => 3,
        SortKey::Year => 4,
    }
}

pub(super) fn repeat_index(r: RepeatMode) -> i32 {
    match r {
        RepeatMode::Off => 0,
        RepeatMode::One => 1,
        RepeatMode::All => 2,
    }
}

pub(super) fn row_of(item: &Item, playing: Option<&Path>) -> TrackRow {
    let number = match (item.pl_pos, &item.track) {
        (Some(p), _) => (p + 1).to_string(),
        (None, track) => track.as_ref().and_then(|t| t.track_no).map(|n| n.to_string()).unwrap_or_default(),
    };
    let mut row = TrackRow {
        title: item.title().into(),
        number: number.into(),
        playing: playing == Some(item.path.as_path()),
        pl_pos: item.pl_pos.map_or(-1, |p| p as i32),
        lyric: item.lyric.as_deref().map(|l| format!("♪ {l}")).unwrap_or_default().into(),
        ..TrackRow::default()
    };
    match &item.track {
        Some(t) => {
            row.artist = t.artist_label().into();
            row.album = t.album_label().into();
            row.year = t.year.map(|y| y.to_string()).unwrap_or_default().into();
            row.duration = fmt_secs(t.duration_ms / 1000).into();
            row.available = t.available;
        }
        None => {
            row.album = tr("(not in library)").into();
            row.available = item.path.is_file();
        }
    }
    row
}

fn kv(label: &str, value: impl Into<String>) -> KeyValue {
    KeyValue { label: label.into(), value: value.into().into() }
}

pub(super) fn details_rows(d: &TrackDetails, path: &Path) -> Vec<KeyValue> {
    let mut rows = Vec::new();
    let mut push = |label: &str, value: Option<String>| {
        if let Some(v) = value.filter(|v| !v.is_empty()) {
            rows.push(kv(label, v));
        }
    };
    push(&tr("Album artist"), d.album_artist.clone());
    push(&tr("Year"), d.year.map(|y| y.to_string()));
    push(
        &tr("Track"),
        d.track_no.map(|n| match d.track_total {
            Some(t) => format!("{n} / {t}"),
            None => n.to_string(),
        }),
    );
    push(
        &tr("Disc"),
        d.disc_no.map(|n| match d.disc_total {
            Some(t) => format!("{n} / {t}"),
            None => n.to_string(),
        }),
    );
    push(&tr("Genre"), d.genre.clone());
    push(&tr("Composer"), d.composer.clone());
    push(&tr("Duration"), (d.duration_ms > 0).then(|| fmt_secs(d.duration_ms / 1000)));
    push(&tr("Format"), Some(d.format.clone()));
    let mut quality = Vec::new();
    if let Some(hz) = d.sample_rate {
        quality.push(fmt_khz(hz));
    }
    if let Some(b) = d.bit_depth {
        quality.push(trf("{b} bits", &[("b", &b.to_string())]));
    }
    match d.channels {
        Some(1) => quality.push(tr("Mono")),
        Some(2) => quality.push(tr("Stereo")),
        Some(n) => quality.push(trf("{n} channels", &[("n", &n.to_string())])),
        None => {}
    }
    push(&tr("Quality"), (!quality.is_empty()).then(|| quality.join(" · ")));
    push(&tr("Bitrate"), d.bitrate_kbps.map(|b| format!("{b} kbps")));
    let gain = |db: f32| dec(format!("{db:+.1} dB"));
    let rg = &d.replay_gain;
    let track = rg.track_gain.map(|g| format!("{} {}", tr("track"), gain(g)));
    let album = rg.album_gain.map(|g| format!("{} {}", tr("album"), gain(g)));
    let both: Vec<String> = track.into_iter().chain(album).collect();
    push("ReplayGain", (!both.is_empty()).then(|| both.join(" · ")));
    push(&tr("Size"), (d.file_size > 0).then(|| fmt_size(d.file_size)));
    push(&tr("Folder"), path.parent().map(|p| p.display().to_string()));
    push(&tr("File"), path.file_name().map(|n| n.to_string_lossy().into_owned()));
    rows
}
