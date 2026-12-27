#!/usr/bin/env bash
# Аудит зависимостей PlayDeck: лицензии, источники, дубли версий,
# а при установленных cargo-deny/cargo-audit — ещё и уязвимости.
# CI/workflow не трогает: запуск вручную перед релизом.
set -u
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"

status=0
python3 tools/audit.py x86_64-pc-windows-gnu || status=$?
python3 tools/audit.py x86_64-unknown-linux-gnu || status=$?

if command -v cargo-deny >/dev/null 2>&1; then
    echo "--- cargo-deny (deny.toml, включая уязвимости RustSec) ---"
    cargo deny check || status=$?
elif command -v cargo-audit >/dev/null 2>&1; then
    echo "--- cargo-audit (уязвимости RustSec) ---"
    cargo audit || status=$?
else
    echo "cargo-deny/cargo-audit не установлены: уязвимости RustSec НЕ проверены."
    echo "Установка: cargo install cargo-deny  (или cargo install cargo-audit)"
fi
exit $status
