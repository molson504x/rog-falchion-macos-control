//! Key names, per-key LED IDs and the on-screen layout.
//!
//! `LED ID = column * 8 + row` (columns 0-14, rows 0-4). The table matches
//! the ANSI keyboard as verified on hardware; see `docs/PROTOCOL.md`.

use crate::error::{Error, Result};

/// Number of columns in the LED grid.
pub const COLUMNS: u8 = 15;
/// Number of rows in the LED grid.
pub const ROWS: u8 = 5;

/// A per-key LED ID (`column * 8 + row`) of a key that exists (ANSI layout).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LedId(u8);

impl LedId {
    /// Builds the ID of the key at `column`, `row`. Fails when that grid slot
    /// is outside the grid or has no key.
    pub fn new(column: u8, row: u8) -> Result<Self> {
        if column >= COLUMNS || row >= ROWS {
            return Err(Error::InvalidKey(format!("column {column}, row {row}")));
        }
        Self::from_value(column * 8 + row)
    }

    /// Validates a raw LED ID against the key table.
    pub fn from_value(id: u8) -> Result<Self> {
        if KEYS.iter().any(|k| k.id.0 == id) {
            Ok(Self(id))
        } else {
            Err(Error::InvalidKey(format!("id:{id}")))
        }
    }

    /// The wire value.
    pub const fn value(self) -> u8 {
        self.0
    }

    /// Grid column (0-14).
    pub const fn column(self) -> u8 {
        self.0 / 8
    }

    /// Grid row (0-4).
    pub const fn row(self) -> u8 {
        self.0 % 8
    }
}

/// A named key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Key {
    /// Lower-case name, as used on the command line and in colour files.
    pub name: &'static str,
    /// LED ID.
    pub id: LedId,
}

const fn key(name: &'static str, column: u8, row: u8) -> Key {
    Key {
        name,
        id: LedId(column * 8 + row),
    }
}

/// Every key of the ANSI Falchion, row by row from the top left.
pub const KEYS: [Key; 68] = [
    key("esc", 0, 0),
    key("1", 1, 0),
    key("2", 2, 0),
    key("3", 3, 0),
    key("4", 4, 0),
    key("5", 5, 0),
    key("6", 6, 0),
    key("7", 7, 0),
    key("8", 8, 0),
    key("9", 9, 0),
    key("0", 10, 0),
    key("-", 11, 0),
    key("=", 12, 0),
    key("bksp", 13, 0),
    key("ins", 14, 0),
    key("tab", 0, 1),
    key("q", 1, 1),
    key("w", 2, 1),
    key("e", 3, 1),
    key("r", 4, 1),
    key("t", 5, 1),
    key("y", 6, 1),
    key("u", 7, 1),
    key("i", 8, 1),
    key("o", 9, 1),
    key("p", 10, 1),
    key("[", 11, 1),
    key("]", 12, 1),
    key("\\", 13, 1),
    key("del", 14, 1),
    key("caps", 0, 2),
    key("a", 1, 2),
    key("s", 2, 2),
    key("d", 3, 2),
    key("f", 4, 2),
    key("g", 5, 2),
    key("h", 6, 2),
    key("j", 7, 2),
    key("k", 8, 2),
    key("l", 9, 2),
    key(";", 10, 2),
    key("'", 11, 2),
    key("enter", 13, 2),
    key("pgup", 14, 2),
    key("lshift", 0, 3),
    key("z", 2, 3),
    key("x", 3, 3),
    key("c", 4, 3),
    key("v", 5, 3),
    key("b", 6, 3),
    key("n", 7, 3),
    key("m", 8, 3),
    key(",", 9, 3),
    key(".", 10, 3),
    key("/", 11, 3),
    key("rshift", 12, 3),
    key("up", 13, 3),
    key("pgdn", 14, 3),
    key("lctrl", 0, 4),
    key("win", 1, 4),
    key("lalt", 2, 4),
    key("space", 6, 4),
    key("ralt", 9, 4),
    key("fn", 10, 4),
    key("rctrl", 11, 4),
    key("left", 12, 4),
    key("down", 13, 4),
    key("right", 14, 4),
];

