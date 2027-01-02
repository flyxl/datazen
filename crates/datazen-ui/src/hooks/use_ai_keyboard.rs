
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AiKeyboardInput {
    composing: bool,
    clear_pending: bool,
}

impl AiKeyboardInput {
    pub fn composition_start(&mut self) {
        self.composing = true;
        self.clear_pending = false;
    }

    pub fn composition_end(&mut self) {
        self.clear_pending = true;
    }

    pub fn end_of_frame(&mut self) {
        if self.clear_pending {
            self.composing = false;
            self.clear_pending = false;
        }
    }

    pub fn on_key(&self, key: &rune::Key, shift: bool, native_is_composing: bool) -> Option<()> {
        if !matches!(key, rune::Key::Enter) {
            return None;
        }
        if shift || self.composing || native_is_composing {
            return None;
        }
        Some(())
    }

    pub fn is_composing(&self) -> bool {
        self.composing
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    #[test]
    fn plain_enter_submits_and_shift_enter_does_not() {
        let input = AiKeyboardInput::default();
        assert_eq!(input.on_key(&rune::Key::Enter, false, false), Some(()));
        assert_eq!(
            input.on_key(&rune::Key::Enter, true, false),
            None,
            "Shift+Enter is a newline"
        );
        assert_eq!(
            input.on_key(&rune::Key::Text("a".to_owned()), false, false),
            None
        );
        assert_eq!(input.on_key(&rune::Key::Escape, false, false), None);
    }

    #[test]
    fn composition_time_enter_never_submits() {
        let mut input = AiKeyboardInput::default();
        input.composition_start();
        assert!(input.is_composing());
        assert_eq!(input.on_key(&rune::Key::Enter, false, false), None);
        assert_eq!(
            AiKeyboardInput::default().on_key(&rune::Key::Enter, false, true),
            None
        );
    }

    #[test]
    fn the_composition_clear_lands_at_the_frame_boundary() {
        let mut input = AiKeyboardInput::default();
        input.composition_start();
        input.composition_end();
        assert!(input.is_composing());
        assert_eq!(input.on_key(&rune::Key::Enter, false, false), None);
        input.end_of_frame();
        assert!(!input.is_composing());
        assert_eq!(input.on_key(&rune::Key::Enter, false, false), Some(()));
        input.composition_start();
        assert_eq!(input.on_key(&rune::Key::Enter, false, false), None);
        input.composition_end();
        input.end_of_frame();
        assert!(!input.is_composing());
    }

    #[test]
    fn a_new_composition_cancels_a_pending_clear() {
        let mut input = AiKeyboardInput::default();
        input.composition_start();
        input.composition_end();
        input.composition_start();
        input.end_of_frame();
        assert!(input.is_composing(), "the second composition is still live");
    }
}
