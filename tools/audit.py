#!/usr/bin/env python3
"""Встроенный аудит зависимостей PlayDeck без внешних тулзов.

Что проверяет (по `cargo metadata`, офлайн, платформа Windows):
- все лицензии дерева входят в allow-список из deny.toml;
- источники пакетов — только crates.io (без git-зависимостей);
- дубли версий одного крейта (раздувают exe) — предупреждение;
- прямые зависимости и размер дерева — для отчёта о размере exe.

Уязвимости RustSec этот скрипт НЕ проверяет: для них нужен
cargo-deny/cargo-audit и сеть. tools/audit.sh запускает их,
если они установлены, и честно пишет, если нет.
"""

import collections
import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PLATFORM = sys.argv[1] if len(sys.argv) > 1 else "x86_64-pc-windows-gnu"


def allowed_licenses() -> set[str]:
    text = (ROOT / "deny.toml").read_text(encoding="utf-8")
    match = re.search(r"\[licenses\].*?allow\s*=\s*\[(.*?)\]", text, re.S)
    if not match:
        return set()
    licenses = set(re.findall(r'"([^"]+)"', match.group(1)))
    # Исключения вида Apache-2.0 WITH LLVM-exception из deny.toml.
    licenses.update(re.findall(r'allow\s*=\s*\["([^"]+)"\]', text))
    return licenses


def license_tokens(expression: str) -> set[str]:
    tokens = re.split(r"[\s()/]+", expression)
    return {t for t in tokens if t and t not in {"OR", "AND", "WITH"}}


def main() -> int:
    result = subprocess.run(
        [
            "cargo",
            "metadata",
            "--format-version",
            "1",
            "--offline",
            "--filter-platform",
            PLATFORM,
        ],
        cwd=ROOT,
        capture_output=True,
        text=True,
    )
    if result.returncode != 0:
        print("cargo metadata не удалось (офлайн-кэш неполон?):")
        print(result.stderr[-2000:])
        return 2
    metadata = json.loads(result.stdout)
    packages = metadata["packages"]
    allow = allowed_licenses()
    problems: list[str] = []
    warnings: list[str] = []

    for package in packages:
        name = f"{package['name']} {package['version']}"
        source = package.get("source")
        if source and not source.startswith("registry+"):
            problems.append(f"{name}: источник не crates.io: {source}")
        license_expr = package.get("license")
        if not license_expr:
            if package["name"] != "playdeck":
                problems.append(f"{name}: лицензия не указана")
            continue
        unknown = license_tokens(license_expr) - allow
        if unknown:
            problems.append(
                f"{name}: лицензия вне allow-списка deny.toml: "
                f"{license_expr} (неизвестны: {', '.join(sorted(unknown))})"
            )

    versions: dict[str, set[str]] = collections.defaultdict(set)
    for package in packages:
        versions[package["name"]].add(package["version"])
    for name, found in sorted(versions.items()):
        if len(found) > 1:
            warnings.append(f"дубль версий: {name} {sorted(found)}")

    root_package = next(p for p in packages if p["name"] == "playdeck")
    direct = sorted({dep["name"] for dep in root_package["dependencies"]})
    print(f"Платформа: {PLATFORM}")
    print(f"Пакетов в дереве: {len(packages)}")
    print(f"Прямые зависимости ({len(direct)}): {', '.join(direct)}")
    for warning in warnings:
        print(f"ПРЕДУПРЕЖДЕНИЕ: {warning}")
    if problems:
        for problem in problems:
            print(f"ПРОБЛЕМА: {problem}")
        print(f"Аудит НЕ пройден: проблем {len(problems)}")
        return 1
    print("Лицензии и источники в порядке (allow-список deny.toml).")
    print("Уязвимости RustSec здесь не проверяются — нужен cargo-deny/cargo-audit.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
