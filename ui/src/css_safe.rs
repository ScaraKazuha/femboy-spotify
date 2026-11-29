//! The sieve every piece of CSS the user writes goes through (custom CSS, their own
//! snippets, the CSS in a backup that is restored) before it is put on the page.
//!
//! CSS cannot run code. The one thing it can do behind the user's back is fetch an
//! address (a picture, a font, another style sheet), and a pasted "theme" could use
//! that to tell a stranger's server when the app is open. So what comes out of
//! `clean` cannot fetch anything except pictures written into the CSS itself
//! (`data:image/...`) and the app's own files under `art/`.
//!
//! Plain text in, plain text out: nothing here touches the page, so `cargo test`
//! runs it.

/// The longest custom CSS (user.css) that is taken: a wallpaper as a data: picture fits.
pub const MAX_USER_CSS: usize = 1_500_000;
/// The longest CSS of one snippet of the user's.
pub const MAX_SNIPPET: usize = 100_000;

/// Stands, with a number between two of them, where an allowed `url(...)` was cut
/// out. `tidy` takes every control character out of the text first, so the text
/// itself can never contain one.
const MARK: char = '\u{1}';

/// What can fetch an address: none of these may be in a picture's address that is kept.
const FETCHES: [&str; 5] = ["url(", "image-set(", "image(", "src(", "@import"];
/// A rule or a declaration that still has one of these in it is dropped (the allowed
/// `url(...)` are cut out before the look). The at-rules are dropped by their name.
const BANNED: [&str; 10] = ["url(", "image-set(", "image(", "src(", "//", "http:", "https:", "@import", "@font-face", "@namespace"];
/// Blocks inside blocks deeper than this are dropped (nobody writes them, and the
/// sieve calls itself once per level).
const MAX_DEPTH: usize = 12;

/// The four characters CSS counts as blank here.
const BLANK: [char; 4] = [' ', '\t', '\n', '\r'];

/// `Err` with words for the user when `css` is longer than `max` bytes.
pub fn check_size(css: &str, max: usize) -> Result<(), String> {
    if css.len() <= max {
        return Ok(());
    }
    let limit = if max >= 1_000_000 { format!("{:.1} MB", max as f64 / 1e6) } else { format!("{} KB", max / 1000) };
    Err(format!("that CSS is too long (the limit is {limit})"))
}

/// The CSS without anything that could fetch an address, and how many rules and
/// declarations were taken out. Text over `MAX_USER_CSS` is refused whole.
///
/// The order matters. A picture written into the CSS (`url(data:image/png;base64,...)`)
/// has ';' and often "//" in it, so the allowed addresses are cut out and set aside
/// before the text is split at ';' and searched for what is banned, and are put
/// back at the end.
pub fn clean(css: &str) -> (String, usize) {
    if css.len() > MAX_USER_CSS {
        return (String::new(), 1);
    }
    let mut kept = Vec::new();
    let text = lift_urls(&tidy(css), &mut kept);
    let mut out = String::with_capacity(text.len());
    let mut removed = 0;
    sift(&text, &mut out, &mut removed, 0);
    (put_back(&out, &kept), removed)
}

/// Step 1: no backslashes (CSS escapes are not supported: `u\rl(` would hide a
/// `url(` from the search), no control characters, no comments. A comment leaves a
/// blank, so the words around it never join into a new one.
fn tidy(css: &str) -> String {
    let plain: String = css.chars().filter(|c| *c != '\\' && (!c.is_control() || BLANK.contains(c))).collect();
    let mut out = String::with_capacity(plain.len());
    let mut rest = plain.as_str();
    while let Some(i) = rest.find("/*") {
        out.push_str(&rest[..i]);
        out.push(' ');
        // (a comment that never ends takes the rest, as it does in a browser)
        rest = rest[i + 2..].find("*/").map_or("", |j| &rest[i + 2 + j + 2..]);
    }
    out.push_str(rest);
    out
}

/// Step 2: every `url(...)` whose address is allowed is cut out and kept as it was
/// written; a numbered mark stands in its place. The others stay in the text (and
/// take their rule or declaration with them in `sift`).
fn lift_urls(text: &str, kept: &mut Vec<String>) -> String {
    // (ASCII letters only: every character keeps its place)
    let lower = text.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut from = 0;
    while let Some(i) = lower[from..].find("url(").map(|i| i + from) {
        match allowed_url(&text[i..]) {
            Some(len) => {
                out.push_str(&text[from..i]);
                out.push(MARK);
                out.push_str(&kept.len().to_string());
                out.push(MARK);
                kept.push(text[i..i + len].to_string());
                from = i + len;
            }
            None => {
                out.push_str(&text[from..i + 4]);
                from = i + 4;
            }
        }
    }
    out.push_str(&text[from..]);
    out
}

