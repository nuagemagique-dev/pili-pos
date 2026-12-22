//! What a bar / kitchen slip reads in Chinese, for a printer set to it
//! (`slip_printers`): the names the menu holds in Chinese, and the quick
//! notes of a new installation. What has no Chinese prints in the ticket
//! language. Local data, never fiscal: the signed order, the ticket and the
//! archive keep the ticket names.

use rusqlite::{Connection, OptionalExtension};

use pos_print::slip_text::ItemZh;

/// The quick notes a new installation starts with (`quick_notes`), and
/// their Chinese.
const NOTES: [(&str, &str); 9] = [
    ("Sans wasabi", "不要芥末"),
    ("Sans sésame", "不要芝麻"),
    ("Sans sauce", "不要酱"),
    ("Sauce à part", "酱另放"),
    ("Bien cuit", "全熟"),
    ("Épicé", "加辣"),
    ("Pas épicé", "不要辣"),
    ("Sans oignon", "不要洋葱"),
    ("À emporter", "打包"),
];

/// The Chinese name of a `menu_item` or a `modifier`.
fn name(db: &Connection, entity: &str, id: i64) -> Option<String> {
    db.query_row(
        "SELECT value FROM translations
         WHERE entity_type = ?1 AND entity_id = ?2 AND field = 'name' AND lang = 'zh'",
        (entity, id),
        |r| r.get::<_, String>(0),
    )
    .optional()
    .unwrap_or_else(|err| {
        tracing::warn!(%err, entity, id, "Chinese name unreadable");
        None
    })
    .map(|zh| zh.trim().to_string())
    .filter(|zh| !zh.is_empty())
}

/// An option as its line records it (`modifiers_json`).
#[derive(serde::Deserialize)]
struct Picked {
    id: i64,
    name: String,
    /// How many times it was picked; not written when once.
    #[serde(default = "once")]
    quantity: i64,
}

fn once() -> i64 {
    1
}

/// The options of a line, in its order, and whether it was weighed: the
/// options of a weighed bowl print under it, any other line has them in its
/// name.
fn picked(db: &Connection, line_id: i64) -> (Vec<Picked>, bool) {
    db.query_row(
        "SELECT modifiers_json, weight_grams IS NOT NULL FROM order_lines WHERE id = ?1",
        [line_id],
        |r| Ok((r.get::<_, Option<String>>(0)?, r.get(1)?)),
    )
    .optional()
    .unwrap_or_else(|err| {
        tracing::warn!(%err, line_id, "options unreadable");
        None
    })
    .map(|(json, weighed)| {
        let options = json.and_then(|json| serde_json::from_str(&json).ok());
        (options.unwrap_or_default(), weighed)
    })
    .unwrap_or_default()
}

/// The Chinese of a slip line: its product, its note, and the options
/// printed under it. Options that are part of the product's name ("Ramen
/// (piquant)") stay part of it.
pub(crate) fn item(
    db: &Connection,
    menu_item_id: i64,
    line_id: Option<i64>,
    note_text: Option<&str>,
) -> ItemZh {
    let (picked, weighed) = line_id.map(|id| picked(db, id)).unwrap_or_default();
    let names: Vec<Option<String>> = picked.iter().map(|p| name(db, "modifier", p.id)).collect();
    let product = name(db, "menu_item", menu_item_id).map(|product| {
        if picked.is_empty() || weighed {
            return product;
        }
        let options: Vec<String> = picked
            .iter()
            .zip(&names)
            .map(|(p, zh)| {
                let option = zh.as_deref().unwrap_or(&p.name);
                // As the ticket name has it (`modifiers::Picked::label`).
                if p.quantity > 1 {
                    format!("{}x {option}", p.quantity)
                } else {
                    option.to_string()
                }
            })
            .collect();
        format!("{product} ({})", options.join(", "))
    });
    ItemZh {
        name: product,
        note: note_text.and_then(note),
        options: if weighed { names } else { Vec::new() },
    }
}

/// The Chinese of an online order's line: its product, when the menu has
/// it, and the options it names by key.
#[cfg(feature = "hubrise")]
pub(crate) fn online_item(
    db: &Connection,
    menu_item_id: Option<i64>,
    options: &[Option<String>],
) -> ItemZh {
    let Some(product) = menu_item_id else {
        return ItemZh::default();
    };
    ItemZh {
        name: name(db, "menu_item", product),
        note: None,
        options: options
            .iter()
            .map(|key| {
                let id = pos_hubrise::webshop::option_id(db, product, key.as_deref()?)
                    .ok()
                    .flatten()?;
                name(db, "modifier", id)
            })
            .collect(),
    }
}

/// A kitchen note with its known quick notes in Chinese, the rest as typed;
/// `None` when it holds none.
pub(crate) fn note(text: &str) -> Option<String> {
    let mut known = false;
    let parts: Vec<&str> = text
        .split(',')
        .map(str::trim)
        .map(|part| {
            NOTES
                .iter()
                .find(|(fr, _)| fr.to_lowercase() == part.to_lowercase())
                .map_or(part, |(_, zh)| {
                    known = true;
                    zh
                })
        })
        .collect();
    known.then(|| parts.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_default_quick_note_has_its_chinese() {
        for fr in crate::commands::quick_notes::DEFAULT_QUICK_NOTES {
            assert!(note(fr).is_some(), "{fr}");
        }
    }

    #[test]
    fn an_option_picked_twice_says_so() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            r#"CREATE TABLE translations (entity_type TEXT, entity_id INTEGER, field TEXT, lang TEXT, value TEXT);
               CREATE TABLE order_lines (id INTEGER, modifiers_json TEXT, weight_grams INTEGER);
               INSERT INTO translations VALUES
                 ('menu_item', 1, 'name', 'zh', '套餐'), ('modifier', 7, 'name', 'zh', '味噌汤');
               INSERT INTO order_lines VALUES
                 (3, '[{"id":7,"name":"Soupe miso","price_cents":0,"quantity":2},{"id":8,"name":"Riz","price_cents":0}]', NULL);"#,
        )
        .unwrap();
        assert_eq!(
            item(&db, 1, Some(3), None).name.as_deref(),
            Some("套餐 (2x 味噌汤, Riz)")
        );
    }

    #[test]
    fn a_note_keeps_what_was_typed_by_hand() {
        assert_eq!(
            note("sans wasabi, table du fond").as_deref(),
            Some("不要芥末, table du fond")
        );
        assert_eq!(note("table du fond"), None);
    }
}
