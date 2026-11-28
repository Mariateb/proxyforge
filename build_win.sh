#!/bin/sh
# Cross-build the Windows exe (needs Ubuntu rustc-1.91 + rust-1.91-src + mingw-w64).
export PATH=/usr/lib/rust-1.91/bin:$PATH RUSTC_BOOTSTRAP=1
exec cargo build --release -Zbuild-std=std,panic_abort --target x86_64-pc-windows-gnu --target-dir target-win "$@"
