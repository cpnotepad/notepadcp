// NotepadCP downstream change: one debounced trim per all-windows background interval.
use std::time::Duration;

use crate::platform::Instant;

#[derive(Default)]
pub(super) struct BackgroundMemory {
    idle_since: Option<Instant>,
    pub(super) trimmed: bool,
}

impl BackgroundMemory {
    /// Returns the next deadline and whether to trim now.
    pub(super) fn poll(
        &mut self,
        now: Instant,
        delay: Option<Duration>,
        all_background: bool,
    ) -> (Option<Instant>, bool) {
        let Some(delay) = delay.filter(|_| all_background) else {
            *self = Self::default();
            return (None, false);
        };
        if self.trimmed {
            return (None, false);
        }
        let since = *self.idle_since.get_or_insert(now);
        if now.saturating_duration_since(since) >= delay {
            self.trimmed = true;
            (None, true)
        } else {
            (since.checked_add(delay), false)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debounces_and_trims_only_once_until_restored() {
        let start = Instant::now();
        let delay = Duration::from_secs(5);
        let mut state = BackgroundMemory::default();
        assert_eq!(state.poll(start, Some(delay), true), (Some(start + delay), false));
        let quick = start + Duration::from_secs(1);
        assert_eq!(state.poll(quick, Some(delay), false), (None, false));
        assert_eq!(state.poll(quick, Some(delay), true), (Some(quick + delay), false));
        assert_eq!(state.poll(start + delay, Some(delay), true), (Some(quick + delay), false));
        assert_eq!(state.poll(quick + delay, Some(delay), true), (None, true));
        assert_eq!(state.poll(quick + delay * 2, Some(delay), true), (None, false));
        assert_eq!(state.poll(quick + delay * 2, Some(delay), false), (None, false));
        assert!(!state.trimmed);
    }

    #[test]
    fn disabled_or_visible_sibling_cancels_pending_trim() {
        let now = Instant::now();
        let delay = Duration::from_secs(5);
        let mut state = BackgroundMemory::default();
        assert_eq!(state.poll(now, None, true), (None, false));
        assert_eq!(state.poll(now, Some(delay), false), (None, false));
        assert_eq!(state.poll(now, Some(delay), true), (Some(now + delay), false));
        assert_eq!(state.poll(now + delay, None, true), (None, false));
        assert_eq!(state.poll(now + delay, Some(delay), true), (Some(now + delay * 2), false));
    }
}