impl Key {
    /// Finds a key by name (case-insensitive) or as `id:<n>` for a real key.
    pub fn parse(text: &str) -> Result<Key> {
        let wanted = text.trim().to_ascii_lowercase();
        if let Some(raw) = wanted.strip_prefix("id:") {
            let bad = || Error::InvalidKey(text.to_string());
            let id = raw.parse::<u8>().map_err(|_| bad())?;
            return Key::by_id(LedId::from_value(id)?).ok_or_else(bad);
        }
        KEYS.iter()
            .find(|k| k.name == wanted)
            .copied()
            .ok_or_else(|| Error::InvalidKey(text.to_string()))
    }

    /// The key with this LED ID.
    pub fn by_id(id: LedId) -> Option<Key> {
        KEYS.iter().find(|k| k.id == id).copied()
    }
}

/// One slot in a [`LAYOUT`] row: a key, or a gap when `key` is `None`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Slot {
    /// The key drawn here.
    pub key: Option<Key>,
    /// Width in key units (a standard key is 1.0).
    pub width: f32,
}

const fn slot(name: &'static str, column: u8, row: u8, width: f32) -> Slot {
    Slot {
        key: Some(key(name, column, row)),
        width,
    }
}

/// Total width of every [`LAYOUT`] row, in key units.
pub const LAYOUT_WIDTH: f32 = 16.0;

