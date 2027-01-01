//! ReplayGain : égalise le volume perçu à partir des valeurs présentes dans les tags.
//! La lecture ne calcule rien ; `replaygain_scan` complète les tags manquants à la demande.

use std::path::Path;

use lofty::file::TaggedFileExt;
use lofty::tag::ItemKey;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReplayGainMode {
    #[default]
    Off,
    /// Chaque piste au même niveau.
    Track,
    /// Conserve les écarts de volume entre les pistes d'un album.
    Album,
}

/// Valeurs lues dans les tags (gains en dB, crêtes en amplitude, 1.0 = pleine échelle).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ReplayGain {
    pub track_gain: Option<f32>,
    pub track_peak: Option<f32>,
    pub album_gain: Option<f32>,
    pub album_peak: Option<f32>,
}

impl ReplayGain {
    /// Facteur d'amplitude à appliquer. Sans gain d'album, celui de la piste sert (et
    /// inversement). La crête, si elle est connue, limite le facteur pour ne pas saturer.
    pub fn factor(&self, mode: ReplayGainMode) -> f32 {
        let track = self.track_gain.map(|g| (g, self.track_peak));
        let album = self.album_gain.map(|g| (g, self.album_peak));
        let chosen = match mode {
            ReplayGainMode::Off => None,
            ReplayGainMode::Track => track.or(album),
            ReplayGainMode::Album => album.or(track),
        };
        let Some((gain, peak)) = chosen else { return 1.0 };
        let factor = 10f32.powf(gain / 20.0);
        match peak {
            Some(p) if p > 0.0 => factor.min(1.0 / p),
            _ => factor,
        }
    }
}

/// « -6.48 dB » → -6.48. Les valeurs aberrantes (tag abîmé) sont ignorées.
fn parse(text: &str, max: f32) -> Option<f32> {
    let text = text.trim();
    let number = text.strip_suffix("dB").or_else(|| text.strip_suffix("db")).unwrap_or(text);
    number.trim().parse::<f32>().ok().filter(|v| v.is_finite() && v.abs() <= max)
}

/// Lit les tags ReplayGain ; tout est cherché dans chacun des tags du fichier (un MP3 peut
/// les porter en APE à côté de son tag ID3).
pub fn read(path: &Path) -> ReplayGain {
    let Ok(tagged) = lofty::read_from_path(path) else { return ReplayGain::default() };
    let find = |key: ItemKey, max: f32| tagged.tags().iter().find_map(|t| parse(t.get_string(&key)?, max));
    ReplayGain {
        track_gain: find(ItemKey::ReplayGainTrackGain, 60.0),
        track_peak: find(ItemKey::ReplayGainTrackPeak, 16.0),
        album_gain: find(ItemKey::ReplayGainAlbumGain, 60.0),
        album_peak: find(ItemKey::ReplayGainAlbumPeak, 16.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factor_follows_the_mode_and_avoids_clipping() {
        let rg =
            ReplayGain { track_gain: Some(-6.0), album_gain: Some(6.0), album_peak: Some(0.8), ..Default::default() };
        assert_eq!(rg.factor(ReplayGainMode::Off), 1.0);
        assert!((rg.factor(ReplayGainMode::Track) - 0.501).abs() < 0.001);
        assert_eq!(rg.factor(ReplayGainMode::Album), 1.25);
        let only_track = ReplayGain { track_gain: Some(-20.0), ..Default::default() };
        assert!((only_track.factor(ReplayGainMode::Album) - 0.1).abs() < 0.001);
        assert_eq!(ReplayGain::default().factor(ReplayGainMode::Track), 1.0);
    }

    #[test]
    fn values_are_parsed_and_nonsense_ignored() {
        assert_eq!(parse("-6.48 dB", 60.0), Some(-6.48));
        assert_eq!(parse(" +2.5", 60.0), Some(2.5));
        assert_eq!(parse("999 dB", 60.0), None);
        assert_eq!(parse("NaN", 60.0), None);
        assert_eq!(parse("abc", 60.0), None);
    }
}
