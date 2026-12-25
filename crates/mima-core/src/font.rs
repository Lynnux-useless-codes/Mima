//! Thin wrapper around `skrifa` for the font metrics and glyph outlines used
//! by dialogue wrapping and image-text rendering.

use skrifa::instance::{Location, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::{FontRef, GlyphId, MetadataProvider};

pub(crate) struct FontFace<'a> {
    font: FontRef<'a>,
    location: Location,
    units_per_em: u16,
    ascender: f32,
    descender: f32,
}

impl<'a> FontFace<'a> {
    pub(crate) fn new(data: &'a [u8], face_index: u32, weight: Option<f32>) -> Option<Self> {
        let font = FontRef::from_index(data, face_index).ok()?;
        let location = match weight {
            Some(w) if w.is_finite() => font.axes().location([("wght", w)]),
            _ => Location::default(),
        };
        let metrics = font.metrics(Size::unscaled(), &location);
        Some(Self {
            font,
            location,
            units_per_em: metrics.units_per_em,
            ascender: metrics.ascent,
            descender: metrics.descent,
        })
    }

    pub(crate) fn units_per_em(&self) -> u16 {
        self.units_per_em
    }

    pub(crate) fn ascender(&self) -> f32 {
        self.ascender
    }

    pub(crate) fn descender(&self) -> f32 {
        self.descender
    }

    pub(crate) fn glyph_index(&self, ch: char) -> Option<GlyphId> {
        self.font.charmap().map(ch)
    }

    pub(crate) fn glyph_hor_advance(&self, glyph: GlyphId) -> Option<f32> {
        self.font
            .glyph_metrics(Size::unscaled(), &self.location)
            .advance_width(glyph)
    }

    pub(crate) fn outline_glyph(&self, glyph: GlyphId, pen: &mut impl OutlinePen) -> bool {
        let Some(outline) = self.font.outline_glyphs().get(glyph) else {
            return false;
        };
        let settings = DrawSettings::unhinted(Size::unscaled(), &self.location);
        outline.draw(settings, pen).is_ok()
    }
}
