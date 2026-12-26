//! The options of an online order as the staff reads them, on the board and
//! on the kitchen slip. An option the customer took out of the product comes
//! with its plain name ("Wasabi") and the flag `removed`: whoever shows it
//! must say so, a missed one can hurt someone with an allergy. The signed
//! line has its own wording (`pos_hubrise::webshop`), which never changes
//! with this one.

use serde::Serialize;

/// One option of an online order's item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WebshopOption {
    /// As the order has it; without its own "sans" when `removed`, so that
    /// the word is never said twice.
    pub name: String,
    /// The menu's Chinese for it, when there is one.
    pub name_zh: Option<String>,
    /// How many times it was taken for one unit of the item, at least 1.
    pub quantity: i64,
    /// Taken out by the customer: never to be shown as an ordered option.
    pub removed: bool,
}

impl WebshopOption {
    /// The option as it is shown: a removed one without its own "sans", in
    /// both languages, and a quantity of at least 1.
    #[must_use]
    pub(crate) fn tidied(mut self) -> Self {
        if self.removed {
            self.name = bare(&self.name).to_string();
            self.name_zh = self.name_zh.map(|zh| bare(&zh).to_string());
        }
        self.quantity = self.quantity.max(1);
        self
    }
}

/// How a name already says "without", in the languages of the platforms. A
/// word counts only when a space follows it ("Nori" is not "no").
const WITHOUT_WORDS: [&str; 7] = ["sans", "without", "no", "zonder", "geen", "ohne", "pas de"];
/// The same in Chinese, which has no spaces. Not 去 nor 无: they are part of
/// ordinary names (去骨鸡 is boneless chicken).
const WITHOUT_ZH: [&str; 3] = ["不要", "不加", "不放"];

/// `name` without the "without" it starts with, if any.
fn bare(name: &str) -> &str {
    let name = name.trim();
    let rest = WITHOUT_WORDS
        .iter()
        .find_map(|word| {
            let (start, rest) = name.split_at_checked(word.len())?;
            (start.eq_ignore_ascii_case(word) && rest.starts_with(char::is_whitespace))
                .then_some(rest)
        })
        .or_else(|| WITHOUT_ZH.iter().find_map(|word| name.strip_prefix(word)))
        .map_or(name, str::trim);
    if rest.is_empty() { name } else { rest }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_removed_option_loses_its_own_without() {
        for (name, expected) in [
            ("Wasabi", "Wasabi"),
            ("Sans wasabi", "wasabi"),
            ("SANS  Wasabi", "Wasabi"),
            ("No onions", "onions"),
            ("zonder ui", "ui"),
            ("Pas de sésame", "sésame"),
            ("不要芥末", "芥末"),
            // Not the word: part of another one, or alone.
            ("Nori", "Nori"),
            ("Sansho", "Sansho"),
            ("Sans", "Sans"),
            ("去骨鸡", "去骨鸡"),
            ("é", "é"),
        ] {
            let option = WebshopOption {
                name: name.into(),
                name_zh: Some(name.into()),
                quantity: 1,
                removed: true,
            }
            .tidied();
            assert_eq!(option.name, expected);
            assert_eq!(option.name_zh.as_deref(), Some(expected));
        }
    }

    #[test]
    fn an_ordered_option_keeps_the_order_s_text() {
        let option = WebshopOption {
            name: "Sans wasabi".into(),
            name_zh: None,
            quantity: 0,
            removed: false,
        }
        .tidied();
        assert_eq!((option.name.as_str(), option.quantity), ("Sans wasabi", 1));
    }
}
