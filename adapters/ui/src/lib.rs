//! An interface kit for TRend: layout, a theme, and widgets that share the screen with live
//! pictures.
//!
//! Every frame you say what is on the screen, and each widget tells you at once what the person
//! did with it. [`App`] runs the whole loop:
//!
//! ```no_run
//! # #[cfg(feature = "terminal")]
//! # mod counter {
//! use trend_ui::prelude::*;
//!
//! fn main() -> Result<(), AppError> {
//!     let mut count = 0;
//!     App::new().title("Counter").run(|ui| {
//!         let mut area = ui.area().inset(1);
//!         ui.label(area.take_top(1), &format!("Pressed {count} times"));
//!         if ui.button(area.take_top(1), "Press me").clicked {
//!             count += 1;
//!         }
//!         if ui.button(area.take_top(1), "Quit").clicked || ui.pressed(Key::Esc) {
//!             return Flow::Quit;
//!         }
//!         Flow::Continue
//!     })
//! }
//! # }
//! # fn main() {}
//! ```
//!
//! # What is here
//!
//! - **Layout** is rectangles of cells ([`Rect`]) that you split and cut: [`Rect::rows`],
//!   [`Rect::columns`], [`Rect::grid`], [`Rect::take_top`], [`Rect::inset`],
//!   [`Rect::centered`]. Every widget is given the rectangle it fills.
//!   [`Ui::splitter`] lets the person drag the line between two parts, and
//!   [`Ui::scroll_area`] holds more than fits.
//! - **Words:** [`Ui::label`], [`Ui::hint`], [`Ui::heading`], [`Ui::paragraph`],
//!   [`Ui::text_view`], [`Ui::panel`], [`Ui::separator`].
//! - **Things to press and set:** [`Ui::button`], [`Ui::checkbox`], [`Ui::radio`],
//!   [`Ui::toggle`], [`Ui::slider`], [`Ui::stepper`], [`Ui::select`], [`Ui::tabs`].
//! - **Things to pick from:** [`Ui::list`], [`Ui::table`] with columns that sort,
//!   [`Ui::tree`] with branches that fold, [`Ui::grid`] of cells you draw yourself.
//! - **Things to type in:** [`Ui::text_field`] and [`Ui::text_area`], with selection, copy and
//!   paste.
//! - **Things on top:** [`Ui::menu_bar`], [`Ui::context_menu`], [`Ui::popup`], [`Ui::modal`],
//!   [`Ui::dialog`], [`Ui::tooltip`], and [`Ui::toast`] for a passing message.
//! - **Pictures** are what sets this apart: [`Ui::picture`] hands you the pixels behind any
//!   rectangle to draw on, and [`Ui::image`] fits a picture into one. They sit in the same
//!   layout as everything else, scroll with it, and are encoded by whichever encoder the
//!   surface uses. [`Ui::sparkline`], [`Ui::line_chart`], [`Ui::bar_chart`] and
//!   [`Ui::big_text`] are drawn the same way.
//! - **Showing work:** [`Ui::progress`], [`Ui::spinner`].
//! - **A larger interface:** [`UiState::set_scale`] lays everything out on a coarser grid and
//!   draws its text as pixels, for a terminal zoomed far out to show finer pictures.
//! - **An area of your own:** [`Ui::mouse`] gives everything the mouse did over a rectangle,
//!   for a page, a map or a 3D view that handles it itself.
//!
//! What a widget must remember between frames (a list's selection, a field's text) lives in a
//! small struct you own: [`ListState`], [`TableState`], [`TreeState`], [`GridState`],
//! [`TextState`]. Simple values are plain variables: a `bool` for a checkbox, a `usize` for
//! tabs.
//!
//! # Input
//!
//! Tab and Shift+Tab move the keyboard between widgets, Enter or Space presses what has it,
//! and the mouse works throughout: clicks, double clicks, dragging, the wheel. Keys no widget
//! used are yours: [`Ui::pressed`], [`Ui::shortcut`], [`Ui::keys`]. While a dialog is open,
//! nothing under it hears anything; what lies under a menu or pop-up does not hear the mouse
//! there. [`Ui::disabled`] switches a group of widgets off.
//!
//! # A loop of your own
//!
//! [`App`] is a convenience. The kit itself only needs every event passed to
//! [`UiState::handle`] and a surface to draw on:
//!
//! ```no_run
//! # #[cfg(feature = "terminal")]
//! # mod own_loop {
//! use trend_term::prelude::*;
//! use trend_ui::prelude::*;
//!
//! fn main() -> Result<(), Box<dyn std::error::Error>> {
//!     let mut session = Session::enter(SessionOptions::new().with_mouse(true))?;
//!     let mut surface = session.surface(HalfBlock)?;
//!     let (mut state, theme) = (UiState::new(), Theme::dark());
//!     let mut clock = FrameClock::new(30);
//!     loop {
//!         while let Some(event) = session.poll_now()? {
//!             if let Event::Resize(viewport) = event {
//!                 surface.resize(viewport)?;
//!             }
//!             state.handle(&event);
//!         }
//!         let mut ui = state.frame(&mut surface, &theme);
//!         let quit = ui.button(ui.area().centered(10, 1), "Quit").clicked;
//!         ui.finish()?;
//!         session.present(&mut surface)?;
//!         if quit {
//!             return Ok(());
//!         }
//!         clock.tick();
//!     }
//! }
//! # }
//! # fn main() {}
//! ```
//!
//! # Without a terminal
//!
//! [`App`] and the example above need the `terminal` feature (on by default). With
//! `default-features = false` the kit draws into any [`trend::Surface`] and reads whatever
//! events its host passes to [`UiState::handle`], with no terminal at all: in WebAssembly, for
//! instance, where the page also gives it the time each frame with [`UiState::set_clock`].

#[cfg(feature = "terminal")]
mod app;
mod basic;
mod edit;
mod layout;
mod more;
mod motion;
mod overlay;
mod picture;
mod rows;
mod scaled;
mod scroll;
mod state;
mod text;
mod theme;
mod ui;

#[cfg(feature = "terminal")]
pub use app::{App, AppError, Flow, clipboard_sequence};
pub use edit::{TextResponse, TextState};
pub use layout::{Rect, Size};
pub use more::Stretch;
pub use motion::{Ease, Motion, Motions, Side};
pub use overlay::Menu;
pub use picture::{Fit, Series, Whole};
pub use rows::{
    Column, GridState, ListResponse, ListState, TableResponse, TableState, TreeNode, TreeResponse,
    TreeState,
};
pub use scaled::readable_scale;
pub use state::{KeyPress, UiState};
pub use text::{Align, width_of, wrap};
pub use theme::{Glyphs, Theme};
/// The fonts [`Ui::text_in_font`] draws with.
pub use trend_text::Font;
pub use ui::{MouseInput, Response, Ui};

/// The names a program using the kit needs: `use trend_ui::prelude::*;`.
pub mod prelude {
    pub use crate::{
        Align, Column, Fit, GridState, KeyPress, ListResponse, ListState, Menu, MouseInput, Rect,
        Response, Series, Size, TableResponse, TableState, TextResponse, TextState, Theme,
        TreeNode, TreeResponse, TreeState, Ui, UiState,
    };
    #[cfg(feature = "terminal")]
    pub use crate::{App, AppError, Flow};
    pub use trend::{Color, PixelViewMut};
    pub use trend_term::{Key, Modifiers, MouseAction, MouseButton};
}
