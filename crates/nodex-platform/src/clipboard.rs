use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::time::Duration;

pub const MAX_CLIPBOARD_TEXT_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipboardError {
    ContentNotAvailable,
    Occupied,
    Other(String),
}

pub trait ClipboardBackend {
    fn change_count(&self) -> Option<i64>;
    fn get_text(&mut self) -> Result<String, ClipboardError>;
    fn set_text(&mut self, text: &str) -> Result<(), ClipboardError>;
}

fn hash_str(s: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    s.hash(&mut hasher);
    hasher.finish()
}

pub fn normalize_line_endings_to_lf(text: &str) -> String {
    if !text.contains('\r') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\r' {
            if chars.peek() == Some(&'\n') {
                let _ = chars.next();
            }
            out.push('\n');
        } else {
            out.push(ch);
        }
    }
    out
}

pub fn format_text_for_os(lf_text: &str, windows_crlf: bool) -> String {
    let normalized = normalize_line_endings_to_lf(lf_text);
    if windows_crlf {
        normalized.replace('\n', "\r\n")
    } else {
        normalized
    }
}

pub fn format_text_for_local_os(lf_text: &str) -> String {
    format_text_for_os(lf_text, cfg!(target_os = "windows"))
}

pub fn recommended_poll_interval() -> Duration {
    if cfg!(any(target_os = "macos", target_os = "windows")) {
        Duration::from_millis(100)
    } else {
        Duration::from_millis(150)
    }
}

pub struct ArboardBackend {
    clipboard: Option<arboard::Clipboard>,
}

impl Default for ArboardBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl ArboardBackend {
    pub fn new() -> Self {
        Self { clipboard: None }
    }

    fn ensure_clipboard(&mut self) -> Result<&mut arboard::Clipboard, ClipboardError> {
        if self.clipboard.is_none() {
            let cb = arboard::Clipboard::new().map_err(map_arboard_error)?;
            self.clipboard = Some(cb);
        }
        Ok(self.clipboard.as_mut().unwrap())
    }
}

fn map_arboard_error(err: arboard::Error) -> ClipboardError {
    match err {
        arboard::Error::ContentNotAvailable => ClipboardError::ContentNotAvailable,
        arboard::Error::ClipboardOccupied => ClipboardError::Occupied,
        other => ClipboardError::Other(other.to_string()),
    }
}

impl ClipboardBackend for ArboardBackend {
    fn change_count(&self) -> Option<i64> {
        crate::clipboard_change_count()
    }

    fn get_text(&mut self) -> Result<String, ClipboardError> {
        let cb = self.ensure_clipboard()?;
        cb.get_text().map_err(map_arboard_error)
    }

    fn set_text(&mut self, text: &str) -> Result<(), ClipboardError> {
        for attempt in 0..3 {
            let res = {
                let cb = match self.ensure_clipboard() {
                    Ok(c) => c,
                    Err(e) => {
                        if e == ClipboardError::Occupied && attempt < 2 {
                            std::thread::sleep(Duration::from_millis(20));
                            continue;
                        }
                        return Err(e);
                    }
                };
                cb.set_text(text.to_owned()).map_err(map_arboard_error)
            };
            match res {
                Ok(()) => return Ok(()),
                Err(ClipboardError::Occupied) if attempt < 2 => {
                    std::thread::sleep(Duration::from_millis(20));
                }
                Err(e) => return Err(e),
            }
        }
        Err(ClipboardError::Occupied)
    }
}

pub struct ClipboardSyncEngine<B: ClipboardBackend> {
    backend: B,
    last_seen_hash: Option<u64>,
    last_change_count: Option<i64>,
    windows_crlf: bool,
}

impl<B: ClipboardBackend> ClipboardSyncEngine<B> {
    pub fn new_seeded(backend: B, windows_crlf: bool) -> Self {
        let mut engine = Self {
            backend,
            last_seen_hash: None,
            last_change_count: None,
            windows_crlf,
        };
        engine.resync_baseline();
        engine
    }

    pub fn resync_baseline(&mut self) {
        let cur_seq = self.backend.change_count();
        match self.backend.get_text() {
            Ok(raw) => {
                self.last_change_count = cur_seq;
                if raw.is_empty() || raw.len() > MAX_CLIPBOARD_TEXT_BYTES {
                    self.last_seen_hash = None;
                } else {
                    let lf = normalize_line_endings_to_lf(&raw);
                    self.last_seen_hash = Some(hash_str(&lf));
                }
            }
            Err(ClipboardError::ContentNotAvailable) => {
                self.last_change_count = cur_seq;
                self.last_seen_hash = None;
            }
            Err(_) => {
                // Leave last_change_count unset/unchanged so next poll retries.
                self.last_seen_hash = None;
            }
        }
    }

