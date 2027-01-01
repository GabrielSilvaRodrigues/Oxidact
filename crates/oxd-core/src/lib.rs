mod storage;

pub use storage::{DocumentStore, DocumentTransaction};

pub trait RemoteDatabase {
    fn execute(
        &mut self,
        source: &str,
        language: &str,
        operation_id: Option<&str>,
        body: &str,
        parameters: &std::collections::HashMap<String, String>,
    ) -> std::io::Result<Option<String>>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Px(pub u16);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Color {
    Blue,
    Emerald,
    White,
    Black,
    Gray,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Display {
    Block,
    Flex,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlexDir {
    Row,
    Column,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Style {
    pub padding: Option<Px>,
    pub margin_top: Option<Px>,
    pub radius: Option<Px>,
    pub gap: Option<Px>,
    pub background: Option<Color>,
    pub color: Option<Color>,
    pub display: Option<Display>,
    pub flex_dir: Option<FlexDir>,
    pub bold: bool,
    pub full_width: bool,
    pub border: Option<(Px, Color)>,
}

impl Style {
    pub const fn new() -> Self {
        Self {
            padding: None,
            margin_top: None,
            radius: None,
            gap: None,
            background: None,
            color: None,
            display: None,
            flex_dir: None,
            bold: false,
            full_width: false,
            border: None,
        }
    }

    pub const fn padding(mut self, value: Px) -> Self {
        self.padding = Some(value);
        self
    }

    pub const fn margin_top(mut self, value: Px) -> Self {
        self.margin_top = Some(value);
        self
    }

    pub const fn radius(mut self, value: Px) -> Self {
        self.radius = Some(value);
        self
    }

    pub const fn gap(mut self, value: Px) -> Self {
        self.gap = Some(value);
        self
    }

    pub const fn background(mut self, value: Color) -> Self {
        self.background = Some(value);
        self
    }

    pub const fn with_background(self, value: Color) -> Self {
        self.background(value)
    }

    pub const fn color(mut self, value: Color) -> Self {
        self.color = Some(value);
        self
    }

    pub const fn flex(mut self) -> Self {
        self.display = Some(Display::Flex);
        self
    }

    pub const fn column(mut self) -> Self {
        self.flex_dir = Some(FlexDir::Column);
        self
    }

    pub const fn bold(mut self) -> Self {
        self.bold = true;
        self
    }

    pub const fn full_width(mut self) -> Self {
        self.full_width = true;
        self
    }

    pub const fn border(mut self, width: Px, color: Color) -> Self {
        self.border = Some((width, color));
        self
    }

    /// Merges field by field; values in `over` take precedence.
    pub const fn merge(self, over: Style) -> Self {
        Self {
            padding: match over.padding {
                Some(value) => Some(value),
                None => self.padding,
            },
            margin_top: match over.margin_top {
                Some(value) => Some(value),
                None => self.margin_top,
            },
            radius: match over.radius {
                Some(value) => Some(value),
                None => self.radius,
            },
            gap: match over.gap {
                Some(value) => Some(value),
                None => self.gap,
            },
            background: match over.background {
                Some(value) => Some(value),
                None => self.background,
            },
            color: match over.color {
                Some(value) => Some(value),
                None => self.color,
            },
            display: match over.display {
                Some(value) => Some(value),
                None => self.display,
            },
            flex_dir: match over.flex_dir {
                Some(value) => Some(value),
                None => self.flex_dir,
            },
            bold: over.bold || self.bold,
            full_width: over.full_width || self.full_width,
            border: match over.border {
                Some(value) => Some(value),
                None => self.border,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_uses_override_values_and_keeps_base_values() {
        let base = Style::new().padding(Px(8)).radius(Px(4));
        let over = Style::new().padding(Px(16)).bold();
        let merged = base.merge(over);

        assert_eq!(merged.padding, Some(Px(16)));
        assert_eq!(merged.radius, Some(Px(4)));
        assert!(merged.bold);
    }
}
