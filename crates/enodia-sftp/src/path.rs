use enodia_core::{Error, Result};

/// A single name that stays inside its directory on POSIX servers.
pub(crate) fn is_component(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && name.len() <= 255
        && !name.contains(['/', '\0'])
}

/// Joins a remote directory and one name.
pub fn child(directory: &str, name: &str) -> Result<String> {
    if !is_component(name) || directory.contains('\0') {
        return Err(Error::invalid("This name cannot be used."));
    }
    Ok(format!("{}/{name}", directory.trim_end_matches('/')))
}

/// Splits a remote path into directory and name.
pub fn parent(path: &str) -> Option<(&str, &str)> {
    let (directory, name) = path.trim_end_matches('/').rsplit_once('/')?;
    Some((if directory.is_empty() { "/" } else { directory }, name))
}

/// Checks that a name sent by the server is safe to create locally, on any
/// platform: no separators, drives, streams or device names.
pub fn local_name(name: &str) -> Result<&str> {
    const DEVICES: &[&str] = &["con", "prn", "aux", "nul", "conin$", "conout$"];
    let stem = name.split('.').next().unwrap_or(name).trim().to_lowercase();
    let numbered = ["com", "lpt"].iter().any(|prefix| {
        stem.strip_prefix(prefix)
            .is_some_and(|rest| rest.chars().count() == 1)
    });
    let safe = is_component(name)
        && !name.contains(['\\', ':', '\u{fffd}'])
        && !name.chars().any(char::is_control)
        && (!cfg!(windows)
            || (!name.contains(['<', '>', '"', '|', '?', '*'])
                && !name.ends_with(['.', ' '])
                && !DEVICES.contains(&stem.as_str())
                && !numbered));
    if safe {
        Ok(name)
    } else {
        Err(Error::invalid(
            "This file name cannot be used on this computer.",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[allow(clippy::unwrap_used)]
    fn names_cannot_leave_their_directory() {
        assert_eq!(child("/srv/", "a b").unwrap(), "/srv/a b");
        assert_eq!(child("/", "etc").unwrap(), "/etc");
        for bad in ["", ".", "..", "a/b", "../x", "/abs", "a\0"] {
            assert!(child("/srv", bad).is_err(), "{bad:?}");
            assert!(local_name(bad).is_err(), "{bad:?}");
        }
        for bad in ["..\\x", "C:evil", "a\nb", "file:stream"] {
            assert!(local_name(bad).is_err(), "{bad:?}");
        }
        assert_eq!(local_name("relatório.pdf").unwrap(), "relatório.pdf");
        assert_eq!(parent("/srv/a"), Some(("/srv", "a")));
        assert_eq!(parent("/a"), Some(("/", "a")));
    }
}
