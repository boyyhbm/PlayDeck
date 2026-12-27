#!/usr/bin/env bash
# Проверки PlayDeck перед релизом: те же, что гоняет CI, но локально.
# Workflow (.github/workflows) этот скрипт не трогает и не заменяет.
set -eu
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"

echo "--- cargo fmt --check ---"
cargo fmt --check
echo "--- cargo clippy --locked --all-targets -- -D warnings ---"
cargo clippy --locked --all-targets -- -D warnings
echo "--- cargo test --locked ---"
cargo test --locked
echo "--- cargo build --release --locked ---"
cargo build --release --locked
echo "Все проверки пройдены."
