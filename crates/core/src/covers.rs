//! Pochettes : image du dossier (`cover.jpg`, `folder.png`…) ou pochette intégrée,
//! réduite en miniature et mise en cache sur disque (clé = contenu de l'image).

use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use directories::ProjectDirs;

use crate::tags;

/// Miniature décodée, en RGBA 8 bits.
pub struct Thumb {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Couleurs d'accent tirées d'une pochette (RVB).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Accent {
    /// Fonds pleins (boutons, curseurs) : assez sombre pour porter du texte blanc.
    pub base: [u8; 3],
    /// Texte et icônes : lisible sur fond clair comme sur fond sombre.
    pub text: [u8; 3],
}

/// Luminances visées (celles de l'accent violet d'origine, à peu de chose près).
const BASE_LUMINANCE: f32 = 0.10;
const TEXT_LUMINANCE: f32 = 0.18;
const HUES: usize = 24;

fn linear(c: u8) -> f32 {
    let c = f32::from(c) / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn encode(c: f32) -> u8 {
    let c = c.clamp(0.0, 1.0);
    let c = if c <= 0.003_130_8 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 };
    (c * 255.0).round() as u8
}

/// Même teinte, ramenée à la luminance `target` (assombrie, ou éclaircie vers le blanc).
fn with_luminance(rgb: [f32; 3], target: f32) -> [u8; 3] {
    let now = 0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2];
    rgb.map(|c| encode(if now > target { c * target / now } else { c + (1.0 - c) * (target - now) / (1.0 - now) }))
}

/// Noms de fichiers reconnus dans un dossier d'album, par ordre de priorité.
const FOLDER_NAMES: &[&str] = &["cover", "folder", "front", "albumart", "album"];
const FOLDER_EXTS: &[&str] = &["jpg", "jpeg", "png"];

/// Côté maximal du fond flouté : agrandi par le GPU à l'affichage, il n'a pas besoin de détails.
const BACKDROP_SIZE: u32 = 128;
const BACKDROP_BLUR: f32 = 4.0;

impl Thumb {
    /// Version réduite et floutée, pour servir d'arrière-plan (ex. derrière les paroles).
    pub fn backdrop(&self) -> Option<Thumb> {
        let img = image::RgbaImage::from_raw(self.width, self.height, self.rgba.clone())?;
        let small = image::DynamicImage::ImageRgba8(img).thumbnail(BACKDROP_SIZE, BACKDROP_SIZE).to_rgba8();
        Some(to_thumb(image::DynamicImage::ImageRgba8(image::imageops::blur(&small, BACKDROP_BLUR))))
    }

    /// Vrai si, assombrie par un voile noir d'opacité `shade`, l'image appelle un texte clair
    /// plutôt que sombre (seuil où les deux contrastes s'équivalent).
    pub fn is_dark(&self, shade: f32) -> bool {
        let sum: f64 = self
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| 0.2126 * f64::from(p[0]) + 0.7152 * f64::from(p[1]) + 0.0722 * f64::from(p[2]))
            .sum();
        let count = (self.rgba.len() / 4).max(1) as f64;
        sum / count / 255.0 * f64::from(1.0 - shade) < 0.46
    }

    /// La teinte vive la plus présente ; `None` pour une image (presque) en gris.
    pub fn accent(&self) -> Option<Accent> {
        // par teinte : poids, puis somme pondérée des composantes linéaires
        let mut bins = [[0.0f32; 4]; HUES];
        let pixels = self.rgba.as_chunks::<4>().0;
        for &[r, g, b, a] in pixels {
            let (max, min) = (r.max(g).max(b), r.min(g).min(b));
            let chroma = f32::from(max - min);
            let saturation = chroma / f32::from(max.max(1));
            if a < 128 || max < 50 || saturation < 0.25 {
                continue;
            }
            let (r_, g_, b_) = (f32::from(r), f32::from(g), f32::from(b));
            let sector = if max == r {
                ((g_ - b_) / chroma).rem_euclid(6.0)
            } else if max == g {
                (b_ - r_) / chroma + 2.0
            } else {
                (r_ - g_) / chroma + 4.0
            };
            let bin = &mut bins[(sector / 6.0 * HUES as f32) as usize % HUES];
            let weight = saturation * f32::from(max) / 255.0;
            bin[0] += weight;
            for (sum, c) in bin[1..].iter_mut().zip([r, g, b]) {
                *sum += weight * linear(c);
            }
        }
        // les teintes voisines comptent ensemble
        let around = |i: usize| [(i + HUES - 1) % HUES, i, (i + 1) % HUES];
        let score = |i: usize| around(i).iter().map(|&j| bins[j][0]).sum::<f32>();
        let best = (0..HUES).max_by(|&a, &b| score(a).total_cmp(&score(b)))?;
        let total = score(best);
        if total < pixels.len() as f32 * 0.02 || total <= 0.0 {
            return None;
        }
        let rgb = [1, 2, 3].map(|c| around(best).iter().map(|&j| bins[j][c]).sum::<f32>() / total);
        Some(Accent { base: with_luminance(rgb, BASE_LUMINANCE), text: with_luminance(rgb, TEXT_LUMINANCE) })
    }

    /// Écrit la miniature en PNG (ex. pour l'`artUrl` MPRIS). Retourne `false` en cas d'échec.
    pub fn write_png(&self, path: &Path) -> bool {
        let Some(img) = image::RgbaImage::from_raw(self.width, self.height, self.rgba.clone()) else {
            return false;
        };
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        img.save_with_format(path, image::ImageFormat::Png).is_ok()
    }
}