/// `s` starts with "url(". How long the whole `url(...)` is, when its address may stay.
fn allowed_url(s: &str) -> Option<usize> {
    let inner = &s[4..];
    let body = inner.trim_start_matches(BLANK);
    let lead = 4 + inner.len() - body.len();
    match body.chars().next()? {
        quote @ ('"' | '\'') => {
            let end = body[1..].find(quote)?;
            let after = &body[end + 2..];
            // nothing but blanks between the closing quote and the ')'
            let tail = after.trim_start_matches(BLANK);
            (tail.starts_with(')') && safe_address(&body[1..=end], true)).then(|| lead + end + 2 + (after.len() - tail.len()) + 1)
        }
        _ => {
            // an address without quotes ends at the first ')' and has no bracket or
            // quote in it (`safe_address` says so too). Stopping at whichever comes
            // first keeps this quick: a megabyte of "url(" that never closes would
            // otherwise be read to its end once per "url(".
            let end = body.find([')', '(', '"', '\''])?;
            if !body[end..].starts_with(')') {
                return None;
            }
            safe_address(body[..end].trim_end_matches(BLANK), false).then_some(lead + end + 1)
        }
    }
}

/// May this address stay? Only a picture written into the CSS itself (`data:image/`)
/// or a file of the app's own (`art/`), and never with ".." in it.
///
/// A kept `url(...)` is put back exactly as it was written, so it must be harmless
/// wherever it ends up, also where a browser would read the text around it another
/// way than `sift` does (inside a string that was opened earlier, say). That is why
/// an address has nothing in it that could fetch, why one without quotes has no
/// quote, blank or bracket in it, and why a file of the app's is spelled with
/// plain letters only (a tab or "%2e" would make ".." after the check).
fn safe_address(address: &str, quoted: bool) -> bool {
    if address.contains("..") || address.chars().any(char::is_control) {
        return false;
    }
    if !quoted && address.contains(['"', '\'', '(', ' ']) {
        return false;
    }
    if address.starts_with("art/") {
        return address.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '.' | '-' | '_'));
    }
    let lower = address.to_ascii_lowercase();
    lower.starts_with("data:image/") && !FETCHES.iter().any(|f| lower.contains(f))
}

/// Steps 3 and 4: one level of a style sheet, or the inside of a block. It is a row
/// of declarations and statements that end in ';' and of rules `before { inside }`.
/// Each is kept as it was written or dropped whole; the inside of a kept rule is
/// sieved the same way.
fn sift(src: &str, out: &mut String, removed: &mut usize, depth: usize) {
    let bytes = src.as_bytes();
    let mut start = 0;
    while start < bytes.len() {
        let end = next_stop(bytes, start);
        let piece = &src[start..end];
        match bytes.get(end) {
            Some(b'{') => {
                let close = block_end(bytes, end + 1);
                if depth < MAX_DEPTH && allowed(piece) {
                    out.push_str(piece);
                    out.push('{');
                    sift(&src[end + 1..close], out, removed, depth + 1);
                    out.push('}');
                } else {
                    *removed += 1;
                }
                start = close + 1;
            }
            stop => {
                if !allowed(piece) {
                    *removed += 1;
                } else if stop.is_some() {
                    // (a '}' that closes nothing ends the piece like a ';' would, so
                    // the words before and after it stay apart)
                    out.push_str(piece);
                    out.push(';');
                } else {
                    out.push_str(piece);
                }
                start = end + 1;
            }
        }
    }
}

/// Is there nothing banned in this declaration, statement, or the part of a rule
/// before its '{'?
fn allowed(piece: &str) -> bool {
    let lower = piece.to_ascii_lowercase();
    !BANNED.iter().any(|b| lower.contains(b))
}

/// Where a quoted string that opens at `from` ends: at its closing quote, or at the
/// end of the line (an open string ends there in a browser too).
fn string_end(bytes: &[u8], from: usize) -> usize {
    let quote = bytes[from];
    let mut i = from + 1;
    while i < bytes.len() && bytes[i] != quote && bytes[i] != b'\n' && bytes[i] != b'\r' {
        i += 1;
    }
    i
}

/// Where the piece that starts at `from` ends: at the first ';', '{' or '}' that is
/// not inside a quoted string or brackets (or at the end of the text).
fn next_stop(bytes: &[u8], from: usize) -> usize {
    let mut round = 0usize;
    let mut i = from;
    while i < bytes.len() {
        match bytes[i] {
            b'"' | b'\'' => i = string_end(bytes, i),
            b'(' | b'[' => round += 1,
            b')' | b']' => round = round.saturating_sub(1),
            b';' | b'{' | b'}' if round == 0 => return i,
            _ => {}
        }
        i += 1;
    }
    bytes.len()
}

