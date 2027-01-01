//! How a typed place name is compared with the list's names.

/// 0: the whole name; 1: a word of the name starts with the query; 2: the
/// query is anywhere in it.
pub fn match_rank(name: &str, q: &str) -> Option<u8> {
    if name == q {
        Some(0)
    } else if name.starts_with(q) || name.contains(&format!(" {q}")) {
        Some(1)
    } else if name.contains(q) {
        Some(2)
    } else {
        None
    }
}

/// What was typed, or a place's name, made comparable: lowercase ASCII
/// words, accents taken off ("Düsseldorf" -> "dusseldorf"), apostrophes
/// dropped and other marks read as spaces, like letters without a plain
/// Latin form ("ə", other scripts).
pub fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        // Apostrophes, and marks typed apart from their letter ("z\u{327}").
        if matches!(c, '\'' | '\u{2019}' | '\u{2018}' | '\u{2bb}' | '\u{2bc}' | '\u{2bf}' | '\u{2be}' | '`' | '\u{b4}' | '\u{300}'..='\u{36f}') {
            continue;
        }
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if c.is_ascii() {
            out.push(' ');
        } else {
            match latin_plain(c) {
                Some(Latin::Letter(b)) => out.push(b as char),
                Some(Latin::Pair(p)) => out.push_str(p),
                Some(Latin::Mark) | None => out.push(' '),
            }
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

enum Latin {
    Letter(u8),
    Pair(&'static str),
    /// Not a letter, or one without a plain form (read as a space).
    Mark,
}

/// A Latin letter with marks, plainly: one letter, or two for the ligatures.
fn latin_plain(c: char) -> Option<Latin> {
    let cp = c as u32;
    let b = match cp {
        0xC0..=0x24F => LATIN[(cp - 0xC0) as usize],
        0x1E00..=0x1EFF => LATIN_ADDITIONAL[(cp - 0x1E00) as usize],
        _ => return None,
    };
    Some(match b {
        b'_' => Latin::Mark,
        b'*' => Latin::Pair(match cp {
            0xC6 | 0xE6 => "ae",
            0xDE | 0xFE => "th",
            0xDF | 0x1E9E => "ss",
            0x132 | 0x133 => "ij",
            0x152 | 0x153 => "oe",
            0x1C4..=0x1C6 | 0x1F1..=0x1F3 => "dz",
            0x1C7..=0x1C9 => "lj",
            _ => "nj",
        }),
        b => Latin::Letter(b),
    })
}

/// U+00C0 to U+024F plainly: a letter, `_`
/// for none, `*` for two (see [`latin_plain`]).
const LATIN: &[u8; 400] = b"\
aaaaaa*ceeeeiiiidnooooo_ouuuuy**aaaaaa*ceeeeiiiidnooooo_ouuuuy*y\
aaaaaaccccccccddddeeeeeeeeeegggggggghhhhiiiiiiiiii**jjkkklllllll\
lllnnnnnnn__oooooo**rrrrrrssssssssttttttuuuuuuuuuuuuwwyyyzzzzzzs\
________________________________oo_____________uu_______________\
____*********aaiioouuuuuuuuuu_aaaa____ggkkoooo__j***gg__nnaa____\
aaaaeeeeiiiioooorrrruuuusstt__hh______aaeeooooooooyy____________\
________________";

/// U+1E00 to U+1EFF (Vietnamese and other Latin letters with marks).
const LATIN_ADDITIONAL: &[u8; 256] = b"\
aabbbbbbccddddddddddeeeeeeeeeeffgghhhhhhhhhhiiiikkkkkkllllllllmm\
mmmmnnnnnnnnoooooooopppprrrrrrrrssssssssssttttttttuuuuuuuuuuvvvv\
wwwwwwwwwwxxxxyyzzzzzzhtwyas__*_aaaaaaaaaaaaaaaaaaaaaaaaeeeeeeee\
eeeeeeeeiiiioooooooooooooooooooooooouuuuuuuuuuuuuuyyyyyyyy______";
