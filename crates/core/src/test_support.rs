//! Utilitaires partagés par les tests.

use std::fs;
use std::path::Path;

/// WAV PCM 8 kHz mono 8 bits, 1 seconde de silence.
pub(crate) fn write_wav(path: &Path) {
    let data_len: u32 = 8000;
    let mut b = Vec::new();
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data_len).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&8000u32.to_le_bytes());
    b.extend_from_slice(&8000u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&8u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data_len.to_le_bytes());
    b.extend(std::iter::repeat_n(128u8, data_len as usize));
    fs::write(path, b).expect("écriture du WAV de test");
}