    pub fn poll_local_change(&mut self) -> Option<String> {
        let cur_seq = self.backend.change_count();
        if cur_seq.is_some() && cur_seq == self.last_change_count {
            return None;
        }

        match self.backend.get_text() {
            Ok(raw) => {
                self.last_change_count = cur_seq;
                if raw.is_empty() || raw.len() > MAX_CLIPBOARD_TEXT_BYTES {
                    return None;
                }
                let lf = normalize_line_endings_to_lf(&raw);
                let h = hash_str(&lf);
                if self.last_seen_hash == Some(h) {
                    return None;
                }
                self.last_seen_hash = Some(h);
                Some(lf)
            }
            Err(ClipboardError::ContentNotAvailable) => {
                self.last_change_count = cur_seq;
                // Clearing last_seen_hash allows re-copying the previous text after copying an image/file.
                self.last_seen_hash = None;
                None
            }
            Err(ClipboardError::Occupied) | Err(ClipboardError::Other(_)) => {
                // Do not advance last_change_count so we retry on the next tick.
                None
            }
        }
    }

    pub fn apply_remote_text(&mut self, remote_text: &str) -> Result<bool, String> {
        if remote_text.is_empty() || remote_text.len() > MAX_CLIPBOARD_TEXT_BYTES {
            return Ok(false);
        }
        let lf = normalize_line_endings_to_lf(remote_text);
        let h = hash_str(&lf);
        let cur_seq = self.backend.change_count();
        if self.last_seen_hash == Some(h)
            && (cur_seq.is_none() || cur_seq == self.last_change_count)
        {
            return Ok(false);
        }
        let local_text = format_text_for_os(&lf, self.windows_crlf);
        self.backend
            .set_text(&local_text)
            .map_err(|e| format!("clipboard set_text failed: {e:?}"))?;
        self.last_seen_hash = Some(h);
        self.last_change_count = self.backend.change_count();
        Ok(true)
    }
}

pub type SystemClipboardSync = ClipboardSyncEngine<ArboardBackend>;

