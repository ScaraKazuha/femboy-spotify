//! Lyrics Plus: how the lyrics page is set (the size of its letters, where its lines
//! stand, the song's own colours on the side card), the delay each song's lyrics
//! were given, the page's row of tools, where the song is within a line (for
//! "pretty lyrics") and Latin letters under Korean and Japanese lines ("romanize").

use serde::{Deserialize, Serialize};

use crate::app;
use crate::state::{State, st};
use crate::types::LyricLine;
use crate::util::*;

pub const SIZE_MIN: u8 = 22;
pub const SIZE_MAX: u8 = 48;
const SIZE_DEFAULT: u8 = 34;
const SIZE_STEP: u8 = 2;

/// One press of "earlier" or "later" (ms), and the furthest a song's lyrics are shifted.
const DELAY_STEP: i32 = 500;
const DELAY_MAX: i32 = 10_000;
/// How many songs keep a delay of their own; past that the oldest one is let go.
const DELAYS_MAX: usize = 300;

/// A pause between two lines longer than this (ms) is an interlude: "pretty
/// lyrics" shows three marks that fill up while it lasts. A line is also taken to
/// be sung within this time when nothing follows it sooner.
pub const INTERLUDE_MS: f64 = 5000.0;

// ---------- settings ----------

/// How the lyrics page is set (store key "lyrics").
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LyricsCfg {
    /// the size of the page's letters in px (`SIZE_MIN` to `SIZE_MAX`)
    pub size: u8,
    /// left | center
    pub align: String,
    /// the side card takes the colours Spotify gives the song's lyrics
    pub colors: bool,
}

impl Default for LyricsCfg {
    fn default() -> Self {
        LyricsCfg { size: SIZE_DEFAULT, align: "left".into(), colors: false }
    }
}

impl LyricsCfg {
    /// The same settings with every value one this app would have written.
    pub fn fit(self) -> Self {
        LyricsCfg {
            size: self.size.clamp(SIZE_MIN, SIZE_MAX),
            align: if self.align == "center" { "center".into() } else { "left".into() },
            colors: self.colors,
        }
    }

    pub fn load() -> Self {
        store_get("lyrics", LyricsCfg::default()).fit()
    }

    fn save(&self) {
        store_set("lyrics", self);
    }

    pub fn centered(&self) -> bool {
        self.align == "center"
    }
}

/// The delays the user gave songs (store key "lyricsDelay"): (the song's id, ms),
/// the one that was set last at the end. A list and not a map: the oldest entry
/// has to be known when the list is full.
pub type Delays = Vec<(String, i32)>;

pub fn load_delays() -> Delays {
    let mut list: Delays = store_get("lyricsDelay", Vec::new());
    list.retain(|(id, ms)| !id.is_empty() && id.len() <= 64 && *ms != 0);
    for (_, ms) in &mut list {
        *ms = (*ms).clamp(-DELAY_MAX, DELAY_MAX);
    }
    let extra = list.len().saturating_sub(DELAYS_MAX);
    list.drain(..extra);
    list
}

/// The delay of the song `id` (0 when it has none of its own).
pub fn delay_of(list: &Delays, id: &str) -> i32 {
    list.iter().find(|(song, _)| song == id).map(|(_, ms)| *ms).unwrap_or(0)
}

/// Remembers the delay of the song `id` (0: it is forgotten).
fn remember_delay(list: &mut Delays, id: &str, ms: i32) {
    list.retain(|(song, _)| song != id);
    if ms != 0 {
        list.push((id.to_string(), ms));
    }
    if list.len() > DELAYS_MAX {
        list.remove(0);
    }
}

/// "+0.5 s", "-1.0 s", "0 s"
fn delay_text(ms: i32) -> String {
    match ms {
        0 => "0 s".into(),
        ms => format!("{}{:.1} s", if ms > 0 { "+" } else { "−" }, f64::from(ms.abs()) / 1000.0),
    }
}

// ---------- what the lyrics are like ----------

/// Do the lyrics move with the song? (Each line has its time: Spotify says so, and
/// at least one line is not at 0.)
pub fn timed(s: &State) -> bool {
    s.lyr.synced && s.lyrics.as_ref().is_some_and(|lines| lines.iter().any(|l| l.start_ms > 0.0))
}

