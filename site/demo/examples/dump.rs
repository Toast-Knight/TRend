//! Writes a demo's frame as numbers, for looking at it outside a browser:
//! `cargo run -p trend-site --example dump -- KIND COLUMNS ROWS SECONDS > frame.bin`, where
//! KIND is the demo's number. Clicks can follow as `click:COLUMN:ROW@SECONDS`.

use std::io::Write;

use trend_site::{Host, SceneKind};
use trend_term::{Event, Modifiers, MouseAction, MouseButton};

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let number = |index: usize, default: f32| {
        arguments
            .get(index)
            .and_then(|value| value.parse().ok())
            .unwrap_or(default)
    };
    let kind = SceneKind::from_number(number(0, 0.0) as u32).expect("a demo number");
    let (columns, rows, seconds) = (
        number(1, 100.0) as u16,
        number(2, 32.0) as u16,
        number(3, 2.0),
    );
    let mut clicks: Vec<(u16, u16, f32)> = arguments
        .iter()
        .skip(4)
        .filter_map(|argument| {
            let rest = argument.strip_prefix("click:")?;
            let (place, at) = rest.split_once('@')?;
            let (column, row) = place.split_once(':')?;
            Some((column.parse().ok()?, row.parse().ok()?, at.parse().ok()?))
        })
        .collect();
    clicks.sort_by(|a, b| a.2.total_cmp(&b.2));
    let mut host = Host::new(kind, columns, rows);
    let mut time = 0.0;
    while time < seconds {
        while let Some(&(column, row, at)) = clicks.first() {
            if at > time {
                break;
            }
            for action in [
                MouseAction::Down(MouseButton::Left),
                MouseAction::Up(MouseButton::Left),
            ] {
                host.event(&Event::Mouse {
                    action,
                    column,
                    row,
                    modifiers: Modifiers::default(),
                });
            }
            clicks.remove(0);
        }
        host.frame(time);
        time += 1.0 / 30.0;
    }
    let cells = host.frame(seconds);
    let mut out = std::io::stdout().lock();
    for value in cells {
        out.write_all(&value.to_le_bytes()).expect("stdout");
    }
}
