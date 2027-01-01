//! What a Linux host is, in Playwright's terms, and the system packages that
//! each family of browsers needs on it.
//!
//! The apt tables are Playwright's own, copied from
//! `packages/playwright-core/src/server/registry/nativeDeps.ts`, and the
//! distribution detection follows its `hostPlatform.ts`. Playwright
//! publishes one table per release because package names change between
//! them (`libasound2` became `libasound2t64`, `libicu70` is `libicu72` on
//! Debian 12), so a list from one release fails `apt-get` on another. Its
//! arm64 tables are the x64 ones, so the architecture does not pick a
//! table. Arch is not something Playwright supports; its lists are ours.

use ferridriver_error::{FerriError, Result};
use ferridriver_product::Family;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PackageManager {
  Apt,
  Pacman,
}

/// Playwright's name for this host, such as `ubuntu24.04-arm64`, from the
/// contents of `/etc/os-release` and the CPU architecture.
pub(super) fn host_platform(os_release: &str, arch: &str) -> String {
  let suffix = if arch == "aarch64" { "-arm64" } else { "-x64" };
  let mut id = String::new();
  let mut version = String::new();
  for line in os_release.lines() {
    if let Some(value) = line.strip_prefix("ID=") {
      id = value.trim_matches('"').to_lowercase();
    } else if let Some(value) = line.strip_prefix("VERSION_ID=") {
      version = value.trim_matches('"').to_string();
    }
  }
  let major = version.split('.').next().and_then(|s| s.parse::<u32>().ok());
  let distro = match id.as_str() {
    "ubuntu" | "pop" | "neon" | "tuxedo" => match major {
      Some(..20) => "ubuntu18.04".to_string(),
      Some(20..22) => "ubuntu20.04".to_string(),
      Some(22..24) => "ubuntu22.04".to_string(),
      Some(24..26) | None => "ubuntu24.04".to_string(),
      Some(26..28) => "ubuntu26.04".to_string(),
      Some(_) => format!("ubuntu{version}"),
    },
    "linuxmint" => match major {
      Some(..=20) => "ubuntu20.04".to_string(),
      Some(21) => "ubuntu22.04".to_string(),
      _ => "ubuntu24.04".to_string(),
    },
    "debian" | "raspbian" => match version.as_str() {
      "11" => "debian11".to_string(),
      "12" => "debian12".to_string(),
      // Testing and unstable carry no VERSION_ID; Playwright treats
      // them as the newest release.
      "13" | "" => "debian13".to_string(),
      _ => "ubuntu24.04".to_string(),
    },
    "arch" | "manjaro" | "endeavouros" | "garuda" | "artix" | "cachyos" => "arch".to_string(),
    _ => "ubuntu24.04".to_string(),
  };
  format!("{distro}{suffix}")
}

/// The package manager and the deduplicated packages that browsers of
/// `families` need on `platform`, with the virtual display and the fonts that
/// every browser uses.
pub(super) fn packages(platform: &str, families: &[Family]) -> Result<(PackageManager, Vec<&'static str>)> {
  let distro = platform
    .strip_suffix("-arm64")
    .or_else(|| platform.strip_suffix("-x64"))
    .unwrap_or(platform);
  let (manager, table) = match distro {
    "ubuntu22.04" => (PackageManager::Apt, &UBUNTU_22_04),
    "ubuntu24.04" => (PackageManager::Apt, &UBUNTU_24_04),
    "ubuntu26.04" => (PackageManager::Apt, &UBUNTU_26_04),
    "debian12" => (PackageManager::Apt, &DEBIAN_12),
    "debian13" => (PackageManager::Apt, &DEBIAN_13),
    "arch" => (PackageManager::Pacman, &ARCH),
    _ => {
      return Err(FerriError::unavailable(format!(
        "no system dependency list for {platform}: lists exist for Ubuntu 22.04, 24.04 and 26.04, Debian 12 and 13, \
         and Arch Linux"
      )));
    },
  };
  let of_families = families.iter().flat_map(|family| table.family(*family));
  let mut packages: Vec<&'static str> = table.tools.iter().chain(of_families).copied().collect();
  packages.push(CA_CERTIFICATES);
  packages.sort_unstable();
  packages.dedup();
  Ok((manager, packages))
}