/// Is there an interlude after line `i` (-1: before the first line)? The song's
/// end after the last line is not one.
pub fn gap_after(lines: &[LyricLine], i: i64) -> bool {
    let start = if i < 0 { 0.0 } else { lines.get(i as usize).map(|l| l.start_ms).unwrap_or(f64::MAX) };
    lines.get((i + 1) as usize).is_some_and(|next| next.start_ms - start > INTERLUDE_MS)
}

/// Where the song is within the line that is sung now.
pub struct Place {
    /// how much of the line is sung (0 to 1)
    pub fill: f64,
    /// how much of the interlude after it has passed (0 to 1), when it has one
    pub gap: Option<f64>,
}

/// Where the song is within the line the lyrics page marks as sung (`last_line`).
/// `None` while the page is not on screen or its lyrics do not move with the song.
pub fn place(s: &State) -> Option<Place> {
    if s.view.name != "lyrics" || !timed(s) {
        return None;
    }
    Some(place_in(s.lyrics.as_deref()?, s.last_line, s.position() + 150.0 + s.lyr_delay, s.duration()))
}

/// The same from plain numbers: line `i` (-1: before the first) at `pos` ms into a
/// song of `dur` ms.
fn place_in(lines: &[LyricLine], i: i64, pos: f64, dur: f64) -> Place {
    let start = if i < 0 { 0.0 } else { lines.get(i as usize).map(|l| l.start_ms).unwrap_or(0.0) };
    let next = lines.get((i + 1) as usize).map(|l| l.start_ms).unwrap_or(dur);
    let part = |from: f64, len: f64| if len > 0.0 { ((pos - from) / len).clamp(0.0, 1.0) } else { 1.0 };
    if gap_after(lines, i) {
        // the line is sung first (nothing is, before the first line), then the marks fill
        let sung = if i < 0 { 0.0 } else { INTERLUDE_MS };
        Place { fill: part(start, sung), gap: Some(part(start + sung, next - start - sung)) }
    } else {
        Place { fill: part(start, (next - start).min(INTERLUDE_MS)), gap: None }
    }
}

// ---------- the page's tools ----------

fn chip(arg: &str, label: &str, tip: &str, active: bool, off: bool) -> String {
    format!(
        r#"<button class="chip{}" data-cz="lyr:{arg}" data-tip="{tip}" aria-label="{tip}"{}>{label}</button>"#,
        if active { " active" } else { "" },
        if off { " disabled" } else { "" },
    )
}

