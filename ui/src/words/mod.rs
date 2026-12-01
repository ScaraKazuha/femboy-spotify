//! The dictionary: every text of the app as (English, Russian, Hebrew).
//!
//! - The English is the text exactly as the page shows it (spaces around it and
//!   line breaks inside it do not count).
//! - "{#}" in the English stands for a number, "{}" for anything else that
//!   changes (a name, a part that has an entry of its own). The translation has
//!   "{}" for each of them, in the same order.
//! - "[a|b|c]" in a translation is picked by the number: Russian has three forms
//!   (1 трек, 2 трека, 5 треков), Hebrew two (one, many).
//! - An empty translation: the text stays English in that language.
//! - Names stay as they are: Femboy Spotify, Spotify, DJ X, Discord, palettes.
//!
//! `cargo test` checks the tables (no entry twice, the same holes on both sides).
//! The demo's "?collect" lists what is still without a translation: switch the
//! language, walk through the app, read `[...window.__missing]` in the console.

mod main;
mod pages;
mod small;
mod workspace;

pub type Table = &'static [(&'static str, &'static str, &'static str)];

pub const ALL: &[Table] = &[main::W, pages::W, workspace::W, small::W];
