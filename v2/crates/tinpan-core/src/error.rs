use thiserror::Error;

/// A failure the app can say in one sentence. The message is already translated.
#[derive(Debug, Error)]
pub enum Error {
    /// Suno no longer accepts the sign-in (it said so; a network failure isn't this).
    #[error("{0}")]
    SignInRequired(String),

    /// Suno, or the network on the way, turned the request down. `status` is the HTTP status, if there was one.
    #[error("{message}")]
    Api { message: String, status: Option<u16> },

    #[error("{0}")]
    Io(String),
}

impl Error {
    pub fn api(message: impl Into<String>) -> Self {
        Error::Api { message: message.into(), status: None }
    }

    pub fn api_status(message: impl Into<String>, status: u16) -> Self {
        Error::Api { message: message.into(), status: Some(status) }
    }

    pub fn status(&self) -> Option<u16> {
        match self {
            Error::Api { status, .. } => *status,
            _ => None,
        }
    }

    /// Whether asking Suno the same thing again may work: it was busy, had a problem on its side, or the
    /// connection dropped.
    pub fn may_pass(&self) -> bool {
        matches!(self, Error::Api { status, .. } if status.is_none_or(|s| s == 429 || s >= 500))
    }
}

pub type Result<T> = std::result::Result<T, Error>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_busy_suno_or_a_lost_connection_may_pass() {
        assert!(Error::api("no connection").may_pass());
        for (status, passes) in [(429, true), (500, true), (503, true), (400, false), (403, false), (404, false)] {
            assert_eq!(Error::api_status("x", status).may_pass(), passes, "{status}");
        }
        assert!(!Error::SignInRequired("x".into()).may_pass());
        assert!(!Error::Io("x".into()).may_pass());
    }
}
