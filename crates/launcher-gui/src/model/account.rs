//! Lightforge's own Battle.net sign-in, as the app sees it.

/// Where the sign-in stands. The work in a state is aborted with it, which
/// also closes the sign-in window.
#[derive(Debug, Default)]
pub(crate) enum Account {
    #[default]
    SignedOut,
    /// The keyring is being asked.
    Checking,
    /// Waiting for the user in the browser.
    SigningIn(#[allow(dead_code, reason = "aborts when dropped")] iced::task::Handle),
    SignedIn,
    /// Signed in, reading the accounts.
    Reading(#[allow(dead_code, reason = "aborts when dropped")] iced::task::Handle),
}
