//! Ownership of every FFI record and enum (PD56), written by P2-T4 from the engine sources.
//!
//! One row per type reachable from the 86 cert commands (parameters and return types, through
//! their fields), from the event payloads and from the money helpers. `invoice` is part of the cert set
//! (V11-D1, invoicing is in every build; its records live in `records/invoice.rs`). The owner is the card that defines the type: the file of a domain card is
//! `records/<owner>.rs`, the shared ones are in `records/common.rs` (this card).
//!
//! - **common**: reachable from two or more domains of the command map
//!   (`check_ipc_wrappers.py --map`), from an event payload, or from a helper. A domain card
//!   never redefines one: it imports it with `use super::common::...`.
//! - **orders** = order, modifiers, menu, tables, session; **checkout** = checkout, unpaid,
//!   refund, copy, delivery, print; **reports** = report, social, financial, settings,
//!   `fdm_monitor`, signing; **auth** = auth, integrations, support; **hubrise** = hubrise, webshop,
//!   `menu_sync`; **badges** = badges (staff badge reader, lane 5); **invoice** = invoice; **`menu_admin`** = the
//!   menu editor (`records/menu_admin.rs`).
//! - The FFI name is the engine name, except `ShowPos` (`pos_fiscal::types`, once `Display`),
//!   which is `FdmMessageDisplay`. No two reachable engine types share a name (`Order`, `Category` and
//!   `Language` also exist in `pos_hubrise_types` and `pos_catalog`, but none of those is
//!   reachable from a command); a domain card that ever needs one of them prefixes its domain.
//! - The two JSON commands get typed records built from their JSON shape: `FdmStatusReport` (the
//!   FDM status as the FDM answers it, or `{connected: false, error}` when it does not; every
//!   field of both shapes is optional, absent keys stay `None`) and `FiscalEventSummary` (one
//!   element of the `list_fiscal_events` array, camelCase keys).
//!   Shapes, for the checkout card (camelCase keys, `deny_unknown_fields`, `convert::out` from the
//!   engine's JSON value):
//!   `FdmStatusReport { connected: Option<bool>, error: Option<String>, device: Option<FdmDevice>,
//!   initialized: Option<bool>, informations / warnings / errors: Option<Vec<MessageItem>> }` with
//!   `FdmDevice { fdm_id, fdm_sw_version, fdm_date_time: String, buffer_capacity_used: f64 }`
//!   (`pos_fiscal::response::FdmStatus` when the FDM answers, `{connected: false, error}` when it
//!   does not); `FiscalEventSummary { id: i64, event_type: String, sequence_number: i64,
//!   order_id: Option<i64>, fdm_id / fdm_datetime / event_label / short_signature: Option<String> }`
//!   (keys `id`, `eventType`, `sequenceNumber`, `orderId`, `fdmId`, `fdmDatetime`, `eventLabel`,
//!   `shortSignature`; note `fdmDatetime` with a lowercase t).
//! - Types the helpers return (`settle_preview`, `cash_due_cents`: the checkout card; `vat_split`:
//!   the orders card) are defined by the card that implements the helper, in its own file, and
//!   take their shared members from `common` (`PaymentPart`, `PaymentMethod`, `VatCode`).
//! - "used by": the commands, `event <topic>` or `helper <name>` that reach the type; at most
//!   three commands are named, the rest is counted.
//!
//! Rules for every record in this directory: the engine's serde attributes, derives
//! `Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, uniffi::Record` (or
//! `uniffi::Enum`), `#[serde(deny_unknown_fields)]` on records, `u32`/`u64`/`usize` become `i64`,
//! chrono times `String`, `serde_json::Value` a `String` with
//! `#[serde(with = "crate::convert::json_text")]` (`json_text_opt` for an `Option`), `f64` stays
//! `f64`. A type serde cannot mirror carries `// contract: custom` and its own conversion and test.
//!
//! | FFI name | engine path | owner | used by |
//! |---|---|---|---|
//! | `CallbackEvent` | `pos_hubrise_types::callback::CallbackEvent` | common | event webshop-order-*, catalog-* |
//! | `CheckoutResult` | `pos_engine::commands::checkout::CheckoutResult` | common | checkout, close_unpaid, refund_checkout (+4 commands) |
//! | `DataItem` | `pos_fiscal::response::DataItem` | common | event fdm-sign-messages |
//! | `DeliveryOutcome` | `pos_engine::commands::delivery::DeliveryOutcome` | common | checkout, close_unpaid, copy_ticket (+5 commands) |
//! | `EmailStatus` | `pos_engine::commands::delivery::EmailStatus` | common | checkout, close_unpaid, copy_ticket (+5 commands) |
//! | `EventLabel` | `pos_fiscal::types::EventLabel` | common | checkout, close_unpaid, copy_ticket (+5 commands) |
//! | `ExtensionItem` | `pos_fiscal::response::ExtensionItem` | common | event fdm-sign-messages |
//! | `GiftVoucherPrint` | `pos_engine::commands::gift_vouchers::GiftVoucherPrint` | common | checkout, close_unpaid, refund_checkout (+4 commands) |
//! | `FdmHealth` | `pos_engine::commands::fdm_monitor::FdmHealth` | common | fdm_check_now, fdm_health; event fdm-status |
//! | `FdmMessageDisplay` | `pos_fiscal::types::ShowPos` | common | event fdm-sign-messages |
//! | `FdmReference` | `pos_fiscal::response::FdmReference` | common | checkout, close_unpaid, copy_ticket (+5 commands) |
//! | `FdmTokenState` | `pos_engine::commands::fdm_token::FdmTokenState` | fdm_token | get_fdm_token_state, set_fdm_token |
//! | `FdmSeverity` | `pos_engine::commands::fdm_monitor::FdmSeverity` | common | fdm_check_now, fdm_health; event fdm-status |
//! | `FdmWarningCode` | `pos_fiscal::types::FdmWarningCode` | common | event fdm-sign-messages |
//! | `FiscalTicket` | `pos_fiscal::ticket::FiscalTicket` | common | checkout, close_unpaid, copy_ticket (+5 commands) |
//! | `LocationItem` | `pos_fiscal::response::LocationItem` | common | event fdm-sign-messages |
//! | `LockReason` | `pos_engine::commands::session::LockReason` | common | event session-locked |
//! | `MessageCategory` | `pos_fiscal::types::MessageCategory` | common | event fdm-sign-messages |
//! | `MessageItem` | `pos_fiscal::response::MessageItem` | common | event fdm-sign-messages |
//! | `OriginalControlData` | `pos_fiscal::ticket::OriginalControlData` | common | checkout, close_unpaid, copy_ticket (+5 commands) |
//! | `PaymentMethod` | `pos_fiscal::payment::PaymentMethod` | common | checkout, webshop_handover_order; helper settle_preview, cash_due_cents |
//! | `PaymentPart` | `pos_fiscal::payment::PaymentPart` | common | checkout, webshop_handover_order; helper settle_preview, cash_due_cents |
//! | `PresenceFailed` | `pos_engine::commands::social::PresenceFailed` | common | event presence-failed |
//! | `PresenceRegistered` | `pos_engine::commands::social::PresenceRegistered` | common | event presence-registered |
//! | `ReceiptLanguage` | `pos_fiscal::ticket::ReceiptLanguage` | common | checkout, close_unpaid, copy_ticket (+5 commands) |
//! | `RequestedMedium` | `pos_engine::commands::delivery::RequestedMedium` | common | checkout, copy_ticket, refund_checkout (+2 commands) |
//! | `SessionLocked` | `pos_engine::commands::session::SessionLocked` | common | event session-locked |
//! | `IdleLockWarning` | `pos_engine::commands::session::IdleLockWarning` | common | event idle-lock-warning |
//! | `PaperOutcome` | `pos_engine::commands::delivery::PaperOutcome` | common | copy_ticket, generate_user_x_report, generate_x_report, generate_z_report |
//! | `SignMessages` | `pos_fiscal::fdm_client::SignMessages` | common | event fdm-sign-messages |
//! | `SlipOutcome` | `pos_engine::commands::bar_slip::SlipOutcome` | common | checkout, close_unpaid, leave_order (+10 commands) |
//! | `TicketDeliveryRequest` | `pos_engine::commands::delivery::TicketDeliveryRequest` | common | checkout, copy_ticket, refund_checkout (+2 commands) |
//! | `TicketLine` | `pos_fiscal::ticket::TicketLine` | common | checkout, close_unpaid, copy_ticket (+5 commands) |
//! | `TicketMedium` | `pos_fiscal::types::TicketMedium` | common | checkout, close_unpaid, copy_ticket (+5 commands) |
//! | `TicketPayment` | `pos_fiscal::ticket::TicketPayment` | common | checkout, close_unpaid, copy_ticket (+5 commands) |
//! | `VatCalcItem` | `pos_fiscal::response::VatCalcItem` | common | checkout, close_unpaid, copy_ticket (+5 commands) |
//! | `VatCode` | `pos_core::vat::VatCode` | common | add_order_line, add_order_line_with_modifiers, get_menu_items (+3 commands); helper vat_split |
//! | `VatLabel` | `pos_fiscal::types::VatLabel` | common | checkout, close_unpaid, copy_ticket (+5 commands) |
//! | `CartPriceChange` | `pos_db::queries::orders::CartPriceChange` | orders | list_cart_lines (inside CartLine) |
//! | `DiscountInput` | `pos_engine::commands::discount::DiscountInput` | orders | apply_discount |
//! | `DiscountKind` | `pos_engine::commands::discount::DiscountKind` | orders | apply_discount |
//! | `DiscountReason` | `pos_engine::commands::discount::DiscountReason` | orders | apply_discount |
//! | `DiscountResult` | `pos_engine::commands::discount::DiscountResult` | orders | apply_discount, remove_discount |
//! | `DiscountTarget` | `pos_engine::commands::discount::DiscountTarget` | orders | apply_discount |
//! | `AddOrderLineInput` | `pos_engine::commands::order::AddOrderLineInput` | orders | add_order_line |
//! | `AddWithModifiersInput` | `pos_engine::commands::modifiers::AddWithModifiersInput` | orders | add_order_line_with_modifiers |
//! | `CartLine` | `pos_db::queries::orders::CartLine` | orders | list_cart_lines |
//! | `Category` | `pos_core::menu::Category` | orders | get_categories |
//! | `CreateOrderInput` | `pos_engine::commands::order::CreateOrderInput` | orders | create_order |
//! | `LeaveReason` | `pos_engine::commands::session::LeaveReason` | orders | leave_order |
//! | `LockOutcome` | `pos_engine::commands::session::LockOutcome` | orders | lock_session |
//! | `MenuItem` | `pos_core::menu::MenuItem` | orders | get_menu_items |
//! | `ModifierGroup` | `pos_core::menu::ModifierGroup` | orders | get_item_modifiers |
//! | `Order` | `pos_core::order::Order` | orders | create_order, get_order, list_open_orders |
//! | `OrderLine` | `pos_core::order::OrderLine` | orders | add_order_line, add_order_line_with_modifiers, list_cart_lines (+1 commands) |
//! | `OrderStatus` | `pos_core::order::OrderStatus` | orders | create_order, get_order, list_open_orders |
//! | `OrderType` | `pos_core::order::OrderType` | orders | create_order, get_order, list_open_orders |
//! | `SoldOutItem` | `pos_db::queries::sold_out::SoldOutItem` | orders | set_sold_out, clear_sold_out, list_sold_out |
//! | `TableInfo` | `pos_engine::commands::tables::TableInfo` | orders | list_tables |
//! | `TablePlan` | `pos_engine::commands::table_plan::TablePlan` | orders | get_table_plan, set_table_plan |
//! | `TablePlanChange` | `pos_db::queries::table_plan::PlanChange` | orders | get_table_plan, set_table_plan |
//! | `TableZone` | `pos_engine::commands::table_plan::TableZone` | orders | get_table_plan, set_table_plan |
//! | `TableTransferResult` | `pos_engine::commands::table_transfer::TableTransferResult` | orders | transfer_table |
//! | `BillUnits` | `pos_engine::commands::bill_split::BillUnits` | orders | start_bill_split |
//! | `BillSplit` | `pos_engine::commands::bill_split::BillSplit` | orders | start_bill_split, get_open_bill_split |
//! | `TakeawayInfo` | `pos_engine::commands::tables::TakeawayInfo` | orders | list_open_takeaways |
//! | `CopyResult` | `pos_engine::commands::copy::CopyResult` | checkout | copy_ticket |
//! | `CopyableTicket` | `pos_db::queries::fiscal::CopyableTicket` | checkout | list_copyable_tickets |
//! | `DeliveryView` | `pos_engine::commands::delivery::DeliveryView` | checkout | list_ticket_deliveries |
//! | `EftPayment` | `pos_engine::commands::eft::EftPayment` | eft | eft_pay, eft_check, list_eft_payments (+1 commands) |
//! | `ManualCardKind` | `pos_engine::commands::eft::ManualCardKind` | eft | eft_resolve_by_hand |
//! | `ManualEftOutcome` | `pos_engine::commands::eft::ManualEftOutcome` | eft | eft_resolve_by_hand |
//! | `PaymentTerminalStatus` | `pos_engine::commands::eft::PaymentTerminalStatus` | eft | check_payment_terminal |
//! | `UnsettledCardPayment` | `pos_engine::commands::eft::UnsettledCardPayment` | eft | list_unsettled_card_payments |
//! | `FdmDevice` | `pos_fiscal::response::FdmDevice` | checkout | check_fdm_status (inside FdmStatusReport) |
//! | `FdmStatusReport` | `json: pos_engine::commands::checkout::do_check_fdm_status` | checkout | check_fdm_status (typed form of its serde_json::Value) |
//! | `FiscalEventSummary` | `json: pos_engine::commands::copy::do_list_fiscal_events` | checkout | list_fiscal_events (typed form of its serde_json::Value) |
//! | `MailStatus` | `pos_engine::commands::delivery::MailStatus` | checkout | check_mail_status |
//! | `RefundItem` | `pos_engine::commands::refund::RefundItem` | checkout | refund_checkout, refund_preview |
//! | `RefundableEvent` | `pos_db::queries::fiscal::RefundableEvent` | checkout | list_refundable_events |
//! | `TicketLookup` | `pos_engine::commands::refund::TicketLookup` | checkout | find_ticket_by_number |
//! | `TicketMatch` | `pos_engine::commands::refund::TicketMatch` | checkout | find_ticket_by_number |
//! | `RefundPreview` | `pos_engine::commands::refund::RefundPreview` | checkout | refund_preview |
//! | `RefundPreviewItem` | `pos_engine::commands::refund::RefundPreviewItem` | checkout | refund_preview |
//! | `RefundPreviewLine` | `pos_engine::commands::refund::RefundPreviewLine` | checkout | refund_preview |
//! | `AlertKinds` | `pos_engine::commands::alerts::AlertKinds` | alerts | get_owner_alerts, set_owner_alerts |
//! | `AlertLogRow` | `pos_db::queries::owner_settings::AlertLogRow` | alerts | list_owner_alert_log |
//! | `AlertTestResult` | `pos_engine::commands::alerts::AlertTestResult` | alerts | send_test_alert |
//! | `OwnerAlerts` | `pos_engine::commands::alerts::OwnerAlerts` | alerts | get_owner_alerts, set_owner_alerts |
//! | `OwnerAlertsInput` | `pos_engine::commands::alerts::OwnerAlertsInput` | alerts | set_owner_alerts |
//! | `AllergenEntry` | `pos_engine::commands::allergens::AllergenEntry` | allergens | list_allergens |
//! | `AllergenNames` | `pos_engine::commands::allergens::AllergenNames` | allergens | list_allergens |
//! | `AllergenRef` | `pos_engine::commands::allergens::AllergenRef` | allergens | get_allergen_sheet |
//! | `AllergenSheetView` | `pos_engine::commands::allergens::AllergenSheetView` | allergens | get_allergen_sheet |
//! | `SetAllergensInput` | `pos_engine::commands::allergens::SetAllergensInput` | allergens | set_allergens |
//! | `SheetOptionView` | `pos_engine::commands::allergens::SheetOptionView` | allergens | get_allergen_sheet |
//! | `SheetProductView` | `pos_engine::commands::allergens::SheetProductView` | allergens | get_allergen_sheet |
//! | `GiftVoucherMovement` | `pos_engine::commands::gift_vouchers::GiftVoucherMovement` | gift_vouchers | lookup_gift_voucher |
//! | `GiftVoucherSettings` | `pos_engine::commands::gift_vouchers::GiftVoucherSettings` | gift_vouchers | get_gift_voucher_settings, set_gift_voucher_settings |
//! | `GiftVoucherView` | `pos_engine::commands::gift_vouchers::GiftVoucherView` | gift_vouchers | list_gift_vouchers, lookup_gift_voucher |
//! | `TakeawayNumbering` | `pos_engine::commands::takeaway::TakeawayNumbering` | takeaway | get_takeaway_numbering, set_takeaway_numbering |
//! | `TakeawayTag` | `pos_engine::commands::takeaway::TakeawayTag` | takeaway | get_takeaway_tag, set_takeaway_customer, set_takeaway_pickup |
//! | `FavouritesMode` | `pos_engine::commands::favourites::FavouritesMode` | favourites | get_favourites_settings, set_favourites_settings, set_favourite |
//! | `FavouritesSettings` | `pos_engine::commands::favourites::FavouritesSettings` | favourites | get_favourites_settings, set_favourites_settings, set_favourite |
//! | `CashPosition` | `pos_engine::commands::cash_position::CashPosition` | cash_position | get_cash_position |
//! | `ForgottenShift` | `pos_engine::commands::forgotten_shifts::ForgottenShift` | forgotten_shifts | get_forgotten_shift, list_forgotten_shifts, set_shift_left_at |
//! | `OpenDay` | `pos_engine::commands::open_day::OpenDay` | open_day | get_open_day |
//! | `ServiceSettings` | `pos_engine::commands::service_settings::ServiceSettings` | service_settings | get_service_settings, set_service_settings |
//! | `QuickNotes` | `pos_engine::commands::quick_notes::QuickNotes` | quick_notes | get_quick_notes, set_quick_notes |
//! | `CandidateMatch` | `pos_engine::commands::network_devices::CandidateMatch` | network_devices | get_network_devices, use_network_device |
//! | `DeviceCandidate` | `pos_engine::commands::network_devices::DeviceCandidate` | network_devices | get_network_devices, use_network_device |
//! | `NetworkDevice` | `pos_engine::commands::network_devices::NetworkDevice` | network_devices | get_network_devices, use_network_device |
//! | `NetworkDeviceState` | `pos_engine::commands::network_devices::NetworkDeviceState` | network_devices | get_network_devices, use_network_device |
//! | `FailedSlip` | `pos_engine::commands::slip_printers::FailedSlip` | slip_printers | list_failed_slips |
//! | `SlipLanguage` | `pos_core::config::SlipLanguage` | slip_printers | get_slip_printers, set_slip_printers |
//! | `SlipPrinter` | `pos_engine::commands::slip_printers::SlipPrinter` | slip_printers | get_slip_printers, set_slip_printers |
//! | `SlipPrinterStatus` | `pos_engine::commands::slip_printers::SlipPrinterStatus` | slip_printers | check_slip_printers |
//! | `SlipPrinters` | `pos_engine::commands::slip_printers::SlipPrinters` | slip_printers | get_slip_printers, set_slip_printers |
//! | `SlipRoute` | `pos_engine::commands::slip_printers::SlipRoute` | slip_printers | get_slip_printers, set_slip_printers |
//! | `StaffSwitch` | `pos_engine::commands::staff_switch::StaffSwitch` | staff_switch | get_staff_switch, set_staff_switch |
//! | `FinancialResult` | `pos_engine::commands::financial::FinancialResult` | reports | correct_payment, money_in_out, open_drawer_fiscal |
//! | `MoneyDirection` | `pos_engine::commands::financial::MoneyDirection` | reports | money_in_out |
//! | `OpenShift` | `pos_db::queries::shifts::OpenShift` | reports | list_open_shifts |
//! | `CorrectionDone` | `pos_engine::commands::payment_correction::CorrectionDone` | reports | list_sale_payments |
//! | `SalePaymentLine` | `pos_engine::commands::payment_correction::SalePaymentLine` | reports | list_sale_payments |
//! | `SalePayments` | `pos_engine::commands::payment_correction::SalePayments` | reports | list_sale_payments |
//! | `SignRequestClosure` | `pos_engine::commands::signing::SignRequestClosure` | reports | close_refused_sign_request |
//! | `SignRequestState` | `pos_engine::commands::signing::SignRequestState` | reports | close_refused_sign_request |
//! | `PosSettings` | `pos_engine::commands::settings::PosSettings` | reports | get_settings |
//! | `ReportResult` | `pos_engine::commands::report::ReportResult` | reports | generate_user_x_report, generate_x_report, generate_z_report |
//! | `SocialResult` | `pos_engine::commands::social::SocialResult` | reports | clock_in_employee, clock_out_employee, close_forgotten_shift, end_shift, work_in, work_out |
//! | `ZReportSummary` | `pos_db::queries::reports::ZReportSummary` | reports | list_z_reports |
//! | `CreateUserInput` | `pos_engine::commands::auth::CreateUserInput` | auth | create_user |
//! | `Integrations` | `pos_engine::commands::integrations::Integrations` | auth | get_integrations, set_hubrise_enabled |
//! | `SupportRunning` | `pos_engine::commands::support::SupportRunning` | auth | remote_support_running |
//! | `SupportStatus` | `pos_engine::commands::support::SupportStatus` | auth | remote_support_status, start_remote_support, stop_remote_support |
//! | `SwitchChange` | `pos_db::queries::integrations::SwitchChange` | auth | get_integrations, set_hubrise_enabled |
//! | `User` | `pos_core::user::User` | auth | create_user, get_current_user, list_users (+2 commands) |
//! | `UserRole` | `pos_core::user::UserRole` | auth | create_user, get_current_user, list_users (+2 commands) |
//! | `ScaleProgress` | `pos_engine::commands::scale::ScaleProgress` | common | event scale-progress |
//! | `ScaleStatus` | `pos_engine::commands::scale::ScaleStatus` | scale | get_scale_status |
//! | `ScaleWeighInput` | `pos_engine::commands::scale::ScaleWeighInput` | scale | scale_start_weighing |
//! | `ActiveBadge` | `pos_db::queries::badges::ActiveBadge` | badges | list_badges |
//! | `BadgeLink` | `pos_engine::commands::badges::BadgeLink` | badges | link_badge |
//! | `BadgeLogEntry` | `pos_db::queries::badges::LogEntry` | badges | list_badges |
//! | `BadgeOutcome` | `pos_engine::commands::badges::BadgeOutcome` | badges | badge_tap |
//! | `BadgeOutcomeKind` | `pos_engine::commands::badges::BadgeOutcomeKind` | badges | badge_tap |
//! | `BadgeOverview` | `pos_engine::commands::badges::BadgeOverview` | badges | list_badges |
//! | `BadgeSettingsInput` | `pos_engine::commands::badges::BadgeSettingsInput` | badges | set_badge_settings |
//! | `BadgeSettingsView` | `pos_engine::commands::badges::BadgeSettingsView` | badges | get_badge_settings, set_badge_settings |
//! | `B2bCustomerInput` | `pos_engine::commands::invoice::B2bCustomerInput` | invoice | save_b2b_customer |
//! | `Customer` | `pos_db::queries::invoicing::Customer` | invoice | save_b2b_customer, search_b2b_customers; inside CustomerLookup |
//! | `CustomerLookup` | `pos_engine::commands::invoice::CustomerLookup` | invoice | lookup_b2b_customer |
//! | `Delivery` | `pos_db::queries::invoicing::Delivery` | invoice | list_peppol_deliveries (inside PeppolDeliveries) |
//! | `InvoicePreview` | `pos_engine::commands::invoice::InvoicePreview` | invoice | invoice_preview |
//! | `InvoiceResult` | `pos_engine::commands::invoice::InvoiceResult` | invoice | sign_invoice_fiscal |
//! | `InvoiceSummary` | `pos_engine::commands::invoice::InvoiceSummary` | invoice | list_invoices |
//! | `InvoiceableSale` | `pos_engine::commands::invoice::InvoiceableSale` | invoice | list_invoiceable_sales, invoice_preview |
//! | `PeppolDeliveries` | `pos_engine::commands::invoice::PeppolDeliveries` | invoice | list_peppol_deliveries |
//! | `PreviewLine` | `pos_engine::commands::invoice::PreviewLine` | invoice | invoice_preview (inside InvoicePreview) |
//! | `PreviewVat` | `pos_engine::commands::invoice::PreviewVat` | invoice | invoice_preview (inside InvoicePreview) |
//! | `AdminAllergens` | `pos_engine::commands::menu_admin::AdminAllergens` | menu_admin | inside MenuAdmin |
//! | `AdminCategory` | `pos_db::queries::menu_admin::AdminCategory` | menu_admin | menu_save_category; inside MenuAdmin |
//! | `AdminGroup` | `pos_db::queries::menu_admin::AdminGroup` | menu_admin | menu_save_modifier_group; inside MenuAdmin |
//! | `AdminOption` | `pos_db::queries::menu_admin::AdminOption` | menu_admin | menu_save_modifier; inside MenuAdmin |
//! | `AdminProduct` | `pos_db::queries::menu_admin::AdminProduct` | menu_admin | menu_save_product; inside MenuAdmin |
//! | `MenuAdmin` | `pos_engine::commands::menu_admin::MenuAdmin` | menu_admin | menu_admin_get; inside MenuSaved |
//! | `MenuChange` | `pos_engine::commands::menu_admin::MenuChange` | menu_admin | list_menu_changes |
//! | `MenuSaved` | `pos_engine::commands::menu_admin::MenuSaved` | menu_admin | menu_save_category, menu_save_product, menu_save_modifier_group (+1 commands) |
//! | `SaveCategoryInput` | `pos_engine::commands::menu_admin::SaveCategoryInput` | menu_admin | menu_save_category |
//! | `SaveModifierGroupInput` | `pos_engine::commands::menu_admin::SaveModifierGroupInput` | menu_admin | menu_save_modifier_group |
//! | `SaveModifierInput` | `pos_engine::commands::menu_admin::SaveModifierInput` | menu_admin | menu_save_modifier |
//! | `SaveProductInput` | `pos_engine::commands::menu_admin::SaveProductInput` | menu_admin | menu_save_product |
//! | `AcceptRequest` | `pos_engine::commands::webshop::AcceptRequest` | hubrise | webshop_accept_order |
//! | `AcceptResult` | `pos_engine::commands::webshop::AcceptResult` | hubrise | webshop_accept_order |
//! | `Attention` | `pos_hubrise::webshop::Attention` | hubrise | hubrise_list_webshop_orders |
//! | `Backlog` | `pos_hubrise::outbox::Backlog` | hubrise | online_orders_status |
//! | `Channel` | `pos_hubrise::webshop::Channel` | hubrise | hubrise_list_channels, hubrise_set_channel |
//! | `HandoverRequest` | `pos_engine::commands::webshop::HandoverRequest` | hubrise | webshop_handover_order |
//! | `LineDiscount` | `pos_hubrise::webshop::LineDiscount` | hubrise | hubrise_list_webshop_orders |
//! | `LineKind` | `pos_hubrise::webshop::LineKind` | hubrise | hubrise_list_webshop_orders |
//! | `CatalogExportOutcome` | `pos_engine::commands::hubrise::CatalogExportOutcome` | hubrise | export_catalog |
//! | `CatalogIssue` | `pos_pili_api::types::CatalogIssue` | hubrise | export_catalog (inside CatalogExportOutcome) |
//! | `CatalogSyncOutcome` | `pos_engine::commands::menu_sync::CatalogSyncOutcome` | menu_sync | sync_catalog_now |
//! | `CatalogSyncStatus` | `pos_engine::commands::menu_sync::CatalogSyncStatus` | menu_sync | catalog_sync_status |
//! | `OnlineOrdersStatus` | `pos_engine::commands::hubrise::OnlineOrdersStatus` | hubrise | online_orders_status |
//! | `RefusedChange` | `pos_pili_api::catalog_status::RefusedChange` | menu_sync | catalog_sync_status (inside CatalogSyncStatus) |
//! | `WaitingEntry` | `pos_pili_api::catalog_status::WaitingEntry` | menu_sync | catalog_sync_status (inside CatalogSyncStatus) |
//! | `PublishState` | `pos_pili_api::catalog_publish::PublishState` | menu_sync | sync_catalog_now, catalog_sync_status, export_catalog (inside their results) |
//! | `PatchStatusRequest` | `pos_engine::commands::hubrise::PatchStatusRequest` | hubrise | hubrise_patch_order_status |
//! | `PiliApiHealth` | `pos_pili_api::sync_state::Health` | hubrise | online_orders_status (inside OnlineOrdersStatus) |
//! | `CancelRequest` | `pos_engine::commands::webshop::CancelRequest` | hubrise | webshop_cancel_order |
//! | `RefundRequest` | `pos_engine::commands::webshop::RefundRequest` | hubrise | webshop_refund_order |
//! | `ResolvedLine` | `pos_hubrise::webshop::ResolvedLine` | hubrise | hubrise_list_webshop_orders |
//! | `SetConfirmedTimeRequest` | `pos_engine::commands::hubrise::SetConfirmedTimeRequest` | hubrise | hubrise_set_confirmed_time |
//! | `AcceptChoices` | `pos_engine::commands::online_times::AcceptChoices` | hubrise | hubrise_list_webshop_orders (inside WebshopOrderSummary) |
//! | `AcceptFrom` | `pos_engine::commands::online_times::AcceptFrom` | hubrise | hubrise_list_webshop_orders (inside AcceptChoices) |
//! | `ExtraLabel` | `pos_hubrise::pili_fields::ExtraLabel` | hubrise | hubrise_list_webshop_orders (inside WebshopOrderSummary) |
//! | `Warning` | `pos_hubrise::webshop::Warning` | hubrise | hubrise_list_webshop_orders |
//! | `WebshopOption` | `pos_engine::commands::online_options::WebshopOption` | hubrise | hubrise_list_webshop_orders (inside WebshopOrderItem) |
//! | `WebshopOrderItem` | `pos_engine::commands::hubrise::WebshopOrderItem` | hubrise | hubrise_list_webshop_orders |
//! | `WebshopOrderSummary` | `pos_engine::commands::hubrise::WebshopOrderSummary` | hubrise | hubrise_list_webshop_orders |
//! | `WebshopState` | `pos_hubrise::webshop::WebshopState` | hubrise | hubrise_list_webshop_orders |

//! The FFI records (`#[derive(uniffi::Record)]`), one file per domain, mirroring the engine's serde
//! shapes; `convert::out` and `convert::inp` move values between the two.

pub mod alerts;
pub mod allergens;
pub mod auth;
pub mod badges;
pub mod cash_position;
pub mod checkout;
pub mod common;
pub mod eft;
pub mod export;
pub mod favourites;
pub mod fdm_token;
pub mod forgotten_shifts;
pub mod gift_vouchers;
pub mod hubrise;
pub mod invoice;
pub mod menu_admin;
pub mod network_devices;
pub mod open_day;
pub mod orders;
pub mod quick_notes;
pub mod reports;
pub mod scale;
pub mod service_settings;
pub mod slip_printers;
pub mod staff_switch;
pub mod takeaway;
