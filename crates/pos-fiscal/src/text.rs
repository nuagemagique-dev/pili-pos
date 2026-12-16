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
//! - Anything else (Chinese, Japanese, Greek, emoji...) has no ASCII
//!   form and becomes [`UNKNOWN`], the `?` the CP858 printer already
//!   prints for it, so the ticket and the signature still agree.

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
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        if (' '..='~').contains(&ch) {
            out.push(ch);
        } else {
            match fold_char(ch) {
                Some(plain) => out.push_str(plain),
                None => out.push(UNKNOWN),
            }
        }
    }
    out
}

/// Whether `text` has a character with no ASCII form, which
/// [`fdm_text`] would turn into [`UNKNOWN`] (a Chinese name).
pub fn has_unknown(text: &str) -> bool {
    text.chars()
        .any(|ch| !(' '..='~').contains(&ch) && fold_char(ch).is_none())
}

/// `serialize_with` for a text field of an FDM input.
pub fn ser<S: Serializer>(text: &str, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(&fdm_text(text))
}

/// `serialize_with` for an optional text field of an FDM input.
pub fn ser_opt<S: Serializer>(text: &Option<String>, serializer: S) -> Result<S::Ok, S::Error> {
    match text {
        Some(text) => serializer.serialize_some(&fdm_text(text)),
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
    fn control_characters_are_dropped() {
        assert_eq!(fdm_text("Sushi\u{001B}@\tbox\n"), "Sushi@ box");
    }

    #[test]
    fn non_latin_becomes_unknown() {
        assert_eq!(fdm_text("Gyoza 餃子"), "Gyoza ??");
        assert!(has_unknown("Gyoza 餃子"));
        assert!(!has_unknown("Crème brûlée"));
        assert_eq!(fdm_text("🍣"), "?");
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