/// The system's CA certificates, which ferridriver's downloads verify
/// against. Playwright needs none, because Node bundles its own, so its
/// lists leave them out and a bare image has none. The package has this name
/// for apt and pacman alike.
const CA_CERTIFICATES: &str = "ca-certificates";

struct AptTable {
  tools: &'static [&'static str],
  chromium: &'static [&'static str],
  gecko: &'static [&'static str],
  webkit: &'static [&'static str],
}

impl AptTable {
  fn family(&self, family: Family) -> &'static [&'static str] {
    match family {
      Family::Chromium => self.chromium,
      Family::Gecko => self.gecko,
      Family::WebKit => self.webkit,
      Family::Own => &[],
    }
  }
}

/// pacman names for the same libraries the apt tables name.
const ARCH: AptTable = AptTable {
  tools: &[
    "xorg-server-xvfb",
    "noto-fonts-emoji",
    "fontconfig",
    "freetype2",
    "xorg-fonts-cyrillic",
    "xorg-fonts-type1",
    "ttf-liberation",
    "otf-ipafont",
    "wqy-zenhei",
    "gnu-free-fonts",
  ],
  chromium: &[
    "alsa-lib",
    "at-spi2-core",
    "cairo",
    "libcups",
    "dbus",
    "libdrm",
    "mesa",
    "glib2",
    "nspr",
    "nss",
    "pango",
    "libxcb",
    "libxcomposite",
    "libxdamage",
    "libxfixes",
    "libxrandr",
    "libxkbcommon",
    "libx11",
    "libxext",
    "wayland",
  ],
  gecko: &[
    "alsa-lib",
    "at-spi2-core",
    "ffmpeg",
    "cairo",
    "dbus",
    "fontconfig",
    "freetype2",
    "gdk-pixbuf2",
    "glib2",
    "gtk3",
    "pango",
    "libx11",
    "libxcb",
    "libxcomposite",
    "libxcursor",
    "libxdamage",
    "libxext",
    "libxfixes",
    "libxi",
    "libxrandr",
    "libxrender",
  ],
  webkit: &[
    "woff2",
    "libvpx",
    "opus",
    "libwebp",
    "harfbuzz-icu",
    "enchant",
    "hyphen",
    "libsecret",
    "libnotify",
    "mesa",
    "libxslt",
    "libevent",
    "libgudev",
    "libsoup3",
    "libavif",
    "gst-plugins-base",
    "gst-plugins-base-libs",
    "gst-plugins-good",
    "gst-plugins-bad",
    "gst-libav",
    "gtk4",
  ],
};

