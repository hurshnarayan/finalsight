//! Compile-time release channel and developer-build detection.

/// Workspace version from `Cargo.toml`.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Return `true` when `version` carries the `-dev` prerelease marker.
pub const fn is_dev_version(version: &str) -> bool {
    let bytes = version.as_bytes();
    let needle = b"-dev";
    if bytes.len() < needle.len() {
        return false;
    }
    let mut i = 0;
    while i + needle.len() <= bytes.len() {
        if bytes[i] == needle[0]
            && bytes[i + 1] == needle[1]
            && bytes[i + 2] == needle[2]
            && bytes[i + 3] == needle[3]
        {
            return true;
        }
        i += 1;
    }
    false
}

/// True when compiled with the `experimental` feature.
pub const IS_EXPERIMENTAL: bool = cfg!(feature = "experimental");

/// True when compiled with debug assertions (`cargo run` / `dev` profile).
pub const IS_DEBUG: bool = cfg!(debug_assertions);

/// True for any non-public build (`debug`, `-dev` version, or `experimental`).
pub const IS_DEV_BUILD: bool = IS_DEBUG || IS_EXPERIMENTAL || is_dev_version(VERSION);

/// Channel name printed by `--version`.
pub const CHANNEL: &str = if IS_EXPERIMENTAL {
    "experimental"
} else if IS_DEV_BUILD {
    "dev"
} else {
    "stable"
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dev_version_detection_distinguishes_prerelease_and_stable_versions() {
        assert!(is_dev_version("0.1.0-dev"));
        assert!(is_dev_version("0.2.0-dev.3"));
        assert!(!is_dev_version("0.1.0"));
        assert!(!is_dev_version("1.2.3"));
    }
}
