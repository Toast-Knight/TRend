//! Every demo draws, takes the pointer and keys, and survives a resize, natively.

use trend_site::{DEFAULT_COLOR, Host, SceneKind, site_key, site_mouse, site_new};
use trend_term::{Event, Modifiers, MouseAction, MouseButton};

fn click(host: &mut Host, column: u16, row: u16) {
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
}

/// How many cells show something: a character, or a colour of their own behind it.
fn drawn(cells: &[u32]) -> usize {
    cells
        .chunks(4)
        .filter(|cell| cell[0] != u32::from(' ') || cell[2] != DEFAULT_COLOR)
        .count()
}

#[test]
fn every_demo_draws_takes_input_and_resizes() {
    for kind in SceneKind::ALL {
        let mut host = Host::new(kind, 100, 32);
        for step in 0..20 {
            let seconds = step as f32 * 0.1;
            let cells = host.frame(seconds);
            assert_eq!(cells.len(), 100 * 32 * 4, "{kind:?}");
            if step == 5 {
                click(&mut host, 50, 16);
            }
            if step == 10 {
                host.event(&Event::Mouse {
                    action: MouseAction::Drag(MouseButton::Left),
                    column: 55,
                    row: 18,
                    modifiers: Modifiers::default(),
                });
            }
        }
        // See-through scenes leave much of the screen to the page; the falling skull draws
        // nothing until its first skull drops.
        let (at, least) = match kind {
            SceneKind::Hero | SceneKind::Intro => (2.5, 200),
            SceneKind::Drop => (5.0, 50),
            _ => (2.5, 100 * 32 / 2),
        };
        // Time moves on a frame at a time, as on the page.
        let mut seconds = 2.0;
        while seconds < at {
            host.frame(seconds);
            seconds += 1.0 / 30.0;
        }
        let cells = host.frame(at);
        assert!(drawn(cells) > least, "{kind:?} drew {}", drawn(cells));
        host.resize(60, 20);
        assert_eq!(host.frame(2.6).len(), 60 * 20 * 4, "{kind:?}");
        assert_eq!(host.size(), (60, 20));
    }
}

#[test]
fn the_page_functions_make_demos_and_pass_events() {
    let handle = site_new(3, 80, 24);
    assert_ne!(handle, u32::MAX);
    assert_eq!(site_new(99, 80, 24), u32::MAX);
    site_mouse(handle, 1, 0, 10, 10);
    site_mouse(handle, 2, 0, 10, 10);
    site_key(handle, 0, u32::from('x'), 0);
    site_key(handle, 1, 3, 0);
    let pointer = trend_site::site_frame(handle, 1.0);
    assert!(!pointer.is_null());
    assert_eq!(trend_site::site_cells_len(handle), 80 * 24 * 4);
}

#[test]
fn the_kit_demo_answers_a_click_on_its_tabs() {
    let mut host = Host::new(SceneKind::Kit, 100, 30);
    let before = host.frame(0.0).to_vec();
    // The tabs are on the third row; "List" is the second tab.
    click(&mut host, 14, 2);
    host.frame(0.1);
    let after = host.frame(0.2).to_vec();
    assert_ne!(before, after);
}
