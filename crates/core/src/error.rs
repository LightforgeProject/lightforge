//! Each module owns a `thiserror` enum for what can go wrong there; the CLI
//! and GUI wrap those in `anyhow`.

/// Render an error together with everything that caused it, as one line.
///
/// `thiserror`'s `Display` drops the cause; walking `source` puts it back:
///
/// ```text
/// i/o error at /home/u/games/World of Warcraft: Permission denied (os error 13)
/// ```
///
/// Used where an error becomes a string.
pub fn chain(error: &dyn std::error::Error) -> String {
    let mut out = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        let text = cause.to_string();
        // `#[error(transparent)]` wraps without adding anything of its own, and
        // a format that already names its cause would say it twice.
        if !out.ends_with(&text) {
            out.push_str(": ");
            out.push_str(&text);
        }
        source = cause.source();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cause_is_appended_once_however_deep_it_sits() {
        #[derive(Debug, thiserror::Error)]
        #[error("i/o error at {path}")]
        struct Io {
            path: &'static str,
            source: std::io::Error,
        }

        let error = Io {
            path: "/games/World of Warcraft",
            source: std::io::Error::from(std::io::ErrorKind::PermissionDenied),
        };
        assert_eq!(
            chain(&error),
            "i/o error at /games/World of Warcraft: permission denied"
        );
    }

    #[test]
    fn a_message_that_already_carries_its_cause_does_not_repeat_it() {
        #[derive(Debug, thiserror::Error)]
        #[error("cannot read {path}: {source}")]
        struct Verbose {
            path: &'static str,
            source: std::io::Error,
        }

        let error = Verbose {
            path: "/tmp/x",
            source: std::io::Error::from(std::io::ErrorKind::NotFound),
        };
        assert_eq!(chain(&error), "cannot read /tmp/x: entity not found");
    }
}
