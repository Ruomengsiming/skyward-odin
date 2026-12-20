//! Magisk's own update channel: the files repository it checks for a
//! newer build, as the Magisk app reads it.

use anyhow::{bail, Context, Result};
use serde::Deserialize;

/// Where Magisk publishes the newest build of each channel.
pub const STABLE: &str = "https://raw.githubusercontent.com/topjohnwu/magisk-files/master/stable.json";
/// topjohnwu's beta, which is not the channel the alpha builds this image
/// carries come from: those are vvb2060's, and their version codes order
/// them against that channel, not this one. Asking BETA in place of an
/// alpha channel would answer of a build that is not the one installed.
pub const BETA: &str = "https://raw.githubusercontent.com/topjohnwu/magisk-files/master/beta.json";
/// Where the alpha builds come from: vvb2060's Magisk, whose releases are
/// the alpha channel. Its releases are asked as GitHub's release of the
/// newest one, not as a channel file, because it publishes none.
pub const ALPHA: &str = "https://api.github.com/repos/vvb2060/Magisk/releases/latest";

/// The name the alpha fork gives the artefact of every release.
const ALPHA_APK: &str = "app-release.apk";

/// The version of GitHub's API the answer is read as, for any redirect
/// the raw content address takes.
const API_VERSION: &str = "2022-11-28";

/// What one of Magisk's channel files says of the newest build.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Newest {
    /// Its version name, such as 28.1 or a canary commit.
    pub version: String,
    /// Its version code, which numbers builds across channels.
    pub version_code: i64,
    /// Where the Magisk app downloads the build from.
    pub url: String,
    /// What the release notes say, where the file carries them.
    pub note: Option<String>,
    /// The SHA-256 the release publishes of what [`Newest::url`] hands
    /// out, in hex, where it publishes one. `None` is not "checked and
    /// sound": it is that there is nothing to check the download against.
    pub sha256: Option<String>,
    /// It is newer than the build installed, by version code.
    pub newer: bool,
}

#[derive(Deserialize)]
struct Channel {
    magisk: MagiskBuild,
}

#[derive(Deserialize)]
struct MagiskBuild {
    version: String,
    /// Magisk writes the code as a string in its channel file.
    #[serde(rename = "versionCode")]
    version_code: String,
    link: String,
    note: Option<String>,
}

/// The newest build `answer`, one of the channel files, tells of, as newer
/// than the installed build of version code `running` where it is.
pub fn newest(answer: &str, running: i64) -> Result<Newest> {
    let channel: Channel = serde_json::from_str(answer).context("read Magisk's channel file")?;
    let version_code: i64 = channel
        .magisk
        .version_code
        .trim()
        .parse()
        .with_context(|| format!("Magisk's channel names version code {:?}", channel.magisk.version_code))?;
    Ok(Newest {
        newer: version_code > running,
        version: channel.magisk.version,
        version_code,
        url: channel.magisk.link,
        note: channel.magisk.note,
        // The channel file says nothing of what the build's own bytes are.
        sha256: None,
    })
}

/// What GitHub's release of the alpha fork says of its newest build.
#[derive(Deserialize)]
struct AlphaRelease {
    tag_name: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    assets: Vec<AlphaAsset>,
}

#[derive(Deserialize)]
struct AlphaAsset {
    name: String,
    browser_download_url: String,
    digest: Option<String>,
}

/// The newest build `answer`, the alpha fork's release of it, tells of, as
/// newer than the installed build of version code `running`.
///
/// The fork names a release by the version code alone — the release titled
/// 0972f67d-alpha is tagged 31100, which is the MAGISK_VER_CODE the build's
/// own util_functions.sh carries — so the tag is the machine-readable
/// version code, and the title is the version name. That is the whole of
/// the ordering: the tag read as a number against the installed code, the
/// way the stable channel's version code is ordered. A release whose tag is
/// not a number is refused rather than ordered by some other reading of it:
/// the codes of both channels are one series, and a tag outside it says
/// nothing of what is newer.
pub fn alpha_newest(answer: &str, running: i64) -> Result<Newest> {
    let release: AlphaRelease = serde_json::from_str(answer).context("read the alpha fork's answer")?;
    let tag = release.tag_name.trim();
    let version_code: i64 = tag
        .parse()
        .with_context(|| format!("the alpha fork's newest release is tagged {tag}, which is not a version code"))?;
    let version = match release.name.as_deref().map(str::trim) {
        Some(name) if !name.is_empty() => name.to_string(),
        _ => tag.to_string(),
    };
    let asset = artefact(&release.assets).with_context(|| format!("the alpha fork's release of {version} names nothing to download"))?;
    Ok(Newest {
        newer: version_code > running,
        version,
        version_code,
        url: asset.browser_download_url.clone(),
        // The release's own words are its changelog, which is long and not
        // what the page has room for.
        note: None,
        sha256: asset.digest.as_deref().and_then(sha256_of),
    })
}

