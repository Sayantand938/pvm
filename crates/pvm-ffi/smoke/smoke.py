#!/usr/bin/env python3
"""Smoke test for the pvm C ABI from a non-Rust runtime (ctypes).

Run with smoke/run.sh, which builds libpvm_ffi.so first.
"""

import ctypes
import json
import os
import shutil
import sys
import tempfile

LIBRARY = os.environ.get("PVM_FFI_LIB", "libpvm_ffi.so")
failures = 0


def check(condition, what, reply=None):
    global failures
    if condition:
        print(f"ok   {what}")
    else:
        failures += 1
        print(f"FAIL {what}")
        if reply is not None:
            print(f"     reply: {reply}")


def main():
    lib = ctypes.CDLL(LIBRARY)
    lib.pvm_engine_new.argtypes = [ctypes.c_char_p, ctypes.c_char_p]
    lib.pvm_engine_new.restype = ctypes.c_void_p
    lib.pvm_engine_free.argtypes = [ctypes.c_void_p]
    lib.pvm_call.argtypes = [ctypes.c_void_p, ctypes.c_char_p]
    lib.pvm_call.restype = ctypes.c_void_p
    lib.pvm_free_string.argtypes = [ctypes.c_void_p]
    lib.pvm_abi_version.restype = ctypes.c_char_p

    print(f"abi  {lib.pvm_abi_version().decode()}")

    base = tempfile.mkdtemp(prefix="pvm-py-smoke-")
    os.environ["PVM_TEST_FAST_KDF"] = "1"

    engine = lib.pvm_engine_new(base.encode(), None)
    check(engine is not None, "engine handle")
    if engine is None:
        return 1

    def call(request):
        raw = lib.pvm_call(engine, json.dumps(request).encode())
        try:
            reply = ctypes.cast(raw, ctypes.c_char_p).value.decode()
        finally:
            lib.pvm_free_string(raw)
        return json.loads(reply), reply

    data, raw = call({"op": "create_account", "identifier": "ada@example.com",
                      "password": "correct horse battery staple"})
    check(data["ok"] is True, "create account", raw)
    check(data["data"]["accountIdentifier"] == "ada@example.com", "account echoed", raw)
    account_id = data["data"]["accountId"]

    data, raw = call({"op": "save_entry", "entry": {
        "name": "github", "username": "octocat", "password": "hunter2"}})
    check(data["ok"] is True, "save entry", raw)

    data, raw = call({"op": "list_entries"})
    check(data["data"][0]["name"] == "github", "entry listed", raw)
    check("hunter2" not in raw, "list never leaks the secret", raw)

    data, raw = call({"op": "get_entry", "name": "github"})
    check(data["data"]["password"] == "hunter2", "entry read back", raw)

    data, raw = call({"op": "totp_for", "name": "github"})
    check(data["ok"] is False and data["error"]["kind"] == "not_found",
          "missing TOTP is reported", raw)

    data, raw = call({"op": "lock"})
    check(data["ok"] is True, "lock", raw)

    data, raw = call({"op": "unlock", "accountId": account_id, "password": "wrong"})
    check(data["error"]["kind"] == "auth", "wrong password rejected", raw)

    data, raw = call({"op": "unlock", "accountId": account_id,
                      "password": "correct horse battery staple"})
    check(data["ok"] is True and len(data["data"]) == 1, "unlock returns entries", raw)

    lib.pvm_engine_free(engine)
    shutil.rmtree(base, ignore_errors=True)

    if failures:
        print(f"\n{failures} check(s) failed")
        return 1
    print("\nPython smoke test passed")
    return 0


if __name__ == "__main__":
    sys.exit(main())
