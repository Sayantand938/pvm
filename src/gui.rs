//! The desktop interface, compiled into the same `pvm` binary.
//!
//! `pvm` with no arguments opens this window; `pvm <command>` is the CLI. Every
//! Tauri command below is a one-line adapter over [`pvm_engine::Engine`]: there
//! is no cryptography, no file format, no locking and no account logic here.

/// Open the window, or explain that this build has no desktop interface.
pub fn launch() {
    #[cfg(feature = "gui")]
    imp::run();

    #[cfg(not(feature = "gui"))]
    {
        eprintln!(
            "pvm: this build has no desktop interface (built with --no-default-features); \
             run 'pvm --help' for the CLI"
        );
        std::process::exit(2);
    }
}

#[cfg(feature = "gui")]
mod imp {
    use tauri::State;

    use pvm_engine::{
        AppInfo, CopyResult, Engine, EntryDto, EntryInput, EntrySummary, GenerateOptions,
        GeneratedPassword, TotpCode,
    };

    type CmdResult<T> = std::result::Result<T, String>;

    /// Interface-facing errors are sentences; the engine keeps them lowercase for
    /// the CLI and for logs.
    fn fail(error: pvm_engine::Error) -> String {
        error.sentence()
    }

    #[tauri::command]
    fn app_info(account_id: Option<String>, engine: State<'_, Engine>) -> CmdResult<AppInfo> {
        engine.app_info(account_id.as_deref()).map_err(fail)
    }

    #[tauri::command]
    fn list_accounts(engine: State<'_, Engine>) -> CmdResult<Vec<pvm_engine::AccountSummary>> {
        engine.list_accounts().map_err(fail)
    }

    #[tauri::command]
    fn create_account(
        identifier: String,
        password: String,
        engine: State<'_, Engine>,
    ) -> CmdResult<AppInfo> {
        engine.create_account(&identifier, &password).map_err(fail)
    }

    #[tauri::command]
    fn init_vault(
        password: String,
        account_id: Option<String>,
        engine: State<'_, Engine>,
    ) -> CmdResult<AppInfo> {
        engine
            .init_vault(&password, account_id.as_deref())
            .map_err(fail)
    }

    #[tauri::command]
    fn unlock_vault(
        password: String,
        account_id: Option<String>,
        engine: State<'_, Engine>,
    ) -> CmdResult<Vec<EntrySummary>> {
        engine
            .unlock(&password, account_id.as_deref())
            .map_err(fail)
    }

    #[tauri::command]
    fn lock_vault(engine: State<'_, Engine>) -> CmdResult<()> {
        engine.lock().map_err(fail)
    }

    #[tauri::command]
    fn list_entries(engine: State<'_, Engine>) -> CmdResult<Vec<EntrySummary>> {
        engine.list_entries().map_err(fail)
    }

    #[tauri::command]
    fn get_entry(name: String, engine: State<'_, Engine>) -> CmdResult<EntryDto> {
        engine.get_entry(&name).map_err(fail)
    }

    #[tauri::command]
    fn save_entry(input: EntryInput, engine: State<'_, Engine>) -> CmdResult<EntryDto> {
        engine.save_entry(input).map_err(fail)
    }

    #[tauri::command]
    fn delete_entry(name: String, engine: State<'_, Engine>) -> CmdResult<()> {
        engine.delete_entry(&name).map_err(fail)
    }

    #[tauri::command]
    fn change_master_password(
        current: String,
        new: String,
        engine: State<'_, Engine>,
    ) -> CmdResult<()> {
        engine.change_master_password(&current, &new).map_err(fail)
    }

    #[tauri::command]
    fn generate_password(
        length: usize,
        symbols: bool,
        avoid_ambiguous: bool,
    ) -> CmdResult<GeneratedPassword> {
        pvm_engine::generate_password(GenerateOptions {
            length,
            symbols,
            avoid_ambiguous,
        })
        .map_err(fail)
    }

    #[tauri::command]
    fn totp_for(name: String, engine: State<'_, Engine>) -> CmdResult<TotpCode> {
        engine.totp_for(&name).map_err(fail)
    }

    #[tauri::command]
    fn copy_field(
        name: String,
        field: String,
        clear_after: Option<u64>,
        engine: State<'_, Engine>,
    ) -> CmdResult<CopyResult> {
        engine.copy_field(&name, &field, clear_after).map_err(fail)
    }

    #[tauri::command]
    fn copy_text(text: String, clear_after: Option<u64>) -> CmdResult<CopyResult> {
        pvm_engine::copy_text(&text, clear_after).map_err(fail)
    }

    #[tauri::command]
    fn open_url(url: String) -> CmdResult<()> {
        pvm_engine::launcher::open(&url).map_err(fail)
    }

    #[cfg_attr(mobile, tauri::mobile_entry_point)]
    pub fn run() {
        let builder = tauri::Builder::default().manage(Engine::from_environment());

        // Development-only bridge for the Tauri MCP server. Localhost only, and
        // never registered in release builds.
        #[cfg(debug_assertions)]
        let builder = builder.plugin(
            tauri_plugin_mcp_bridge::Builder::new()
                .bind_address("127.0.0.1")
                .build(),
        );

        builder
            .invoke_handler(tauri::generate_handler![
                app_info,
                list_accounts,
                create_account,
                init_vault,
                unlock_vault,
                lock_vault,
                list_entries,
                get_entry,
                save_entry,
                delete_entry,
                change_master_password,
                generate_password,
                totp_for,
                copy_field,
                copy_text,
                open_url,
            ])
            .run(tauri::generate_context!())
            .expect("error while running pvm");
    }
}
