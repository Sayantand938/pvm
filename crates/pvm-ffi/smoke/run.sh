#!/bin/sh
# Build the C ABI and exercise it from C and Python.
#
#   crates/pvm-ffi/smoke/run.sh
#
# The Python run is the proof that a non-Rust runtime can drive the engine
# through the same header: a Flutter (dart:ffi) or C# (P/Invoke) shell does
# exactly this.
set -eu

here=$(cd "$(dirname "$0")" && pwd)
crate=$(cd "$here/.." && pwd)
root=$(cd "$crate/../.." && pwd)

cd "$root"
cargo build -p pvm-ffi

lib="$root/target/debug"
out="$lib/pvm-c-smoke"

cc -std=c11 -Wall -Wextra -Werror -I "$crate/include" \
   "$here/smoke.c" -o "$out" -L "$lib" -lpvm_ffi

LD_LIBRARY_PATH="$lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}" "$out"
LD_LIBRARY_PATH="$lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}" \
PVM_FFI_LIB="$lib/libpvm_ffi.so" python3 "$here/smoke.py"