const UBUNTU_22_04: AptTable = AptTable {
  tools: &[
    "xvfb",
    "fonts-noto-color-emoji",
    "fonts-unifont",
    "libfontconfig1",
    "libfreetype6",
    "xfonts-cyrillic",
    "xfonts-scalable",
    "fonts-liberation",
    "fonts-ipafont-gothic",
    "fonts-wqy-zenhei",
    "fonts-tlwg-loma-otf",
    "fonts-freefont-ttf",
  ],
  chromium: &[
    "libasound2",
    "libatk-bridge2.0-0",
    "libatk1.0-0",
    "libatspi2.0-0",
    "libcairo2",
    "libcups2",
    "libdbus-1-3",
    "libdrm2",
    "libgbm1",
    "libglib2.0-0",
    "libnspr4",
    "libnss3",
    "libpango-1.0-0",
    "libwayland-client0",
    "libx11-6",
    "libxcb1",
    "libxcomposite1",
    "libxdamage1",
    "libxext6",
    "libxfixes3",
    "libxkbcommon0",
    "libxrandr2",
  ],
  gecko: &[
    "ffmpeg",
    "libasound2",
    "libatk1.0-0",
    "libcairo-gobject2",
    "libcairo2",
    "libdbus-1-3",
    "libdbus-glib-1-2",
    "libfontconfig1",
    "libfreetype6",
    "libgdk-pixbuf-2.0-0",
    "libglib2.0-0",
    "libgtk-3-0",
    "libpango-1.0-0",
    "libpangocairo-1.0-0",
    "libx11-6",
    "libx11-xcb1",
    "libxcb-shm0",
    "libxcb1",
    "libxcomposite1",
    "libxcursor1",
    "libxdamage1",
    "libxext6",
    "libxfixes3",
    "libxi6",
    "libxrandr2",
    "libxrender1",
    "libxtst6",
  ],
  webkit: &[
    "libsoup-3.0-0",
    "libenchant-2-2",
    "gstreamer1.0-libav",
    "gstreamer1.0-plugins-bad",
    "gstreamer1.0-plugins-base",
    "gstreamer1.0-plugins-good",
    "libicu70",
    "libatk-bridge2.0-0",
    "libatk1.0-0",
    "libcairo2",
    "libdbus-1-3",
    "libdrm2",
    "libegl1",
    "libepoxy0",
    "libevdev2",
    "libffi7",
    "libfontconfig1",
    "libfreetype6",
    "libgbm1",
    "libgdk-pixbuf-2.0-0",
    "libgles2",
    "libglib2.0-0",
    "libglx0",
    "libgstreamer-gl1.0-0",
    "libgstreamer-plugins-base1.0-0",
    "libgstreamer1.0-0",
    "libgtk-4-1",
    "libgudev-1.0-0",
    "libharfbuzz-icu0",
    "libharfbuzz0b",
    "libhyphen0",
    "libjpeg-turbo8",
    "liblcms2-2",
    "libmanette-0.2-0",
    "libnotify4",
    "libopengl0",
    "libopenjp2-7",
    "libopus0",
    "libpango-1.0-0",
    "libpng16-16",
    "libproxy1v5",
    "libsecret-1-0",
    "libwayland-client0",
    "libwayland-egl1",
    "libwayland-server0",
    "libwebpdemux2",
    "libwoff1",
    "libx11-6",
    "libxcomposite1",
    "libxdamage1",
    "libxkbcommon0",
    "libxml2",
    "libxslt1.1",
    "libx264-163",
    "libatomic1",
    "libevent-2.1-7",
    "libavif13",
  ],
};

const UBUNTU_24_04: AptTable = AptTable {
  tools: &[
    "xvfb",
    "fonts-noto-color-emoji",
    "fonts-unifont",
    "libfontconfig1",
    "libfreetype6",
    "xfonts-cyrillic",
    "xfonts-scalable",
    "fonts-liberation",
    "fonts-ipafont-gothic",
    "fonts-wqy-zenhei",
    "fonts-tlwg-loma-otf",
    "fonts-freefont-ttf",
  ],
  chromium: &[
    "libasound2t64",
    "libatk-bridge2.0-0t64",
    "libatk1.0-0t64",
    "libatspi2.0-0t64",
    "libcairo2",
    "libcups2t64",
    "libdbus-1-3",
    "libdrm2",
    "libgbm1",
    "libglib2.0-0t64",
    "libnspr4",
    "libnss3",
    "libpango-1.0-0",
    "libx11-6",
    "libxcb1",
    "libxcomposite1",
    "libxdamage1",
    "libxext6",
    "libxfixes3",
    "libxkbcommon0",
    "libxrandr2",
  ],
  gecko: &[
    "libasound2t64",
    "libatk1.0-0t64",
    "libavcodec60",
    "libcairo-gobject2",
    "libcairo2",
    "libdbus-1-3",
    "libfontconfig1",
    "libfreetype6",
    "libgdk-pixbuf-2.0-0",
    "libglib2.0-0t64",
    "libgtk-3-0t64",
    "libpango-1.0-0",
    "libpangocairo-1.0-0",
    "libx11-6",
    "libx11-xcb1",
    "libxcb-shm0",
    "libxcb1",
    "libxcomposite1",
    "libxcursor1",
    "libxdamage1",
    "libxext6",
    "libxfixes3",
    "libxi6",
    "libxrandr2",
    "libxrender1",
  ],
  webkit: &[
    "gstreamer1.0-libav",
    "gstreamer1.0-plugins-bad",
    "gstreamer1.0-plugins-base",
    "gstreamer1.0-plugins-good",
    "libicu74",
    "libatomic1",
    "libatk-bridge2.0-0t64",
    "libatk1.0-0t64",
    "libcairo-gobject2",
    "libcairo2",
    "libdbus-1-3",
    "libdrm2",
    "libenchant-2-2",
    "libepoxy0",
    "libevent-2.1-7t64",
    "libflite1",
    "libfontconfig1",
    "libfreetype6",
    "libgbm1",
    "libgdk-pixbuf-2.0-0",
    "libgles2",
    "libglib2.0-0t64",
    "libgstreamer-gl1.0-0",
    "libgstreamer-plugins-bad1.0-0",
    "libgstreamer-plugins-base1.0-0",
    "libgstreamer1.0-0",
    "libgtk-4-1",
    "libharfbuzz-icu0",
    "libharfbuzz0b",
    "libhyphen0",
    "libicu74",
    "libjpeg-turbo8",
    "liblcms2-2",
    "libmanette-0.2-0",
    "libopus0",
    "libpango-1.0-0",
    "libpangocairo-1.0-0",
    "libpng16-16t64",
    "libsecret-1-0",
    "libvpx9",
    "libwayland-client0",
    "libwayland-egl1",
    "libwayland-server0",
    "libwebp7",
    "libwebpdemux2",
    "libwoff1",
    "libx11-6",
    "libxkbcommon0",
    "libxml2",
    "libxslt1.1",
    "libx264-164",
    "libavif16",
  ],
};

