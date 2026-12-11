use crate::input::{InputEvent, Key};
use crate::state::ViewMode;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExplorerCommand {
    Back,
    Forward,
    Parent,
    Refresh,
    Home,
    Activate,
    ClearSelection,
    SelectFirst,
    SelectLast,
    SelectDelta(isize),
    SelectGrid { columns: usize, rows: isize },
    SetView(ViewMode),
    FocusAddress,
    FocusSearch,
    ToggleSettings,
    Quit,
}

pub fn command_for(event: InputEvent, grid_columns: usize) -> Option<ExplorerCommand> {
    let InputEvent::KeyDown { key, modifiers } = event else {
        return None;
    };
    let key = match key {
        Key::Character(character) => Key::Character(character.to_ascii_lowercase()),
        key => key,
    };
    match (key, modifiers.control, modifiers.alt) {
        (Key::Character('q'), true, _) => Some(ExplorerCommand::Quit),
        (Key::Character('l'), true, _) => Some(ExplorerCommand::FocusAddress),
        (Key::Character('f'), true, _) => Some(ExplorerCommand::FocusSearch),
        (Key::Character(','), true, _) => Some(ExplorerCommand::ToggleSettings),
        (Key::Character('1'), true, _) => Some(ExplorerCommand::SetView(ViewMode::Grid)),
        (Key::Character('2'), true, _) => Some(ExplorerCommand::SetView(ViewMode::List)),
        (Key::Left, _, true) => Some(ExplorerCommand::Back),
        (Key::Right, _, true) => Some(ExplorerCommand::Forward),
        (Key::Up, _, true) => Some(ExplorerCommand::Parent),
        (Key::Backspace, _, _) => Some(ExplorerCommand::Parent),
        (Key::Function(5), _, _) => Some(ExplorerCommand::Refresh),
        (Key::Enter, _, _) => Some(ExplorerCommand::Activate),
        (Key::Escape, _, _) => Some(ExplorerCommand::ClearSelection),
        (Key::Home, _, _) => Some(ExplorerCommand::SelectFirst),
        (Key::End, _, _) => Some(ExplorerCommand::SelectLast),
        (Key::Left, _, _) => Some(ExplorerCommand::SelectDelta(-1)),
        (Key::Right, _, _) => Some(ExplorerCommand::SelectDelta(1)),
        (Key::Up, _, _) => Some(ExplorerCommand::SelectGrid {
            columns: grid_columns,
            rows: -1,
        }),
        (Key::Down, _, _) => Some(ExplorerCommand::SelectGrid {
            columns: grid_columns,
            rows: 1,
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use crate::input::Modifiers;

    use super::*;

    #[test]
    fn shortcuts_map_without_terminal_protocol_details() {
        let key = |key, modifiers| InputEvent::KeyDown { key, modifiers };
        assert_eq!(
            command_for(key(Key::Function(5), Modifiers::default()), 4),
            Some(ExplorerCommand::Refresh)
        );
        assert_eq!(
            command_for(
                key(
                    Key::Left,
                    Modifiers {
                        alt: true,
                        ..Modifiers::default()
                    }
                ),
                4
            ),
            Some(ExplorerCommand::Back)
        );
        assert_eq!(
            command_for(key(Key::Down, Modifiers::default()), 4),
            Some(ExplorerCommand::SelectGrid {
                columns: 4,
                rows: 1
            })
        );
        assert_eq!(
            command_for(
                key(
                    Key::Character(','),
                    Modifiers {
                        control: true,
                        ..Modifiers::default()
                    }
                ),
                4
            ),
            Some(ExplorerCommand::ToggleSettings)
        );
    }
}
