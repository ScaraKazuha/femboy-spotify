//! Colours as numbers: reading "#rgb" / "#rrggbb", mixing, contrast, and writing
//! them back as CSS text. The palettes (theme.rs) work every variable out with these.
//!
//! `parse` is the only way a colour typed or imported by the user gets in, and the
//! writers below only print numbers: text from a file can never reach a style.

/// One colour: red, green, blue.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Rgb(pub u8, pub u8, pub u8);

pub const WHITE: Rgb = Rgb(255, 255, 255);
pub const BLACK: Rgb = Rgb(0, 0, 0);

/// Reads "#rgb" or "#rrggbb". Anything else (names, rgb(), a longer text) is refused.
pub fn parse(s: &str) -> Option<Rgb> {
    let h = s.strip_prefix('#')?;
    if !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let n = |i: usize, len: usize| u8::from_str_radix(&h[i..i + len], 16).ok();
    match h.len() {
        3 => Some(Rgb(n(0, 1)? * 17, n(1, 1)? * 17, n(2, 1)? * 17)),
        6 => Some(Rgb(n(0, 2)?, n(2, 2)?, n(4, 2)?)),
        _ => None,
    }
}

/// "#rrggbb"
pub fn hex(c: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", c.0, c.1, c.2)
}

/// "rgba(r, g, b, a)"
pub fn rgba(c: Rgb, a: f64) -> String {
    format!("rgba({}, {}, {}, {a})", c.0, c.1, c.2)
}

/// "r, g, b": for the variables used as rgba(var(--x-rgb), alpha)
pub fn triplet(c: Rgb) -> String {
    format!("{}, {}, {}", c.0, c.1, c.2)
}

/// `a` moved `t` (0..=1) of the way toward `b`.
pub fn mix(a: Rgb, b: Rgb, t: f64) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    let ch = |x: u8, y: u8| (f64::from(x) + (f64::from(y) - f64::from(x)) * t).round() as u8;
    Rgb(ch(a.0, b.0), ch(a.1, b.1), ch(a.2, b.2))
}

pub fn lighten(c: Rgb, t: f64) -> Rgb {
    mix(c, WHITE, t)
}

pub fn darken(c: Rgb, t: f64) -> Rgb {
    mix(c, BLACK, t)
}

/// How bright the eye finds it, 0 (black) ..= 1 (white): WCAG's relative luminance.
pub fn luminance(c: Rgb) -> f64 {
    let lin = |v: u8| {
        let v = f64::from(v) / 255.0;
        if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * lin(c.0) + 0.7152 * lin(c.1) + 0.0722 * lin(c.2)
}

/// WCAG contrast of two colours, 1 (the same) ..= 21 (black on white).
/// Text wants 4.5 or more.
pub fn contrast(a: Rgb, b: Rgb) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// (hue 0..360, saturation 0..=1, lightness 0..=1)
fn to_hsl(c: Rgb) -> (f64, f64, f64) {
    let (r, g, b) = (f64::from(c.0) / 255.0, f64::from(c.1) / 255.0, f64::from(c.2) / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let l = (max + min) / 2.0;
    let d = max - min;
    if d < 1e-9 {
        return (0.0, 0.0, l);
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs());
    let h = if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h * 60.0, s.clamp(0.0, 1.0), l)
}

fn from_hsl(h: f64, s: f64, l: f64) -> Rgb {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hp = h.rem_euclid(360.0) / 60.0;
    let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
    let (r, g, b) = match hp as u8 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    let ch = |v: f64| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    Rgb(ch(r), ch(g), ch(b))
}

/// Any colour as a pastel of the same hue: light (but not white) and clearly
/// coloured (but not neon), like the accents of the built-in palettes. A grey stays
/// a grey: it has no hue to bring out.
pub fn pastel(c: Rgb) -> Rgb {
    let (h, s, l) = to_hsl(c);
    let s = if s < 0.08 { s } else { s.clamp(0.45, 0.9) };
    from_hsl(h, s, l.clamp(0.7, 0.8))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_takes_only_hex_colours() {
        assert_eq!(parse("#fff"), Some(WHITE));
        assert_eq!(parse("#7Fa2fF"), Some(Rgb(127, 162, 255)));
        for bad in ["", "#", "fff", "red", "#ff", "#ffff", "#fffffff", "#ggg", "#fff;", "#fff }", " #fff", "#ffé", "rgb(1,2,3)", "#12345é"] {
            assert_eq!(parse(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn writers_print_numbers() {
        assert_eq!(hex(Rgb(1, 171, 255)), "#01abff");
        assert_eq!(rgba(Rgb(1, 2, 3), 0.5), "rgba(1, 2, 3, 0.5)");
        assert_eq!(triplet(Rgb(1, 2, 3)), "1, 2, 3");
        assert_eq!(parse(&hex(Rgb(18, 52, 86))), Some(Rgb(18, 52, 86)));
    }

    #[test]
    fn mixing_and_contrast() {
        assert_eq!(mix(BLACK, WHITE, 0.0), BLACK);
        assert_eq!(mix(BLACK, WHITE, 1.0), WHITE);
        assert_eq!(mix(BLACK, WHITE, 7.0), WHITE);
        assert!((contrast(BLACK, WHITE) - 21.0).abs() < 0.01);
        assert!((contrast(WHITE, WHITE) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn pastel_keeps_the_hue_and_stays_in_its_band() {
        for c in [Rgb(255, 0, 0), Rgb(0, 40, 0), Rgb(10, 10, 200), Rgb(255, 255, 0), Rgb(250, 240, 245), BLACK, WHITE, Rgb(128, 128, 128)] {
            let p = pastel(c);
            let (h0, s0, _) = to_hsl(c);
            let (h1, s1, l1) = to_hsl(p);
            assert!((0.69..=0.81).contains(&l1), "{c:?} -> {p:?}");
            if s0 >= 0.08 {
                assert!((0.43..=0.92).contains(&s1), "{c:?} -> {p:?}");
                let d = (h0 - h1).abs();
                assert!(d.min(360.0 - d) < 4.0, "{c:?} -> {p:?}");
            }
        }
    }
}
