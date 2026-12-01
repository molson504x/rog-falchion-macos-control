//! A set of per-key colours with a simple text file format.
//!
//! One entry per line: `<key> <color>`, where the colour is hex or a name.
//! Lines starting with `#` are comments (hex colours need the `#` mid-line, so
//! there are no trailing comments); blank lines are ignored. `all <color>` colours every
//! key first, so later lines can override it.

use std::collections::BTreeMap;

use crate::color::Rgb;
use crate::error::{Error, Result};
use crate::keymap::{Key, LedId, KEYS};

/// Colours for some or all keys. Keys not in the map are sent as nothing.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ColorMap(BTreeMap<LedId, Rgb>);

impl ColorMap {
    /// An empty map.
    pub fn new() -> Self {
        Self::default()
    }

    /// Colours one key.
    pub fn set(&mut self, id: LedId, color: Rgb) {
        self.0.insert(id, color);
    }

    /// Colours every key.
    pub fn fill(&mut self, color: Rgb) {
        for key in KEYS {
            self.0.insert(key.id, color);
        }
    }

    /// Removes a key's colour; returns whether it had one.
    pub fn clear(&mut self, id: LedId) -> bool {
        self.0.remove(&id).is_some()
    }

    /// Removes every colour.
    pub fn clear_all(&mut self) {
        self.0.clear();
    }

    /// A key's colour, if set.
    pub fn get(&self, id: LedId) -> Option<Rgb> {
        self.0.get(&id).copied()
    }

    /// Entries in LED ID order.
    pub fn iter(&self) -> impl Iterator<Item = (LedId, Rgb)> + '_ {
        self.0.iter().map(|(id, color)| (*id, *color))
    }

    /// Number of coloured keys.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether no key is coloured.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Serializes to the text format, one coloured key per line in keyboard
    /// order.
    pub fn to_text(&self) -> String {
        let mut text = String::new();
        for key in KEYS {
            if let Some(color) = self.get(key.id) {
                text.push_str(&format!("{} {color}\n", key.name));
            }
        }
        text
    }

    /// Parses the text format. Errors name the offending line.
    pub fn from_text(text: &str) -> Result<Self> {
        let mut fill = None;
        let mut entries: Vec<(LedId, Rgb)> = Vec::new();
        for (index, raw) in text.lines().enumerate() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let fail = |why: String| Error::InvalidColorMap(format!("line {}: {why}", index + 1));
            let (name, color) = match line.split_once(char::is_whitespace) {
                Some((name, rest)) => (name, rest.trim()),
                None => return Err(fail(format!("'{line}' has no color"))),
            };
            let color: Rgb = color
                .parse()
                .map_err(|_| fail(format!("invalid color '{color}'")))?;
            if name.eq_ignore_ascii_case("all") {
                if fill.replace(color).is_some() {
                    return Err(fail("duplicate 'all'".into()));
                }
                continue;
            }
            let key = Key::parse(name).map_err(|_| fail(format!("unknown key '{name}'")))?;
            if entries.iter().any(|(id, _)| *id == key.id) {
                return Err(fail(format!("duplicate key '{name}'")));
            }
            entries.push((key.id, color));
        }
        let mut map = Self::new();
        if let Some(color) = fill {
            map.fill(color);
        }
        for (id, color) in entries {
            map.set(id, color);
        }
        Ok(map)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(name: &str) -> LedId {
        Key::parse(name).unwrap().id
    }

    #[test]
    fn set_get_clear_fill() {
        let mut map = ColorMap::new();
        assert!(map.is_empty());
        map.set(id("w"), Rgb::RED);
        assert_eq!((map.len(), map.get(id("w"))), (1, Some(Rgb::RED)));
        assert_eq!(map.get(id("a")), None);
        assert!(map.clear(id("w")));
        assert!(!map.clear(id("w")));
        map.fill(Rgb::BLUE);
        assert_eq!(map.len(), 68);
        assert_eq!(map.iter().count(), 68);
        map.clear_all();
        assert!(map.is_empty());
    }

    #[test]
    fn text_round_trips() {
        let mut map = ColorMap::new();
        map.set(id("esc"), Rgb::new(1, 2, 3));
        map.set(id("space"), Rgb::WHITE);
        map.set(id("="), Rgb::GREEN);
        let text = map.to_text();
        assert_eq!(text, "esc #010203\n= #00ff00\nspace #ffffff\n");
        assert_eq!(ColorMap::from_text(&text), Ok(map));
        assert_eq!(ColorMap::new().to_text(), "");
    }

    #[test]
    fn comments_and_blank_lines_are_ignored() {
        let text = "# my map\n\n  w   red\n\t\nA #00ff00\n  # indented comment\n";
        let map = ColorMap::from_text(text).unwrap();
        assert_eq!(map.len(), 2);
        assert_eq!(map.get(id("w")), Some(Rgb::RED));
        assert_eq!(map.get(id("a")), Some(Rgb::GREEN));
    }

    #[test]
    fn all_applies_first_and_can_be_overridden() {
        let map = ColorMap::from_text("w red\nall blue\n").unwrap();
        assert_eq!(map.len(), 68);
        assert_eq!(map.get(id("w")), Some(Rgb::RED));
        assert_eq!(map.get(id("a")), Some(Rgb::BLUE));
    }

    #[test]
    fn errors_name_the_line() {
        let cases = [
            ("w red\nfoo red\n", "line 2: unknown key 'foo'"),
            ("w purplish\n", "line 1: invalid color 'purplish'"),
            ("\nw\n", "line 2: 'w' has no color"),
            ("w red\nW blue\n", "line 2: duplicate key 'W'"),
            ("all red\nall blue\n", "line 2: duplicate 'all'"),
            ("id:98 red\n", "unknown key"),
        ];
        for (text, needle) in cases {
            let err = ColorMap::from_text(text).unwrap_err();
            assert!(matches!(err, Error::InvalidColorMap(_)));
            assert!(err.to_string().contains(needle), "{text:?}: {err}");
        }
    }
}
