//! Plain ASCII text for everything the POS sends the FDM to sign.
//!
//! The FDM signs the JSON it receives. The FDM description v1.4 §2.4.1
//! (JSON re-encoding) says every code point above U+007E is escaped as
//! `\uXXXX` before hashing, while the SPF verification tool
//! (`gks-tools-dev`, 2026-12) hashes accented letters as they are. Until
//! the SPF says which rule counts, the POS keeps the question away: no
//! text it sends holds a character outside printable ASCII, so both
//! rules give the same bytes.
//!
//! The printed ticket uses the same [`fdm_text`] on the same strings
//! (product names, payment methods, card brands, operator), so what the
//! customer reads is exactly what the FDM signed: "Creme brulee" on
//! paper and in the signature, never "Crème brûlée" on one and
//! "Creme brulee" on the other.
//!
//! Folding rules:
//! - A Latin letter with an accent becomes its base letter (`é` → `e`,
//!   `Ł` → `L`); ligatures and special letters are spelled out (`œ` →
//!   `oe`, `æ` → `ae`, `ß` → `ss`, `þ` → `th`).
//! - Combining accents (decomposed text from a Mac or a phone) are
//!   dropped, keeping the base letter.
//! - Typographic punctuation gets its ASCII stand-in (`’` → `'`, `«` →
//!   `"`, `–` → `-`, `…` → `...`), special spaces become a space, `€`
//!   becomes `EUR`.
//! - Control characters are dropped (a tab becomes a space).
//! - Any other script is transliterated with `deunicode`: Chinese in
//!   pinyin without tones, one word per character (`餃子` → `Jiao Zi`,
//!   decision of Bruno, 2026-12-16), Japanese kana and Greek in Latin
//!   letters. A transliterated word is kept apart from the next letter or
//!   digit by one space (`Gyoza 餃子2` → `Gyoza Jiao Zi 2`).
//! - What has no transliteration at all becomes [`UNKNOWN`].

use serde::Serializer;

/// What a character without an ASCII form becomes.
pub const UNKNOWN: char = '?';

/// Base letters of Latin Extended-A, U+0100 to U+017F, in code point
/// order.
#[rustfmt::skip]
const LATIN_EXTENDED_A: [&str; 128] = [
    "A", "a", "A", "a", "A", "a", // U+0100 Ā ā Ă ă Ą ą
    "C", "c", "C", "c", "C", "c", "C", "c", // U+0106 Ć ć Ĉ ĉ Ċ ċ Č č
    "D", "d", "D", "d", // U+010E Ď ď Đ đ
    "E", "e", "E", "e", "E", "e", "E", "e", "E", "e", // U+0112 Ē ē Ĕ ĕ Ė ė Ę ę Ě ě
    "G", "g", "G", "g", "G", "g", "G", "g", // U+011C Ĝ ĝ Ğ ğ Ġ ġ Ģ ģ
    "H", "h", "H", "h", // U+0124 Ĥ ĥ Ħ ħ
    "I", "i", "I", "i", "I", "i", "I", "i", "I", "i", // U+0128 Ĩ ĩ Ī ī Ĭ ĭ Į į İ ı
    "IJ", "ij", "J", "j", // U+0132 Ĳ ĳ Ĵ ĵ
    "K", "k", "k", // U+0136 Ķ ķ ĸ
    "L", "l", "L", "l", "L", "l", "L", "l", "L", "l", // U+0139 Ĺ ĺ Ļ ļ Ľ ľ Ŀ ŀ Ł ł
    "N", "n", "N", "n", "N", "n", "n", "N", "n", // U+0143 Ń ń Ņ ņ Ň ň ŉ Ŋ ŋ
    "O", "o", "O", "o", "O", "o", "OE", "oe", // U+014C Ō ō Ŏ ŏ Ő ő Œ œ
    "R", "r", "R", "r", "R", "r", // U+0154 Ŕ ŕ Ŗ ŗ Ř ř
    "S", "s", "S", "s", "S", "s", "S", "s", // U+015A Ś ś Ŝ ŝ Ş ş Š š
    "T", "t", "T", "t", "T", "t", // U+0162 Ţ ţ Ť ť Ŧ ŧ
    "U", "u", "U", "u", "U", "u", "U", "u", "U", "u", "U", "u", // U+0168 Ũ ũ Ū ū Ŭ ŭ Ů ů Ű ű Ų ų
    "W", "w", "Y", "y", "Y", // U+0174 Ŵ ŵ Ŷ ŷ Ÿ
    "Z", "z", "Z", "z", "Z", "z", "s", // U+0179 Ź ź Ż ż Ž ž ſ
];

