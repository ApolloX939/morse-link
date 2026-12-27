//! Settings and training progress, kept as files.

use std::fs;
use std::io;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use directories::ProjectDirs;
use morse_core::morse::{MAX_WPM, MIN_WPM};
use morse_core::training::Progress;
use serde::{Deserialize, Serialize};

const SETTINGS: &str = "settings";
const PROGRESS: &str = "progress";

/// How to key.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Layout {
    /// One key, held for shorter or longer.
    #[default]
    OneKey,
    /// A key for dits and another for dahs.
    TwoKeys,
    /// A mouse button for dits and the other for dahs.
    MouseButtons,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub server: String,
    pub callsign: String,
    pub channel: String,
    pub wpm: u32,
    pub layout: Layout,
    /// Makes the left mouse button the dah.
    pub swap_mouse_buttons: bool,
    /// In training: how fast each character is, and how fast they follow each other.
    pub character_wpm: u32,
    pub overall_wpm: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            server: String::new(),
            callsign: String::new(),
            channel: String::new(),
            wpm: 12,
            layout: Layout::default(),
            swap_mouse_buttons: false,
            character_wpm: 20,
            overall_wpm: 10,
        }
    }
}

pub struct Store {
    folder: PathBuf,
}

impl Store {
    /// The usual place for this user's files, if the system has one.
    pub fn for_user() -> Option<Self> {
        let folders = ProjectDirs::from("io.github", "apollox939", "Morse Link")?;
        Some(Self::new(folders.data_dir().into()))
    }

    pub fn new(folder: PathBuf) -> Self {
        Self { folder }
    }

    pub fn load_settings(&self) -> Settings {
        let mut settings: Settings =
            self.load(SETTINGS, |json| serde_json::from_str(json).map_err(drop));
        for wpm in [
            &mut settings.wpm,
            &mut settings.character_wpm,
            &mut settings.overall_wpm,
        ] {
            *wpm = (*wpm).clamp(MIN_WPM, MAX_WPM);
        }
        settings
    }

    pub fn load_progress(&self) -> Progress {
        self.load(PROGRESS, |json| Progress::from_json(json).map_err(drop))
    }

    pub fn save_settings(&self, settings: &Settings) -> io::Result<()> {
        let json = serde_json::to_string_pretty(settings)?;
        self.save(SETTINGS, &json)
    }

    pub fn save_progress(&self, progress: &Progress) -> io::Result<()> {
        self.save(PROGRESS, &progress.to_json())
    }

    fn load<T: Default>(&self, name: &str, parse: impl Fn(&str) -> Result<T, ()>) -> T {
        let file = self.folder.join(format!("{name}.json"));
        let parsed = match fs::read(&file) {
            Ok(bytes) => std::str::from_utf8(&bytes).map_err(drop).and_then(parse),
            Err(_) => return T::default(),
        };
        parsed.unwrap_or_else(|()| {
            // Set it aside, so that the next save doesn't destroy it.
            let now = SystemTime::now().duration_since(UNIX_EPOCH);
            let seconds = now.map_or(0, |n| n.as_secs());
            let aside = self.folder.join(format!("{name}-damaged-{seconds}.json"));
            let _ = fs::rename(&file, aside);
            T::default()
        })
    }

    /// Replaces the file in one step, so a crash can't leave half of it.
    fn save(&self, name: &str, json: &str) -> io::Result<()> {
        fs::create_dir_all(&self.folder)?;
        let fresh = self.folder.join(format!("{name}.json.new"));
        fs::write(&fresh, json)?;
        fs::rename(fresh, self.folder.join(format!("{name}.json")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let name = format!("morse-desktop-{name}-{}", std::process::id());
            Self(std::env::temp_dir().join(name))
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn remembers_settings_and_progress() {
        let folder = Folder::new("remembers");
        let store = Store::new(folder.0.clone());
        assert_eq!(store.load_settings(), Settings::default());
        assert_eq!(store.load_progress(), Progress::default());

        let settings = Settings {
            callsign: "W1AW".into(),
            wpm: 18,
            ..Settings::default()
        };
        let mut progress = Progress::default();
        progress.set_known(5);
        store.save_settings(&settings).unwrap();
        store.save_progress(&progress).unwrap();
        store.save_progress(&progress).unwrap();
        assert_eq!(store.load_settings(), settings);
        assert_eq!(store.load_progress(), progress);
    }

    #[test]
    fn sets_damaged_files_aside() {
        let folder = Folder::new("damaged");
        fs::create_dir_all(&folder.0).unwrap();
        fs::write(folder.0.join("progress.json"), "{oops").unwrap();
        assert_eq!(
            Store::new(folder.0.clone()).load_progress(),
            Progress::default()
        );
        let names: Vec<_> = fs::read_dir(&folder.0)
            .unwrap()
            .map(|f| f.unwrap().file_name().into_string().unwrap())
            .collect();
        assert_eq!(names.len(), 1);
        assert!(names[0].starts_with("progress-damaged-"), "{names:?}");
    }

    #[test]
    fn corrects_impossible_speeds() {
        let folder = Folder::new("speeds");
        fs::create_dir_all(&folder.0).unwrap();
        fs::write(folder.0.join("settings.json"), r#"{"wpm": 0}"#).unwrap();
        let settings = Store::new(folder.0.clone()).load_settings();
        assert_eq!(settings.wpm, MIN_WPM);
        assert_eq!(settings.character_wpm, 20);
    }
}
