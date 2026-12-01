//! The Russian of the interface: English text -> Russian. A text with "{}" in it is a
//! pattern (the part that changes); "[one|few|many]" picks a form by the number in it.
//! See lang.rs.

pub const WORDS: &[(&str, &str)] = &[
    ("What do you want to play?", "Что хочешь послушать?"),
    ("language", "язык"),
];
