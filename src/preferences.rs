//! No session state, scan results, or consent to arm ever reaches disk.
use crate::rules::Rules;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

const VERSION: u8 = 2;
const LIMIT: u64 = 16 * 1024;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Example {
    #[default]
    Watch,
    Phone,
}

impl Example {
    pub fn name(self) -> &'static str {
        match self {
            Self::Watch => "Meu relógio",
            Self::Phone => "Meu celular",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Retention {
    Day,
    #[default]
    Week,
    Month,
}

impl Retention {
    pub fn days(self) -> u8 {
        match self {
            Self::Day => 1,
            Self::Week => 7,
            Self::Month => 30,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Options {
    pub history: bool,
    pub retention: Retention,
    pub notifications: bool,
    pub high_contrast: bool,
    pub reduce_motion: bool,
    pub large_controls: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Preferences {
    pub configured: bool,
    pub example: Example,
    pub rules: Rules,
    pub options: Options,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Document<T = Preferences> {
    version: u8,
    preferences: T,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Previous {
    configured: bool,
    example: Example,
    rules: Rules,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Legacy {
    version: u8,
    far_dbm: i16,
    near_dbm: i16,
}

pub fn location() -> Option<PathBuf> {
    dirs::config_dir().map(|root| root.join("perto").join("preferences.json"))
}

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "Preferências inválidas ou incompatíveis",
    )
}

fn decode(bytes: &[u8]) -> io::Result<Preferences> {
    let preferences = if let Ok(document) = serde_json::from_slice::<Document>(bytes) {
        if document.version != VERSION {
            return Err(invalid());
        }
        document.preferences
    } else if let Ok(document) = serde_json::from_slice::<Document<Previous>>(bytes) {
        if document.version != 1 {
            return Err(invalid());
        }
        let old = document.preferences;
        Preferences {
            configured: old.configured,
            example: old.example,
            rules: old.rules,
            options: Options::default(),
        }
    } else {
        // The draft v0 schema only supported thresholds. Require setup again.
        let old: Legacy = serde_json::from_slice(bytes).map_err(|_| invalid())?;
        if old.version != 0 {
            return Err(invalid());
        }
        Preferences {
            rules: Rules {
                far_dbm: old.far_dbm,
                near_dbm: old.near_dbm,
                ..Rules::default()
            },
            ..Preferences::default()
        }
    };
    preferences
        .rules
        .valid()
        .then_some(preferences)
        .ok_or_else(invalid)
}

pub fn load(path: &Path) -> io::Result<Preferences> {
    let file = match File::open(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Preferences::default()),
        other => other?,
    };
    let mut bytes = Vec::new();
    file.take(LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > LIMIT {
        return Err(invalid());
    }
    decode(&bytes)
}

pub fn save(path: &Path, preferences: &Preferences) -> io::Result<()> {
    if !preferences.rules.valid() {
        return Err(invalid());
    }
    write_json(
        path,
        &Document {
            version: VERSION,
            preferences: preferences.clone(),
        },
    )
}

pub(crate) fn write_json(path: &Path, data: &impl Serialize) -> io::Result<()> {
    let dir = path.parent().ok_or_else(invalid)?;
    fs::create_dir_all(dir)?;
    // Same filesystem, unique temporary file, replace even on Windows.
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer_pretty(&mut temp, data)?;
    temp.write_all(b"\n")?;
    temp.as_file().sync_all()?;
    temp.persist(path).map_err(|e| e.error)?;
    #[cfg(unix)]
    File::open(dir)?.sync_all()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atomic_replacement_keeps_last_valid_settings_and_no_authority() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test/preferences.json");
        assert_eq!(load(&path).unwrap(), Preferences::default());
        let mut p = Preferences::default();
        save(&path, &p).unwrap();
        p.configured = true;
        p.example = Example::Phone;
        p.rules.validity_hours = 2;
        save(&path, &p).unwrap();
        assert_eq!(load(&path).unwrap(), p);
        for field in ["armed", "unlocked", "last_password", "address"] {
            assert!(!fs::read_to_string(&path).unwrap().contains(field));
        }
        p.rules.validity_hours = 0;
        assert!(save(&path, &p).is_err());
        assert_eq!(load(&path).unwrap().rules.validity_hours, 2);
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
    }

    #[test]
    fn migration_revalidates_and_never_grants_consent() {
        let p = decode(br#"{"version":0,"far_dbm":-80,"near_dbm":-62}"#).unwrap();
        assert_eq!(p.rules.far_dbm, -80);
        assert!(!p.configured);
        for bytes in [
            &br#"{"version":0,"far_dbm":-55,"near_dbm":-60}"#[..],
            br#"{"version":0,"far_dbm":-65,"near_dbm":-60}"#,
            br#"{"version":0,"far_dbm":-75,"near_dbm":-60,"armed":true}"#,
            br#"{"version":99,"far_dbm":-80,"near_dbm":-60}"#,
            b"{}",
            b"not json",
        ] {
            assert_eq!(
                decode(bytes).unwrap_err().kind(),
                io::ErrorKind::InvalidData
            );
        }
        let mut value = serde_json::to_value(Document {
            version: VERSION,
            preferences: Preferences::default(),
        })
        .unwrap();
        for (key, bad) in [
            ("far_dbm", -101),
            ("near_dbm", -70),
            ("exit_seconds", 0),
            ("return_seconds", 61),
            ("validity_hours", 0),
            ("absence_minutes", 1441),
        ] {
            let mut copy = value.clone();
            copy["preferences"]["rules"][key] = bad.into();
            assert!(decode(&serde_json::to_vec(&copy).unwrap()).is_err());
        }
        value["version"] = 3.into();
        assert!(decode(&serde_json::to_vec(&value).unwrap()).is_err());
    }
}

#[cfg(test)]
#[test]
fn v1_migration_preserves_choices_and_leaves_optional_collection_off() {
    let mut p = serde_json::to_value(Preferences {
        configured: true,
        example: Example::Phone,
        ..Preferences::default()
    })
    .unwrap();
    p.as_object_mut().unwrap().remove("options");
    let mut doc = serde_json::json!({"version":1, "preferences": p});
    let decode_doc = |doc: &serde_json::Value| decode(&serde_json::to_vec(doc).unwrap());
    let old = decode_doc(&doc).unwrap();
    assert!(old.configured);
    assert_eq!(old.example, Example::Phone);
    assert_eq!(old.options, Options::default());
    doc["version"] = 2.into();
    assert!(decode_doc(&doc).is_err());
    doc["preferences"]["options"] = serde_json::to_value(Options::default()).unwrap();
    doc["preferences"]["options"]["retention"] = "Forever".into();
    assert!(decode_doc(&doc).is_err());
}
