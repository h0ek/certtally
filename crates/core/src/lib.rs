pub mod templates;
use semver::Version;

pub mod annual;

pub fn stable_update_available(current: &str, tag: &str) -> Result<bool, semver::Error> {
    let current = Version::parse(current)?;
    let candidate = Version::parse(tag.strip_prefix('v').unwrap_or(tag))?;
    Ok(candidate.pre.is_empty() && candidate > current)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stable_supersedes_alpha() {
        assert!(stable_update_available("1.0.0-alpha.1", "v1.0.0").unwrap());
    }

    #[test]
    fn compares_numeric_components() {
        assert!(stable_update_available("1.9.0", "v1.10.0").unwrap());
        assert!(!stable_update_available("1.10.0", "v1.9.0").unwrap());
    }

    #[test]
    fn ignores_prereleases_and_equal_versions() {
        assert!(!stable_update_available("1.0.0", "v2.0.0-beta.1").unwrap());
        assert!(!stable_update_available("1.0.0", "v1.0.0").unwrap());
    }

    #[test]
    fn rejects_invalid_versions() {
        assert!(stable_update_available("1.0.0", "latest").is_err());
    }
}

pub mod cpe;
pub mod domain;

pub mod provider_rules;
