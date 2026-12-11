use std::time::Duration;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Point {
    pub x: u16,
    pub y: u16,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Modifiers {
    pub shift: bool,
    pub control: bool,
    pub alt: bool,
    pub super_key: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Key {
    Character(char),
    Enter,
    Escape,
    Backspace,
    Tab,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    Delete,
    Function(u8),
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PointerButton {
    Primary,
    Secondary,
    Middle,
    Other(u8),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PointerSource {
    Mouse,
    Touch,
    Pen,
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InputEvent {
    KeyDown {
        key: Key,
        modifiers: Modifiers,
    },
    KeyUp {
        key: Key,
        modifiers: Modifiers,
    },
    PointerMove {
        position: Point,
        source: PointerSource,
    },
    PointerDown {
        position: Point,
        button: PointerButton,
        source: PointerSource,
    },
    PointerUp {
        position: Point,
        button: PointerButton,
        source: PointerSource,
    },
    Click {
        position: Point,
        source: PointerSource,
    },
    DoubleClick {
        position: Point,
        source: PointerSource,
    },
    LongPress {
        position: Point,
        source: PointerSource,
    },
    Scroll {
        position: Point,
        lines_x: i16,
        lines_y: i16,
    },
    Drag {
        from: Point,
        to: Point,
        button: PointerButton,
        source: PointerSource,
    },
    Resize {
        width: u16,
        height: u16,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Press {
    position: Point,
    button: PointerButton,
    source: PointerSource,
    at: Duration,
}

#[derive(Clone, Copy, Debug)]
pub struct InputNormalizer {
    press: Option<Press>,
    last_click: Option<(Point, PointerSource, Duration)>,
    double_click_interval: Duration,
    long_press_interval: Duration,
}

impl Default for InputNormalizer {
    fn default() -> Self {
        Self {
            press: None,
            last_click: None,
            double_click_interval: Duration::from_millis(500),
            long_press_interval: Duration::from_millis(600),
        }
    }
}

impl InputNormalizer {
    pub fn pointer_down(
        &mut self,
        position: Point,
        button: PointerButton,
        source: PointerSource,
        at: Duration,
    ) -> InputEvent {
        self.press = Some(Press {
            position,
            button,
            source,
            at,
        });
        InputEvent::PointerDown {
            position,
            button,
            source,
        }
    }

    pub fn pointer_move(&self, position: Point) -> InputEvent {
        match self.press {
            Some(press) if press.position != position => InputEvent::Drag {
                from: press.position,
                to: position,
                button: press.button,
                source: press.source,
            },
            Some(press) => InputEvent::PointerMove {
                position,
                source: press.source,
            },
            None => InputEvent::PointerMove {
                position,
                source: PointerSource::Unknown,
            },
        }
    }

    pub fn pointer_up(
        &mut self,
        position: Point,
        button: PointerButton,
        source: PointerSource,
        at: Duration,
    ) -> Vec<InputEvent> {
        let mut events = vec![InputEvent::PointerUp {
            position,
            button,
            source,
        }];
        let Some(press) = self.press.take() else {
            return events;
        };
        if press.button != button || press.position != position {
            return events;
        }
        if at.saturating_sub(press.at) >= self.long_press_interval {
            events.push(InputEvent::LongPress { position, source });
            self.last_click = None;
            return events;
        }
        let is_double = self
            .last_click
            .is_some_and(|(last_position, last_source, last_at)| {
                last_position == position
                    && last_source == source
                    && at.saturating_sub(last_at) <= self.double_click_interval
            });
        if is_double {
            events.push(InputEvent::DoubleClick { position, source });
            self.last_click = None;
        } else {
            events.push(InputEvent::Click { position, source });
            self.last_click = Some((position, source, at));
        }
        events
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mouse_and_touch_share_click_semantics() {
        for source in [PointerSource::Mouse, PointerSource::Touch] {
            let mut normalizer = InputNormalizer::default();
            normalizer.pointer_down(
                Point { x: 4, y: 2 },
                PointerButton::Primary,
                source,
                Duration::ZERO,
            );
            let events = normalizer.pointer_up(
                Point { x: 4, y: 2 },
                PointerButton::Primary,
                source,
                Duration::from_millis(20),
            );
            assert_eq!(
                events[1],
                InputEvent::Click {
                    position: Point { x: 4, y: 2 },
                    source
                }
            );
        }
    }

    #[test]
    fn second_click_and_held_press_are_normalized() {
        let mut normalizer = InputNormalizer::default();
        let point = Point { x: 1, y: 1 };
        normalizer.pointer_down(
            point,
            PointerButton::Primary,
            PointerSource::Mouse,
            Duration::ZERO,
        );
        normalizer.pointer_up(
            point,
            PointerButton::Primary,
            PointerSource::Mouse,
            Duration::from_millis(10),
        );
        normalizer.pointer_down(
            point,
            PointerButton::Primary,
            PointerSource::Mouse,
            Duration::from_millis(100),
        );
        let double = normalizer.pointer_up(
            point,
            PointerButton::Primary,
            PointerSource::Mouse,
            Duration::from_millis(110),
        );
        assert!(matches!(double[1], InputEvent::DoubleClick { .. }));

        normalizer.pointer_down(
            point,
            PointerButton::Primary,
            PointerSource::Touch,
            Duration::from_secs(1),
        );
        let held = normalizer.pointer_up(
            point,
            PointerButton::Primary,
            PointerSource::Touch,
            Duration::from_secs(2),
        );
        assert!(matches!(held[1], InputEvent::LongPress { .. }));
    }
}
