//! Magisk on the phone: the build the system carries, its modules, and
//! whether Magisk's channel has a newer build. The recovery only reads
//! and marks what Magisk in the system acts on at its next start.

use super::*;

/// Which Magisk build one-click install patches the boot with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MagiskChannel {
    Stable,
    Alpha,
}

/// The Magisk build installed and its modules, as the page shows them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MagiskInfo {
    /// Empty when Magisk is not installed under /data/adb at all.
    pub version: String,
    pub version_code: i64,
    pub modules: Vec<MagiskModule>,
    /// Why the build could not be read, when it could not.
    pub error: Option<String>,
}

impl MagiskInfo {
    /// Whether a Magisk build is present to manage.
    pub fn installed(&self) -> bool {
        !self.version.is_empty()
    }
}

/// One Magisk module.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MagiskModule {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub enabled: bool,
}

/// How far asking Magisk's channel for a newer build has come.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum MagiskCheck {
    #[default]
    Idle,
    Asking,
    Failed(String),
    Answered(MagiskNewest),
}

/// What the channel the installed build belongs to says of its newest one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MagiskNewest {
    pub version: String,
    pub version_code: i64,
    pub url: String,
    /// The SHA-256 the release publishes of what [`MagiskNewest::url`]
    /// hands out, in hex, where it publishes one: `None` is that the
    /// download can be held against nothing, which the page says rather
    /// than leaving it to be taken as checked.
    pub sha256: Option<String>,
    pub newer: bool,
    /// The build the answer was compared with, as its scripts name it,
    /// such as 28.1 or 0972f67d-alpha.
    pub installed: String,
}

impl MagiskNewest {
    /// Whether the build compared is an alpha, which vvb2060 publishes as
    /// releases of its own: the check asks that channel of an alpha and
    /// Magisk's stable channel file of any other build.
    pub fn alpha(&self) -> bool {
        self.installed.contains("-alpha")
    }

    /// What is to be checked of the build before it is written, in the
    /// page's words: whether its release publishes a checksum to hold the
    /// download against, which is the one thing the page can promise.
    pub fn checksum_published(&self) -> bool {
        self.sha256.is_some()
    }
}

impl App {
    /// What the recovery read of Magisk under /data/adb. A phone with no
    /// Magisk yet is not an error: the page offers to install one.
    pub fn magisk_read(&mut self, info: Result<(String, i64, Vec<MagiskModule>), String>) {
        self.state.magisk = Some(match info {
            Ok((version, version_code, modules)) => Ok(MagiskInfo { version, version_code, modules, error: None }),
            Err(why) if why.contains("no Magisk") || why.contains("util_functions") || why.contains("/data/adb") => {
                Ok(MagiskInfo { version: String::new(), version_code: 0, modules: Vec::new(), error: None })
            }
            Err(why) => Err(why),
        });
        if matches!(self.screen(), Screen::Magisk | Screen::Advanced) {
            self.refresh();
        }
    }

    /// What Magisk's channel answered of a newer build.
    pub fn magisk_checked(&mut self, answer: Result<MagiskNewest, String>) {
        self.state.magisk_check = match answer {
            Ok(newest) => MagiskCheck::Answered(newest),
            Err(why) => MagiskCheck::Failed(why),
        };
        if matches!(self.screen(), Screen::Magisk) {
            self.refresh();
        }
    }

    /// Changing a module failed: the page says why. A change that went
    /// has the runtime read the list again before telling the page.
    pub fn magisk_failed(&mut self, why: String, now: u64) {
        self.report(&why, now);
    }

    /// One-click Magisk install finished: say how it went. A success is
    /// followed by the runtime reading the build again.
    pub fn magisk_installed(&mut self, outcome: Result<String, String>, now: u64) {
        match outcome {
            Ok(note) => self.report(&note, now),
            Err(why) => self.report(&why, now),
        }
    }

