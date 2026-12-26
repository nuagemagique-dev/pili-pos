//! What pili-api says of an online order beyond the shape the online
//! order rules work on, kept with the stored order under
//! `custom_fields.pili`.
//!
//! The extras (chopsticks, sauce) and the cash the customer pays with
//! come apart from the customer's comment, so the screens and the slips
//! show each on its own line, in the language of the staff.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Something the customer asked for with the order: `chopsticks`, or
/// `sauce` with `sweet`, `salty` or `both`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Extra {
    pub name: String,
    #[serde(default)]
    pub options: Vec<String>,
}

/// The fields of `custom_fields.pili` the screens and the slips read.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PiliFields {
    /// Whether the restaurant may still cancel the order once accepted.
    /// Absent (an older pili-api): no.
    #[serde(default)]
    pub can_cancel: bool,
    /// The customer's comment alone.
    #[serde(default)]
    pub customer_comment: Option<String>,
    #[serde(default)]
    pub extras: Vec<Extra>,
    /// The amount a cash customer pays with.
    #[serde(default)]
    pub cash_tendered_cents: Option<i64>,
}

/// The words of one [`Extra`], ready to show.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ExtraLabel {
    pub name: String,
    pub name_zh: String,
    pub name_en: String,
}

impl PiliFields {
    /// The fields of a stored order; all empty for an order without them.
    pub fn of(raw: &Value) -> Self {
        raw.pointer("/custom_fields/pili")
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default()
    }

    /// The comment to show. An older reader needs the extras and the cash
    /// inside `customer_notes`, in English: with either of them known
    /// apart, the comment alone stands in for it.
    pub fn comment(&self, customer_notes: Option<&str>) -> Option<String> {
        let apart = !self.extras.is_empty() || self.cash_tendered_cents.is_some();
        let text = if apart {
            self.customer_comment.as_deref()
        } else {
            customer_notes
        };
        text.map(str::trim)
            .filter(|t| !t.is_empty())
            .map(str::to_string)
    }
}

impl Extra {
    /// The extra in the languages of the staff. One the POS does not know
    /// shows as it came.
    pub fn label(&self) -> ExtraLabel {
        let options: Vec<&str> = self
            .options
            .iter()
            .map(|o| o.trim())
            .filter(|o| !o.is_empty())
            .collect();
        let (words, options_said) = match self.name.trim().to_lowercase().as_str() {
            "chopsticks" => (["Baguettes", "筷子", "Chopsticks"], false),
            "sauce" | "sauces" => match sauce(&options) {
                Some(words) => (words, true),
                None => (["Sauce", "酱油", "Sauce"], false),
            },
            _ => ([self.name.trim(); 3], false),
        };
        let detail = if options.is_empty() || options_said {
            String::new()
        } else {
            format!(" ({})", options.join(", "))
        };
        let [fr, zh, en] = words;
        ExtraLabel {
            name: format!("{fr}{detail}"),
            name_zh: format!("{zh}{detail}"),
            name_en: format!("{en}{detail}"),
        }
    }
}

/// The sauce asked for, in French, Chinese and English; `None` without a
/// choice, or with one the POS does not know.
fn sauce(options: &[&str]) -> Option<[&'static str; 3]> {
    let (mut sweet, mut salty) = (false, false);
    for option in options {
        match option.to_lowercase().as_str() {
            "sweet" => sweet = true,
            "salty" => salty = true,
            "both" => (sweet, salty) = (true, true),
            _ => return None,
        }
    }
    match (sweet, salty) {
        (true, true) => Some([
            "Sauce sucrée et sauce salée",
            "甜酱油和咸酱油",
            "Sweet and salty sauce",
        ]),
        (true, false) => Some(["Sauce sucrée", "甜酱油", "Sweet sauce"]),
        (false, true) => Some(["Sauce salée", "咸酱油", "Salty sauce"]),
        (false, false) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn extra(name: &str, options: &[&str]) -> Extra {
        Extra {
            name: name.into(),
            options: options.iter().map(|o| (*o).to_string()).collect(),
        }
    }

    #[test]
    fn the_extras_read_in_french_chinese_and_english() {
        for (extra, fr, zh, en) in [
            (extra("chopsticks", &[]), "Baguettes", "筷子", "Chopsticks"),
            (
                extra("Chopsticks", &["2"]),
                "Baguettes (2)",
                "筷子 (2)",
                "Chopsticks (2)",
            ),
            (
                extra("sauce", &["sweet"]),
                "Sauce sucrée",
                "甜酱油",
                "Sweet sauce",
            ),
            (
                extra("sauce", &["salty"]),
                "Sauce salée",
                "咸酱油",
                "Salty sauce",
            ),
            (
                extra("sauce", &["both"]),
                "Sauce sucrée et sauce salée",
                "甜酱油和咸酱油",
                "Sweet and salty sauce",
            ),
            (
                extra("sauces", &["sweet", "salty"]),
                "Sauce sucrée et sauce salée",
                "甜酱油和咸酱油",
                "Sweet and salty sauce",
            ),
            (
                extra("sauce", &["spicy"]),
                "Sauce (spicy)",
                "酱油 (spicy)",
                "Sauce (spicy)",
            ),
            (
                extra("napkins", &["3"]),
                "napkins (3)",
                "napkins (3)",
                "napkins (3)",
            ),
        ] {
            let label = extra.label();
            assert_eq!(
                (&*label.name, &*label.name_zh, &*label.name_en),
                (fr, zh, en)
            );
        }
    }

    #[test]
    fn the_comment_alone_shows_once_the_extras_or_the_cash_come_apart() {
        let notes = Some("Sonnez\nExtras: chopsticks");
        let raw = json!({ "custom_fields": { "pili": {
            "customer_comment": "Sonnez", "extras": [{ "name": "chopsticks" }]
        } } });
        assert_eq!(
            PiliFields::of(&raw).comment(notes).as_deref(),
            Some("Sonnez")
        );
        // No comment, only the change to prepare: no note at all.
        let raw = json!({ "custom_fields": { "pili": { "cash_tendered_cents": 5000 } } });
        assert_eq!(PiliFields::of(&raw).comment(Some("Cash: 50")), None);
        // A platform's order, or an older pili-api: the note as it came.
        for raw in [
            json!({}),
            json!({ "custom_fields": { "pili": { "seq": 3 } } }),
        ] {
            let fields = PiliFields::of(&raw);
            assert_eq!(
                fields.comment(Some(" no wasabi ")).as_deref(),
                Some("no wasabi")
            );
            assert!(!fields.can_cancel);
        }
    }
}
