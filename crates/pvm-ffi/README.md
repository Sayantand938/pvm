# pvm-ffi

A stable, tiny C ABI over the pvm engine, so a UI written in C#, Dart/Flutter,
Python, Go, C or anything else can drive the same vault logic as the Rust CLI
and the Tauri app.

```c
#include "pvm.h"

PvmEngine *engine = pvm_engine_new("/home/me/.local/share/pvm", NULL);
char *reply = pvm_call(engine, "{\"op\":\"list_accounts\"}");
printf("%s\n", reply);
pvm_free_string(reply);
pvm_engine_free(engine);
```

Export name: `pvm_ffi` → `libpvm_ffi.so` / `libpvm_ffi.dylib` / `pvm_ffi.dll`
(and a `staticlib` for embedding).

## Contract

| function | purpose |
| --- | --- |
| `pvm_abi_version()` | contract version of the JSON below (`"1"`) |
| `pvm_version()` | engine version |
| `pvm_engine_new(base_dir, explicit_vault)` | create a handle; `NULL` args mean "platform default" / "profiles enabled" |
| `pvm_call(engine, json)` | handle one request, return a heap reply |
| `pvm_free_string(ptr)` | release a reply |
| `pvm_engine_free(engine)` | destroy the handle |

Replies are always JSON and never `NULL`:

```json
{"ok": true,  "data": { ... }}
{"ok": false, "error": {"kind": "auth", "message": "Wrong master password or corrupted vault file."}}
```

`kind` is one of `usage`, `auth`, `locked`, `changed`, `not_found`, `conflict`,
`io`, `json`, `core`, `cancelled`, `other`, `invalid_request`, `invalid_handle`,
`panic`.

## Operations

| `op` | arguments | `data` |
| --- | --- | --- |
| `app_info` | `accountId?` | app info (paths, KDF, unlocked state) |
| `list_accounts` | — | account summaries |
| `create_account` | `identifier`, `password` | app info; the new account is unlocked |
| `init_vault` | `password`, `accountId?` | app info |
| `unlock` | `password`, `accountId?` | entry summaries |
| `lock` | — | `null` |
| `list_entries` | — | entry summaries (no secrets) |
| `get_entry` | `name` | one entry, including the password |
| `save_entry` | `entry` object (`name`, `originalName?`, `username?`, `password?`, `url?`, `notes?`, `totp?`) | the saved entry |
| `delete_entry` | `name` | `null` |
| `change_master_password` | `current`, `new` | `null` |
| `generate_password` | `options` (`length`, `symbols`, `avoidAmbiguous`) | password + entropy |
| `totp_for` | `name` | `code`, `remaining`, `period`, `digits` |
| `copy_field` | `name`, `field`, `clearAfter?` | `seconds` |
| `copy_text` | `text`, `clearAfter?` | `seconds` |
| `open_url` | `url` (http/https only) | `null` |

Names are resolved like the CLI: exact, case-insensitive, then unique prefix.

## C#

```csharp
using System.Runtime.InteropServices;

static class Pvm {
    [DllImport("pvm_ffi")] static extern IntPtr pvm_engine_new(string? baseDir, string? vault);
    [DllImport("pvm_ffi")] static extern IntPtr pvm_call(IntPtr engine, string request);
    [DllImport("pvm_ffi")] static extern void pvm_free_string(IntPtr reply);
    [DllImport("pvm_ffi")] static extern void pvm_engine_free(IntPtr engine);

    public static string Call(nint engine, string json) {
        var reply = pvm_call(engine, json);
        try { return Marshal.PtrToStringUTF8(reply) ?? ""; }
        finally { pvm_free_string(reply); }
    }
}
```

Ship `pvm_ffi.dll` next to the assembly (or set `NativeLibrary` search paths)
and parse the reply with `System.Text.Json`.

## Dart / Flutter

```dart
final lib = DynamicLibrary.open('libpvm_ffi.so');

typedef _CallNative = Pointer<Utf8> Function(Pointer<Void>, Pointer<Utf8>);
final call = lib.lookupFunction<_CallNative, _CallNative>('pvm_call');

String request(Pointer<Void> engine, String json) {
  final reply = call(engine, json.toNativeUtf8());
  final text = reply.toDartString();
  lib.lookupFunction<Void Function(Pointer<Utf8>), void Function(Pointer<Utf8>)>(
      'pvm_free_string')(reply);
  return text;
}
```

Bundle the `.so`/`.framework` with the app the usual way (`jniLibs` on Android,
an XCFramework on iOS/macOS).

## Threading

Calls on one handle are serialized internally, but the handle is not meant to be
shared across independent worker threads; use one engine per thread group.

## Tests

`smoke/run.sh` builds the library and drives it from C (`smoke.c`) and Python
(`smoke.py`), covering account creation, entry CRUD, password rotation, locking
and error kinds. `cargo test -p pvm-ffi` covers the JSON dispatch itself.