/// The asset of a release to download: the app the fork builds, or else a
/// zip of the same tools, or else nothing.
fn artefact(assets: &[AlphaAsset]) -> Option<&AlphaAsset> {
    let by = |wanted: &dyn Fn(&str) -> bool| assets.iter().find(|a| wanted(&a.name.to_lowercase()));
    by(&|name| name == ALPHA_APK).or_else(|| by(&|name| name.ends_with(".apk"))).or_else(|| by(&|name| name.ends_with(".zip")))
}

/// The SHA-256 GitHub gives an asset, in hex, where it gives one: a digest
/// of another kind is none, as the download can be held against neither.
fn sha256_of(digest: &str) -> Option<String> {
    let hex = digest.strip_prefix("sha256:")?;
    (hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit())).then(|| hex.to_lowercase())
}

/// Ask Magisk's channel for the newest stable build, as newer than the
/// installed build of version code `running`.
pub fn ask(agent: &ureq::Agent, running: i64) -> Result<Newest> {
    ask_channel(agent, STABLE, running)
}

/// Ask the channel file at `url` for the newest build, as newer than the
/// installed build of version code `running`.
pub fn ask_channel(agent: &ureq::Agent, url: &str, running: i64) -> Result<Newest> {
    let mut response = agent
        .get(url)
        .header("Accept", "application/json")
        .header("X-GitHub-Api-Version", API_VERSION)
        .header("User-Agent", format!("Skyward/{running}"))
        .call()
        .with_context(|| format!("ask {url}"))?;
    let status = response.status();
    let body = response.body_mut().read_to_string().with_context(|| format!("read the answer of {url}"))?;
    if !status.is_success() {
        bail!("Magisk's channel answered {status}");
    }
    newest(&body, running)
}

/// Ask the alpha fork's releases for its newest build, as newer than the
/// installed build of version code `running`.
pub fn ask_alpha(agent: &ureq::Agent, running: i64) -> Result<Newest> {
    let mut request = agent
        .get(ALPHA)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", API_VERSION)
        .header("User-Agent", format!("Skyward/{running}"));
    if let Some(token) = crate::http::token() {
        request = request.header("Authorization", format!("Bearer {token}"));
    }
    let mut response = request.call().with_context(|| format!("ask {ALPHA}"))?;
    let status = response.status();
    let body = response.body_mut().read_to_string().with_context(|| format!("read the answer of {ALPHA}"))?;
    if !status.is_success() {
        // Asked without an account, GitHub answers a set number of times an
        // hour to one address, and says so in the words this carries on. A
        // build that carries a token asks as its account, which that number
        // is not counted against.
        bail!(crate::github::refusal(status, &body));
    }
    alpha_newest(&body, running)
}

/// Ask the channel the installed `build` belongs to for its newest build:
/// the alpha fork's releases where the build names itself alpha, and
/// Magisk's stable channel file for any other. `running` is the installed
/// build's version code.
pub fn ask_installed(agent: &ureq::Agent, build: &str, running: i64) -> Result<Newest> {
    match is_alpha(build) {
        true => ask_alpha(agent, running),
        false => ask(agent, running),
    }
}

