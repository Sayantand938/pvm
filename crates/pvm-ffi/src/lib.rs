//! `pvm-ffi`: one stable C ABI over the pvm engine.
//!
//! The ABI is deliberately tiny — create an engine, send it a JSON request,
//! free the JSON reply — so a C#, Dart/Flutter, Python or Go shell can drive the
//! same engine the Rust CLI and the Tauri app use, without binding generators or
//! a symbol per use case.
//!
//! ```text
//! pvm_engine *engine = pvm_engine_new("/home/me/.local/share/pvm", NULL);
//! char *reply = pvm_call(engine, "{\"op\":\"list_accounts\"}");
//! printf("%s\n", reply);
//! pvm_free_string(reply);
//! pvm_engine_free(engine);
//! ```
//!
//! Request:  `{"op": "...", ...named args...}`
//! Response: `{"ok": true, "data": ...}` or
//!           `{"ok": false, "error": {"kind": "...", "message": "..."}}`
//!
//! The payload types are exactly the engine's `camelCase` DTOs, so the JSON a
//! C ABI caller parses is the same JSON the Tauri front end receives.

use std::ffi::{CStr, CString, c_char};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::ptr;

use pvm_engine::{Engine, EngineConfig, Error};
use serde::Serialize;
use serde_json::{Value, json};
use zeroize::Zeroizing;

/// Bumped whenever the request/response contract changes incompatibly.
const ABI_VERSION: &[u8] = b"1\0";
static VERSION: &[u8] = concat!(env!("CARGO_PKG_VERSION"), "\0").as_bytes();

/// Opaque handle owned by the caller.
#[repr(C)]
pub struct PvmEngine {
    engine: Engine,
}

#[unsafe(no_mangle)]
pub extern "C" fn pvm_abi_version() -> *const c_char {
    ABI_VERSION.as_ptr().cast()
}

#[unsafe(no_mangle)]
pub extern "C" fn pvm_version() -> *const c_char {
    VERSION.as_ptr().cast()
}

/// Create an engine.
///
/// `base_dir` may be NULL to use the platform data directory. `explicit_vault`
/// may be NULL; passing a path disables account profiles, exactly like setting
/// `PVM_VAULT`. Returns NULL only if the arguments are not valid UTF-8.
///
/// # Safety
/// Both pointers must be NULL or valid NUL-terminated strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pvm_engine_new(
    base_dir: *const c_char,
    explicit_vault: *const c_char,
) -> *mut PvmEngine {
    let base = match unsafe { read_string(base_dir) } {
        Ok(value) => value,
        Err(()) => return ptr::null_mut(),
    };
    let explicit = match unsafe { read_string(explicit_vault) } {
        Ok(value) => value,
        Err(()) => return ptr::null_mut(),
    };

    // Deliberately no environment inheritance: an embedding application passes
    // its own paths, so `PVM_VAULT` in the host process cannot silently change
    // behaviour.
    let mut config = EngineConfig::new(
        base.map(PathBuf::from)
            .unwrap_or_else(EngineConfig::default_base_dir),
    );
    if let Some(path) = explicit {
        config.explicit_vault = Some(PathBuf::from(path));
    }

    Box::into_raw(Box::new(PvmEngine {
        engine: Engine::new(config),
    }))
}

/// Destroy an engine returned by [`pvm_engine_new`].
///
/// # Safety
/// `engine` must be NULL or a pointer previously returned by `pvm_engine_new`
/// that has not been freed yet.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pvm_engine_free(engine: *mut PvmEngine) {
    if !engine.is_null() {
        drop(unsafe { Box::from_raw(engine) });
    }
}

