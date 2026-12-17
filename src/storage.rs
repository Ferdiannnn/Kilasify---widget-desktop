use crate::lyrics::{self, TimedLyrics};
use crate::media::Track;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

const MAX_LYRIC_BYTES: u64 = 1024 * 1024;
pub const MAX_OFFSET: i32 = 5000;

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "PascalCase")]
pub struct Position {
    pub left: i32,
    pub top: i32,
}

pub struct Store {
    root: PathBuf,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Visibility {
    pub clock: bool,
    pub spotify: bool,
    pub lyrics: bool,
}

impl Default for Visibility {
    fn default() -> Self {
        Self {
            clock: true,
            spotify: true,
            lyrics: true,
        }
    }
}

impl Store {
    pub fn open() -> io::Result<Self> {
        let local = std::env::var_os("LOCALAPPDATA").ok_or_else(|| {
            io::Error::new(io::ErrorKind::NotFound, "LOCALAPPDATA tidak tersedia.")
        })?;
        let local = Path::new(&local);
        let store = Self {
            root: local.join("Kilasify"),
        };
        store.migrate_legacy(&local.join("Sela"));
        Ok(store)
    }

    fn migrate_legacy(&self, directory: &Path) {
        for name in ["position.json", "automatic-lyrics.json"] {
            self.copy_legacy(directory, Path::new(name));
        }
        if let Ok(entries) = directory.join("lyrics").read_dir() {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_file()
                    && path
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("lrc"))
                {
                    self.copy_legacy(directory, &Path::new("lyrics").join(entry.file_name()));
                }
            }
        }
    }

    fn copy_legacy(&self, directory: &Path, name: &Path) {
        let destination = self.root.join(name);
        if destination.exists() {
            return;
        }
        let _ = (|| {
            let mut source = File::open(directory.join(name))?;
            let mut staged = stage(&destination)?;
            io::copy(&mut source, &mut staged)?;
            staged.persist_noclobber(&destination)?;
            Ok::<_, io::Error>(())
        })();
    }

    pub fn position(&self) -> Option<Position> {
        read_json(&self.root.join("position.json")).flatten()
    }

    pub fn save_position(&self, position: Option<Position>) -> io::Result<()> {
        write_json(&self.root.join("position.json"), &position)
    }

    pub fn automatic(&self) -> bool {
        read_json(&self.root.join("automatic-lyrics.json")).unwrap_or(true)
    }

    pub fn save_automatic(&self, automatic: bool) -> io::Result<()> {
        write_json(&self.root.join("automatic-lyrics.json"), &automatic)
    }

    pub fn startup_initialized(&self) -> io::Result<bool> {
        self.root.join("startup-initialized.json").try_exists()
    }

    pub fn mark_startup_initialized(&self) -> io::Result<()> {
        write_json(&self.root.join("startup-initialized.json"), &true)
    }

    fn offset_path(&self, track: &Track) -> PathBuf {
        self.root
            .join("lyric-offsets")
            .join(format!("{}.json", track_key(track)))
    }

    pub fn offset(&self, track: &Track) -> i32 {
        read_json(&self.offset_path(track))
            .unwrap_or(0_i32)
            .clamp(-MAX_OFFSET, MAX_OFFSET)
    }

    pub fn save_offset(&self, track: &Track, offset: i32) -> io::Result<()> {
        write_json(
            &self.offset_path(track),
            &offset.clamp(-MAX_OFFSET, MAX_OFFSET),
        )
    }

    fn lyric_path(&self, track: &Track) -> PathBuf {
        self.root
            .join("lyrics")
            .join(format!("{}.lrc", track_key(track)))
    }

    pub fn lyrics(&self, track: &Track) -> io::Result<Option<TimedLyrics>> {
        match read_lyric(&self.lyric_path(track)) {
            Ok(text) => parse_lyric(&text).map(Some),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    pub fn import(&self, track: &Track, path: &Path) -> io::Result<TimedLyrics> {
        let contents = read_lyric(path)?;
        let parsed = parse_lyric(&contents)?;
        let destination = self.lyric_path(track);
        let mut staged = stage(&destination)?;
        staged.write_all(contents.as_bytes())?;
        staged.persist(&destination)?;
        Ok(parsed)
    }

    pub fn visibility(&self) -> Visibility {
        read_json(&self.root.join("widget-visibility.json")).unwrap_or_else(|| Visibility {
            lyrics: read_json(&self.root.join("show-lyrics.json")).unwrap_or(true),
            ..Visibility::default()
        })
    }

    pub fn save_visibility(&self, visibility: Visibility) -> io::Result<()> {
        write_json(&self.root.join("widget-visibility.json"), &visibility)
    }
}

fn parse_lyric(text: &str) -> io::Result<TimedLyrics> {
    lyrics::lrc(text).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "File tidak berisi lirik dengan penanda waktu LRC.",
        )
    })
}

