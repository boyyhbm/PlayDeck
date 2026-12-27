# Аудит зависимостей PlayDeck на Windows: лицензии, источники,
# дубли версий, а при установленных cargo-deny/cargo-audit — ещё
# и уязвимости. CI/workflow не трогает: запуск вручную.
$ErrorActionPreference = "Continue"
Set-Location (Join-Path $PSScriptRoot "..")

$status = 0
python tools/audit.py x86_64-pc-windows-msvc
if ($LASTEXITCODE -ne 0) { $status = $LASTEXITCODE }

if (Get-Command cargo-deny -ErrorAction SilentlyContinue) {
    Write-Host "--- cargo-deny (deny.toml, включая уязвимости RustSec) ---"
    cargo deny check
    if ($LASTEXITCODE -ne 0) { $status = $LASTEXITCODE }
} elseif (Get-Command cargo-audit -ErrorAction SilentlyContinue) {
    Write-Host "--- cargo-audit (уязвимости RustSec) ---"
    cargo audit
    if ($LASTEXITCODE -ne 0) { $status = $LASTEXITCODE }
} else {
    Write-Host "cargo-deny/cargo-audit не установлены: уязвимости RustSec НЕ проверены."
    Write-Host "Установка: cargo install cargo-deny"
}
exit $status
