//! The Hebrew of the interface: English text -> Hebrew. A text with "{}" in it is a
//! pattern (the part that changes); "[one|many]" picks a form by the number in it.
//! See lang.rs.

pub const WORDS: &[(&str, &str)] = &[
    ("What do you want to play?", "מה בא לך לשמוע?"),
    ("language", "שפה"),
];