fn read_lyric(path: &Path) -> io::Result<String> {
    let mut bytes = Vec::new();
    File::open(path)?
        .take(MAX_LYRIC_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_LYRIC_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Ukuran file lirik melebihi 1 MB.",
        ));
    }
    let text = if let Some(rest) = bytes.strip_prefix(&[0xff, 0xfe, 0x00, 0x00]) {
        decode_utf32(rest, u32::from_le_bytes)
    } else if let Some(rest) = bytes.strip_prefix(&[0x00, 0x00, 0xfe, 0xff]) {
        decode_utf32(rest, u32::from_be_bytes)
    } else if let Some(rest) = bytes.strip_prefix(&[0xff, 0xfe]) {
        decode_utf16(rest, u16::from_le_bytes)
    } else if let Some(rest) = bytes.strip_prefix(&[0xfe, 0xff]) {
        decode_utf16(rest, u16::from_be_bytes)
    } else {
        String::from_utf8_lossy(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&bytes))
            .into_owned()
    };
    if text.len() as u64 > MAX_LYRIC_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Ukuran file lirik melebihi 1 MB saat disimpan sebagai UTF-8.",
        ));
    }
    Ok(text)
}

fn decode_utf16(bytes: &[u8], decode: fn([u8; 2]) -> u16) -> String {
    let (words, remainder) = bytes.as_chunks();
    char::decode_utf16(
        words
            .iter()
            .copied()
            .map(decode)
            .chain((!remainder.is_empty()).then_some(0xfffd)),
    )
    .map(|result| result.unwrap_or(char::REPLACEMENT_CHARACTER))
    .collect()
}

fn decode_utf32(bytes: &[u8], decode: fn([u8; 4]) -> u32) -> String {
    let (words, remainder) = bytes.as_chunks();
    words
        .iter()
        .copied()
        .map(decode)
        .chain((!remainder.is_empty()).then_some(0xfffd))
        .map(|value| char::from_u32(value).unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect()
}

fn read_json<T: DeserializeOwned>(path: &Path) -> Option<T> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

fn write_json(path: &Path, value: &impl Serialize) -> io::Result<()> {
    let mut staged = stage(path)?;
    serde_json::to_writer(staged.as_file_mut(), value)?;
    staged.persist(path)?;
    Ok(())
}

fn stage(path: &Path) -> io::Result<tempfile::NamedTempFile> {
    let parent = path.parent().expect("settings file has a parent directory");
    fs::create_dir_all(parent)?;
    tempfile::NamedTempFile::new_in(parent)
}

fn track_key(track: &Track) -> String {
    // Keep the exact System.Text.Json representation used by the WPF release.
    let mut json = String::from("{");
    for (key, value) in [
        ("Title", &track.title),
        ("Artist", &track.artist),
        ("Album", &track.album),
    ] {
        if json.len() > 1 {
            json.push(',');
        }
        write!(json, "\"{key}\":\"").unwrap();
        for unit in value.encode_utf16() {
            match unit {
                8 => json.push_str(r"\b"),
                9 => json.push_str(r"\t"),
                10 => json.push_str(r"\n"),
                12 => json.push_str(r"\f"),
                13 => json.push_str(r"\r"),
                92 => json.push_str(r"\\"),
                34 | 38 | 39 | 43 | 60 | 62 | 96 => write!(json, "\\u{unit:04X}").unwrap(),
                32..=126 => json.push(char::from(unit as u8)),
                _ => write!(json, "\\u{unit:04X}").unwrap(),
            }
        }
        json.push('"');
    }
    json.push('}');
    format!("{:X}", Sha256::digest(json))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widget_visibility_defaults_to_on_and_preserves_preferences() {
        let profile = tempfile::tempdir().unwrap();
        let store = Store {
            root: profile.path().to_path_buf(),
        };
        assert!(store.visibility() == Visibility::default());
        fs::write(store.root.join("show-lyrics.json"), "false").unwrap();
        assert!(!store.visibility().lyrics);
        let settings = Visibility {
            clock: false,
            spotify: true,
            lyrics: true,
        };
        store.save_visibility(settings).unwrap();
        let reopened = Store {
            root: profile.path().to_path_buf(),
        };
        assert!(reopened.visibility() == settings);
    }

    #[test]
    fn reads_wpf_profile_with_unicode_track_key() {
        let profile = tempfile::tempdir().unwrap();
        let store = Store {
            root: profile.path().into(),
        };
        let track = Track {
            title: "Bunga + Co. \"Mawar\"".into(),
            artist: "José & 雪".into(),
            album: "Edisi '24 🎵".into(),
        };
        let wpf_key = "A2746B6CF53ABDCABDCAD76E391D1E06181230A188F95F1E3A78A6F7EC6AE4D7";
        fs::write(
            store.root.join("position.json"),
            r#"{"Left":-20,"Top":150}"#,
        )
        .unwrap();
        fs::write(store.root.join("automatic-lyrics.json"), "false").unwrap();
        fs::create_dir_all(store.root.join("lyric-offsets")).unwrap();
        fs::write(
            store
                .root
                .join("lyric-offsets")
                .join(format!("{wpf_key}.json")),
            "-300",
        )
        .unwrap();
        fs::create_dir_all(store.root.join("lyrics")).unwrap();
        fs::write(
            store.root.join("lyrics").join(format!("{wpf_key}.lrc")),
            "[01:05]Baris dari versi WPF",
        )
        .unwrap();

        let position = store.position().unwrap();
        assert_eq!((position.left, position.top), (-20, 150));
        assert!(!store.automatic());
        assert_eq!(store.offset(&track), -300);
        assert_eq!(
            store.lyrics(&track).unwrap().unwrap().text,
            "Baris dari versi WPF"
        );
        store.save_offset(&track, 800).unwrap();
        assert_eq!(
            fs::read_to_string(
                store
                    .root
                    .join("lyric-offsets")
                    .join(format!("{wpf_key}.json"))
            )
            .unwrap(),
            "800"
        );
    }
}