const UBUNTU_26_04: AptTable = AptTable {
  tools: &[
    "xvfb",
    "fonts-noto-color-emoji",
    "fonts-unifont",
    "libfontconfig1",
    "libfreetype6",
    "xfonts-cyrillic",
    "xfonts-scalable",
    "fonts-liberation",
    "fonts-ipafont-gothic",
    "fonts-wqy-zenhei",
    "fonts-tlwg-loma-otf",
    "fonts-freefont-ttf",
  ],
  chromium: &[
    "libasound2t64",
    "libatk-bridge2.0-0t64",
    "libatk1.0-0t64",
    "libatspi2.0-0t64",
    "libcairo2",
    "libcups2t64",
    "libdbus-1-3",
    "libdrm2",
    "libgbm1",
    "libglib2.0-0t64",
    "libnspr4",
    "libnss3",
    "libpango-1.0-0",
    "libx11-6",
    "libxcb1",
    "libxcomposite1",
    "libxdamage1",
    "libxext6",
    "libxfixes3",
    "libxkbcommon0",
    "libxrandr2",
  ],
  gecko: &[
    "libasound2t64",
    "libatk1.0-0t64",
    "libavcodec62",
    "libcairo-gobject2",
    "libcairo2",
    "libdbus-1-3",
    "libfontconfig1",
    "libfreetype6",
    "libgdk-pixbuf-2.0-0",
    "libglib2.0-0t64",
    "libgtk-3-0t64",
    "libpango-1.0-0",
    "libpangocairo-1.0-0",
    "libx11-6",
    "libx11-xcb1",
    "libxcb-shm0",
    "libxcb1",
    "libxcomposite1",
    "libxcursor1",
    "libxdamage1",
    "libxext6",
    "libxfixes3",
    "libxi6",
    "libxrandr2",
    "libxrender1",
  ],
  webkit: &[
    "gstreamer1.0-libav",
    "gstreamer1.0-plugins-bad",
    "gstreamer1.0-plugins-base",
    "gstreamer1.0-plugins-good",
    "libicu78",
    "libatomic1",
    "libatk-bridge2.0-0t64",
    "libatk1.0-0t64",
    "libcairo-gobject2",
    "libcairo2",
    "libdbus-1-3",
    "libdrm2",
    "libenchant-2-2",
    "libepoxy0",
    "libevent-2.1-7t64",
    "libflite1",
    "libfontconfig1",
    "libfreetype6",
    "libgbm1",
    "libgdk-pixbuf-2.0-0",
    "libgles2",
    "libglib2.0-0t64",
    "libgstreamer-gl1.0-0",
    "libgstreamer-plugins-bad1.0-0",
    "libgstreamer-plugins-base1.0-0",
    "libgstreamer1.0-0",
    "libgtk-4-1",
    "libharfbuzz-icu0",
    "libharfbuzz0b",
    "libhyphen0",
    "libjpeg-turbo8",
    "liblcms2-2",
    "libmanette-0.2-0",
    "libopus0",
    "libpango-1.0-0",
    "libpangocairo-1.0-0",
    "libpng16-16t64",
    "libsecret-1-0",
    "libvpx12",
    "libwayland-client0",
    "libwayland-egl1",
    "libwayland-server0",
    "libwebp7",
    "libwebpdemux2",
    "libwoff1",
    "libx11-6",
    "libxkbcommon0",
    "libxml2-16",
    "libxslt1.1",
    "libx264-165",
    "libavif16",
  ],
};