/// The row of tools under the song's name on the lyrics page.
pub fn tools_html(s: &State) -> String {
    let (c, timed) = (&s.lyr_cfg, timed(s));
    let mut html = String::new();
    html.push_str(&chip("size-", "A−", "smaller letters", false, c.size <= SIZE_MIN));
    html.push_str(&chip("size+", "A+", "bigger letters", false, c.size >= SIZE_MAX));
    html.push_str(&chip("align", "centred", "the lines in the middle, or on the left", c.centered(), false));
    if timed {
        let ms = s.lyr_delay as i32;
        html.push_str(&chip("delay-", "−0.5 s", "the words come half a second later", false, ms <= -DELAY_MAX));
        html.push_str(&format!(
            r#"<span class="lyr-offset" data-tip="how much earlier the words of this song come">{}</span>"#,
            delay_text(ms)
        ));
        html.push_str(&chip("delay+", "+0.5 s", "the words come half a second earlier", false, ms >= DELAY_MAX));
    }
    html.push_str(&chip("copy", "copy lyrics", "copy all the lines", false, false));
    html.push_str(&chip("colors", "song colours", "the lyrics card on the right in this song's own colours", c.colors, false));
    // the window as a small strip with the line that is sung (app::set_window_mode)
    html.push_str(&format!(
        r#"<button class="chip icon-chip" data-cz="lyr:popup" data-tip="the lyrics in a small window that stays on top" aria-label="pop-up lyrics">{}pop-up lyrics</button>"#,
        crate::icons::icon("lyrics-popup"),
    ));
    if !s.lyr.provider.is_empty() {
        html.push_str(&format!(r#"<span class="lyr-note">lyrics by {}</span>"#, esc(&s.lyr.provider)));
    }
    if !timed {
        html.push_str(r#"<span class="lyr-note">not time-synced</span>"#);
    }
    html
}

/// The page's settings as the `style` of its lines.
pub fn view_style(c: &LyricsCfg) -> String {
    format!("--lyr-size:{}px", c.size)
}

/// Shows a changed setting on the lyrics page without drawing it again (its
/// lines keep their marks and the page stays where it is scrolled).
fn show_settings() {
    let (tools, style, centered) = st(|s| (tools_html(s), view_style(&s.lyr_cfg), s.lyr_cfg.centered()));
    if let Some(row) = try_el("lyr-tools") {
        row.set_inner_html(&tools);
    }
    if let Some(view) = try_el("lyrics-view") {
        let _ = view.set_attribute("style", &style);
        toggle(&view, "center", centered);
    }
}

/// A click on one of the tools (`data-cz="lyr:<arg>"`).
pub fn click(arg: &str) {
    match arg {
        "size-" => resize(false),
        "size+" => resize(true),
        "delay-" => shift(false),
        "delay+" => shift(true),
        "align" => {
            let cfg = st(|s| {
                s.lyr_cfg.align = if s.lyr_cfg.centered() { "left".into() } else { "center".into() };
                s.lyr_cfg.clone()
            });
            cfg.save();
            show_settings();
        }
        "colors" => {
            let cfg = st(|s| {
                s.lyr_cfg.colors = !s.lyr_cfg.colors;
                s.lyr_cfg.clone()
            });
            cfg.save();
            show_settings();
            app::tint_lyrics_card();
        }
        "copy" => {
            let text = st(|s| s.lyrics.as_ref().map(|lines| lines.iter().map(|l| l.words.as_str()).collect::<Vec<_>>().join("\n")));
            match text {
                Some(text) => crate::menu::copy(text, "lyrics"),
                None => toast("no lyrics to copy~"),
            }
        }
        // (the page is not on screen in that mode: nothing of the row to go back to)
        "popup" => return app::toggle_window_mode("lyrics"),
        _ => return,
    }
    // (the row was drawn again: the key that pressed the chip stays on it)
    crate::customize::focus_cz(&format!("lyr:{arg}"));
}

/// Bigger or smaller letters on the lyrics page (its A+ and A- chips, and two
/// actions a key can be given).
pub fn resize(up: bool) {
    let cfg = st(|s| {
        let size = if up { s.lyr_cfg.size.saturating_add(SIZE_STEP) } else { s.lyr_cfg.size.saturating_sub(SIZE_STEP) };
        s.lyr_cfg.size = size.clamp(SIZE_MIN, SIZE_MAX);
        s.lyr_cfg.clone()
    });
    cfg.save();
    show_settings();
}

/// The lyrics of the song that plays come half a second earlier, or later: for
/// when they are out of step. Remembered for this song only.
pub fn shift(earlier: bool) {
    let done = st(|s| {
        let id = s.now.as_ref().map(|t| t.id.clone()).filter(|id| !id.is_empty())?;
        if !timed(s) {
            return None;
        }
        let ms = (s.lyr_delay as i32 + if earlier { DELAY_STEP } else { -DELAY_STEP }).clamp(-DELAY_MAX, DELAY_MAX);
        s.lyr_delay = f64::from(ms);
        remember_delay(&mut s.lyr_delays, &id, ms);
        Some((ms, s.lyr_delays.clone(), s.view.name == "lyrics"))
    });
    let Some((ms, list, on_page)) = done else { return toast("these lyrics have no times to shift~") };
    store_set("lyricsDelay", &list);
    show_settings();
    // the line that is sung is worked out again at once
    app::resync_lyrics();
    if !on_page {
        toast(format!("lyrics {}", delay_text(ms)));
    }
}

// ---------- romanize ----------

/// Revised Romanization, letter by letter (a syllable is initial + medial + final).
const INITIAL: [&str; 19] = ["g", "kk", "n", "d", "tt", "r", "m", "b", "pp", "s", "ss", "", "j", "jj", "ch", "k", "t", "p", "h"];
const MEDIAL: [&str; 21] =
    ["a", "ae", "ya", "yae", "eo", "e", "yeo", "ye", "o", "wa", "wae", "oe", "yo", "u", "wo", "we", "wi", "yu", "eu", "ui", "i"];
const FINAL: [&str; 28] = [
    "", "k", "k", "k", "n", "n", "n", "t", "l", "k", "m", "l", "l", "l", "p", "l", "m", "p", "p", "t", "t", "ng", "t", "t", "k", "t", "p", "t",
];

/// One Hangul syllable in Latin letters. The 11172 syllables stand in Unicode in
/// the order initial, medial, final: its three parts are worked out of its number.
fn hangul(c: char) -> Option<String> {
    let n = (c as u32).checked_sub(0xAC00).filter(|n| *n < 19 * 21 * 28)? as usize;
    Some(format!("{}{}{}", INITIAL[n / (21 * 28)], MEDIAL[n / 28 % 21], FINAL[n % 28]))
}

/// A katakana letter as its hiragana twin (anything else stays as it is).
fn as_hiragana(c: char) -> char {
    match c {
        'ァ'..='ヶ' => char::from_u32(c as u32 - 0x60).unwrap_or(c),
        _ => c,
    }
}

/// One hiragana letter in Latin letters (Hepburn).
fn kana(c: char) -> Option<&'static str> {
    Some(match c {
        'あ' | 'ぁ' => "a",
        'い' | 'ぃ' => "i",
        'う' | 'ぅ' => "u",
        'え' | 'ぇ' => "e",
        'お' | 'ぉ' => "o",
        'か' | 'ゕ' => "ka",
        'き' => "ki",
        'く' => "ku",
        'け' | 'ゖ' => "ke",
        'こ' => "ko",
        'が' => "ga",
        'ぎ' => "gi",
        'ぐ' => "gu",
        'げ' => "ge",
        'ご' => "go",
        'さ' => "sa",
        'し' => "shi",
        'す' => "su",
        'せ' => "se",
        'そ' => "so",
        'ざ' => "za",
        'じ' | 'ぢ' => "ji",
        'ず' | 'づ' => "zu",
        'ぜ' => "ze",
        'ぞ' => "zo",
        'た' => "ta",
        'ち' => "chi",
        'つ' => "tsu",
        'て' => "te",
        'と' => "to",
        'だ' => "da",
        'で' => "de",
        'ど' => "do",
        'な' => "na",
        'に' => "ni",
        'ぬ' => "nu",
        'ね' => "ne",
        'の' => "no",
        'は' => "ha",
        'ひ' => "hi",
        'ふ' => "fu",
        'へ' => "he",
        'ほ' => "ho",
        'ば' => "ba",
        'び' => "bi",
        'ぶ' => "bu",
        'べ' => "be",
        'ぼ' => "bo",
        'ぱ' => "pa",
        'ぴ' => "pi",
        'ぷ' => "pu",
        'ぺ' => "pe",
        'ぽ' => "po",
        'ま' => "ma",
        'み' => "mi",
        'む' => "mu",
        'め' => "me",
        'も' => "mo",
        'や' | 'ゃ' => "ya",
        'ゆ' | 'ゅ' => "yu",
        'よ' | 'ょ' => "yo",
        'ら' => "ra",
        'り' => "ri",
        'る' => "ru",
        'れ' => "re",
        'ろ' => "ro",
        'わ' | 'ゎ' => "wa",
        'ゐ' => "wi",
        'ゑ' => "we",
        'を' => "wo",
        'ん' => "n",
        'ゔ' => "vu",
        _ => return None,
    })
}

/// A syllable and the small letter after it as one sound, when they make one:
/// ki + small ya = kya, shi + small yu = shu, fu + small a = fa, te + small i = ti.
fn joined(syllable: &str, small: char) -> Option<String> {
    let stem = &syllable[..syllable.len() - 1];
    match small {
        // after a letter of the i row (but not a bare "i")
        'ゃ' | 'ゅ' | 'ょ' if syllable.len() > 1 && syllable.ends_with('i') => {
            let y = kana(small)?;
            // sh, ch and j already have the y in them
            Some(format!("{stem}{}", if matches!(stem, "sh" | "ch" | "j") { &y[1..] } else { y }))
        }
        'ぁ' | 'ぃ' | 'ぅ' | 'ぇ' | 'ぉ' => {
            let vowel = kana(small)?;
            if syllable.ends_with(vowel) {
                None // the same vowel again only draws the sound out ("nee")
            } else if syllable == "u" {
                Some(format!("w{vowel}"))
            } else if syllable.len() > 1 {
                Some(format!("{stem}{vowel}"))
            } else {
                None
            }
        }
        _ => None,
    }
}

/// A line of lyrics in Latin letters: Korean (Hangul, by the Revised Romanization
/// without its sound-change rules) and Japanese kana (Hepburn). `None` when the
/// line has no such letters. Kanji, Chinese and everything else stay as they are.
pub fn romanize(line: &str) -> Option<String> {
    let letters: Vec<char> = line.chars().collect();
    let mut out = String::new();
    let mut found = false;
    // a small tsu doubles the consonant that comes next
    let mut double = false;
    let mut i = 0;
    while i < letters.len() {
        let c = letters[i];
        i += 1;
        if let Some(syllable) = hangul(c) {
            out.push_str(&syllable);
            found = true;
            continue;
        }
        let k = as_hiragana(c);
        if k == 'っ' {
            double = true;
            found = true;
            continue;
        }
        if c == 'ー' {
            // the long-vowel mark: the vowel before it once more
            if let Some(v) = out.chars().last().filter(|v| "aiueo".contains(*v)) {
                out.push(v);
            }
            continue;
        }
        let Some(base) = kana(k) else {
            double = false;
            out.push(c);
            continue;
        };
        let mut syllable = base.to_string();
        if let Some(both) = letters.get(i).and_then(|next| joined(base, as_hiragana(*next))) {
            syllable = both;
            i += 1;
        }
        if std::mem::take(&mut double) {
            match syllable.chars().next() {
                Some('c') => out.push('t'), // "tchi", as Hepburn writes it
                Some(first) if !"aiueo".contains(first) => out.push(first),
                _ => {}
            }
        }
        out.push_str(&syllable);
        found = true;
    }
    found.then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(starts: &[f64]) -> Vec<LyricLine> {
        starts.iter().map(|ms| LyricLine { start_ms: *ms, words: "la".into() }).collect()
    }

    #[test]
    fn hangul_is_read_syllable_by_syllable() {
        assert_eq!(romanize("사랑해").as_deref(), Some("saranghae"));
        assert_eq!(romanize("안녕 하세요").as_deref(), Some("annyeong haseyo"));
        assert_eq!(romanize("한글").as_deref(), Some("hangeul"));
        // the first and the last syllable there are
        assert_eq!(romanize("가").as_deref(), Some("ga"));
        assert_eq!(romanize("힣").as_deref(), Some("hit"));
        // what is not Hangul stays as it is
        assert_eq!(romanize("oh 내 사랑 (yeah)").as_deref(), Some("oh nae sarang (yeah)"));
    }

    #[test]
    fn kana_is_read_with_its_small_letters() {
        assert_eq!(romanize("ありがとう").as_deref(), Some("arigatou"));
        assert_eq!(romanize("きょう").as_deref(), Some("kyou"));
        assert_eq!(romanize("しゃしん").as_deref(), Some("shashin"));
        assert_eq!(romanize("ちょっと まって").as_deref(), Some("chotto matte"));
        assert_eq!(romanize("じゅう").as_deref(), Some("juu"));
        assert_eq!(romanize("まっちゃ").as_deref(), Some("matcha"));
        assert_eq!(romanize("ねぇ").as_deref(), Some("nee"));
    }

    #[test]
    fn katakana_reads_like_hiragana() {
        assert_eq!(romanize("キャンディ").as_deref(), Some("kyandi"));
        assert_eq!(romanize("コーヒー").as_deref(), Some("koohii"));
        assert_eq!(romanize("ファイト").as_deref(), Some("faito"));
        assert_eq!(romanize("ウィンク").as_deref(), Some("winku"));
        assert_eq!(romanize("ロック").as_deref(), Some("rokku"));
        assert_eq!(romanize("チェック").as_deref(), Some("chekku"));
        assert_eq!(romanize("ヴァイオリン").as_deref(), Some("vaiorin"));
    }

    #[test]
    fn other_lines_are_left_alone() {
        assert_eq!(romanize("pink pink pink ♡"), None);
        assert_eq!(romanize(""), None);
        assert_eq!(romanize("Привет, мир"), None);
        // kanji is not covered: it stays, the kana around it is read
        assert_eq!(romanize("君の名は").as_deref(), Some("君no名ha"));
        assert_eq!(romanize("ー"), None);
    }

    #[test]
    fn a_long_pause_between_lines_is_an_interlude() {
        let l = lines(&[6000.0, 8000.0, 20_000.0]);
        assert!(gap_after(&l, -1), "the song starts with one");
        assert!(!gap_after(&l, 0));
        assert!(gap_after(&l, 1));
        assert!(!gap_after(&l, 2), "the end of the song is not one");
        assert!(!gap_after(&lines(&[1000.0]), -1));
        assert!(!gap_after(&[], -1));
    }

    #[test]
    fn a_line_fills_up_while_it_is_sung() {
        let l = lines(&[6000.0, 8000.0, 20_000.0]);
        // before the first line: nothing to fill, the marks do
        let p = place_in(&l, -1, 3000.0, 30_000.0);
        assert_eq!((p.fill, p.gap), (1.0, Some(0.5)));
        // a line with the next one close behind fills until that one starts
        let p = place_in(&l, 0, 7000.0, 30_000.0);
        assert_eq!((p.fill, p.gap), (0.5, None));
        // a line before an interlude is sung in five seconds, then the marks fill
        let p = place_in(&l, 1, 10_500.0, 30_000.0);
        assert_eq!((p.fill, p.gap), (0.5, Some(0.0)));
        let p = place_in(&l, 1, 16_500.0, 30_000.0);
        assert_eq!((p.fill, p.gap), (1.0, Some(0.5)));
        // the last line, and a place before its line (the song was wound back)
        let p = place_in(&l, 2, 22_500.0, 30_000.0);
        assert_eq!((p.fill, p.gap), (0.5, None));
        assert_eq!(place_in(&l, 2, 0.0, 30_000.0).fill, 0.0);
    }

    #[test]
    fn a_delay_is_kept_per_song_and_the_oldest_goes_first() {
        let mut list = Delays::new();
        remember_delay(&mut list, "a", 500);
        remember_delay(&mut list, "b", -1000);
        remember_delay(&mut list, "a", 1000);
        assert_eq!(list, vec![("b".to_string(), -1000), ("a".to_string(), 1000)]);
        assert_eq!((delay_of(&list, "a"), delay_of(&list, "b"), delay_of(&list, "c")), (1000, -1000, 0));
        // back at 0: forgotten
        remember_delay(&mut list, "b", 0);
        assert_eq!(list.len(), 1);
        for i in 0..DELAYS_MAX + 5 {
            remember_delay(&mut list, &format!("s{i}"), 500);
        }
        assert_eq!(list.len(), DELAYS_MAX);
        assert_eq!((delay_of(&list, "a"), delay_of(&list, "s4"), delay_of(&list, "s5")), (0, 0, 500));
    }

    #[test]
    fn saved_settings_are_brought_within_their_limits() {
        let odd: LyricsCfg = serde_json::from_str(r#"{"size":200,"align":"sideways"}"#).unwrap();
        assert_eq!(odd.fit(), LyricsCfg { size: SIZE_MAX, align: "left".into(), colors: false });
        let fine: LyricsCfg = serde_json::from_str(r#"{"size":40,"align":"center","colors":true}"#).unwrap();
        assert_eq!(fine.clone().fit(), fine);
        assert_eq!(LyricsCfg::default().fit(), LyricsCfg::default());
        assert_eq!((delay_text(0), delay_text(500), delay_text(-1500)), ("0 s".to_string(), "+0.5 s".to_string(), "−1.5 s".to_string()));
    }
}
