//! One operation of each kind a till signs, to play the same story with
//! every one of them (`tests/lost_answer_retry.rs`, `tests/fdm_failures.rs`).

use pos_core::order::OrderType;
use pos_engine::commands::auth::do_set_pin;
use pos_engine::commands::checkout::{CheckoutPaymentMethod, do_checkout};
use pos_engine::commands::copy::do_copy_ticket;
use pos_engine::commands::financial::{
    DrawerAfter, FinancialResult, MoneyDirection, do_money_in_out, do_open_drawer_fiscal,
};
use pos_engine::commands::invoice::do_sign_invoice_fiscal;
use pos_engine::commands::order::{
    AddOrderLineInput, CreateOrderInput, do_add_order_line, do_create_order,
};
use pos_engine::commands::payment_correction::do_correct_payment;
use pos_engine::commands::refund::{RefundItem, do_refund_checkout};
use pos_engine::commands::report::{
    do_generate_user_x_report, do_generate_x_report, do_generate_z_report,
};
use pos_engine::commands::social::{do_work_in, do_work_out};
use pos_engine::commands::table_transfer::do_transfer_table;
use pos_engine::commands::tables::{do_sign_pre_bill, do_sign_table_order};
use pos_fiscal::payment::PaymentMethod;

use super::harness::TestApp;

/// Who does it, and their PIN.
pub const OPERATOR: &str = "75061189702";
pub const PIN: &str = "4826";

pub async fn money(app: &TestApp, cents: i64, drawer: DrawerAfter) -> FinancialResult {
    do_money_in_out(
        &app.state,
        OPERATOR.into(),
        cents,
        MoneyDirection::In,
        "float".into(),
        drawer,
    )
    .await
    .unwrap()
}

pub fn table_order(app: &TestApp, table: i32) -> i64 {
    app.state
        .db
        .lock()
        .unwrap()
        .execute_batch(
            "INSERT OR IGNORE INTO categories (id, sort_order, active) VALUES (1, 0, 1);
             INSERT OR IGNORE INTO menu_items
                (id, category_id, price_cents, vat_code, sort_order, active)
             VALUES (900, 1, 1200, 'B', 0, 1);",
        )
        .unwrap();
    let order = do_create_order(
        &app.state,
        CreateOrderInput {
            order_type: OrderType::DineIn,
            table_number: Some(table),
            user_insz: OPERATOR.into(),
        },
    )
    .unwrap()
    .id;
    add_line(app, order);
    order
}

pub fn add_line(app: &TestApp, order_id: i64) {
    do_add_order_line(
        &app.state,
        AddOrderLineInput {
            order_id,
            menu_item_id: 900,
            quantity: 1,
            modifiers_json: None,
            unit_price_cents: None,
        },
    )
    .unwrap();
}

/// One operation of each kind the operator can be told to try again.
#[derive(Debug, Clone, Copy)]
pub enum Act {
    Money,
    Drawer,
    Correction { sale: i64 },
    Sale { order: i64 },
    Refund { sale: i64 },
    Copy { sale: i64 },
    Invoice { sale: i64, customer: i64 },
    TableOrder { order: i64 },
    PreBill { order: i64 },
    Move { order: i64 },
    ReportX,
    ReportUserX,
    ReportZ,
    WorkIn,
    WorkOut,
}

/// Every operation, by the mutation it sends.
pub const ACTS: [(&str, &str); 15] = [
    ("money", "signMoneyInOut"),
    ("drawer", "signDrawerOpen"),
    ("correction", "signPaymentCorrection"),
    ("sale", "signSale"),
    ("refund", "signSale"),
    ("copy", "signCopy"),
    ("invoice", "signInvoice"),
    ("table order", "signOrder"),
    ("pre-bill", "signPreBill"),
    ("move", "signCostCenterChange"),
    ("x", "signReportTurnoverX"),
    ("user x", "signReportUserX"),
    ("z", "signReportTurnoverZ"),
    ("work in", "signWorkIn"),
    ("work out", "signWorkOut"),
];