    /// An update finished: say how it went, and ask the channel again the
    /// next time the page is opened. What was installed is now the build
    /// the answer was about, so the answer is no longer one to act on.
    pub fn magisk_updated(&mut self, outcome: Result<String, String>, now: u64) {
        self.state.magisk_check = MagiskCheck::Idle;
        self.magisk_installed(outcome, now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::testing::*;

    fn magisk_info() -> MagiskInfo {
        MagiskInfo {
            version: "28.1".into(),
            version_code: 28100,
            modules: vec![MagiskModule {
                id: "demo".into(),
                name: "Demo".into(),
                version: "1.0".into(),
                description: "A module".into(),
                enabled: true,
            }],
            error: None,
        }
    }

    #[test]
    fn the_magisk_page_reads_as_it_opens_and_checks_when_online() {
        let (f, i) = (fonts(), info());
        let mut app = App::new(Screen::Advanced, W, H, PPD);
        assert_eq!(tap(&mut app, &f, &i, Action::Open(Screen::Magisk)), vec![Effect::ReadMagisk]);
        app.magisk_read(Ok(("0972f67d-alpha".into(), 31100, vec![])));
        assert!(app.state.magisk.as_ref().unwrap().is_ok());
        // Without a network the check asks for one on the WLAN page, as
        // the system update's own check does.
        assert!(tap(&mut app, &f, &i, Action::CheckMagisk).is_empty());
        assert_eq!(app.screen(), Screen::Wlan, "asking takes a network, which the WLAN page joins");
        app.key(Key::Back, 0);
        app.set_wlan(connected("Skyward"), 0);
        // Checking asks the channel only once an answer is wanted.
        let fx = tap(&mut app, &f, &i, Action::CheckMagisk);
        assert_eq!(fx, vec![Effect::CheckMagisk]);
        app.magisk_checked(Ok(MagiskNewest {
            version: "29.0".into(),
            version_code: 29000,
            url: "u".into(),
            sha256: None,
            newer: true,
            installed: "0972f67d-alpha".into(),
        }));
        let MagiskCheck::Answered(newest) = &app.state.magisk_check else { panic!("the answer is kept") };
        assert!(newest.alpha(), "an alpha build is asked of the alpha fork's channel");
        assert!(!newest.checksum_published(), "and this answer publishes nothing to hold a download against");
    }

    /// A newer build is a row that leads to a swipe, and the swipe is what
    /// writes it: no other control of the page runs an update.
    #[test]
    fn a_newer_build_is_written_on_a_swipe() {
        let (f, i) = (fonts(), info());
        let mut app = App::new(Screen::Magisk, W, H, PPD);
        app.magisk_read(Ok(("0972f67d-alpha".into(), 31100, vec![])));
        app.set_wlan(connected("Skyward"), 0);
        app.magisk_checked(Ok(MagiskNewest {
            version: "96221b69-alpha".into(),
            version_code: 31200,
            url: "https://github.com/vvb2060/Magisk/releases/download/31200/app-release.apk".into(),
            sha256: Some("2f0c5d0d8d6c9c5c4b8c1f0e3b7a6d5c4e3f2a1b0c9d8e7f6a5b4c3d2e1f0a9b".into()),
            newer: true,
            installed: "0972f67d-alpha".into(),
        }));
        let MagiskCheck::Answered(newest) = &app.state.magisk_check else { panic!("the answer is kept") };
        assert!(newest.checksum_published(), "the release publishes a SHA-256 to hold the download against");
        assert!(tap(&mut app, &f, &i, Action::UpdateMagisk).is_empty(), "the row opens the swipe, and writes nothing");
        assert_eq!(app.state.magisk_confirm, Some(MagiskConfirm::Update));
        assert_eq!(app.confirmed(Confirm::Magisk, 0), vec![Effect::UpdateMagisk]);
        assert_eq!(app.state.magisk_confirm, None, "the swipe is spent on the one write");
    }

    #[test]
    fn a_module_is_turned_off_and_the_list_read_again() {
        let (f, i) = (fonts(), info());
        let mut app = App::new(Screen::Magisk, W, H, PPD);
        app.magisk_read(Ok(("28.1".into(), 28100, vec![MagiskModule {
            id: "demo".into(),
            name: "Demo".into(),
            version: "1.0".into(),
            description: String::new(),
            enabled: true,
        }])));
        assert_eq!(
            tap(&mut app, &f, &i, Action::MagiskEnabled { index: 0, enabled: false }),
            vec![Effect::MagiskEnabled { id: "demo".into(), enabled: false }]
        );
        // Remove is an action the page's rows do not carry as a hit; it is
        // still answered when it is asked for.
        assert_eq!(
            app.act(Action::MagiskRemove(0), 0),
            vec![Effect::MagiskRemove("demo".into())]
        );
        let _ = magisk_info();
    }
}
