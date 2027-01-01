//! What this machine is called where builds for it are published.

use ferridriver_product::{Build, Release};

#[cfg(target_os = "linux")]
use crate::linux;

/// The names a [`Build`] for this machine goes by, the most exact first: the release of its system
/// as Playwright names it, then its system and processor.
pub(crate) fn names() -> Vec<String> {
  let arch = std::env::consts::ARCH;
  let processor = match arch {
    "x86_64" => "x64",
    "aarch64" => "arm64",
    "x86" => "x86",
    other => other,
  };
  match std::env::consts::OS {
    #[cfg(target_os = "linux")]
    "linux" => vec![linux::host_platform(&os_release(), arch), format!("linux-{processor}")],
    #[cfg(unix)]
    "macos" => {
      let uname = rustix::system::uname();
      vec![
        mac_host_platform(&uname.release().to_string_lossy(), arch),
        format!("mac-{processor}"),
      ]
    },
    // Windows runs the programs for x64 on ARM too.
    "windows" if arch == "aarch64" => vec!["win-arm64".to_owned(), "win-x64".to_owned()],
    "windows" => vec![format!("win-{processor}")],
    os => vec![format!("{os}-{processor}")],
  }
}

/// What a Linux system says of itself, empty elsewhere.
pub(crate) fn os_release() -> String {
  std::fs::read_to_string("/etc/os-release").unwrap_or_default()
}

/// The build of `release` for a machine that goes by `names`.
pub(crate) fn build_for<'a>(release: &'a Release, names: &[String]) -> Option<&'a Build> {
  names
    .iter()
    .find_map(|name| release.builds.iter().find(|build| build.on == *name))
}

/// The newest macOS major that Playwright publishes builds for. A newer
/// Darwin, a beta say, takes this one's build.
#[cfg(any(unix, test))]
const LAST_STABLE_MACOS_MAJOR: u32 = 26;

/// The macOS platform name from the Darwin kernel release
/// (`uname -r`). Darwin 20 to 24 are macOS 11 to 15; Apple then jumped to
/// macOS 26 for Darwin 25.
#[cfg(any(unix, test))]
pub(crate) fn mac_host_platform(darwin_release: &str, arch: &str) -> String {
  let darwin = darwin_release
    .split('.')
    .next()
    .and_then(|major| major.parse::<u32>().ok())
    .unwrap_or(0);
  let version = match darwin {
    ..18 => "10.13".to_string(),
    18 => "10.14".to_string(),
    19 => "10.15".to_string(),
    20..25 => (darwin - 9).to_string(),
    _ => (darwin + 1).min(LAST_STABLE_MACOS_MAJOR).to_string(),
  };
  let suffix = if darwin >= 20 && arch == "aarch64" {
    "-arm64"
  } else {
    ""
  };
  format!("mac{version}{suffix}")
}

#[cfg(test)]
mod tests {
  use ferridriver_product::products::{CHROMIUM, FIREFOX, WEBKIT};

  use super::*;

  fn asset(release: Option<&Release>, names: &[&str]) -> Option<String> {
    let names: Vec<String> = names.iter().map(|name| (*name).to_owned()).collect();
    build_for(release?, &names).map(|build| build.asset.to_string())
  }

  #[test]
  fn darwin_releases_map_to_mac_platforms() {
    for (release, arch, platform) in [
      ("17.7.0", "x86_64", "mac10.13"),
      ("18.0.0", "x86_64", "mac10.14"),
      ("19.6.0", "x86_64", "mac10.15"),
      ("20.6.0", "aarch64", "mac11-arm64"),
      ("23.6.0", "aarch64", "mac14-arm64"),
      ("24.1.0", "x86_64", "mac15"),
      ("25.0.0", "aarch64", "mac26-arm64"),
      ("27.2.0", "aarch64", "mac26-arm64"),
    ] {
      assert_eq!(mac_host_platform(release, arch), platform, "{release} {arch}");
    }
  }

  #[test]
  fn each_system_takes_the_build_made_for_it() {
    let webkit = WEBKIT.description().release.as_ref();
    let firefox = FIREFOX.description().release.as_ref();
    for (release, on, built) in [
      (webkit, "mac14-arm64", Some("webkit-mac-14-arm64.zip")),
      (webkit, "mac15", Some("webkit-mac-15.zip")),
      (webkit, "mac26-arm64", Some("webkit-mac-26-arm64.zip")),
      (webkit, "mac13-arm64", None),
      (webkit, "debian12-arm64", Some("webkit-debian-12-arm64.zip")),
      (webkit, "ubuntu26.04-x64", Some("webkit-ubuntu-26.04.zip")),
      (webkit, "arch-x64", Some("webkit-ubuntu-24.04.zip")),
      (webkit, "ubuntu20.04-x64", None),
      (firefox, "debian13-x64", Some("firefox-debian-13.zip")),
      (firefox, "ubuntu26.04-arm64", Some("firefox-ubuntu-24.04-arm64.zip")),
      (firefox, "ubuntu20.04-x64", None),
      // One static build for each processor, for the same releases.
      (
        Some(&crate::playwright::FFMPEG),
        "debian13-arm64",
        Some("ffmpeg-linux-arm64.zip"),
      ),
      (Some(&crate::playwright::FFMPEG), "arch-x64", Some("ffmpeg-linux.zip")),
      (Some(&crate::playwright::FFMPEG), "ubuntu20.04-x64", None),
    ] {
      assert_eq!(asset(release, &[on]).as_deref(), built, "{on}");
    }
  }

  #[test]
  fn windows_on_arm_runs_the_build_for_x64_where_it_has_none_of_its_own() {
    let arm = ["win-arm64", "win-x64"];
    let chromium = CHROMIUM.description().release.as_ref();
    assert_eq!(asset(chromium, &arm).as_deref(), Some("win64/chrome-win64.zip"));
    let mozilla = FIREFOX
      .channel("moz-firefox")
      .and_then(|channel| channel.release.as_ref());
    assert!(asset(mozilla, &arm).unwrap().starts_with("win64-aarch64/"));
  }

  #[test]
  fn this_machine_has_a_name() {
    assert!(names().iter().all(|name| !name.is_empty()) && !names().is_empty());
  }
}
