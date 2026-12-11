# trend-ui

An optional interface kit for TRend: layout, a theme, and widgets that share the screen with
live pictures. It is for programs that want lists, tables, menus and text fields *around* what
TRend draws: a file browser with previews, a player with its controls, a model viewer with
settings, a dashboard with charts.

Every frame you say what is on the screen, and each widget tells you at once what the person
did with it. There are no callbacks and no widget tree to keep in step with your data.

```rust
use trend_ui::prelude::*;

fn main() -> Result<(), AppError> {
    let names = ["Red", "Green", "Blue"];
    let colors = [[220, 60, 50, 255], [60, 180, 80, 255], [60, 110, 230, 255]];
    let mut picked = ListState::default();
    App::new().title("Colours").run(|ui| {
        let [side, main] = ui.area().columns([Size::Cells(20), Size::Fill(1)]);
        let inside = ui.panel(side, "Colours");
        ui.list(inside, "colours", &names, &mut picked);
        // Pixels, in the same layout as everything else.
        ui.picture(main.inset(1), |mut pixels| pixels.clear(colors[picked.selected]));
        if ui.pressed(Key::Esc) {
            return Flow::Quit;
        }
        Flow::Continue
    })
}
```

`cargo run --release -p trend-ui --example gallery` shows every widget in one program.

![The gallery example: a menu bar, a tree, tabs, a planet drawn live under its name in large letters, and a row of controls](../../docs/images/ui-gallery.png)

*The `gallery` example in a 120 × 32 terminal. The planet and its name are drawn into pixels
every frame; the rest is terminal text.*