/// Handle one JSON request and return a JSON reply.
///
/// The returned string is allocated by the library and must be released with
/// [`pvm_free_string`]. The function never returns NULL: failures, including
/// panics, come back as `{"ok": false, ...}`. Calls on the same engine are
/// serialized internally, but callers should still use one engine per thread
/// group.
///
/// # Safety
/// `engine` must be a live handle and `request` a valid NUL-terminated string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pvm_call(engine: *mut PvmEngine, request: *const c_char) -> *mut c_char {
    let reply = catch_unwind(AssertUnwindSafe(|| {
        if engine.is_null() {
            return error_reply("invalid_handle", "the engine handle is NULL");
        }
        let request = match unsafe { read_string(request) } {
            Ok(Some(request)) => request,
            Ok(None) => return error_reply("invalid_request", "the request is NULL"),
            Err(()) => {
                return error_reply("invalid_request", "the request is not valid UTF-8");
            }
        };

        let engine = unsafe { &(*engine).engine };
        match dispatch(engine, &request) {
            Ok(value) => json!({ "ok": true, "data": value }).to_string(),
            Err(error) => error_reply(error.kind(), &error.sentence()),
        }
    }))
    .unwrap_or_else(|_| error_reply("panic", "the pvm engine panicked"));

    CString::new(reply)
        .unwrap_or_else(|_| CString::new("{\"ok\":false,\"error\":{\"kind\":\"panic\",\"message\":\"unrepresentable reply\"}}").unwrap())
        .into_raw()
}

/// Release a string returned by [`pvm_call`].
///
/// # Safety
/// `value` must be NULL or a pointer returned by `pvm_call` that has not been
/// freed yet.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pvm_free_string(value: *mut c_char) {
    if !value.is_null() {
        drop(unsafe { CString::from_raw(value) });
    }
}

// ---------------------------------------------------------------- dispatch

fn dispatch(engine: &Engine, request: &str) -> Result<Value, Error> {
    let request: Value = serde_json::from_str(request)
        .map_err(|error| Error::usage(format!("invalid request JSON: {error}")))?;
    let op = request
        .get("op")
        .and_then(Value::as_str)
        .ok_or_else(|| Error::usage("request is missing the \"op\" field"))?;

    match op {
        "app_info" => {
            let account = optional_str(&request, "accountId")?;
            ok(engine.app_info(account.as_deref())?)
        }
        "list_accounts" => ok(engine.list_accounts()?),
        "create_account" => {
            let identifier = required_str(&request, "identifier")?;
            let password = password(&request)?;
            ok(engine.create_account(&identifier, &password)?)
        }
        "init_vault" => {
            let password = password(&request)?;
            let account = optional_str(&request, "accountId")?;
            ok(engine.init_vault(&password, account.as_deref())?)
        }
        "unlock" => {
            let password = password(&request)?;
            let account = optional_str(&request, "accountId")?;
            ok(engine.unlock(&password, account.as_deref())?)
        }
        "lock" => ok(engine.lock()?),
        "list_entries" => ok(engine.list_entries()?),
        "get_entry" => ok(engine.get_entry(&required_str(&request, "name")?)?),
        "save_entry" => {
            let input: pvm_engine::EntryInput = serde_json::from_value(
                request
                    .get("entry")
                    .cloned()
                    .ok_or_else(|| Error::usage("request is missing the \"entry\" object"))?,
            )
            .map_err(|error| Error::usage(format!("invalid entry: {error}")))?;
            ok(engine.save_entry(input)?)
        }
        "delete_entry" => ok(engine.delete_entry(&required_str(&request, "name")?)?),
        "change_master_password" => {
            let current = password_named(&request, "current")?;
            let new = password_named(&request, "new")?;
            ok(engine.change_master_password(&current, &new)?)
        }
        "generate_password" => {
            let options: pvm_engine::GenerateOptions = serde_json::from_value(
                request
                    .get("options")
                    .cloned()
                    .ok_or_else(|| Error::usage("request is missing the \"options\" object"))?,
            )
            .map_err(|error| Error::usage(format!("invalid generator options: {error}")))?;
            ok(engine.generate_password(options)?)
        }
        "totp_for" => ok(engine.totp_for(&required_str(&request, "name")?)?),
        "copy_field" => {
            let name = required_str(&request, "name")?;
            let field = required_str(&request, "field")?;
            let clear_after = request.get("clearAfter").and_then(Value::as_u64);
            ok(engine.copy_field(&name, &field, clear_after)?)
        }
        "copy_text" => {
            let text = required_str(&request, "text")?;
            let clear_after = request.get("clearAfter").and_then(Value::as_u64);
            ok(engine.copy_text(&text, clear_after)?)
        }
        "open_url" => ok(engine.open_url(&required_str(&request, "url")?)?),
        other => Err(Error::usage(format!("unknown operation '{other}'"))),
    }
}

