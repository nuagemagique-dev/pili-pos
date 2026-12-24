//! Card data as it may leave this crate: a normalized brand, its type, the
//! last 4 digits and never a full card number.

use crate::CardType;

/// `raw` in its display spelling, and the debit/credit type it implies.
pub(crate) fn brand(raw: &str) -> (Option<String>, CardType) {
    let brand = pos_eft::brand::normalize(raw).filter(|b| !holds_card_number(b));
    let card_type = match pos_eft::brand::card_type_of(brand.as_deref()) {
        pos_eft::CardType::Debit => CardType::Debit,
        pos_eft::CardType::Credit => CardType::Credit,
        pos_eft::CardType::Unknown => CardType::Unknown,
    };
    (brand, card_type)
}

/// The last 4 digits of a truncated or full card number.
pub(crate) fn last_four(pan: &str) -> Option<String> {
    let digits: String = pan.chars().filter(char::is_ascii_digit).collect();
    let start = digits.len().checked_sub(4)?;
    digits.get(start..).map(str::to_owned)
}

/// `text` trimmed; `None` when empty or when it contains a card number.
pub(crate) fn safe_text(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty() && !holds_card_number(text)).then(|| text.to_owned())
}

/// True when 13 to 19 digits in a row, blanks and dashes ignored, pass the
/// check digit of card numbers.
fn holds_card_number(text: &str) -> bool {
    let joined: String = text.chars().filter(|c| !matches!(c, ' ' | '-')).collect();
    joined
        .split(|c: char| !c.is_ascii_digit())
        .any(|run| (13..=19).contains(&run.len()) && check_digit_ok(run))
}

/// The Luhn check digit.
fn check_digit_ok(digits: &str) -> bool {
    let sum: u32 = digits
        .chars()
        .rev()
        .filter_map(|c| c.to_digit(10))
        .enumerate()
        .map(|(i, d)| match (i % 2, d * 2) {
            (0, _) => d,
            (_, twice) if twice > 9 => twice - 9,
            (_, twice) => twice,
        })
        .sum();
    sum.is_multiple_of(10)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_number_is_cut_to_four_digits() {
        assert_eq!(last_four("1234").as_deref(), Some("1234"));
        assert_eq!(last_four("4111 1111 1111 1111").as_deref(), Some("1111"));
        assert_eq!(last_four("************9903").as_deref(), Some("9903"));
        assert_eq!(last_four("12"), None);
        assert_eq!(last_four(""), None);
    }

    #[test]
    fn a_text_with_a_card_number_is_dropped() {
        assert_eq!(safe_text("4111111111111111"), None);
        assert_eq!(safe_text("ref 4111-1111-1111-1111;x"), None);
        assert_eq!(safe_text("  "), None);
        assert_eq!(
            safe_text("PaymentSolRef-013543-22234;kjhj3ll3jJHGGSk").as_deref(),
            Some("PaymentSolRef-013543-22234;kjhj3ll3jJHGGSk")
        );
        assert_eq!(safe_text(" 00 123456 ").as_deref(), Some("00 123456"));
    }

    #[test]
    fn the_brand_gives_the_type() {
        assert_eq!(
            brand("BANCONTACT"),
            (Some("Bancontact".to_owned()), CardType::Debit)
        );
        assert_eq!(
            brand("AMERICAN_EXPRESS"),
            (Some("American Express".to_owned()), CardType::Credit)
        );
        assert_eq!(brand(""), (None, CardType::Unknown));
    }
}
