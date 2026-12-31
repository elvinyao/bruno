//! B23: the fixed web addresses the app opens in the system browser
//! (Help › Documentation, the GitHub button, the error page's issues
//! link, global search's "Bruno Documentation"). Only these constants
//! can be opened, and the browser starts off the UI thread. Under test
//! nothing is launched: the address is recorded for the test thread to
//! read back.
use std::sync::Mutex;

/// An address the app may open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Link {
    /// Help › Documentation (Bruno's `main:open-docs`).
    Docs,
    /// Global search's "Bruno Documentation" result.
    SearchDocs,
    /// The status bar's GitHub Repository button.
    Github,
    /// Where the error page asks to report a crash.
    Issues,
}

impl Link {
    pub const fn url(self) -> &'static str {
        match self {
            Self::Docs => "https://docs.usebruno.com",
            Self::SearchDocs => "https://docs.usebruno.com/",
            Self::Github => "https://github.com/usebruno/bruno",
            Self::Issues => "https://github.com/usebruno/bruno/issues",
        }
    }
}

/// Links that failed to open, for the app to tell (taken each frame).
static FAILED: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Open `link` in the system browser, on a thread of its own.
pub fn open(link: Link) {
    let url = link.url();
    #[cfg(test)]
    OPENED.with(|o| o.borrow_mut().push(url.to_owned()));
    #[cfg(not(test))]
    std::thread::spawn(move || {
        if let Err(error) = webbrowser::open(url) {
            FAILED
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(format!("Could not open {url}: {error}"));
        }
    });
}

/// Messages for links that failed to open since the last call.
pub fn take_failures() -> Vec<String> {
    std::mem::take(&mut *FAILED.lock().unwrap_or_else(|e| e.into_inner()))
}

#[cfg(test)]
thread_local! {
    static OPENED: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The addresses [`open`] was asked for on this thread, taken.
#[cfg(test)]
pub fn take_opened() -> Vec<String> {
    OPENED.with(|o| std::mem::take(&mut *o.borrow_mut()))
}