pub struct CoverCache {
    dir: Option<PathBuf>,
    /// dossier -> image trouvée (ou absence), pour ne lister chaque dossier qu'une fois
    /// (vidé par [`CoverCache::forget_folders`]).
    folders: Mutex<HashMap<PathBuf, Option<PathBuf>>>,
}

impl Default for CoverCache {
    fn default() -> Self {
        Self::new()
    }
}

impl CoverCache {
    /// Cache disque par défaut : `~/.cache/singalong/covers`.
    pub fn new() -> Self {
        Self::with_dir(ProjectDirs::from("", "", "singalong").map(|d| d.cache_dir().join("covers")))
    }

    pub fn with_dir(dir: Option<PathBuf>) -> Self {
        Self { dir, folders: Mutex::new(HashMap::new()) }
    }

    /// Oublie les images trouvées (ou absentes) : à appeler quand des fichiers ont pu changer.
    pub fn forget_folders(&self) {
        if let Ok(mut map) = self.folders.lock() {
            map.clear();
        }
    }

    /// Écrit la miniature de la piste `key` dans le dossier d'art (`~/.cache/singalong/art`) et
    /// retourne son chemin. Les plus anciens fichiers sont supprimés au-delà de 40.
    pub fn export_art(&self, key: &Path, thumb: &Thumb) -> Option<PathBuf> {
        let dir = self.dir.as_ref()?.parent()?.join("art");
        let mut h = DefaultHasher::new();
        key.hash(&mut h);
        // Le contenu compte aussi : une pochette remplacée change de fichier, donc d'URL.
        thumb.rgba.hash(&mut h);
        let file = dir.join(format!("{:016x}.png", h.finish()));
        if !file.exists() && !thumb.write_png(&file) {
            return None;
        }
        if let Ok(rd) = fs::read_dir(&dir) {
            let mut files: Vec<(std::time::SystemTime, PathBuf)> =
                rd.flatten().filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path()))).collect();
            if files.len() > 40 {
                files.sort();
                for (_, old) in files.iter().take(files.len() - 40) {
                    if old != &file {
                        let _ = fs::remove_file(old);
                    }
                }
            }
        }
        Some(file)
    }

    /// `cover.jpg` / `folder.png`… dans `dir` (insensible à la casse).
    pub fn folder_cover(&self, dir: &Path) -> Option<PathBuf> {
        if let Some(hit) = self.folders.lock().ok()?.get(dir) {
            return hit.clone();
        }
        let mut best: Option<(usize, PathBuf)> = None;
        if let Ok(rd) = fs::read_dir(dir) {
            for e in rd.flatten() {
                let p = e.path();
                let stem = p.file_stem().and_then(|s| s.to_str()).map(str::to_lowercase);
                let ext = p.extension().and_then(|s| s.to_str()).map(str::to_lowercase);
                let (Some(stem), Some(ext)) = (stem, ext) else { continue };
                if !FOLDER_EXTS.contains(&ext.as_str()) {
                    continue;
                }
                if let Some(rank) = FOLDER_NAMES.iter().position(|n| *n == stem) {
                    if best.as_ref().map(|(r, _)| rank < *r).unwrap_or(true) {
                        best = Some((rank, p));
                    }
                }
            }
        }
        let found = best.map(|(_, p)| p);
        if let Ok(mut map) = self.folders.lock() {
            map.insert(dir.to_owned(), found.clone());
        }
        found
    }

    /// Pochette d'un album : image du dossier si elle existe, sinon pochette
    /// intégrée de l'une des premières pistes.
    pub fn album_thumb(&self, tracks: &[PathBuf], size: u32) -> Option<Thumb> {
        let dir = tracks.first()?.parent()?;
        if let Some(file) = self.folder_cover(dir) {
            if let Some(t) = fs::read(&file).ok().and_then(|b| self.thumb_from_bytes(&b, size)) {
                return Some(t);
            }
        }
        tracks.iter().take(3).find_map(|t| self.embedded_thumb(t, size))
    }

    /// Pochette d'une piste : intégrée au fichier, sinon image du dossier.
    pub fn track_thumb(&self, track: &Path, size: u32) -> Option<Thumb> {
        if let Some(t) = self.embedded_thumb(track, size) {
            return Some(t);
        }
        let file = self.folder_cover(track.parent()?)?;
        fs::read(file).ok().and_then(|b| self.thumb_from_bytes(&b, size))
    }

    fn embedded_thumb(&self, track: &Path, size: u32) -> Option<Thumb> {
        let cover = tags::read_cover(track).ok().flatten()?;
        self.thumb_from_bytes(&cover.data, size)
    }

    fn thumb_from_bytes(&self, bytes: &[u8], size: u32) -> Option<Thumb> {
        let mut h = DefaultHasher::new();
        bytes.hash(&mut h);
        size.hash(&mut h);
        let cache_file = self.dir.as_ref().map(|d| d.join(format!("{:016x}.png", h.finish())));

        if let Some(f) = &cache_file {
            if let Ok(img) = image::open(f) {
                return Some(to_thumb(img));
            }
        }
        let img = image::load_from_memory(bytes).ok()?.thumbnail(size, size);
        if let Some(f) = &cache_file {
            if let Some(parent) = f.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let _ = img.save_with_format(f, image::ImageFormat::Png);
        }
        Some(to_thumb(img))
    }
}