/// What must be there before `name`, all signed.
pub async fn prepare(app: &TestApp, name: &str) -> Act {
    match name {
        "money" => Act::Money,
        "drawer" => Act::Drawer,
        "correction" => {
            do_set_pin(&app.state, OPERATOR.into(), PIN.into(), None).unwrap();
            let sale = app.sell_cash(5_200).await;
            Act::Correction { sale }
        }
        "sale" => Act::Sale {
            order: app.order_of(1_200),
        },
        "refund" => {
            let order = table_order(app, 1);
            add_line(app, order);
            let sold = do_checkout(&app.state, order, CheckoutPaymentMethod::Cash)
                .await
                .unwrap();
            Act::Refund {
                sale: sold.fiscal_event_id.unwrap(),
            }
        }
        "copy" => Act::Copy {
            sale: app.sell_cash(1_200).await,
        },
        "invoice" => {
            app.enable_peppol_section();
            Act::Invoice {
                customer: app.save_customer("BE0308357159", "Client Test SRL"),
                sale: app.sell_cash(1_200).await,
            }
        }
        "table order" => Act::TableOrder {
            order: table_order(app, 1),
        },
        "pre-bill" | "move" => {
            let order = table_order(app, 4);
            do_sign_table_order(&app.state, order).await.unwrap();
            if name == "move" {
                Act::Move { order }
            } else {
                Act::PreBill { order }
            }
        }
        "work in" => Act::WorkIn,
        "work out" => {
            assert!(
                do_work_in(&app.state, OPERATOR.into())
                    .await
                    .unwrap()
                    .success
            );
            Act::WorkOut
        }
        report => {
            app.sell_cash(1_200).await;
            match report {
                "x" => Act::ReportX,
                "user x" => Act::ReportUserX,
                "z" => Act::ReportZ,
                other => panic!("{other}"),
            }
        }
    }
}

/// Do it, or give the error the operator reads.
pub async fn act(app: &TestApp, act: &Act) -> Result<(), String> {
    let state = &app.state;
    let me = || OPERATOR.to_string();
    let told = |success: bool, error: Option<String>| {
        if success {
            Ok(())
        } else {
            Err(error.unwrap_or_default())
        }
    };
    match *act {
        Act::Money => {
            let r = money(app, 10_000, DrawerAfter::Kick).await;
            told(r.success, r.error)
        }
        Act::Drawer => {
            let r = do_open_drawer_fiscal(state, me()).await?;
            told(r.success, r.error)
        }
        Act::Correction { sale } => {
            let pin = Some(PIN.to_string());
            let r = do_correct_payment(state, sale, 0, PaymentMethod::Card, me(), pin).await?;
            told(r.success, r.error)
        }
        Act::Sale { order } => {
            let r = do_checkout(state, order, CheckoutPaymentMethod::Cash).await?;
            assert!(!r.success || r.ticket.is_some(), "the sale's ticket");
            told(r.success, r.error)
        }
        Act::Refund { sale } => {
            let one = RefundItem {
                line_id: None,
                menu_item_id: 900,
                quantity: 1,
            };
            let r = do_refund_checkout(state, sale, vec![one], me()).await?;
            told(r.success, r.error)
        }
        Act::Copy { sale } => {
            let r = do_copy_ticket(state, sale, me()).await?;
            told(r.success, r.error)
        }
        Act::Invoice { sale, customer } => {
            let r = do_sign_invoice_fiscal(state, vec![sale], customer, me()).await?;
            assert!(!r.success || r.invoice_no.is_some(), "the invoice's number");
            told(r.success, r.error)
        }
        Act::TableOrder { order } => do_sign_table_order(state, order).await.map(drop),
        Act::PreBill { order } => do_sign_pre_bill(state, order).await.map(drop),
        Act::Move { order } => {
            let moved = do_transfer_table(state, order, 8).await?;
            assert_eq!((moved.from_table, moved.to_table), (4, 8));
            Ok(())
        }
        Act::ReportX => {
            let r = do_generate_x_report(state, me()).await?;
            told(r.success, r.error)
        }
        Act::ReportUserX => {
            let r = do_generate_user_x_report(state, me()).await?;
            told(r.success, r.error)
        }
        Act::ReportZ => {
            let r = do_generate_z_report(state, me()).await?;
            assert!(!r.success || r.report_no == Some(1), "the Z's number");
            told(r.success, r.error)
        }
        Act::WorkIn => {
            let r = do_work_in(state, me()).await?;
            told(r.success, r.error)
        }
        Act::WorkOut => {
            let r = do_work_out(state, me()).await?;
            told(r.success, r.error)
        }
    }
}
