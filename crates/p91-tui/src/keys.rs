//! Key mapping for the terminal frontend.
//!
//! Mapping lives here rather than in [`p91_ui`] because the GUI binds the same
//! actions to different gestures; the state machine stays key-agnostic.

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use p91_ui::{Action, Mode, Screen};

/// Translate one key press into an action, if it means anything.
pub fn translate(key: KeyEvent, mode: &Mode) -> Option<Action> {
    if key.kind == KeyEventKind::Release {
        return None;
    }
    match mode {
        Mode::Help => return Some(Action::ToggleHelp),
        Mode::Prompt(_) => {
            return match key.code {
                KeyCode::Esc => Some(Action::PromptCancel),
                KeyCode::Enter => Some(Action::PromptSubmit),
                KeyCode::Backspace => Some(Action::PromptBackspace),
                KeyCode::Char(ch) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                    Some(Action::PromptChar(ch))
                }
                _ => None,
            };
        }
        Mode::Browse => {}
    }

    let action = match key.code {
        KeyCode::Esc => Action::Quit,
        KeyCode::Tab => Action::NextScreen,
        KeyCode::BackTab => Action::PrevScreen,
        KeyCode::Up => Action::Up,
        KeyCode::Down => Action::Down,
        KeyCode::Left => Action::Decrease,
        KeyCode::Right => Action::Increase,
        KeyCode::Home => Action::Select(0),
        KeyCode::End => Action::Select(usize::MAX),
        KeyCode::Enter | KeyCode::Char(' ') => Action::Activate,
        KeyCode::Char(ch) => match ch.to_ascii_lowercase() {
            'q' => Action::Quit,
            '?' => Action::ToggleHelp,
            'a' => Action::Apply,
            'b' => Action::Backup,
            'u' => Action::Restore,
            'r' => Action::Reload,
            's' => Action::SaveDraft,
            'v' => Action::Revert,
            'l' => Action::ToggleLanguage,
            'c' => Action::ClearLog,
            '1'..='8' => Action::Goto(Screen::ALL[(ch as u8 - b'1') as usize]),
            _ => return None,
        },
        _ => return None,
    };
    Some(action)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::KeyEventState;

    fn press(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    #[test]
    fn digits_jump_to_tabs() {
        assert_eq!(
            translate(press(KeyCode::Char('1')), &Mode::Browse),
            Some(Action::Goto(Screen::Device))
        );
        assert_eq!(
            translate(press(KeyCode::Char('8')), &Mode::Browse),
            Some(Action::Goto(Screen::Log))
        );
        assert_eq!(translate(press(KeyCode::Char('9')), &Mode::Browse), None);
    }

    #[test]
    fn prompt_mode_swallows_navigation_keys() {
        let prompt = Mode::Prompt(p91_ui::Prompt {
            title: String::new(),
            hint: String::new(),
            buffer: String::new(),
            target: p91_ui::PromptTarget::SaveProfile,
        });
        assert_eq!(
            translate(press(KeyCode::Char('q')), &prompt),
            Some(Action::PromptChar('q'))
        );
        assert_eq!(
            translate(press(KeyCode::Enter), &prompt),
            Some(Action::PromptSubmit)
        );
        assert_eq!(
            translate(press(KeyCode::Esc), &prompt),
            Some(Action::PromptCancel)
        );
        assert_eq!(translate(press(KeyCode::Tab), &prompt), None);
    }

    #[test]
    fn help_closes_on_any_key_and_releases_are_ignored() {
        assert_eq!(
            translate(press(KeyCode::F(5)), &Mode::Help),
            Some(Action::ToggleHelp)
        );
        let release = KeyEvent {
            code: KeyCode::Char('a'),
            modifiers: KeyModifiers::NONE,
            kind: KeyEventKind::Release,
            state: KeyEventState::NONE,
        };
        assert_eq!(translate(release, &Mode::Browse), None);
    }

    #[test]
    fn letters_map_to_the_documented_operations() {
        let cases = [
            ('a', Action::Apply),
            ('b', Action::Backup),
            ('u', Action::Restore),
            ('r', Action::Reload),
            ('s', Action::SaveDraft),
            ('v', Action::Revert),
            ('l', Action::ToggleLanguage),
            ('?', Action::ToggleHelp),
            ('q', Action::Quit),
        ];
        for (ch, expected) in cases {
            assert_eq!(
                translate(press(KeyCode::Char(ch)), &Mode::Browse),
                Some(expected),
                "key {ch}"
            );
        }
    }
}
