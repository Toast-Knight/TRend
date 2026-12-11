//! Type: what you write, drawn large in pixels in three typefaces.

use trend::Color;
use trend::text::TextStyle;
use trend_text::Font;
use trend_ui::{Align, TextState, Ui};

use super::{Scene, palette};
use crate::Dyn;

pub struct Type {
    text: TextState,
    fonts: Vec<(&'static str, Font)>,
}

impl Type {
    pub fn new() -> Self {
        let mut fonts = vec![("Built-in pixel font", Font::pixel())];
        // [snippet:type]
        // Any TrueType or OpenType font draws text in pixels.
        let vt323 = Font::from_ttf(include_bytes!("../../assets/fonts/VT323-Regular.ttf").to_vec());
        // [/snippet]
        if let Ok(font) = vt323 {
            fonts.push(("VT323", font));
        }
        if let Ok(font) =
            Font::from_ttf(include_bytes!("../../assets/fonts/KarmaFuture.otf").to_vec())
        {
            fonts.push(("Karma Future", font));
        }
        Self {
            text: TextState::new("Hello, terminal"),
            fonts,
        }
    }
}

impl Scene for Type {
    fn frame(&mut self, ui: &mut Ui<'_, Dyn>, seconds: f32) {
        let theme = *ui.theme();
        let mut area = ui.area();
        ui.fill(area, theme.background);
        let mut top = area.take_top(3).inset_by(1, 1);
        ui.text(top.take_left(11), "Write here", TextStyle::new(theme.muted));
        ui.text_field(top, "text", &mut self.text, "Type something");
        let shown = if self.text.text.trim().is_empty() {
            "TRend"
        } else {
            self.text.text.as_str()
        };
        let count = self.fonts.len() as u16;
        let each = area.height / count.max(1);
        for (index, (name, font)) in self.fonts.iter().enumerate() {
            let mut band = area.take_top(each);
            let label = band.take_top(1).inset_by(1, 0);
            ui.text(label, name, TextStyle::new(theme.muted));
            let color = palette(index as f32 * 0.3 + seconds * 0.05);
            ui.text_in_font(
                band.inset_by(1, 0),
                shown,
                font,
                Color::rgb(color[0], color[1], color[2]),
                Align::Left,
            );
        }
    }
}