![The gallery's Charts tab: a bar chart, a line chart of two live waves, large text and a sparkline](../../docs/images/ui-gallery-charts.png)

*Charts are pixels too, so they are as fine as the surface's encoder allows.*

![A dialog asking whether to delete a note, over the Notes tab, with a passing message at the bottom](../../docs/images/ui-gallery-dialog.png)

*A dialog over the rest, which waits for it, and a toast.*

## What is in it

| | |
| --- | --- |
| **Layout** | `Rect` is a rectangle of cells. Split it with `rows` and `columns` (`Size::Cells`, `Size::Percent`, `Size::Fill`), or `rows_of`, `columns_of` and `grid` when the count is not fixed; cut pieces off with `take_top`, `take_bottom`, `take_left`, `take_right`; shrink it with `inset`; centre something with `centered`. Every widget is given the rectangle it fills. `splitter` puts a divider between two parts that the person can drag. |
| **Words** | `label`, `hint`, `heading`, `paragraph` (wrapped), `text_view` (wrapped and scrolling), `separator`, `text` and `text_aligned` with any style. |
| **Boxes** | `panel` draws a border with a title and returns the rectangle inside it. `fill` colours a rectangle. `scroll_area` holds anything taller than it is: widgets, text and pictures inside it scroll and are cut at its edges. `clipped` cuts without scrolling. |
| **Things to press and set** | `button`, `checkbox`, `radio`, `toggle`, `slider`, `stepper` (a whole number with − and +), `select` (a drop-down), `tabs`. |
| **Things to pick from** | `list`; `table` with headings that record sorting; `tree` with branches that fold; `grid` of equal cells you draw yourself (thumbnails, swatches). All scroll, with a scroll bar that drags. |
| **Things to type in** | `text_field` (one line) and `text_area` (many). Both select with Shift or by dragging, copy, cut and paste, and jump by words. |
| **Things on top** | `menu_bar`, `context_menu` (at a right click), `popup`, `modal`, `dialog` (a question with buttons), `tooltip`, and `toast` for a message that goes away by itself. |
| **Pictures** | `picture` hands you the pixels behind a rectangle to draw anything on; `canvas` does the same and says where the whole drawing lies when part is scrolled out of view; `image` fits a picture into a rectangle (`Fit::Contain`, `Cover`, `Stretch`); `backdrop` is a picture behind the whole interface (a game's view, a film), down to the last terminal cell. Text and widgets made afterwards can sit on top. `cells` places cells a program encoded itself (an icon, a thumbnail, a video frame from an encoder of its own) in the same layers, so a menu or dialog opened over them covers them; see-through cells take the colour behind them. |
| **Charts and big text** | `sparkline`, `line_chart` (a scale and a legend), `bar_chart` (says which bar is pointed at), and `big_text` in the built-in pixel font. All are drawn in pixels, on the colour of whatever they were put on. |
| **Showing work** | `progress`, `spinner`. |
| **Smaller parts** | `seek_bar` (a thin bar to seek along, drawn in pixels, with stretches under it for what has loaded), `cycler` (a value to step through between two arrows), `breadcrumbs` (the parts of a path, each to press), `key_hints` (the keys a screen answers to, which also work as buttons), `disc` (a round mark), `text_in_font` (a line in any `trend-text` font), `option_row` (a row of a menu the program moves through itself, by a game controller or its own keys: a name, its value, picked out when chosen). |
| **Thumbnails and media** | Not here: [`trend-ui-media`](../ui-media/) adds pictures loaded in the background and zones for an image, a 3D model, an animation or a video. |
| **Motion** | `animated` and `entering` make whatever is drawn inside them slide in from a side, fade up, or both, and `Motion::bounce` lands it with an overshoot: past where it belongs, back out, in past it once more by less, then onto it. `animated` plays the way out too. `animate` eases a number to its target and `presence` gives the raw progress for a motion of your own. Menus, dialogs, tips and messages arrive this way when the theme asks: `Theme::dark().with_motion(Motions::lively())` (or `gentle()`); they do not move by default. |
| **Theme** | `Theme::dark()`, `Theme::light()`, and `.ascii()` for terminals without box-drawing characters. Every colour and character is a public field. `ui.set_theme` changes it while running. |
| **A larger interface** | `UiState::set_scale(n)` lays everything out on a coarser grid, each cell `n` terminal cells each way, and draws its text as pixels in the built-in font: for a terminal zoomed far out to show finer pictures, where terminal text is too small to read. Nothing else in the program changes. `readable_scale` gives the least `n` that draws every letter whole. |
| **The loop** | `App` enters the terminal, feeds the events in, calls you once a frame and restores the terminal: `App::new().title(..).theme(..).encoder(Sextant).frames_per_second(60).run(\|ui\| ..)`. |

What a widget must remember between frames lives in a small struct you own: `ListState`,
`TableState`, `TreeState`, `GridState`, `TextState`, or just a `bool`, an `f32`, a `usize`. The
kit keeps which widget has the keyboard and what is open.

## Motion

Draw a thing where it belongs, inside `animated` or `entering`, and it is moved and faded on
its way there. Nothing else about it changes: it still hears the mouse and the keys.

```rust
use trend_ui::{Motion, Side};

// A side panel that slides in from the left, fades up, and lands with a bounce:
// past where it belongs, back out, in past it once more by less, then onto it.
let side = ui.area().take_left(30);
ui.animated("places", open, Motion::bounce(Side::Left).with_fade(), side, |ui| {
    let inside = ui.panel(side, "Places");
    ui.list(inside, "places", &names, &mut picked);
});
```

While `open` is false it leaves the way it came, without the bounce, and then is no longer
drawn. `Motion::slide(side)`, `Motion::fade()` and `Motion::bounce(side)` are the starting
points; `.with_fade()`, `.with_ease(..)`, `.lasting(millis)` and `.within()` (it stays inside
its own rectangle, like a menu coming out of its bar) change them. The kit's own menus,
dialogs, tips and messages arrive with a motion once the theme has one:

```rust
let theme = Theme::dark().with_motion(Motions::lively());
```

![A panel sliding in from the right, going past its place, back out, in once more, and settling; then leaving](../../docs/images/ui-motion.gif)

*The gallery's details drawer with `Motion::bounce(Side::Right).with_fade()`.*

A motion needs frames to be seen. `App` draws all the time. A loop of your own that draws
only when something happens should keep drawing while `UiState::is_animating()` is true. A
slide moves a whole cell at a time, which is the smallest step a terminal has, so a bounce is
made large enough for each swing to show. Over a picture a fade comes up from the theme's
background, because a cell cannot be seen through.

## Keyboard and mouse

- **Tab** and **Shift+Tab** move the keyboard from widget to widget, in the order they were
  made, and a scrolled area moves to show where it landed. **Enter** or **Space** presses what
  has it. Lists, tables, trees, grids, sliders, steppers, tabs and text views use the arrow
  keys, Page Up, Page Down, Home and End. In a tree, Right opens a branch and Left closes it.
- **The mouse** clicks, double-clicks (which chooses in a list, table, tree or grid), drags
  sliders, dividers and scroll bars, selects text, and scrolls with the wheel. The right button
  opens a `context_menu`.
- **Menus:** click a title, or give the bar the keyboard and press Enter or Down. Left and
  Right change menus, Up and Down move, Enter chooses, Esc closes. A line of `"-"` is a divider.
- **Text:** Shift with the arrows, Home or End selects; Ctrl+A selects everything; Ctrl+C,
  Ctrl+X and Ctrl+V copy, cut and paste; Ctrl+Left and Ctrl+Right jump by words; Ctrl+U
  clears back to the start of the line. What is copied
  stays in the kit's own clipboard and, under `App`, is also sent to the system clipboard on
  terminals that accept it (OSC 52). Pasting from the system clipboard is the terminal's own
  paste, which arrives as typing.
- **Keys no widget used are yours.** `ui.pressed(Key::Esc)` asks for one, `ui.shortcut(Key::Char('s'))`
  for one with Control, and `ui.keys()` lists the rest. A text field with the keyboard takes
  letters, so ask for single-letter shortcuts after the widgets are made.
- **Your own clickable things:** `ui.clicked(rect)`, `ui.pressed_in(rect)` (at once, on the
  press), `ui.double_clicked(rect)`, `ui.right_clicked(rect)`, `ui.middle_clicked(rect)`,
  `ui.hovered(rect)` and `ui.scrolled(rect)` work on any rectangle, such as a picture.
- **An area that handles the mouse itself** (a page, a map, a 3D view) asks for all of it:
  `ui.mouse(rect, "name")` gives every press, release, move, drag and wheel turn over it since
  the last frame, in order, with where in the cell it was and what was held. A drag that
  starts in the area is heard until it ends, wherever it goes.
- **Other keys:** `ui.take_key(|press| ..)` takes any press you describe, such as one with Alt.
  `UiState::set_tab_focus(false)` leaves Tab to the program, for one whose own content wants
  it.
- **Switching off:** widgets made inside `ui.disabled(true, |ui| ..)` are drawn muted and ignore
  everything. `ui.focus_next()` hands the keyboard to the next widget made, and
  `ui.clear_focus()` takes it from whichever has it.
- **Colouring a part differently:** `ui.with_theme(&theme, |ui| ..)`, for a toolbar or a side
  bar in its own colours. `ui.text_at(x, y, text, style)` writes text exactly where you say,
  cut only at the edges, for text that brings its own layout.

## What lies over what

Panels made with `overlay`, menus, drop-downs, pop-ups, dialogs, tips and toasts are each drawn
on a layer of their own, stacked by kind whatever order they are made in: panels over the
ordinary widgets, menus, drop-downs, pop-ups and tips over panels, dialogs over all of those,
and toasts over everything. Among layers of one kind, the one made later lies on top. What a
layer covers stops hearing the mouse there; under a `modal` or a `dialog` nothing hears
anything, keys included, until it is gone. `take_key_anywhere` is the one way round that, for a
program's own way out such as Ctrl+Q. A dialog is made every frame for as long as it should
stay:

```rust
# use trend_ui::prelude::*;
# fn frame<E: trend::CellEncoder>(ui: &mut Ui<'_, E>, asking: &mut bool) {
if *asking {
    match ui.dialog("Delete", "Delete the file? This cannot be undone.", &["Delete", "Cancel"]) {
        Some(0) => { /* delete it */ *asking = false; }
        Some(_) => *asking = false, // Cancel, or Esc
        None => {}
    }
}
# }
```

The cover takes effect from the frame after the layer first appears, because a widget hears its
input when it is made and the layers above it are made later.

A press of the left button on nothing that takes the keyboard (the background, a picture, a
label) takes the keyboard away from whatever had it, so that a slider clicked a while ago does
not keep the arrow keys from the program. A press inside a menu, a panel or a scroll bar leaves
it where it is.

## A loop of your own

`App` is a convenience. The kit itself needs only every event passed to `UiState::handle` and a
`Surface` to draw on, so it fits a program that already has its own loop:

```rust
use trend_term::prelude::*;
use trend_ui::prelude::*;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut session = Session::enter(SessionOptions::new().with_mouse(true))?;
    let mut surface = session.surface(Sextant)?;
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let mut clock = FrameClock::new(30);
    loop {
        while let Some(event) = session.poll_now()? {
            if let Event::Resize(viewport) = event {
                surface.resize(viewport)?;
            }
            state.handle(&event);
        }
        let mut ui = state.frame(&mut surface, &theme);
        let quit = ui.button(ui.area().centered(10, 1), "Quit").clicked;
        ui.finish()?;
        session.present(&mut surface)?;
        if quit {
            return Ok(());
        }
        clock.tick();
    }
}
```

There, `state.take_copied()` gives what was copied (for the system clipboard, with
`clipboard_sequence`) and `state.take_theme()` a theme asked for with `ui.set_theme`.

## A larger interface

A terminal zoomed far out has many more cells, so pictures in it are much finer, but its own
text becomes too small to read. `state.set_scale(3)` makes every cell of the interface three
terminal cells each way: `ui.area()` is a third the size, the mouse is reported in the same
larger cells, a picture gets nine times the pixels for the same rectangle, and text is drawn as
pixels. Lines, corners, dots and arrowheads are drawn as shapes; letters come from the built-in
font, which has printable ASCII and a few symbols (accented letters lose their accents, and
anything else is a `?`).

```rust
# use trend_ui::prelude::*;
# fn setup<E: trend::CellEncoder>(state: &mut UiState, surface: &trend::Surface<E>, zoomed_out: bool) {
state.set_scale(if zoomed_out { trend_ui::readable_scale(surface.spec()) } else { 1 });
# }
```

Two things differ from an interface of ordinary size. The whole screen is encoded every frame.
And what is made over a picture (a caption, a menu) is drawn into the picture's own pixels, so
draw each picture again every frame.

## How a frame is put together

`picture`, `canvas`, `image`, the charts and `big_text` draw into the surface's pixels straight
away. Everything else is noted down. `finish` encodes only the rectangles that hold pictures,
then writes the fills and text over the cells layer by layer, in the order they were made, so a
panel made before a picture does not cover it and a caption made after it sits on top. The
surface then presents only the cells that changed, as it always does.

How many pixels a cell has depends on the surface's encoder (`HalfBlock` 1 × 2, `Quadrant`
2 × 2, `Sextant` 2 × 3, `Braille` 2 × 4), and the pixels are not square: `ui.spec().pixel_aspect()`
gives their shape. `image` allows for it.

## What it does not do

- **Layout is yours.** There is no automatic sizing: you cut the rectangles, and a widget is as
  big as the one it is given. Text that does not fit is cut with `…`.
- **A text area does not wrap** its lines; a long one scrolls sideways.
- **A table does not sort.** It records which heading was clicked and shows the arrow; putting
  the rows in order is the program's job (the gallery shows how).
- **A menu has one level**: no menus inside menus.
- **`big_text` uses the built-in pixel font**: printable ASCII and a few symbols, in whole
  steps of size. For other fonts, draw with `trend-text` inside a `picture`.
- **Hovering** (tips, lit rows, menus that follow the pointer) needs the terminal to report
  plain movement. Most do; a few only report it while a button is held.
- **Windows has not been run yet.** Everything here was tested on Linux, in tests that need no
  terminal and by driving the gallery in a pseudo-terminal.

It depends on `trend`, on `trend-term` for the events and for `App`, and on `trend-text` for
the built-in pixel font (`big_text`, and the text of a larger interface). Apart from `App`,
nothing in it touches the terminal: everything ends up as cells on a `Surface`.
