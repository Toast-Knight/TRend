//! The shortest way to a picture: decode an image file and print it, fitted into 40 × 12 cells.

use std::env;
use std::io::{self, Write};

use trend::{
    AnsiPresenter, CellFrame, FitMode, RenderRequest, Renderer, TerminalColorMode, Viewport,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = env::args_os()
        .nth(1)
        .ok_or("usage: cargo run -p trend-first-render -- <image file>")?;
    let image = trend_image::load(path)?;
    let pixels = image.as_view();

    let mut cells = CellFrame::default();
    Renderer::new().render_into(
        pixels,
        RenderRequest {
            viewport: Viewport {
                width: 40,
                height: 12,
            },
            fit: FitMode::Contain,
            generation: 1,
        },
        &mut cells,
    )?;

    let mut presenter = AnsiPresenter::new(TerminalColorMode::TrueColor);
    io::stdout().write_all(presenter.present(&cells))?;
    Ok(())
}
