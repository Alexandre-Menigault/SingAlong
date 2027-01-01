//! Écriture des champs ReplayGain. Chaque format est modifié avec son type de tag natif : passer
//! par le tag générique de lofty perdrait les trames qu'il ne connaît pas (notes, chapitres…).

use std::borrow::Cow;

use lofty::aac::AacFile;
use lofty::flac::FlacFile;
use lofty::id3::v2::{Frame, Id3v2Tag};
use lofty::iff::aiff::AiffFile;
use lofty::iff::wav::WavFile;
use lofty::mp4::{Atom, AtomData, AtomIdent, Ilst, Mp4File};
use lofty::mpeg::MpegFile;
use lofty::ogg::{VorbisComments, VorbisFile};

use super::*;

/// Modifie une copie du fichier puis la met à sa place : un arrêt en cours d'écriture ne peut
/// pas abîmer l'original, et le lecteur garde la version qu'il est en train de lire.
pub(super) fn write(path: &Path, fields: &[(&str, String)]) -> Result<()> {
    let path = fs::canonicalize(path)?;
    let mut name = std::ffi::OsString::from(".");
    name.push(path.file_name().ok_or_else(|| Error::BadPath(path.clone()))?);
    name.push(".singalong-tmp");
    let copy = path.with_file_name(name);
    let result = fs::copy(&path, &copy).map_err(Error::from).and_then(|_| {
        let mut file = OpenOptions::new().read(true).write(true).open(&copy)?;
        write_in_place(&mut file, fields)?;
        file.sync_all()?;
        fs::rename(&copy, &path)?;
        Ok(())
    });
    if result.is_err() {
        let _ = fs::remove_file(&copy);
    }
    result
}

fn write_in_place(file: &mut File, fields: &[(&str, String)]) -> Result<()> {
    let kind = Probe::new(std::io::BufReader::new(&mut *file)).guess_file_type()?.file_type();
    file.seek(SeekFrom::Start(0))?;
    let options = ParseOptions::new();

    // Lit le format `$type`, applique `$edit` puis réécrit le fichier.
    macro_rules! edit {
        ($type:ty, |$audio:ident| $edit:expr) => {{
            let mut $audio = <$type>::read_from(file, options)?;
            $edit;
            file.seek(SeekFrom::Start(0))?;
            $audio.save_to(file, WriteOptions::default())?;
        }};
    }
    // Conteneurs à tag ID3v2, créé au besoin à partir des autres tags pour ne rien masquer.
    macro_rules! edit_id3 {
        ($type:ty) => {{
            let generic = Probe::new(std::io::BufReader::new(&mut *file)).guess_file_type()?.read()?;
            file.seek(SeekFrom::Start(0))?;
            edit!($type, |audio| {
                if audio.id3v2().is_none() {
                    let seed: Option<Tag> = generic.first_tag().cloned();
                    audio.set_id3v2(seed.map(Id3v2Tag::from).unwrap_or_default());
                }
                if let Some(tag) = audio.id3v2_mut() {
                    set_id3(tag, fields);
                }
            })
        }};
    }

    match kind {
        Some(FileType::Mpeg) => edit_id3!(MpegFile),
        Some(FileType::Aac) => edit_id3!(AacFile),
        Some(FileType::Wav) => edit_id3!(WavFile),
        Some(FileType::Aiff) => edit_id3!(AiffFile),
        Some(FileType::Flac) => edit!(FlacFile, |audio| {
            if audio.vorbis_comments().is_none() {
                audio.set_vorbis_comments(VorbisComments::default());
            }
            if let Some(tag) = audio.vorbis_comments_mut() {
                set_vorbis(tag, fields);
            }
        }),
        Some(FileType::Vorbis) => edit!(VorbisFile, |audio| set_vorbis(audio.vorbis_comments_mut(), fields)),
        Some(FileType::Mp4) => edit!(Mp4File, |audio| {
            if audio.ilst().is_none() {
                audio.set_ilst(Ilst::default());
            }
            if let Some(tag) = audio.ilst_mut() {
                set_mp4(tag, fields);
            }
        }),
        _ => return Err(Error::Invalid(tr("this file format cannot store ReplayGain values"))),
    }
    Ok(())
}

fn set_id3(tag: &mut Id3v2Tag, fields: &[(&str, String)]) {
    for (key, value) in fields {
        // Une trame vide peut exister sous une autre casse.
        let old: Vec<String> = tag
            .clone()
            .into_iter()
            .filter_map(|f| match f {
                Frame::UserText(t) if t.description.eq_ignore_ascii_case(key) => Some(t.description.to_string()),
                _ => None,
            })
            .collect();
        for description in old {
            tag.remove_user_text(&description);
        }
        tag.insert_user_text((*key).to_owned(), value.clone());
    }
}

fn set_vorbis(tag: &mut VorbisComments, fields: &[(&str, String)]) {
    for (key, value) in fields {
        tag.remove(key).for_each(drop);
        tag.push((*key).to_owned(), value.clone());
    }
}

fn set_mp4(tag: &mut Ilst, fields: &[(&str, String)]) {
    for (key, value) in fields {
        let ident =
            AtomIdent::Freeform { mean: Cow::Borrowed("com.apple.iTunes"), name: Cow::Owned(key.to_ascii_lowercase()) };
        tag.remove(&ident).for_each(drop);
        tag.insert(Atom::new(ident, AtomData::UTF8(value.clone())));
    }
}
