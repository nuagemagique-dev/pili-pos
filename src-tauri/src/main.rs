#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

// The Tauri-bound modules live in `lib.rs`; the fiscal core is the
// `pos-engine` crate.
use pili_pos::events::TauriEventSink;
use pili_pos::{cli, health, ipc, paths};
use pos_engine::commands::support::SupportProgram;
use pos_engine::engine::{
    ALLOW_NEWER_DB_ENV, Engine, EngineConfig, EnginePaths, EngineTimers, allow_newer_db_from,
    config_source_from,
};
use pos_engine::install;
use pos_engine::{HttpTls, SoftwareIdentity};

use std::sync::{Arc, PoisonError};

// Every shipped build has the HubRise integration (switched on or off
// per installation); the handler lists below assume it.
#[cfg(not(feature = "hubrise"))]
compile_error!("pili-pos is built with feature `hubrise` (`cert` includes it)");

fn main() {
    // Offline commands (image build, install scripts) run before any
    // logging or UI setup and exit.
    let args: Vec<String> = std::env::args().skip(1).collect();
    match cli::parse(&args) {
        Ok(cli::Command::RunUi) => {}
        Ok(cli::Command::Version) => {
            println!("pili-pos {}", env!("CARGO_PKG_VERSION"));
            return;
        }
        Ok(cli::Command::CheckConfig) => {
            let problems = install::check_config(
                std::env::var("PILI_POS_CONFIG").ok().as_deref(),
                std::path::Path::new(paths::PRODUCTION_CONFIG),
            );
            if problems.is_empty() {
                println!("configuration OK");
                return;
            }
            for problem in &problems {
                eprintln!("{problem}");
            }
            std::process::exit(1);
        }
        Ok(cli::Command::InitDb { seed }) => {
            let db_path = paths::db_path();
            match install::init_db(&db_path, seed.as_deref()) {
                Ok(()) => {
                    println!("database ready: {}", db_path.display());
                    return;
                }
                Err(e) => {
                    eprintln!("pili-pos --init-db: {e:#}");
                    std::process::exit(1);
                }
            }
        }
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    }

    // Development only: load a .env file (if present) BEFORE anything
    // reads env vars. A release build never reads one: the installation's
    // settings come from pos.json and the unit's environment (systemd),
    // and a stray .env must not change what the fiscal shell runs with.
    #[cfg(debug_assertions)]
    dotenvy::dotenv().ok();

    // Structured logging - daily-rotated log file + stderr for dev.
    // Must be initialized BEFORE anything that calls tracing macros.
    let logs_dir = paths::logs_dir();
    std::fs::create_dir_all(&logs_dir).ok();
    let file_appender = tracing_appender::rolling::daily(&logs_dir, "pos.log");
    let (non_blocking, _guard) = tracing_appender::non_blocking(file_appender);
    tracing_subscriber::fmt()
        .with_writer(non_blocking)
        .with_ansi(false)
        .with_target(true)
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();
    tracing::info!("pili-pos starting");

    // The engine's events reach the webview through this sink; the
    // handle is set in `setup`, before the background loops start.
    let sink = Arc::new(TauriEventSink::new());

    let engine = Engine::open(EngineConfig {
        paths: EnginePaths::under(paths::data_dir()),
        config: config_source_from(
            std::env::var("PILI_POS_CONFIG").ok().as_deref(),
            std::path::Path::new(paths::PRODUCTION_CONFIG),
        ),
        events: sink.clone(),
        timers: EngineTimers::default(),
        // The version string the FDM and the tickets carry.
        identity: SoftwareIdentity::new(concat!("pili-pos/", env!("CARGO_PKG_VERSION")))
            .unwrap_or_else(|e| fatal("software identity", &e)),
        http_tls: HttpTls::Platform,
        // The pos.json value: the Linux kiosk has no override.
        device_id_override: None,
        support_program: paths::support_program().map(SupportProgram::Process),
        // The technician's override after a rollback to an older binary
        // (deploy/UPDATE-STRATEGY.md, "Rollback"): only the exact value
        // "1" opens a database a newer build migrated; the engine logs it.
        allow_newer_db: allow_newer_db_from(std::env::var_os(ALLOW_NEWER_DB_ENV).as_deref()),
    })
    .unwrap_or_else(|e| fatal("Failed to initialize app state", &e));

    // Handles the health listener and the window need, taken BEFORE the
    // engine is moved into Tauri's managed state.
    let health_db = engine.poller_db.clone();
    let health_cancel = engine.shutdown_token.clone();

    let builder = tauri::Builder::default()
        .manage(engine)
        .setup(move |app| {
            use tauri::Manager;

            sink.set_handle(app.handle().clone());

            // Kiosk (deploy/pili-pos.service sets PILI_KIOSK=1): no
            // title bar, so no close or minimise button on the
            // touchscreen. tao draws its own header bar, so Cage's
            // server-side decoration flag cannot remove it. Development
            // keeps a normal window.
            if std::env::var_os("PILI_KIOSK").is_some()
                && let Some(window) = app.get_webview_window("main")
            {
                if let Err(e) = window.set_decorations(false) {
                    tracing::warn!(%e, "kiosk: could not remove the title bar");
                }
                if let Err(e) = window.set_fullscreen(true) {
                    tracing::warn!(%e, "kiosk: could not go fullscreen");
                }
            }

            // The automatic Z, the mail outbox and the HubRise workers
            // run in the engine (`pos_engine::background`), on Tauri's
            // runtime; their events come back through the sink above.
            app.state::<Engine>()
                .start_background(tauri::async_runtime::handle().inner());

            // Healthcheck: tiny HTTP server on localhost:9999 so
            // tsb-dashboard or a cron can verify the POS is alive.
            // Returns 200 + JSON with uptime info. Gracefully shuts
            // down with the same CancellationToken as the other workers.
            let start_time = std::time::Instant::now();
            tauri::async_runtime::spawn(async move {
                let listener = match tokio::net::TcpListener::bind("127.0.0.1:9999").await {
                    Ok(l) => l,
                    Err(e) => {
                        tracing::warn!(%e, "healthcheck: failed to bind :9999");
                        return;
                    }
                };
                tracing::info!("healthcheck listening on http://127.0.0.1:9999/health");
                // Each connection on its own task, at most MAX_CONNECTIONS at
                // once, each one given up after CONNECTION_TIMEOUT: a client
                // that never reads or a database that does not answer never
                // holds the listener.
                let slots = Arc::new(tokio::sync::Semaphore::new(health::MAX_CONNECTIONS));
                loop {
                    let accept = tokio::select! {
                        _ = health_cancel.cancelled() => return,
                        accept = listener.accept() => accept,
                    };
                    let Ok((mut stream, _)) = accept else { continue };
                    let Ok(slot) = Arc::clone(&slots).try_acquire_owned() else {
                        tracing::warn!("healthcheck: too many connections, one closed");
                        continue;
                    };
                    let uptime_secs = start_time.elapsed().as_secs();
                    let db = Arc::clone(&health_db);
                    tauri::async_runtime::spawn(async move {
                        let _slot = slot;
                        // The query takes the connection's mutex and
                        // touches the disk: not on an async worker.
                        let outbox_pending = async move {
                            let count = tauri::async_runtime::spawn_blocking(move || {
                                // A poisoned lock still holds a usable
                                // connection; the count below decides.
                                let db = db.lock().unwrap_or_else(PoisonError::into_inner);
                                db.query_row(
                                    "SELECT COUNT(*) FROM hubrise_outbox WHERE sent_at IS NULL AND parked_at IS NULL",
                                    [], |r| r.get::<_, i64>(0),
                                ).map_err(|e| e.to_string())
                            })
                            .await
                            .unwrap_or_else(|e| Err(e.to_string()));
                            if let Err(e) = &count {
                                tracing::warn!(%e, "healthcheck: database not answering");
                            }
                            count.ok()
                        };
                        if !health::answer(
                            &mut stream,
                            uptime_secs,
                            outbox_pending,
                            health::CONNECTION_TIMEOUT,
                        )
                        .await
                        {
                            tracing::warn!("healthcheck: connection given up after its timeout");
                        }
                    });
                }
            });

            Ok(())
        })
        .on_window_event(move |window, event| {
            if matches!(event, tauri::WindowEvent::CloseRequested { .. }) {
                use tauri::Manager;
                window.app_handle().state::<Engine>().shutdown();
            }
        });

    // One handler list for every build: HubRise and invoicing are always
    // compiled in; whether they run is the installation's switch.
    let builder = builder.invoke_handler(tauri::generate_handler![
        // Menu
        ipc::menu::get_categories,
        ipc::menu::get_menu_items,
        ipc::menu::list_sold_out,
        ipc::menu::set_sold_out,
        ipc::menu::clear_sold_out,
        // Orders
        ipc::order::create_order,
        ipc::order::add_order_line,
        ipc::order::remove_order_line,
        ipc::order::update_order_line_quantity,
        ipc::order::set_line_note,
        ipc::order::get_order,
        ipc::order::list_order_lines,
        ipc::order::list_open_orders,
        // Auth
        ipc::auth::login,
        ipc::auth::login_with_new_pin,
        ipc::auth::list_users,
        ipc::auth::create_user,
        ipc::auth::set_pin,
        ipc::auth::get_current_user,
        ipc::auth::logout,
        ipc::auth::deactivate_user,
        ipc::auth::confirm_manager,
        // Checkout
        ipc::checkout::checkout,
        ipc::unpaid::close_unpaid,
        ipc::eft::eft_pay,
        ipc::eft::eft_abort,
        ipc::eft::eft_check,
        ipc::eft::list_eft_payments,
        ipc::eft::check_payment_terminal,
        ipc::eft::list_unsettled_card_payments,
        ipc::eft::eft_resolve_by_hand,
        ipc::checkout::check_fdm_status,
        ipc::fdm_monitor::fdm_health,
        ipc::fdm_monitor::fdm_check_now,
        // Ticket delivery (paper / email)
        ipc::delivery::check_mail_status,
        ipc::delivery::list_ticket_deliveries,
        ipc::delivery::print_missing_original,
        // Nightly export
        ipc::export::export_status,
        ipc::export::export_run_now,
        // Print
        ipc::print::check_printer,
        ipc::print::check_kitchen_printer,
        ipc::print::print_webshop_kitchen,
        ipc::print::print_webshop_customer,
        // Session
        ipc::session::set_active_order,
        ipc::session::leave_order,
        ipc::session::lock_session,
        ipc::session::user_activity,
        // Settings
        ipc::settings::get_settings,
        ipc::settings::set_training_mode,
        // Owner alerts (Telegram)
        ipc::alerts::get_owner_alerts,
        ipc::alerts::set_owner_alerts,
        ipc::alerts::send_test_alert,
        ipc::alerts::list_owner_alert_log,
        // Allergens
        ipc::allergens::list_allergens,
        ipc::allergens::get_allergen_sheet,
        ipc::allergens::print_allergen_sheet,
        ipc::allergens::set_allergens,
        ipc::favourites::get_favourites_settings,
        ipc::favourites::set_favourites_settings,
        ipc::favourites::set_favourite,
        ipc::favourites::list_favourites,
        ipc::kitchen_printing::get_kitchen_printing,
        ipc::kitchen_printing::set_kitchen_printing,
        ipc::fdm_token::get_fdm_token_state,
        ipc::fdm_token::set_fdm_token,
        ipc::quick_notes::get_quick_notes,
        ipc::quick_notes::set_quick_notes,
        ipc::cash_position::get_cash_position,
        ipc::open_day::get_open_day,
        ipc::forgotten_shifts::get_forgotten_shift,
        ipc::forgotten_shifts::close_forgotten_shift,
        ipc::forgotten_shifts::list_forgotten_shifts,
        ipc::forgotten_shifts::set_shift_left_at,
        ipc::service_settings::get_service_settings,
        ipc::service_settings::set_service_settings,
        ipc::network_devices::get_network_devices,
        ipc::network_devices::use_network_device,
        ipc::network_devices::search_network_devices,
        ipc::slip_printers::get_slip_printers,
        ipc::slip_printers::set_slip_printers,
        ipc::slip_printers::check_slip_printers,
        ipc::slip_printers::list_failed_slips,
        ipc::slip_printers::reprint_failed_slip,
        ipc::slip_printers::dismiss_failed_slip,
        ipc::staff_switch::get_staff_switch,
        ipc::staff_switch::set_staff_switch,
        ipc::staff_switch::switch_user,
        ipc::takeaway::get_takeaway_numbering,
        ipc::takeaway::set_takeaway_numbering,
        ipc::takeaway::get_takeaway_tag,
        ipc::takeaway::set_takeaway_customer,
        ipc::takeaway::set_takeaway_pickup,
        ipc::gift_vouchers::get_gift_voucher_settings,
        ipc::gift_vouchers::set_gift_voucher_settings,
        ipc::gift_vouchers::add_gift_voucher_line,
        ipc::gift_vouchers::lookup_gift_voucher,
        ipc::gift_vouchers::list_gift_vouchers,
        ipc::gift_vouchers::print_gift_voucher,
        // Tables
        ipc::tables::list_tables,
        ipc::tables::get_table_plan,
        ipc::tables::set_table_plan,
        ipc::tables::get_order_covers,
        ipc::tables::set_order_covers,
        ipc::order::list_cart_lines,
        ipc::social::list_open_shifts,
        ipc::tables::list_open_takeaways,
        ipc::tables::sign_table_order,
        ipc::tables::sign_pre_bill,
        ipc::tables::transfer_table,
        ipc::bill_split::start_bill_split,
        ipc::bill_split::cancel_bill_split,
        ipc::bill_split::get_open_bill_split,
        // Reports
        ipc::report::generate_x_report,
        ipc::report::generate_user_x_report,
        ipc::report::generate_z_report,
        ipc::report::list_z_reports,
        ipc::report::needs_z_report,
        ipc::report::backup_database,
        ipc::report::sales_report,
        ipc::report::print_sales_report,
        // Copy
        ipc::copy::copy_ticket,
        ipc::copy::list_fiscal_events,
        ipc::copy::list_copyable_tickets,
        ipc::support::remote_support_status,
        ipc::support::remote_support_running,
        ipc::support::start_remote_support,
        ipc::support::stop_remote_support,
        // Signing recovery (a request the FDM keeps refusing)
        ipc::signing::close_refused_sign_request,
        // Refund
        ipc::refund::list_refundable_events,
        ipc::refund::find_ticket_by_number,
        ipc::refund::refund_preview,
        ipc::refund::refund_checkout,
        // Social (Event S - ONSS clock in/out)
        ipc::social::work_in,
        ipc::social::work_out,
        ipc::social::clock_in_employee,
        ipc::social::clock_out_employee,
        ipc::social::end_shift,
        // Staff badges (reader setting, enrolment, scans)
        ipc::badges::get_badge_settings,
        ipc::badges::set_badge_settings,
        ipc::badges::list_badges,
        ipc::badges::link_badge,
        ipc::badges::revoke_badge,
        ipc::badges::badge_tap,
        ipc::scale::get_scale_status,
        ipc::scale::scale_start_weighing,
        ipc::scale::scale_cancel_weighing,
        // Financial (Event F - cash in/out, drawer)
        ipc::financial::money_in_out,
        ipc::financial::open_drawer_fiscal,
        ipc::financial::list_sale_payments,
        ipc::financial::correct_payment,
        // HubRise
        ipc::hubrise::hubrise_list_webshop_orders,
        ipc::hubrise::hubrise_patch_order_status,
        ipc::hubrise::hubrise_set_confirmed_time,
        ipc::hubrise::online_orders_status,
        ipc::hubrise::pull_online_orders,
        ipc::hubrise::export_catalog,
        ipc::hubrise::sync_catalog_now,
        ipc::hubrise::catalog_sync_status,
        ipc::hubrise::hubrise_list_channels,
        ipc::hubrise::hubrise_set_channel,
        ipc::menu_admin::menu_admin_get,
        ipc::menu_admin::menu_save_category,
        ipc::menu_admin::menu_save_product,
        ipc::menu_admin::menu_save_modifier_group,
        ipc::menu_admin::menu_save_modifier,
        ipc::menu_admin::list_menu_changes,
        ipc::modifiers::get_item_modifiers,
        ipc::modifiers::add_order_line_with_modifiers,
        ipc::modifiers::change_line_modifiers,
        ipc::discount::apply_discount,
        ipc::discount::remove_discount,
        ipc::webshop::webshop_accept_order,
        ipc::webshop::webshop_handover_order,
        ipc::webshop::webshop_reject_order,
        ipc::webshop::webshop_cancel_order,
        ipc::webshop::webshop_refund_order,
        ipc::webshop::webshop_complete_order,
        ipc::webshop::webshop_close_cancelled_order,
        ipc::integrations::get_integrations,
        ipc::integrations::set_hubrise_enabled,
        // B2B invoices (event I) and the Peppol delivery queue
        ipc::invoice::list_invoiceable_sales,
        ipc::invoice::invoice_preview,
        ipc::invoice::lookup_b2b_customer,
        ipc::invoice::search_b2b_customers,
        ipc::invoice::save_b2b_customer,
        ipc::invoice::sign_invoice_fiscal,
        ipc::invoice::list_invoices,
        ipc::invoice::list_peppol_deliveries,
        ipc::invoice::retry_peppol_delivery,
    ]);

    if let Err(e) = builder.run(tauri::generate_context!()) {
        fatal("error while running tauri application", &e);
    }
}

/// A start-up failure the shell cannot continue from: log the whole cause
/// chain to `pos.log` (the kiosk has no terminal to read a panic message
/// from), then stop. The panic unwinds `main`, so the log writer's guard
/// flushes the line first.
fn fatal(what: &str, error: &dyn std::fmt::Display) -> ! {
    tracing::error!("{what}: {error:#}");
    panic!("{what}: {error:#}");
}
