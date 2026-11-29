#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use certtally_storage::app_data::AppDataPaths;
use tauri::utils::config::{AppDirectoriesOverride, AppDirectoryOverrides};
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};

mod activity_commands;
mod certification_commands;
mod online_templates;
mod renewal_commands;
mod template_commands;
mod workspace_commands;

mod legacy_transfer_commands;
mod m4_commands;
mod maintenance_commands;
mod report_commands;
mod report_tools_commands;

mod draft_evidence;
mod evidence_review_commands;

mod evidence_recovery_commands;

mod release_updates;

mod claims_commands;
mod cpe_commands;

mod credential_route_commands;
mod requirements_commands;

fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    #[cfg(windows)]
    if args.len() == 1 && args[0] == "--internal-windows-update" {
        release_updates::run_windows_update_helper();
        return;
    }
    if args.len() == 1 && args[0] == "--version" {
        println!("CertTally {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    if args.len() == 1 && args[0] == "--help" {
        println!("CertTally\nUsage: certtally [--help | --version]\nWithout arguments, opens the desktop application.");
        return;
    }
    if !args.is_empty() {
        eprintln!("Unsupported arguments. Use --help.");
        std::process::exit(2);
    }
    let mut context = tauri::generate_context!();
    let (paths, locks) = match AppDataPaths::resolve()
        .and_then(|paths| paths.prepare().map(|locks| (paths, locks)))
    {
        Ok(data) => data,
        Err(error) => show_startup_error(context, error),
    };
    context.config_mut().app.app_directories_override =
        Some(AppDirectoriesOverride::Directories(AppDirectoryOverrides {
            data: Some(paths.current().to_path_buf()),
            ..Default::default()
        }));
    let result = tauri::Builder::default()
        .manage(locks)
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            release_updates::check_update,
            release_updates::verify_update_file,
            release_updates::download_update,
            release_updates::appimage_install_target,
            release_updates::install_appimage_update,
            release_updates::windows_install_target,
            release_updates::install_windows_update,
            release_updates::open_release_page,
            m4_commands::fee_list,
            m4_commands::fee_save,
            m4_commands::fee_delete,
            m4_commands::payment_save,
            m4_commands::payment_delete,
            m4_commands::evidence_list,
            draft_evidence::draft_evidence_pick,
            draft_evidence::draft_evidence_discard,
            evidence_review_commands::evidence_attach_batch,
            evidence_review_commands::evidence_open_directory,
            evidence_review_commands::evidence_review_page,
            evidence_recovery_commands::evidence_recover,
            evidence_recovery_commands::evidence_orphan_review,
            m4_commands::evidence_attach,
            m4_commands::evidence_update,
            m4_commands::evidence_verify,
            m4_commands::evidence_open,
            m4_commands::evidence_export,
            m4_commands::evidence_delete,
            m4_commands::backup_create,
            m4_commands::backup_restore,
            maintenance_commands::workspace_copy,
            maintenance_commands::catalogue_backup,
            maintenance_commands::catalogue_restore,
            maintenance_commands::legacy_preview,
            maintenance_commands::legacy_import,
            legacy_transfer_commands::legacy_import_extended,
            legacy_transfer_commands::legacy_allocation_export,
            legacy_transfer_commands::workspace_json_export,
            maintenance_commands::fee_suggestions,
            maintenance_commands::fee_schedule_save,
            report_commands::report_snapshot,
            report_commands::report_export,
            report_commands::demo_create,
            report_tools_commands::report_filtered,
            report_tools_commands::report_filtered_export,
            report_tools_commands::activity_transfer_pick,
            report_tools_commands::activity_transfer_import,
            report_tools_commands::activity_transfer_export,
            cpe_commands::cycle_credit_preview,
            claims_commands::cycle_claim_list,
            claims_commands::cycle_claim_change,
            requirements_commands::cycle_requirements_report,
            requirements_commands::cycle_category_change,
            credential_route_commands::credential_award_get,
            credential_route_commands::credential_award_change,
            credential_route_commands::cycle_routes_list,
            credential_route_commands::cycle_routes_change,
            workspace_commands::list_workspaces,
            workspace_commands::storage_info,
            workspace_commands::create_workspace,
            workspace_commands::rename_workspace,
            workspace_commands::workspace_profiles,
            workspace_commands::workspace_set_archived,
            maintenance_commands::workspace_remove_archived,
            maintenance_commands::workspace_archived_backup,
            maintenance_commands::workspace_removal_residues,
            template_commands::template_list,
            template_commands::template_revisions,
            template_commands::template_get,
            template_commands::template_pick,
            template_commands::template_import,
            template_commands::template_export,
            online_templates::online_template_list,
            online_templates::online_template_preview,
            online_templates::bundled_template_pack,
            certification_commands::certification_templates,
            certification_commands::certification_list,
            certification_commands::certification_categories,
            certification_commands::certification_snapshot,
            certification_commands::certification_create,
            certification_commands::certification_update,
            certification_commands::certification_delete,
            activity_commands::activity_templates,
            activity_commands::activity_list,
            activity_commands::activity_create,
            activity_commands::activity_update,
            activity_commands::activity_delete,
            activity_commands::category_create,
            activity_commands::category_rename,
            activity_commands::category_delete,
            renewal_commands::renewal_list,
            renewal_commands::renewal_record_cycle,
            renewal_commands::renewal_corrections,
            renewal_commands::renewal_correct_dates,
            renewal_commands::renewal_void_cycle,
            renewal_commands::renewal_record_event
        ])
        .run(context);
    if let Err(error) = result {
        eprintln!("CertTally: {error}");
        std::process::exit(1);
    }
}

fn show_startup_error(mut context: tauri::Context<tauri::Wry>, error: String) -> ! {
    eprintln!("CertTally: {error}");
    context.config_mut().app.windows.clear();
    let _ = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(move |app| {
            let handle = app.handle().clone();
            app.dialog()
                .message(error)
                .kind(MessageDialogKind::Error)
                .show(move |_| handle.exit(1));
            Ok(())
        })
        .run(context);
    std::process::exit(1);
}