/// Where the block whose inside starts at `from` closes: its own '}', not one in a
/// quoted string, in brackets or of a block inside it (or the end of the text).
fn block_end(bytes: &[u8], from: usize) -> usize {
    let (mut round, mut curly) = (0usize, 0usize);
    let mut i = from;
    while i < bytes.len() {
        match bytes[i] {
            b'"' | b'\'' => i = string_end(bytes, i),
            b'(' | b'[' => round += 1,
            b')' | b']' => round = round.saturating_sub(1),
            b'{' if round == 0 => curly += 1,
            b'}' if round == 0 && curly == 0 => return i,
            b'}' if round == 0 => curly -= 1,
            _ => {}
        }
        i += 1;
    }
    bytes.len()
}

/// Step 5: the allowed `url(...)` go back where their marks stand. (A mark that was
/// dropped with its declaration takes its address with it.)
fn put_back(text: &str, kept: &[String]) -> String {
    let mut out = String::with_capacity(text.len() + kept.iter().map(String::len).sum::<usize>());
    // (the marks come in pairs, so every second part is the number between two)
    for (i, part) in text.split(MARK).enumerate() {
        if i % 2 == 0 {
            out.push_str(part);
        } else if let Some(url) = part.parse::<usize>().ok().and_then(|n| kept.get(n)) {
            out.push_str(url);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// what comes out, and how many pieces were dropped
    fn c(css: &str) -> (String, usize) {
        clean(css)
    }

    #[test]
    fn a_normal_rule_passes_unchanged() {
        let css = ".tname { color: teal; font-weight: 700 }\r\n.trow:hover, .trow.selected {\n  background: rgba(0, 0, 0, .1);\n}\n@media (max-width: 900px) { .right { display: none } }\n:root { --r-sm: 4px }\n";
        assert_eq!(c(css), (css.to_string(), 0));
        assert_eq!(c(""), (String::new(), 0));
    }

    #[test]
    fn a_data_url_with_a_semicolon_is_kept() {
        let css = "#app { background: url(data:image/png;base64,iVBORw0KGgo//8AAA==) center / cover; color: red }";
        assert_eq!(c(css), (css.to_string(), 0));
        let quoted = ".main { background-image: url( \"data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg'/%3E\" ); }";
        assert_eq!(c(quoted), (quoted.to_string(), 0));
        let art = "body { cursor: url(art/icons/cursor.png) 0 0, auto } .bar-knob { background: URL('art/icons/knob.png') }";
        assert_eq!(c(art), (art.to_string(), 0));
    }

    #[test]
    fn an_import_in_capitals_is_dropped() {
        let (out, n) = c("@IMPORT url(https://example.com/x.css);\n.hero { background: url(https://example.com/a.png) }");
        assert_eq!((out.as_str(), n), ("\n.hero {}", 2));
        assert_eq!(c("@import 'x.css'; a { color: red }"), (" a { color: red }".into(), 1));
        assert_eq!(c("@Font-Face { font-family: x; src: local(y) } a { color: red }"), (" a { color: red }".into(), 1));
        assert_eq!(c("@namespace svg \"x\"; a { color: red }"), (" a { color: red }".into(), 1));
    }

    #[test]
    fn a_closing_brace_in_a_string_does_not_end_the_rule() {
        let css = ".a::before { content: \"}\"; color: red }\n.b::after { content: ';{' }\n.c { color: blue }";
        assert_eq!(c(css), (css.to_string(), 0));
        // the rule after the string is still looked at
        let (out, n) = c(".a::before { content: \"}\" } .b { background: url(http://x/y.png) }");
        assert_eq!((out.as_str(), n), (".a::before { content: \"}\" } .b {}", 1));
    }

    #[test]
    fn an_escaped_url_is_dropped() {
        let (out, n) = c("a { background: u\\rl(https://x); color: red }");
        assert_eq!((out.as_str(), n), ("a { color: red }", 1));
        // a comment does not hide one either
        let (out, n) = c("a { background: ur/**/l(https://x); color: red }");
        assert_eq!((out.as_str(), n), ("a { color: red }", 1));
        let (out, n) = c("a { background: url(/**/https://x); color: red }");
        assert_eq!((out.as_str(), n), ("a { color: red }", 1));
    }

    #[test]
    fn a_way_out_of_the_art_folder_is_dropped() {
        assert_eq!(c("a { background: url(art/../../x) }"), ("a {}".into(), 1));
        assert_eq!(c("a { background: url('art/%2e%2e/x') }"), ("a {}".into(), 1));
        assert_eq!(c("a { background: url(\"art/.\t./x\") }"), ("a {}".into(), 1));
        assert_eq!(c("a { background: url(art/x.png?https) }"), ("a {}".into(), 1));
        assert_eq!(c("a { background: url(other/x.png) }"), ("a {}".into(), 1));
    }

    #[test]
    fn nothing_that_fetches_gets_through() {
        for bad in [
            "background: url(https://x/a.png)",
            "background: url('//x/a.png')",
            "background: URL( \"http://x\" )",
            "background: image-set('a.png' 1x)",
            "background: -webkit-image-set(\"a.png\" 1x)",
            "background: image('a.png')",
            "background: src('a.png')",
            "--x: 'https://x'",
            "--x: url(https://x)",
            "background: url(data:text/html,hi)",
            "background: url(javascript:alert(1))",
            "background: url(art/a.png), url(b.png)",
            "background: url('art/a.png' 'b.png')",
        ] {
            let (out, n) = c(&format!("a {{ {bad}; color: red }}"));
            assert_eq!((out.as_str(), n), ("a { color: red }", 1), "{bad}");
        }
        // inside other blocks too, and the rule before a banned word goes whole
        let (out, n) = c("@media (min-width: 1px) { a { background: url(https://x); color: red } }");
        assert_eq!((out.as_str(), n), ("@media (min-width: 1px) { a { color: red } }", 1));
        assert_eq!(c("a[href^='http://x'] { color: red } b { color: blue }"), (" b { color: blue }".into(), 1));
    }

    #[test]
    fn a_kept_address_cannot_carry_a_fetch() {
        // a browser reads the first string as ending at the second ': what follows is
        // live there, so the url(...) around it must not be kept
        let (out, _) = c("a { content: 'x url(\"data:image/x,' ; background: url(https://evil.example) ; color: '\") ' }");
        assert!(!out.contains("evil"), "{out}");
        let (out, _) = c("a { content: 'x url(\"data:image/x,' ; background: image-set('https://evil.example' 1x) ; color: '\") ' }");
        assert!(!out.contains("evil"), "{out}");
        let (out, _) = c("a { content: 'x url(\"data:image/x,' } @import 'https://evil.example'; b { color: '\")' }");
        assert!(!out.contains("evil"), "{out}");
        // an address without quotes has no quote or blank in it
        assert_eq!(c("a { background: url(data:image/png,a\"b) }").1, 1);
        assert_eq!(c("a { background: url(data:image/png,a b) }").1, 1);
        // dropping a piece never joins its neighbours into a new word
        let (out, _) = c("ur}l(https://x) { color: red }");
        assert!(!out.contains("url("), "{out}");
        let (out, _) = c("a { background: ur; x: url(https://x); l(evil.png) }");
        assert!(!out.contains("url("), "{out}");
    }

    #[test]
    fn odd_text_does_not_break_it() {
        // never closed, closed too often, too deep, too long
        assert_eq!(c("a { color: red"), ("a { color: red}".into(), 0));
        assert_eq!(c("a { color: red } } b { color: blue }").1, 0);
        assert_eq!(c("a { color: rgb(1, 2; } b { background: url(https://x) }").1, 1);
        let deep = format!("{}color: red{}", "a {".repeat(40), "}".repeat(40));
        let (out, n) = c(&deep);
        assert_eq!(n, 1);
        assert!(!out.contains("color"));
        let endless = "a{".repeat(200_000);
        assert_eq!(c(&endless).1, 1);
        assert_eq!(c(&"a".repeat(MAX_USER_CSS + 1)), (String::new(), 1));
        assert!(check_size("a", 1).is_ok() && check_size("ab", 1).is_err());
        // a mark of the sieve's own cannot be typed in
        let (out, _) = c("a { color: red; b: \u{1}0\u{1} } c { background: url(art/a.png) }");
        assert_eq!(out, "a { color: red; b: 0 } c { background: url(art/a.png) }");
        // a comment that never ends takes the rest
        assert_eq!(c("a { color: red } /* b { color: blue }"), ("a { color: red }  ".into(), 0));
    }

    #[test]
    fn a_long_row_of_open_urls_is_read_quickly() {
        // each "url(" used to be read to the end of the text: minutes for a text of
        // this size, and the sieve runs at every start of the app
        for open in ["url(", "url( ", "url(\"", "url('", "url(\"url('", "a{url(", "url(a ", "(url(a"] {
            let text = open.repeat(MAX_USER_CSS / open.len());
            let started = std::time::Instant::now();
            let (out, _) = c(&text);
            assert!(!out.to_ascii_lowercase().contains("url("), "{open}");
            assert!(started.elapsed().as_secs() < 5, "{open}: {:?}", started.elapsed());
        }
    }
}