/// The ASCII form of one character, `None` when it has none.
fn fold_char(ch: char) -> Option<&'static str> {
    Some(match ch {
        'À'..='Å' => "A",
        'Æ' => "AE",
        'Ç' => "C",
        'È'..='Ë' => "E",
        'Ì'..='Ï' => "I",
        'Ð' => "D",
        'Ñ' => "N",
        'Ò'..='Ö' | 'Ø' => "O",
        'Ù'..='Ü' => "U",
        'Ý' => "Y",
        'Þ' => "TH",
        'ß' => "ss",
        'à'..='å' | 'ª' => "a",
        'æ' => "ae",
        'ç' => "c",
        'è'..='ë' => "e",
        'ì'..='ï' => "i",
        'ð' => "d",
        'ñ' => "n",
        'ò'..='ö' | 'ø' | '°' | 'º' => "o",
        'ù'..='ü' | 'µ' => "u",
        'ý' | 'ÿ' => "y",
        'þ' => "th",
        '\u{0100}'..='\u{017F}' => LATIN_EXTENDED_A[usize::try_from(u32::from(ch) - 0x100).ok()?],
        // Romanian comma-below letters.
        'Ș' => "S",
        'ș' => "s",
        'Ț' => "T",
        'ț' => "t",
        '×' => "x",
        '÷' => "/",
        '€' => "EUR",
        '£' => "GBP",
        '¡' => "!",
        '¿' => "?",
        '±' => "+/-",
        '²' => "2",
        '³' => "3",
        '¹' => "1",
        '½' => "1/2",
        '¼' => "1/4",
        '¾' => "3/4",
        '·' | '\u{2022}' => ".",
        '«' | '»' | '\u{201C}' | '\u{201D}' | '\u{201E}' | '\u{2033}' => "\"",
        '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{2032}' | '\u{02BC}' | '\u{2039}'
        | '\u{203A}' | '´' | '`' => "'",
        '\u{2010}'..='\u{2015}' | '\u{2212}' => "-",
        '\u{2026}' => "...",
        '\u{2122}' => "TM",
        '©' => "(C)",
        '®' => "(R)",
        '\u{00A0}' | '\u{2000}'..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}' | '\t' => " ",
        // Zero-width characters, soft hyphens, combining accents and
        // control characters: nothing.
        '\u{200B}'..='\u{200D}'
        | '\u{2060}'
        | '\u{FEFF}'
        | '\u{00AD}'
        | '\u{0300}'..='\u{036F}'
        | '\u{0000}'..='\u{001F}'
        | '\u{007F}'..='\u{009F}' => "",
        _ => return None,
    })
}

/// `text` in printable ASCII (U+0020 to U+007E), see the module notes.
/// Plain ASCII text comes back unchanged.
pub fn fdm_text(text: &str) -> String {
    if text.bytes().all(|b| (0x20..0x7F).contains(&b)) {
        return fdm_finish(text);
    }
    let mut out = String::with_capacity(text.len());
    // A transliterated word was just written: a space goes before the
    // next letter or digit.
    let mut gap = false;
    for ch in text.chars() {
        let piece = if (' '..='~').contains(&ch) {
            Piece::Plain(ch)
        } else if let Some(plain) = fold_char(ch) {
            Piece::Folded(plain)
        } else {
            match transliterate(ch) {
                Some(word) => Piece::Word(word),
                None => Piece::Plain(UNKNOWN),
            }
        };
        let (s, ends_word): (std::borrow::Cow<'_, str>, bool) = match piece {
            Piece::Plain(c) => (c.to_string().into(), false),
            Piece::Folded(s) => (s.into(), false),
            Piece::Word(w) => {
                let trimmed = w.trim_end();
                let ends = trimmed.len() != w.len();
                (trimmed.to_string().into(), ends)
            }
        };
        if gap && s.starts_with(|c: char| c.is_ascii_alphanumeric()) {
            out.push(' ');
        }
        if !s.is_empty() {
            gap = false;
        }
        out.push_str(&s);
        gap |= ends_word;
    }
    fdm_finish(&out)
}

/// The longest text the FDM takes in a free field (POS description
/// v2.2, 2.2.2: "longueur min. 1 et max. 600 caractères").
pub const MAX_TEXT: usize = 600;

/// The last step of [`fdm_text`] on printable ASCII: no white space at
/// either end (FDM description v1.4, 2.2: "Les champs de type chaîne
/// ne contiennent jamais d'espaces blancs en début ou en fin de
/// chaîne"), at most [`MAX_TEXT`] characters.
fn fdm_finish(ascii: &str) -> String {
    let trimmed = ascii.trim();
    // Cut on characters, not bytes, so a stray non-ASCII character can
    // never split.
    let end = trimmed
        .char_indices()
        .nth(MAX_TEXT)
        .map_or(trimmed.len(), |(i, _)| i);
    trimmed[..end].trim_end().to_string()
}