const DEBIAN_12: AptTable = AptTable {
  tools: &[
    "xvfb",
    "fonts-noto-color-emoji",
    "fonts-unifont",
    "libfontconfig1",
    "libfreetype6",
    "xfonts-scalable",
    "fonts-liberation",
    "fonts-ipafont-gothic",
    "fonts-wqy-zenhei",
    "fonts-tlwg-loma-otf",
    "fonts-freefont-ttf",
  ],
  chromium: &[
    "libasound2",
    "libatk-bridge2.0-0",
    "libatk1.0-0",
    "libatspi2.0-0",
    "libcairo2",
    "libcups2",
    "libdbus-1-3",
    "libdrm2",
    "libgbm1",
    "libglib2.0-0",
    "libnspr4",
    "libnss3",
    "libpango-1.0-0",
    "libx11-6",
    "libxcb1",
    "libxcomposite1",
    "libxdamage1",
    "libxext6",
    "libxfixes3",
    "libxkbcommon0",
    "libxrandr2",
  ],
  gecko: &[
    "libasound2",
    "libatk1.0-0",
    "libavcodec59",
    "libcairo-gobject2",
    "libcairo2",
    "libdbus-1-3",
    "libdbus-glib-1-2",
    "libfontconfig1",
    "libfreetype6",
    "libgdk-pixbuf-2.0-0",
    "libglib2.0-0",
    "libgtk-3-0",
    "libharfbuzz0b",
    "libpango-1.0-0",
    "libpangocairo-1.0-0",
    "libx11-6",
    "libx11-xcb1",
    "libxcb-shm0",
    "libxcb1",
    "libxcomposite1",
    "libxcursor1",
    "libxdamage1",
    "libxext6",
    "libxfixes3",
    "libxi6",
    "libxrandr2",
    "libxrender1",
    "libxtst6",
  ],
  webkit: &[
    "libsoup-3.0-0",
    "gstreamer1.0-libav",
    "gstreamer1.0-plugins-bad",
    "gstreamer1.0-plugins-base",
    "gstreamer1.0-plugins-good",
    "libatk-bridge2.0-0",
    "libatk1.0-0",
    "libcairo2",
    "libdbus-1-3",
    "libdrm2",
    "libegl1",
    "libenchant-2-2",
    "libepoxy0",
    "libevdev2",
    "libfontconfig1",
    "libfreetype6",
    "libgbm1",
    "libgdk-pixbuf-2.0-0",
    "libgles2",
    "libglib2.0-0",
    "libglx0",
    "libgstreamer-gl1.0-0",
    "libgstreamer-plugins-base1.0-0",
    "libgstreamer1.0-0",
    "libgtk-4-1",
    "libgudev-1.0-0",
    "libharfbuzz-icu0",
    "libharfbuzz0b",
    "libhyphen0",
    "libicu72",
    "libjpeg62-turbo",
    "liblcms2-2",
    "libmanette-0.2-0",
    "libnotify4",
    "libopengl0",
    "libopenjp2-7",
    "libopus0",
    "libpango-1.0-0",
    "libpng16-16",
    "libproxy1v5",
    "libsecret-1-0",
    "libwayland-client0",
    "libwayland-egl1",
    "libwayland-server0",
    "libwebp7",
    "libwebpdemux2",
    "libwoff1",
    "libx11-6",
    "libxcomposite1",
    "libxdamage1",
    "libxkbcommon0",
    "libxml2",
    "libxslt1.1",
    "libatomic1",
    "libevent-2.1-7",
    "libavif15",
  ],
};