/// The keyboard as drawn: five rows, each [`LAYOUT_WIDTH`] units wide.
/// Widths approximate the physical keys.
pub const LAYOUT: [&[Slot]; 5] = [
    &[
        slot("esc", 0, 0, 1.0),
        slot("1", 1, 0, 1.0),
        slot("2", 2, 0, 1.0),
        slot("3", 3, 0, 1.0),
        slot("4", 4, 0, 1.0),
        slot("5", 5, 0, 1.0),
        slot("6", 6, 0, 1.0),
        slot("7", 7, 0, 1.0),
        slot("8", 8, 0, 1.0),
        slot("9", 9, 0, 1.0),
        slot("0", 10, 0, 1.0),
        slot("-", 11, 0, 1.0),
        slot("=", 12, 0, 1.0),
        slot("bksp", 13, 0, 2.0),
        slot("ins", 14, 0, 1.0),
    ],
    &[
        slot("tab", 0, 1, 1.5),
        slot("q", 1, 1, 1.0),
        slot("w", 2, 1, 1.0),
        slot("e", 3, 1, 1.0),
        slot("r", 4, 1, 1.0),
        slot("t", 5, 1, 1.0),
        slot("y", 6, 1, 1.0),
        slot("u", 7, 1, 1.0),
        slot("i", 8, 1, 1.0),
        slot("o", 9, 1, 1.0),
        slot("p", 10, 1, 1.0),
        slot("[", 11, 1, 1.0),
        slot("]", 12, 1, 1.0),
        slot("\\", 13, 1, 1.5),
        slot("del", 14, 1, 1.0),
    ],
    &[
        slot("caps", 0, 2, 1.75),
        slot("a", 1, 2, 1.0),
        slot("s", 2, 2, 1.0),
        slot("d", 3, 2, 1.0),
        slot("f", 4, 2, 1.0),
        slot("g", 5, 2, 1.0),
        slot("h", 6, 2, 1.0),
        slot("j", 7, 2, 1.0),
        slot("k", 8, 2, 1.0),
        slot("l", 9, 2, 1.0),
        slot(";", 10, 2, 1.0),
        slot("'", 11, 2, 1.0),
        slot("enter", 13, 2, 2.25),
        slot("pgup", 14, 2, 1.0),
    ],
    &[
        slot("lshift", 0, 3, 2.25),
        slot("z", 2, 3, 1.0),
        slot("x", 3, 3, 1.0),
        slot("c", 4, 3, 1.0),
        slot("v", 5, 3, 1.0),
        slot("b", 6, 3, 1.0),
        slot("n", 7, 3, 1.0),
        slot("m", 8, 3, 1.0),
        slot(",", 9, 3, 1.0),
        slot(".", 10, 3, 1.0),
        slot("/", 11, 3, 1.0),
        slot("rshift", 12, 3, 1.75),
        slot("up", 13, 3, 1.0),
        slot("pgdn", 14, 3, 1.0),
    ],
    &[
        slot("lctrl", 0, 4, 1.25),
        slot("win", 1, 4, 1.25),
        slot("lalt", 2, 4, 1.25),
        slot("space", 6, 4, 6.25),
        slot("ralt", 9, 4, 1.0),
        slot("fn", 10, 4, 1.0),
        slot("rctrl", 11, 4, 1.0),
        slot("left", 12, 4, 1.0),
        slot("down", 13, 4, 1.0),
        slot("right", 14, 4, 1.0),
    ],
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn there_are_68_unique_keys_with_grid_ids() {
        assert_eq!(KEYS.len(), 68);
        let names: HashSet<_> = KEYS.iter().map(|k| k.name).collect();
        let ids: HashSet<_> = KEYS.iter().map(|k| k.id).collect();
        assert_eq!((names.len(), ids.len()), (68, 68));
        for k in KEYS {
            assert_eq!(k.id.value(), k.id.column() * 8 + k.id.row(), "{}", k.name);
        }
    }

    #[test]
    fn known_ids_match_the_protocol_table() {
        let id = |n: &str| Key::parse(n).unwrap().id.value();
        let expected = [
            ("esc", 0),
            ("w", 17),
            ("space", 52),
            ("fn", 84),
            ("right", 116),
            ("enter", 106),
            ("lshift", 3),
            ("\\", 105),
        ];
        for (name, value) in expected {
            assert_eq!(id(name), value, "{name}");
        }
    }

    #[test]
    fn empty_slots_and_unused_ids_are_rejected() {
        for bad in [11u8, 98, 5, 128, 255] {
            assert!(LedId::from_value(bad).is_err(), "{bad}");
        }
        assert!(LedId::new(1, 3).is_err(), "ISO slot");
        assert!(LedId::new(12, 2).is_err(), "ISO slot");
        assert!(LedId::new(15, 0).is_err());
        assert!(LedId::new(0, 5).is_err());
        assert_eq!(LedId::new(2, 1).unwrap().value(), 17);
        let valid = (0..=255u8).filter(|&v| LedId::from_value(v).is_ok());
        assert_eq!(valid.count(), 68);
    }

    #[test]
    fn parse_accepts_names_and_ids() {
        assert_eq!(Key::parse("W").unwrap().name, "w");
        assert_eq!(Key::parse(" LShift ").unwrap().name, "lshift");
        assert_eq!(Key::parse("id:17").unwrap().name, "w");
        assert_eq!(Key::parse("ID:0").unwrap().name, "esc");
        assert_eq!(Key::parse("=").unwrap().name, "=");
    }

    #[test]
    fn parse_rejects_unknown_keys() {
        for bad in ["foo", "", "id:98", "id:200", "id:x", "id:300", "id:"] {
            let err = Key::parse(bad).unwrap_err();
            assert!(matches!(err, Error::InvalidKey(_)), "{bad}");
        }
    }

    #[test]
    fn by_id_round_trips_every_key() {
        for k in KEYS {
            assert_eq!(Key::by_id(k.id), Some(k));
        }
    }

    #[test]
    fn layout_covers_every_key_once_with_equal_row_widths() {
        let mut seen = HashSet::new();
        for row in LAYOUT {
            let width: f32 = row.iter().map(|s| s.width).sum();
            assert!((width - LAYOUT_WIDTH).abs() < 1e-4, "row width {width}");
            for slot in row.iter() {
                if let Some(k) = slot.key {
                    assert!(seen.insert(k.id), "{} drawn twice", k.name);
                    assert!(KEYS.contains(&k));
                }
            }
        }
        assert_eq!(seen.len(), 68);
    }

    #[test]
    fn layout_rows_match_key_rows() {
        for (row, slots) in LAYOUT.iter().enumerate() {
            for slot in slots.iter() {
                assert_eq!(slot.key.unwrap().id.row() as usize, row);
            }
        }
    }
}
