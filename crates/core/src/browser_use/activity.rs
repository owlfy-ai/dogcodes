use std::time::{Duration, Instant};

const IDLE: Duration = Duration::from_millis(750);
const TYPING: Duration = Duration::from_secs(2);

#[derive(Default)]
pub(super) struct Activity {
    until: Option<Instant>,
    drag: Option<Instant>,
    composition: Option<Instant>,
    editor: Option<Instant>,
    injected: Vec<(&'static str, Instant)>,
}

impl Activity {
    pub fn busy(&self) -> bool {
        let now = Instant::now();
        [self.until, self.drag, self.composition, self.editor]
            .into_iter()
            .flatten()
            .any(|deadline| deadline > now)
    }

    // Input acknowledgements and renderer bindings travel independently.
    // Match each expected echo only once, even when it follows the reply.
    pub fn expect_echo(&mut self, kind: &'static str) {
        let now = Instant::now();
        self.injected.retain(|(_, deadline)| *deadline > now);
        self.injected.push((kind, now + Duration::from_millis(200)));
    }

    pub fn observe(&mut self, kind: &str) {
        let now = Instant::now();
        if let Some(index) = self
            .injected
            .iter()
            .position(|&(name, deadline)| name == kind && deadline > now)
        {
            self.injected.remove(index);
            return;
        }
        self.signal(kind);
    }

    pub fn signal(&mut self, kind: &str) {
        let now = Instant::now();
        // Bound holds in case a view disappears without sending the end event.
        let hold = Some(now + Duration::from_mins(1));
        match kind {
            "down" => self.drag = hold,
            "up" => self.drag = None,
            "compose" => self.composition = hold,
            "commit" => self.composition = None,
            "blur" => {
                self.drag = None;
                self.composition = None;
                return;
            }
            "editor" => self.editor = Some(now + Duration::from_secs(3)),
            "done" => self.editor = None,
            "wheel" | "key" | "edit" | "click" => {}
            _ => return,
        }
        let delay = if matches!(kind, "edit" | "commit") {
            TYPING
        } else {
            IDLE
        };
        self.until = self.until.max(Some(now + delay));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delayed_input_echo_does_not_mask_another_click() {
        let mut activity = Activity::default();
        activity.expect_echo("down");
        activity.expect_echo("up");
        activity.observe("down");
        activity.observe("up");
        assert!(!activity.busy());
        activity.observe("down");
        assert!(activity.busy());
    }

    #[test]
    fn drags_composition_and_sidebar_editing_outlast_idle() {
        for (start, end) in [("down", "up"), ("compose", "commit"), ("editor", "done")] {
            let mut activity = Activity::default();
            activity.signal(start);
            activity.until = None;
            assert!(activity.busy());
            activity.signal(end);
            assert!(activity.busy());
            activity.until = None;
            assert!(!activity.busy());
        }
    }
}