fn ok<T: Serialize>(value: T) -> Result<Value, Error> {
    serde_json::to_value(value).map_err(Error::from)
}

fn required_str(request: &Value, key: &str) -> Result<String, Error> {
    request
        .get(key)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty() || key == "password")
        .map(str::to_string)
        .ok_or_else(|| Error::usage(format!("request is missing the \"{key}\" string")))
}

fn optional_str(request: &Value, key: &str) -> Result<Option<String>, Error> {
    match request.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.clone())),
        Some(_) => Err(Error::usage(format!("\"{key}\" must be a string or null"))),
    }
}

fn password(request: &Value) -> Result<Zeroizing<String>, Error> {
    password_named(request, "password")
}

fn password_named(request: &Value, key: &str) -> Result<Zeroizing<String>, Error> {
    request
        .get(key)
        .and_then(Value::as_str)
        .map(|value| Zeroizing::new(value.to_string()))
        .ok_or_else(|| Error::usage(format!("request is missing the \"{key}\" string")))
}

fn error_reply(kind: &str, message: &str) -> String {
    json!({
        "ok": false,
        "error": { "kind": kind, "message": message }
    })
    .to_string()
}

// ------------------------------------------------------------------- input

/// `Ok(None)` for a NULL pointer, `Err(())` for invalid UTF-8.
unsafe fn read_string(value: *const c_char) -> Result<Option<String>, ()> {
    if value.is_null() {
        return Ok(None);
    }
    unsafe { CStr::from_ptr(value) }
        .to_str()
        .map(|text| Some(text.to_string()))
        .map_err(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn engine() -> Engine {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("pvm-ffi-{nanos}"));
        std::fs::create_dir_all(&dir).unwrap();
        Engine::new(EngineConfig::new(dir))
    }

    fn parse(reply: Result<Value, Error>) -> Value {
        match reply {
            Ok(data) => json!({ "ok": true, "data": data }),
            Err(error) => json!({
                "ok": false,
                "error": { "kind": error.kind(), "message": error.sentence() }
            }),
        }
    }

    #[test]
    fn unknown_operations_are_usage_errors() {
        let response = parse(dispatch(&engine(), r#"{"op":"nope"}"#));
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["kind"], "usage");
        assert!(
            response["error"]["message"]
                .as_str()
                .unwrap()
                .to_lowercase()
                .contains("unknown operation")
        );
    }

    #[test]
    fn malformed_requests_are_rejected() {
        let response = parse(dispatch(&engine(), "not json"));
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["kind"], "usage");

        let response = parse(dispatch(&engine(), r#"{"op":"get_entry"}"#));
        assert_eq!(response["ok"], false);
        assert!(
            response["error"]["message"]
                .as_str()
                .unwrap()
                .contains("name")
        );
    }

    #[test]
    fn locked_engine_reports_locked() {
        let response = parse(dispatch(&engine(), r#"{"op":"list_entries"}"#));
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["kind"], "locked");
    }

    #[test]
    fn account_and_entry_flow_through_json() {
        let engine = engine();
        let created = parse(dispatch(
            &engine,
            r#"{"op":"create_account","identifier":"ada@example.com","password":"correct horse battery staple"}"#,
        ));
        assert_eq!(created["ok"], true, "{created}");
        let account_id = created["data"]["accountId"].as_str().unwrap().to_string();

        let saved = parse(dispatch(
            &engine,
            r#"{"op":"save_entry","entry":{"name":"github","username":"octocat","password":"hunter2"}}"#,
        ));
        assert_eq!(saved["ok"], true, "{saved}");
        assert_eq!(saved["data"]["name"], "github");

        let listed = parse(dispatch(&engine, r#"{"op":"list_entries"}"#));
        assert_eq!(listed["data"][0]["hasPassword"], true);

        let locked = parse(dispatch(&engine, r#"{"op":"lock"}"#));
        assert_eq!(locked["ok"], true);

        let unlocked = parse(dispatch(
            &engine,
            &format!(
                r#"{{"op":"unlock","accountId":"{account_id}","password":"correct horse battery staple"}}"#
            ),
        ));
        assert_eq!(unlocked["ok"], true, "{unlocked}");
        assert_eq!(unlocked["data"][0]["name"], "github");
    }
}
