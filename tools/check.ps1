# Проверки PlayDeck перед релизом на Windows: fmt, clippy, тесты,
# release-сборка. Workflow (.github/workflows) не трогает.
$ErrorActionPreference = "Stop"
Set-Location (Join-Path $PSScriptRoot "..")

Write-Host "--- cargo fmt --check ---"
cargo fmt --check
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
Write-Host "--- cargo clippy --locked --all-targets -- -D warnings ---"
cargo clippy --locked --all-targets -- -D warnings
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
Write-Host "--- cargo test --locked ---"
cargo test --locked
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
Write-Host "--- cargo build --release --locked ---"
cargo build --release --locked
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
Write-Host "Все проверки пройдены."