/// Décode une image (PNG/JPEG) en RGBA, sans la redimensionner.
pub fn decode_rgba(bytes: &[u8]) -> Option<Thumb> {
    image::load_from_memory(bytes).ok().map(to_thumb)
}

fn to_thumb(img: image::DynamicImage) -> Thumb {
    let rgba = img.to_rgba8();
    Thumb { width: rgba.width(), height: rgba.height(), rgba: rgba.into_raw() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_png(path: &Path, w: u32, h: u32) {
        image::RgbaImage::from_pixel(w, h, image::Rgba([200, 30, 90, 255])).save(path).unwrap();
    }

    #[test]
    fn backdrop_is_small_and_picks_a_readable_text_colour() {
        let solid = |v: u8| Thumb { width: 300, height: 200, rgba: [v, v, v, 255].repeat(300 * 200) };
        let dark = solid(20).backdrop().unwrap();
        assert!(dark.width <= BACKDROP_SIZE && dark.height <= BACKDROP_SIZE);
        assert!(dark.is_dark(0.15));
        assert!(!solid(230).backdrop().unwrap().is_dark(0.15));
    }

    #[test]
    fn accent_follows_the_dominant_vivid_colour() {
        let image = |pixels: &[([u8; 3], usize)]| {
            let rgba: Vec<u8> = pixels.iter().flat_map(|(c, n)| [c[0], c[1], c[2], 255].repeat(*n)).collect();
            Thumb { width: (rgba.len() / 4) as u32, height: 1, rgba }
        };
        let lum = |c: [u8; 3]| 0.2126 * linear(c[0]) + 0.7152 * linear(c[1]) + 0.0722 * linear(c[2]);
        // surtout du gris, un peu de rouge, moins de bleu
        let accent = image(&[([128, 128, 128], 70), ([220, 30, 30], 20), ([30, 30, 220], 10)]).accent().unwrap();
        assert!(accent.base[0] > accent.base[1] && accent.base[0] > accent.base[2]);
        assert!((lum(accent.base) - BASE_LUMINANCE).abs() < 0.01);
        // un jaune très clair reste lisible
        let yellow = image(&[([255, 240, 90], 100)]).accent().unwrap();
        assert!((lum(yellow.base) - BASE_LUMINANCE).abs() < 0.01);
        assert!((lum(yellow.text) - TEXT_LUMINANCE).abs() < 0.01);
        assert_eq!(image(&[([20, 20, 20], 50), ([240, 240, 240], 50)]).accent(), None);
    }

    #[test]
    fn folder_changes_are_seen_once_forgotten() {
        let dir = tempfile::tempdir().unwrap();
        let tracks = vec![dir.path().join("01.flac")];
        let cache = CoverCache::with_dir(None);
        assert!(cache.folder_cover(dir.path()).is_none());

        // Ajout après une première recherche infructueuse.
        let added = dir.path().join("folder.png");
        write_png(&added, 40, 40);
        assert!(cache.folder_cover(dir.path()).is_none(), "résultat mémorisé");
        cache.forget_folders();
        assert_eq!(cache.folder_cover(dir.path()), Some(added.clone()));
        assert!(cache.album_thumb(&tracks, 256).is_some());

        // Renommage, puis suppression.
        let renamed = dir.path().join("cover.png");
        fs::rename(&added, &renamed).unwrap();
        cache.forget_folders();
        assert_eq!(cache.folder_cover(dir.path()), Some(renamed.clone()));
        fs::remove_file(&renamed).unwrap();
        cache.forget_folders();
        assert!(cache.folder_cover(dir.path()).is_none());
    }

    #[test]
    fn exported_art_changes_with_the_cover() {
        let dir = tempfile::tempdir().unwrap();
        let cache = CoverCache::with_dir(Some(dir.path().join("covers")));
        let solid = |v: u8| Thumb { width: 2, height: 2, rgba: [v, v, v, 255].repeat(4) };
        let track = dir.path().join("01.flac");
        let first = cache.export_art(&track, &solid(10)).unwrap();
        assert_eq!(cache.export_art(&track, &solid(10)), Some(first.clone()));
        let second = cache.export_art(&track, &solid(200)).unwrap();
        assert_ne!(first, second);
        assert!(second.is_file());
    }

    #[test]
    fn folder_cover_priority_thumbnail_and_disk_cache() {
        let dir = tempfile::tempdir().unwrap();
        let album = dir.path().join("Album");
        fs::create_dir_all(&album).unwrap();
        write_png(&album.join("Folder.PNG"), 40, 40);
        write_png(&album.join("Cover.png"), 800, 600);
        fs::write(album.join("01.flac"), b"pas un vrai fichier").unwrap();

        let cache_dir = dir.path().join("cache");
        let cache = CoverCache::with_dir(Some(cache_dir.clone()));

        // « cover » passe avant « folder », quelle que soit la casse.
        let found = cache.folder_cover(&album).unwrap();
        assert_eq!(found.file_name().unwrap(), "Cover.png");

        let tracks = vec![album.join("01.flac")];
        let t = cache.album_thumb(&tracks, 256).unwrap();
        assert!(t.width <= 256 && t.height <= 256 && t.width > t.height, "ratio conservé");
        assert_eq!(t.rgba.len(), (t.width * t.height * 4) as usize);
        assert_eq!(fs::read_dir(&cache_dir).unwrap().count(), 1, "miniature écrite sur disque");

        // Deuxième appel : relu depuis le cache disque.
        let again = cache.album_thumb(&tracks, 256).unwrap();
        assert_eq!((again.width, again.height), (t.width, t.height));
        assert_eq!(fs::read_dir(&cache_dir).unwrap().count(), 1);

        // Dossier sans image ni pochette intégrée.
        let empty = dir.path().join("Vide");
        fs::create_dir_all(&empty).unwrap();
        assert!(cache.album_thumb(&[empty.join("x.flac")], 256).is_none());
    }
}
