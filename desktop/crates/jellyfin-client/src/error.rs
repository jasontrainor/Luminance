//! Error type for every call in this crate.

/// Errors returned by [`crate::JellyfinClient`].
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The server answered 401: the token is missing, expired or revoked. Log in again.
    #[error("not authorized (log in again)")]
    Unauthorized,
    /// The server could not be reached (connection refused, DNS, TLS, timeout).
    #[error("network error: {0}")]
    Network(String),
    /// The server answered with a non-success status other than 401.
    #[error("HTTP {0}: {1}")]
    Http(u16, String),
    /// The response body was not the JSON we expected.
    #[error("unexpected response: {0}")]
    Decode(String),
    /// `Source::Cache` was asked for and there is no cached copy (or no cache dir).
    #[error("not in cache")]
    NotCached,
    /// The call needs a logged-in session and there is none.
    #[error("not logged in")]
    NotLoggedIn,
    /// The server URL could not be parsed.
    #[error("invalid server URL: {0}")]
    InvalidUrl(String),
    /// A requested thing does not exist (e.g. user name not found, no media source).
    #[error("not found: {0}")]
    NotFound(String),
    /// Local disk error (cache or device-id file).
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

/// Result alias for this crate.
pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub(crate) fn from_reqwest(e: reqwest::Error) -> Self {
        if e.is_decode() {
            Error::Decode(e.to_string())
        } else if let Some(status) = e.status() {
            if status.as_u16() == 401 {
                Error::Unauthorized
            } else {
                Error::Http(status.as_u16(), e.to_string())
            }
        } else {
            // connect / timeout / request / body errors are all "can't talk to the server".
            Error::Network(e.to_string())
        }
    }

    /// True for errors where showing cached data and retrying later makes sense.
    pub fn is_offline(&self) -> bool {
        matches!(self, Error::Network(_))
    }
}
