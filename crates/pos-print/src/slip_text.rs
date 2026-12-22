//! The words of a bar / kitchen slip in the language of its printer: the
//! ticket language, Chinese, or both. Nothing here is on a VAT ticket, and
//! the "not a VAT ticket" mention of the slips stays in the ticket language.

pub use pos_core::config::SlipLanguage;

use pos_fiscal::ticket::ReceiptLanguage;

use crate::escpos::{EscPosBuilder, PaperWidth, TextStyle};
use crate::labels::{BAR_LABELS_ZH, BarLabels, bar_labels};

/// What a slip line reads in Chinese; an absent text prints in the ticket
/// language.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ItemZh {
    pub name: Option<String>,
    pub note: Option<String>,
    /// One per option of the line, in the same order.
    pub options: Vec<Option<String>>,
}

/// A builder that prints what `language` needs.
pub(crate) fn builder(language: SlipLanguage, paper: PaperWidth) -> EscPosBuilder {
    let p = EscPosBuilder::for_paper(paper);
    match language {
        SlipLanguage::Ticket => p,
        SlipLanguage::Chinese | SlipLanguage::Both => p.with_chinese(),
    }
}

/// A fixed word of the slip.
pub(crate) fn word(
    language: SlipLanguage,
    lang: ReceiptLanguage,
    of: impl Fn(&BarLabels) -> &'static str,
) -> String {
    pair(
        language,
        of(bar_labels(lang)),
        Some(of(&BAR_LABELS_ZH)),
        " ",
    )
}

/// A text on one line: the Chinese, the ticket language, or the Chinese
/// followed by the ticket language.
pub(crate) fn pair(
    language: SlipLanguage,
    ticket: &str,
    zh: Option<&str>,
    between: &str,
) -> String {
    match (language, zh) {
        (SlipLanguage::Ticket, _) | (_, None) => ticket.to_string(),
        (SlipLanguage::Chinese, Some(zh)) => zh.to_string(),
        (SlipLanguage::Both, Some(zh)) => format!("{zh}{between}{ticket}"),
    }
}

/// The name of a product, `lead` ("2 x ") before it: bold in the ticket
/// language; in Chinese in the largest type, the ticket name under it when
/// the slip has both.
pub(crate) fn product(
    p: &mut EscPosBuilder,
    language: SlipLanguage,
    lead: &str,
    ticket: &str,
    zh: Option<&str>,
) {
    match (language, zh) {
        (SlipLanguage::Ticket, _) | (_, None) => {
            p.style(TextStyle {
                bold: true,
                // As easy to spot as the Chinese names around it.
                double_height: language != SlipLanguage::Ticket,
                ..Default::default()
            });
            p.textln_wrapped(&format!("{lead}{ticket}"));
            p.style_reset();
        }
        (_, Some(zh)) => {
            p.style(TextStyle {
                bold: true,
                double_height: true,
                double_width: true,
                ..Default::default()
            });
            p.textln_wrapped_wide(&format!("{lead}{zh}"));
            p.style_reset();
            if language == SlipLanguage::Both {
                p.textln_wrapped(ticket);
            }
        }
    }
}