const DEBIAN_13: AptTable = AptTable {
  tools: &[
    "xvfb",
    "fonts-noto-color-emoji",
    "fonts-unifont",
    "libfontconfig1",
    "libfreetype6",
    "xfonts-scalable",
    "fonts-liberation",
    "fonts-ipafont-gothic",
    "fonts-wqy-zenhei",
    "fonts-tlwg-loma-otf",
    "fonts-freefont-ttf",
  ],
  chromium: &[
    "libasound2t64",
    "libatk-bridge2.0-0t64",
    "libatk1.0-0t64",
    "libatspi2.0-0t64",
    "libcairo2",
    "libcups2t64",
    "libdbus-1-3",
    "libdrm2",
    "libgbm1",
    "libglib2.0-0t64",
    "libnspr4",
    "libnss3",
    "libpango-1.0-0",
    "libx11-6",
    "libxcb1",
    "libxcomposite1",
    "libxdamage1",
    "libxext6",
    "libxfixes3",
    "libxkbcommon0",
    "libxrandr2",
  ],
  gecko: &[
    "libasound2",
    "libatk1.0-0t64",
    "libavcodec61",
    "libcairo-gobject2",
    "libcairo2",
    "libdbus-1-3",
    "libdbus-glib-1-2",
    "libfontconfig1",
    "libfreetype6",
    "libgdk-pixbuf-2.0-0",
    "libglib2.0-0t64",
    "libgtk-3-0t64",
    "libharfbuzz0b",
    "libpango-1.0-0",
    "libpangocairo-1.0-0",
    "libx11-6",
    "libx11-xcb1",
    "libxcb-shm0",
    "libxcb1",
    "libxcomposite1",
    "libxcursor1",
    "libxdamage1",
    "libxext6",
    "libxfixes3",
    "libxi6",
    "libxrandr2",
    "libxrender1",
    "libxtst6",
  ],
  webkit: &[
    "libsoup-3.0-0",
    "gstreamer1.0-libav",
    "gstreamer1.0-plugins-bad",
    "gstreamer1.0-plugins-base",
    "gstreamer1.0-plugins-good",
    "libatk-bridge2.0-0t64",
    "libatk1.0-0t64",
    "libcairo2",
    "libdbus-1-3",
    "libdrm2",
    "libegl1",
    "libenchant-2-2",
    "libepoxy0",
    "libevdev2",
    "libfontconfig1",
    "libfreetype6",
    "libgbm1",
    "libgdk-pixbuf-2.0-0",
    "libgles2",
    "libglib2.0-0t64",
    "libglx0",
    "libgstreamer-gl1.0-0",
    "libgstreamer-plugins-base1.0-0",
    "libgstreamer1.0-0",
    "libgtk-4-1",
    "libgudev-1.0-0",
    "libharfbuzz-icu0",
    "libharfbuzz0b",
    "libhyphen0",
    "libicu76",
    "libjpeg62-turbo",
    "liblcms2-2",
    "libmanette-0.2-0",
    "libnotify4",
    "libopengl0",
    "libopenjp2-7",
    "libopus0",
    "libpango-1.0-0",
    "libpng16-16t64",
    "libproxy1v5",
    "libsecret-1-0",
    "libwayland-client0",
    "libwayland-egl1",
    "libwayland-server0",
    "libwebp7",
    "libwebpdemux2",
    "libwoff1",
    "libx11-6",
    "libxcomposite1",
    "libxdamage1",
    "libxkbcommon0",
    "libxml2",
    "libxslt1.1",
    "libatomic1",
    "libevent-2.1-7t64",
    "libavif16",
  ],
};
#[cfg(test)]
mod tests {
  use super::*;