/// `text`, or `fallback` when [`fdm_text`] leaves nothing of it (a name
/// made of spaces or control characters only). The event builder and
/// the ticket take the same one, so the paper shows what was signed.
pub fn or_if_blank<'a>(text: &'a str, fallback: &'a str) -> &'a str {
    if fdm_text(text).is_empty() {
        fallback
    } else {
        text
    }
}

/// `skip_serializing_if` for an optional text field: absent, or nothing
/// left once folded (a blank card brand or terminal reference). The FDM
/// refuses an empty text; an optional one is left out instead.
pub fn is_blank(text: &Option<String>) -> bool {
    text.as_deref().is_none_or(|t| fdm_text(t).is_empty())
}

enum Piece {
    Plain(char),
    Folded(&'static str),
    Word(&'static str),
}

/// The Latin form `deunicode` gives `ch`, when it is printable ASCII.
fn transliterate(ch: char) -> Option<&'static str> {
    deunicode::deunicode_char(ch).filter(|w| w.bytes().all(|b| (0x20..0x7F).contains(&b)))
}

/// Whether `text` has a character with no ASCII form at all, which
/// [`fdm_text`] turns into [`UNKNOWN`].
pub fn has_unknown(text: &str) -> bool {
    text.chars().any(|ch| {
        !(' '..='~').contains(&ch) && fold_char(ch).is_none() && transliterate(ch).is_none()
    })
}

/// `serialize_with` for a text field of an FDM input.
///
/// A mandatory text with nothing left once folded is refused here,
/// before anything is sent: the FDM would refuse it (`INVALID_REQUEST`).
pub fn ser<S: Serializer>(text: &str, serializer: S) -> Result<S::Ok, S::Error> {
    let folded = fdm_text(text);
    if folded.is_empty() {
        return Err(serde::ser::Error::custom(format!(
            "a mandatory FDM text is empty once folded: {text:?}"
        )));
    }
    serializer.serialize_str(&folded)
}

/// `serialize_with` for an optional text field of an FDM input.
pub fn ser_opt<S: Serializer>(text: &Option<String>, serializer: S) -> Result<S::Ok, S::Error> {
    match text {
        Some(text) => ser(text, serializer),
        None => serializer.serialize_none(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is_plain(s: &str) -> bool {
        s.chars().all(|c| (' '..='~').contains(&c))
    }

    #[test]
    fn ascii_is_unchanged() {
        let s = "Maki saumon x6 (2 pcs) - 12.50 EUR #A/b_c";
        assert_eq!(fdm_text(s), s);
    }

    #[test]
    fn french_dutch_and_german_accents_fold() {
        assert_eq!(fdm_text("Crème brûlée"), "Creme brulee");
        assert_eq!(
            fdm_text("Café élégant à emporter"),
            "Cafe elegant a emporter"
        );
        assert_eq!(
            fdm_text("ÉCLAIR GLACÉ, Noël, maïs"),
            "ECLAIR GLACE, Noel, mais"
        );
        assert_eq!(fdm_text("Bœuf, œuf, Œil"), "Boeuf, oeuf, OEil");
        assert_eq!(fdm_text("Ça va, garçon"), "Ca va, garcon");
        assert_eq!(
            fdm_text("Brötchen, Größe, Übung"),
            "Brotchen, Grosse, Ubung"
        );
        assert_eq!(fdm_text("België, coördinatie"), "Belgie, coordinatie");
        assert_eq!(fdm_text("Łódź, Dvořák, Ångström"), "Lodz, Dvorak, Angstrom");
    }

    #[test]
    fn decomposed_accents_keep_the_letter() {
        // "Crème" typed on a Mac: e + U+0300.
        assert_eq!(fdm_text("Cre\u{0300}me"), "Creme");
    }

    #[test]
    fn punctuation_and_symbols_get_a_stand_in() {
        assert_eq!(fdm_text("L’entrée « du chef »"), "L'entree \" du chef \"");
        assert_eq!(fdm_text("Menu – 12 €…"), "Menu - 12 EUR...");
        assert_eq!(fdm_text("Saké 15°\u{00A0}cl"), "Sake 15o cl");
    }

    #[test]
    fn no_white_space_at_either_end() {
        assert_eq!(fdm_text("Coca "), "Coca");
        assert_eq!(fdm_text("\tCoca\u{00A0}"), "Coca");
        assert_eq!(fdm_text("  Maki  saumon  "), "Maki  saumon");
        assert_eq!(fdm_text(" \u{200B}\t"), "");
    }

    #[test]
    fn a_text_is_cut_at_600_characters() {
        let long = "a".repeat(700);
        assert_eq!(fdm_text(&long).len(), MAX_TEXT);
        // Chinese grows in pinyin: still capped, still trimmed.
        let chinese = "餃子".repeat(200);
        let folded = fdm_text(&chinese);
        assert!(folded.len() <= MAX_TEXT, "{}", folded.len());
        assert_eq!(folded.trim(), folded);
        // A cut that ends on a space does not leave it.
        let spaced = format!("{} b", "a".repeat(599));
        assert_eq!(fdm_text(&spaced), "a".repeat(599));
    }

    #[test]
    fn a_blank_text_falls_back_or_is_left_out() {
        assert_eq!(or_if_blank(" \t", "42"), "42");
        assert_eq!(or_if_blank(" Coca", "42"), " Coca");
        assert!(is_blank(&None));
        assert!(is_blank(&Some("  ".into())));
        assert!(!is_blank(&Some(" Visa ".into())));
    }

    #[test]
    fn a_mandatory_text_with_nothing_left_does_not_serialize() {
        #[derive(serde::Serialize)]
        struct Input {
            #[serde(serialize_with = "ser")]
            name: String,
        }
        assert!(
            serde_json::to_string(&Input {
                name: "\u{200B} ".into()
            })
            .is_err()
        );
        assert_eq!(
            serde_json::to_string(&Input {
                name: " Coca ".into()
            })
            .unwrap(),
            r#"{"name":"Coca"}"#
        );
    }

    #[test]
    fn control_characters_are_dropped() {
        assert_eq!(fdm_text("Sushi\u{001B}@\tbox\n"), "Sushi@ box");
    }

    #[test]
    fn chinese_is_written_in_pinyin() {
        assert_eq!(fdm_text("Gyoza 餃子"), "Gyoza Jiao Zi");
        assert_eq!(fdm_text("餃子"), "Jiao Zi");
        assert_eq!(fdm_text("北京烤鸭"), "Bei Jing Kao Ya");
        assert_eq!(fdm_text("味噌汤2"), "Wei Cheng Tang 2");
        assert_eq!(fdm_text("寿司 (x8)"), "Shou Si (x8)");
        assert_eq!(fdm_text("饺子,煎"), "Jiao Zi,Jian");
        assert!(!has_unknown("Gyoza 餃子"));
    }

    #[test]
    fn other_scripts_are_transliterated() {
        assert_eq!(fdm_text("ラーメン"), "ramen");
        assert_eq!(fdm_text("Ελλάδα"), "Ellada");
    }

    #[test]
    fn what_has_no_latin_form_becomes_unknown() {
        // A private-use character has no transliteration.
        assert!(has_unknown("\u{E000}"));
        assert_eq!(fdm_text("A\u{E000}B"), "A?B");
    }

    #[test]
    fn the_output_is_always_printable_ascii() {
        for text in [
            "Gyoza 餃子 🍣",
            "ラーメン・寿司",
            "Ελλάδα — ½ €",
            "\u{E000}餃\u{0301}",
        ] {
            assert!(is_plain(&fdm_text(text)), "{text}: {:?}", fdm_text(text));
        }
    }

    #[test]
    fn every_latin_1_and_extended_a_letter_folds_to_ascii() {
        for cp in 0xA0_u32..=0x17F {
            let ch = char::from_u32(cp).unwrap();
            let out = fdm_text(&ch.to_string());
            assert!(is_plain(&out), "U+{cp:04X} {ch} gave {out:?}");
            if ch.is_alphabetic() {
                assert!(
                    !has_unknown(&ch.to_string()),
                    "U+{cp:04X} {ch} has no ASCII form"
                );
            }
        }
    }

    #[test]
    fn extended_a_table_is_in_order() {
        // Spot checks at each boundary of the table.
        for (ch, plain) in [
            ('Ā', "A"),
            ('č', "c"),
            ('đ', "d"),
            ('ě', "e"),
            ('ģ', "g"),
            ('ħ', "h"),
            ('ı', "i"),
            ('Ĳ', "IJ"),
            ('ĵ', "j"),
            ('ĸ', "k"),
            ('ł', "l"),
            ('ŋ', "n"),
            ('ő', "o"),
            ('œ', "oe"),
            ('ř', "r"),
            ('š', "s"),
            ('ŧ', "t"),
            ('ų', "u"),
            ('ŵ', "w"),
            ('Ÿ', "Y"),
            ('ž', "z"),
            ('ſ', "s"),
        ] {
            assert_eq!(fdm_text(&ch.to_string()), plain, "{ch}");
        }
    }

    #[test]
    fn serde_helpers_fold() {
        #[derive(serde::Serialize)]
        struct T {
            #[serde(serialize_with = "ser")]
            a: String,
            #[serde(serialize_with = "ser_opt")]
            b: Option<String>,
            #[serde(serialize_with = "ser_opt")]
            c: Option<String>,
        }
        let json = serde_json::to_string(&T {
            a: "Thé".into(),
            b: Some("Espèces".into()),
            c: None,
        })
        .unwrap();
        assert_eq!(json, r#"{"a":"The","b":"Especes","c":null}"#);
    }
}