pub fn new_system_seeded() -> SystemClipboardSync {
    ClipboardSyncEngine::new_seeded(ArboardBackend::new(), cfg!(target_os = "windows"))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct MockClipboard {
        seq: Option<i64>,
        text: Option<String>,
        next_get_err: Option<ClipboardError>,
        next_set_err: Option<ClipboardError>,
        set_calls: Vec<String>,
    }

    impl MockClipboard {
        fn with_seq(initial: Option<&str>) -> Self {
            Self {
                seq: Some(1),
                text: initial.map(str::to_string),
                next_get_err: None,
                next_set_err: None,
                set_calls: Vec::new(),
            }
        }

        fn user_copy(&mut self, text: &str) {
            self.text = Some(text.to_string());
            if let Some(s) = &mut self.seq {
                *s += 1;
            }
        }

        fn user_copy_non_text(&mut self) {
            self.text = None;
            if let Some(s) = &mut self.seq {
                *s += 1;
            }
        }
    }

    impl ClipboardBackend for MockClipboard {
        fn change_count(&self) -> Option<i64> {
            self.seq
        }

        fn get_text(&mut self) -> Result<String, ClipboardError> {
            if let Some(err) = self.next_get_err.take() {
                return Err(err);
            }
            self.text
                .clone()
                .ok_or(ClipboardError::ContentNotAvailable)
        }

        fn set_text(&mut self, text: &str) -> Result<(), ClipboardError> {
            if let Some(err) = self.next_set_err.take() {
                return Err(err);
            }
            self.text = Some(text.to_string());
            self.set_calls.push(text.to_string());
            if let Some(s) = &mut self.seq {
                *s += 1;
            }
            Ok(())
        }
    }

    #[test]
    fn initial_seed_does_not_re_emit_existing_text() {
        let mock = MockClipboard::with_seq(Some("existing"));
        let mut engine = ClipboardSyncEngine::new_seeded(mock, false);
        assert_eq!(engine.poll_local_change(), None);
    }

    #[test]
    fn repeat_copy_a_b_a_emits_a_again() {
        let mock = MockClipboard::with_seq(Some("A"));
        let mut engine = ClipboardSyncEngine::new_seeded(mock, false);
        assert_eq!(engine.poll_local_change(), None);

        assert_eq!(engine.apply_remote_text("B"), Ok(true));
        assert_eq!(engine.poll_local_change(), None);

        engine.backend.user_copy("A");
        assert_eq!(engine.poll_local_change(), Some("A".to_string()));
        assert_eq!(engine.poll_local_change(), None);
    }

    #[test]
    fn remote_write_does_not_echo_back() {
        let mock = MockClipboard::with_seq(None);
        let mut engine = ClipboardSyncEngine::new_seeded(mock, false);
        assert_eq!(engine.apply_remote_text("hello"), Ok(true));
        assert_eq!(engine.backend.set_calls, vec!["hello"]);
        assert_eq!(engine.poll_local_change(), None);
        // Duplicate remote write while unchanged is a no-op
        assert_eq!(engine.apply_remote_text("hello"), Ok(false));
    }

    #[test]
    fn crlf_and_lf_normalize_without_echo() {
        // Windows side converts incoming LF to CRLF and normalizes outgoing CRLF back to LF
        let win_mock = MockClipboard::with_seq(None);
        let mut win_engine = ClipboardSyncEngine::new_seeded(win_mock, true);
        assert_eq!(win_engine.apply_remote_text("line1\nline2\nline3"), Ok(true));
        assert_eq!(win_engine.backend.set_calls, vec!["line1\r\nline2\r\nline3"]);
        assert_eq!(win_engine.poll_local_change(), None);

        win_engine.backend.user_copy("foo\r\nbar\rbaz");
        assert_eq!(
            win_engine.poll_local_change(),
            Some("foo\nbar\nbaz".to_string())
        );

        // macOS/Linux side converts incoming CRLF to LF
        let unix_mock = MockClipboard::with_seq(None);
        let mut unix_engine = ClipboardSyncEngine::new_seeded(unix_mock, false);
        assert_eq!(unix_engine.apply_remote_text("a\r\nb\rc"), Ok(true));
        assert_eq!(unix_engine.backend.set_calls, vec!["a\nb\nc"]);
        assert_eq!(unix_engine.poll_local_change(), None);
    }

    #[test]
    fn occupied_error_on_poll_retries_on_next_tick() {
        let mock = MockClipboard::with_seq(Some("old"));
        let mut engine = ClipboardSyncEngine::new_seeded(mock, false);

        engine.backend.user_copy("new");
        engine.backend.next_get_err = Some(ClipboardError::Occupied);
        assert_eq!(engine.poll_local_change(), None);

        // Next tick sees the same seq, so it MUST retry and emit "new"
        assert_eq!(engine.poll_local_change(), Some("new".to_string()));
    }

    #[test]
    fn non_text_clipboard_clears_hash_for_recopy() {
        let mock = MockClipboard::with_seq(Some("secret"));
        let mut engine = ClipboardSyncEngine::new_seeded(mock, false);
        assert_eq!(engine.poll_local_change(), None);

        engine.backend.user_copy_non_text();
        assert_eq!(engine.poll_local_change(), None);

        engine.backend.user_copy("secret");
        assert_eq!(engine.poll_local_change(), Some("secret".to_string()));
    }

    #[test]
    fn write_failure_does_not_poison_last_seen_hash() {
        let mock = MockClipboard::with_seq(None);
        let mut engine = ClipboardSyncEngine::new_seeded(mock, false);

        engine.backend.next_set_err = Some(ClipboardError::Occupied);
        assert!(engine.apply_remote_text("retry-me").is_err());

        // Retrying the same remote text succeeds because hash was not poisoned
        assert_eq!(engine.apply_remote_text("retry-me"), Ok(true));
        assert_eq!(engine.backend.set_calls, vec!["retry-me"]);
    }

    #[test]
    fn empty_and_oversized_text_are_ignored() {
        let mock = MockClipboard::with_seq(None);
        let mut engine = ClipboardSyncEngine::new_seeded(mock, false);

        assert_eq!(engine.apply_remote_text(""), Ok(false));
        let huge = "x".repeat(MAX_CLIPBOARD_TEXT_BYTES + 1);
        assert_eq!(engine.apply_remote_text(&huge), Ok(false));

        engine.backend.user_copy("");
        assert_eq!(engine.poll_local_change(), None);

        engine.backend.user_copy(&huge);
        assert_eq!(engine.poll_local_change(), None);

        assert!(engine.backend.set_calls.is_empty());
    }
}