  fn os_release(id: &str, version: &str) -> String {
    format!("NAME=\"x\"\nID={id}\nVERSION_ID=\"{version}\"\n")
  }

  #[test]
  fn hosts_map_to_playwright_platforms() {
    assert_eq!(
      host_platform(&os_release("ubuntu", "24.04"), "x86_64"),
      "ubuntu24.04-x64"
    );
    assert_eq!(
      host_platform(&os_release("ubuntu", "24.10"), "aarch64"),
      "ubuntu24.04-arm64"
    );
    assert_eq!(
      host_platform(&os_release("ubuntu", "26.04"), "x86_64"),
      "ubuntu26.04-x64"
    );
    assert_eq!(host_platform(&os_release("pop", "22.04"), "x86_64"), "ubuntu22.04-x64");
    assert_eq!(
      host_platform(&os_release("linuxmint", "21.3"), "x86_64"),
      "ubuntu22.04-x64"
    );
    assert_eq!(host_platform(&os_release("debian", "12"), "aarch64"), "debian12-arm64");
    assert_eq!(host_platform("ID=debian\n", "x86_64"), "debian13-x64");
    assert_eq!(host_platform("ID=arch\nBUILD_ID=rolling\n", "x86_64"), "arch-x64");
    assert_eq!(host_platform(&os_release("fedora", "41"), "x86_64"), "ubuntu24.04-x64");
  }

  #[test]
  fn only_the_requested_browsers_are_installed() {
    let (manager, chromium) = packages("ubuntu24.04-x64", &[Family::Chromium]).unwrap();
    assert_eq!(manager, PackageManager::Apt);
    assert!(chromium.contains(&"libnss3"));
    assert!(chromium.contains(&"xvfb"));
    assert!(
      !chromium.contains(&"libgtk-4-1"),
      "WebKit's GTK came along: {chromium:?}"
    );
    assert!(
      !chromium.contains(&"libgtk-3-0t64"),
      "Firefox's GTK came along: {chromium:?}"
    );

    let (_, all) = packages("ubuntu24.04-x64", &[Family::Chromium, Family::Gecko, Family::WebKit]).unwrap();
    assert!(all.contains(&"libgtk-4-1") && all.contains(&"libgtk-3-0t64"));
    assert!(all.windows(2).all(|pair| pair[0] < pair[1]), "sorted and deduplicated");
  }

  #[test]
  fn debian_gets_debian_package_names() {
    let (_, packages) = packages("debian12-arm64", &[Family::Chromium, Family::WebKit]).unwrap();
    for ubuntu_only in ["libicu70", "libjpeg-turbo8", "libffi7", "libx264-163"] {
      assert!(
        !packages.contains(&ubuntu_only),
        "{ubuntu_only} is not a Debian 12 package"
      );
    }
    assert!(packages.contains(&"libasound2"));
  }

  #[test]
  fn every_list_brings_the_certificates_downloads_are_verified_against() {
    for platform in [
      "ubuntu22.04-x64",
      "ubuntu24.04-arm64",
      "ubuntu26.04-x64",
      "debian12-x64",
      "debian13-arm64",
      "arch-x64",
    ] {
      let (_, tools) = packages(platform, &[Family::Own]).unwrap();
      assert!(tools.contains(&"ca-certificates"), "{platform}: {tools:?}");
      let (_, webkit) = packages(platform, &[Family::WebKit]).unwrap();
      assert_eq!(
        webkit.iter().filter(|package| **package == "ca-certificates").count(),
        1,
        "{platform}"
      );
    }
  }

  #[test]
  fn releases_without_a_list_say_so() {
    let error = packages("ubuntu20.04-x64", &[Family::Chromium]).unwrap_err();
    assert!(error.to_string().contains("ubuntu20.04-x64"), "{error}");
    let (manager, _) = packages("arch-arm64", &[Family::Chromium]).unwrap();
    assert_eq!(manager, PackageManager::Pacman);
  }
}