/// Whether `build` names an alpha, as the builds under /data/adb name
/// themselves: an alpha is a build of the fork's channel, which is asked of
/// its releases, and any other build is of Magisk's stable channel.
pub fn is_alpha(build: &str) -> bool {
    build.trim_end().ends_with("-alpha")
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANSWERED: &str = r#"{"magisk":{"version":"30.6","versionCode":"30600","link":"https://github.com/topjohnwu/Magisk/releases/download/v30.6/Magisk-v30.6.apk","note":"n"},"stub":{"versionCode":"0","link":""}}"#;

    /// What GitHub answered of the alpha fork's newest release on
    /// 2026-10-25, with the parts that do not matter here left out. Its tag
    /// is the version code and its title the version name, which is what the
    /// installed build's own util_functions.sh carries.
    const ANSWERED_ALPHA: &str = r#"{"tag_name":"31100","name":"0972f67d-alpha","draft":false,"prerelease":false,"assets":[{"url":"https://api.github.com/repos/vvb2060/Magisk/releases/assets/1","name":"app-release.apk","size":10683186,"digest":"sha256:2F0C5D0D8D6C9C5C4B8C1F0E3B7A6D5C4E3F2A1B0C9D8E7F6A5B4C3D2E1F0A9B","browser_download_url":"https://github.com/vvb2060/Magisk/releases/download/31100/app-release.apk"}]}"#;

    #[test]
    fn the_channel_file_gives_the_newest_build() {
        let n = newest(ANSWERED, 31100).unwrap();
        assert_eq!(n.version, "30.6");
        assert_eq!(n.version_code, 30600);
        assert!(!n.newer, "an alpha with a higher code is ahead of this stable");
        assert!(newest(ANSWERED, 28000).unwrap().newer);
        assert_eq!(n.sha256, None, "the channel file gives nothing to hold the download against");
        assert!(newest("{}", 1).is_err());
    }

    #[test]
    fn the_alpha_release_gives_its_build_and_what_can_be_checked_of_it() {
        let n = alpha_newest(ANSWERED_ALPHA, 31100).unwrap();
        assert_eq!(n.version, "0972f67d-alpha", "the title is the version name");
        assert_eq!(n.version_code, 31100, "the tag is the version code");
        assert_eq!(n.url, "https://github.com/vvb2060/Magisk/releases/download/31100/app-release.apk");
        assert_eq!(n.sha256.as_deref(), Some("2f0c5d0d8d6c9c5c4b8c1f0e3b7a6d5c4e3f2a1b0c9d8e7f6a5b4c3d2e1f0a9b"));
        assert!(!n.newer, "the same build");
        assert!(alpha_newest(ANSWERED_ALPHA, 31000).unwrap().newer, "the build before it");
        assert!(!alpha_newest(ANSWERED_ALPHA, 31101).unwrap().newer, "a build ahead of every release");
    }

    /// A release that says nothing to check its download against says so,
    /// rather than being read as one that does.
    #[test]
    fn an_alpha_release_with_no_digest_publishes_no_checksum() {
        let unsummed = ANSWERED_ALPHA.replace(r#""digest":"sha256:2F0C5D0D8D6C9C5C4B8C1F0E3B7A6D5C4E3F2A1B0C9D8E7F6A5B4C3D2E1F0A9B""#, r#""digest":null"#);
        assert_eq!(alpha_newest(&unsummed, 31000).unwrap().sha256, None);
        let another = ANSWERED_ALPHA.replace("sha256:", "md5:");
        assert_eq!(alpha_newest(&another, 31000).unwrap().sha256, None, "a digest the download cannot be held against");
        let short = ANSWERED_ALPHA.replace("2F0C5D0D8D6C9C5C4B8C1F0E3B7A6D5C4E3F2A1B0C9D8E7F6A5B4C3D2E1F0A9B", "2f0c5d0d");
        assert_eq!(alpha_newest(&short, 31000).unwrap().sha256, None, "half a digest");
    }

    /// The tag is the ordering, so a tag that is not a version code is
    /// refused instead of ordered as though it were one.
    #[test]
    fn an_alpha_release_tagged_without_a_version_code_is_refused() {
        let tagged = ANSWERED_ALPHA.replace(r#""tag_name":"31100""#, r#""tag_name":"alpha""#);
        let e = alpha_newest(&tagged, 31100).unwrap_err();
        assert!(e.to_string().contains("tagged alpha, which is not a version code"), "{e:#}");
        assert!(alpha_newest("{}", 1).is_err());
    }

    /// The artefact is the app the fork builds; a release that ships a zip
    /// of the same tools is read too, and one that ships neither is not
    /// guessed at.
    #[test]
    fn the_artefact_is_the_app_the_fork_builds() {
        let zipped = ANSWERED_ALPHA
            .replace(r#""name":"app-release.apk""#, r#""name":"Magisk-31100.zip""#)
            .replace("31100/app-release.apk", "31100/Magisk-31100.zip");
        assert_eq!(alpha_newest(&zipped, 31000).unwrap().url, "https://github.com/vvb2060/Magisk/releases/download/31100/Magisk-31100.zip");
        let nothing = ANSWERED_ALPHA.replace(r#""name":"app-release.apk""#, r#""name":"notes.md""#);
        assert!(alpha_newest(&nothing, 31000).is_err());
    }

    /// The build the check asks of is the one installed, so an alpha is
    /// asked of the fork and a stable build of the channel file.
    #[test]
    fn the_channel_asked_is_the_installed_build_s_own() {
        assert!(is_alpha("0972f67d-alpha"));
        assert!(is_alpha("0972f67d-alpha\n"), "as the scripts name it, with the line's end");
        assert!(!is_alpha("30.7"));
        assert!(!is_alpha(""));
        assert!(!is_alpha("alpha"), "the name alone is not a suffix of one");
        assert_eq!(ALPHA, "https://api.github.com/repos/vvb2060/Magisk/releases/latest");
    }
}
