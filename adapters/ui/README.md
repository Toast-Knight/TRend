# trend-ui

An optional interface kit for TRend: layout, a theme, and widgets that share the screen with
live pictures. It is for programs that want lists, buttons and text fields *around* what TRend
draws: a file browser with previews, a player with its controls, a model viewer with settings.

Every frame you say what is on the screen, and each widget tells you at once what the person
did with it. There are no callbacks and no widget tree to keep in step with your data.

```rust
use trend_term::prelude::*;
use trend_ui::prelude::*;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut session = Session::enter(SessionOptions::new().with_mouse(true))?;
    let mut surface = session.surface(Sextant)?;
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let mut clock = FrameClock::new(30);
    let names = ["Red", "Green", "Blue"];
    let mut picked = ListState::default();
    loop {
        while let Some(event) = session.poll_now()? {
            if let Event::Resize(viewport) = event {
                surface.resize(viewport)?;
            }
            state.handle(&event);
        }
        let mut ui = state.frame(&mut surface, &theme);
        let [side, main] = ui.area().columns([Size::Cells(20), Size::Fill(1)]);
        let inside = ui.panel(side, "Colours");
        ui.list(inside, "colours", &names, &mut picked);
        // Pixels, in the same layout as everything else.
        let color = [[220, 60, 50, 255], [60, 180, 80, 255], [60, 110, 230, 255]][picked.selected];
        ui.picture(main.inset(1), |mut pixels| pixels.clear(color));
        let quit = ui.pressed(Key::Esc);
        ui.finish()?;
        session.present(&mut surface)?;
        if quit {
            return Ok(());
        }
        clock.tick();
    }
}
```

`cargo run --release -p trend-ui --example gallery` shows every widget beside a picture that is
drawn live.

![The gallery example: a list, tabs, a live picture with a caption on it, checkboxes, a slider and buttons](../../docs/images/ui-gallery.png)

*The `gallery` example in a 120 × 30 terminal. The planet is drawn into pixels every frame; the
rest is terminal text.*

## What is in it

| | |
| --- | --- |
| **Layout** | `Rect` is a rectangle of cells. Split it with `rows` and `columns` (`Size::Cells`, `Size::Percent`, `Size::Fill`), cut pieces off with `take_top`, `take_bottom`, `take_left`, `take_right`, shrink it with `inset`, centre something with `centered`. Every widget is given the rectangle it fills. |
| **Text** | `label`, `hint`, `heading`, `paragraph` (wrapped), `separator`, and `text` with any style. |
| **Boxes** | `panel` draws a border with a title and returns the rectangle inside it. `fill` colours a rectangle. |
| **Controls** | `button`, `checkbox`, `slider`, `tabs`, `progress`. |
| **Lists and text** | `list` (selection, scrolling, a scroll bar), `text_field` (one line, with a cursor), `text_view` (wrapped text that scrolls). |
| **Pictures** | `picture` hands you the pixels behind a rectangle to draw anything on; `image` fits a picture into one (`Fit::Contain`, `Cover`, `Stretch`). Text and widgets made afterwards can sit on top. |
| **Theme** | `Theme::dark()`, `Theme::light()`, and `.ascii()` for terminals without box-drawing characters. Every colour and character is a public field. |

What a widget must remember between frames lives in a small struct you own: `ListState`,
`TextState`, a `bool`, an `f32`, a `usize`. The kit keeps only which widget has the keyboard.

## Keyboard and mouse

Pass every event to `UiState::handle`.

- **Tab** and **Shift+Tab** move the keyboard from widget to widget, in the order they were
  made. **Enter** or **Space** presses what has it. Lists, sliders, tabs and text views use the
  arrow keys, Page Up, Page Down, Home and End.
- **The mouse** clicks buttons and tabs, selects in lists (a click on the selected item chooses
  it), drags sliders, places the cursor in a text field, and scrolls with the wheel. Turn it on
  with `SessionOptions::new().with_mouse(true)`.
- **Keys no widget used are yours.** `ui.pressed(Key::Esc)` asks for one; `ui.keys()` lists the
  rest, for shortcuts with Control or Alt. A text field with the keyboard takes letters, so ask
  for single-letter shortcuts after the widgets are made.
- **Your own clickable things:** `ui.clicked(rect)`, `ui.hovered(rect)` and `ui.scrolled(rect)`
  work on any rectangle, such as a picture.

## How a frame is put together

`picture` and `image` draw into the surface's pixels straight away. Everything else is noted
down. `finish` encodes only the rectangles that hold pictures, then writes the fills and text
over the cells in the order they were made, so a panel made before a picture does not cover it
and a caption made after it sits on top. The surface then presents only the cells that changed,
as it always does.

How many pixels a cell has depends on the surface's encoder (`HalfBlock` 1 × 2, `Quadrant`
2 × 2, `Sextant` 2 × 3, `Braille` 2 × 4), and the pixels are not square: `ui.spec().pixel_aspect()`
gives their shape. `image` allows for it.

## What it does not do yet

- **Nothing overlaps.** There are no pop-ups, menus or dialogs, and a click goes to every widget
  whose rectangle contains it.
- **One line per text field**, with no selection, copy or paste.
- **No tables, trees or grids of pictures.** A list is lines of text.
- **Text is terminal text**, one cell per character. Large text drawn as pixels is what
  `trend-text` is for; the two are not joined up yet.
- **Hovering needs the terminal to report movement**, which most only do while a button is held.

It depends on `trend` and on `trend-term` for the event types. It never touches the terminal
itself: everything it does ends up as cells on a `Surface`.
