#!/usr/bin/env bash
# Снапшоты экранов PlayDeck под Xvfb: библиотека, профили,
# онбординг, настройки разделами, экран игры, диалог удаления,
# светлая тема, поиск, меню игры, питание.
#
# Каждый экран запускается с фикстурной библиотекой во временной
# папке, снимается через ffmpeg x11grab и проверяется, что кадр
# реально отрисовался (размер PNG, разнообразие яркостей, не
# сплошной чёрный экран). Это не pixel-perfect сравнение с
# эталоном: шрифты/драйверы между машинами гуляют, а проверка
# «экран живой и не пустой» ловит регрессии рендера честно.
#
# В CI не запускается (workflow не трогаем): локально перед
# релизом или через `cargo test -- --ignored snapshot_screens`.
# Результат: target/snapshots/*.png; ключевые кадры v0.5 также
# копируются в docs/ (docs/*.png в .gitignore).
set -u
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"

OUT="target/snapshots"
mkdir -p "$OUT"
BIN="target/release/playdeck"
if [ "${PLAYDECK_SNAPSHOT_SKIP_BUILD:-}" != "1" ]; then
    cargo build --release --offline || cargo build --release || exit 1
fi
[ -x "$BIN" ] || { echo "нет бинарника $BIN"; exit 1; }
command -v Xvfb >/dev/null || { echo "нужен Xvfb"; exit 1; }
command -v ffmpeg >/dev/null || { echo "нужен ffmpeg для x11grab"; exit 1; }

# Фикстурные данные во временной папке: настоящие данные не трогаем.
FIXTURE="$(mktemp -d)"
trap 'rm -rf "$FIXTURE"' EXIT
mkdir -p "$FIXTURE/config/PlayDeck"
cat > "$FIXTURE/config/PlayDeck/profiles.json" <<'JSON'
{
  "version": 1,
  "active_id": "profile-default",
  "profiles": [
    {
      "id": "profile-default",
      "name": "Игрок 1",
      "color_index": 0,
      "created_unix": 1700000000,
      "library": {
        "games": [
          {"id": "steam:570", "title": "Dota 2", "source": "steam", "appid": 570,
           "last_played": 1700000300, "playtime_secs": 360000, "launch_count": 42,
           "size_on_disk": 40000000000, "favorite": true,
           "extra": {"achievements_unlocked": 12, "achievements_total": 40, "friends_online": 2}, "play_history": [[20730, 5400], [20731, 3600]]},
          {"id": "steam:730", "title": "Counter-Strike 2", "source": "steam", "appid": 730,
           "last_played": 1700000200, "playtime_secs": 72000, "launch_count": 10},
          {"id": "browser:https://krunker.io", "title": "Krunker", "source": "browser",
           "target": "https://krunker.io", "trusted": true}
        ],
        "hidden_ids": []
      },
      "settings": {"version": 3, "fullscreen": false, "boot_animation": false,
                   "sound": false, "vibration": false, "language": "ru",
                   "onboarded": true}
    },
    {
      "id": "profile-guest",
      "name": "Гость",
      "color_index": 3,
      "created_unix": 1700001000,
      "library": {"games": [], "hidden_ids": []},
      "settings": {"version": 3, "fullscreen": false, "boot_animation": false,
                   "sound": false, "vibration": false, "language": "ru",
                   "onboarded": true}
    }
  ]
}
JSON

DISPLAY_NUM=99
Xvfb :$DISPLAY_NUM -screen 0 1600x900x24 >/dev/null 2>&1 &
XVFB_PID=$!
trap 'kill $XVFB_PID 2>/dev/null; rm -rf "$FIXTURE"' EXIT
sleep 1

fail=0
shoot() {
    name="$1"; shift
    png="$OUT/$name.png"
    env -i HOME="$FIXTURE" XDG_CONFIG_HOME="$FIXTURE/config" \
        DISPLAY=":$DISPLAY_NUM" PLAYDECK_WINDOW=1600x900 \
        PLAYDECK_ALLOW_MULTIPLE=1 "$@" "./$BIN" >/dev/null 2>&1 &
    app_pid=$!
    sleep 3
    if ! kill -0 "$app_pid" 2>/dev/null; then
        echo "FAIL $name: приложение завершилось до скриншота"
        fail=1
        return
    fi
    ffmpeg -y -loglevel error -f x11grab -video_size 1600x900 \
        -i ":$DISPLAY_NUM" -frames:v 1 "$png"
    kill "$app_pid" 2>/dev/null
    wait "$app_pid" 2>/dev/null
    # Проверка кадра: PNG не крошечный, яркостей много, не чёрный.
    if python3 - "$png" <<'PY'
import subprocess, sys
png = sys.argv[1]
raw = subprocess.run(
    ["ffmpeg", "-loglevel", "error", "-i", png,
     "-vf", "scale=320:180,format=gray", "-f", "rawvideo", "-"],
    capture_output=True).stdout
if len(raw) < 1000:
    sys.exit(1)
distinct = len(set(raw))
mean = sum(raw) / len(raw)
variance = sum((b - mean) ** 2 for b in raw) / len(raw)
print(f"  яркостей: {distinct}, средняя: {mean:.1f}, дисперсия: {variance:.1f}")
sys.exit(0 if distinct > 24 and variance > 40 else 1)
PY
    then
        echo "OK   $name ($(stat -c%s "$png") байт)"
    else
        echo "FAIL $name: кадр пустой/однотонный ($png)"
        fail=1
    fi
}

shoot library PLAYDECK_NO_PROFILE_PICKER=1
shoot profiles PLAYDECK_OPEN_PROFILES=1
shoot onboarding PLAYDECK_OPEN_ONBOARDING=1
shoot settings PLAYDECK_OPEN_SETTINGS=1
shoot settings-appearance PLAYDECK_OPEN_SETTINGS=1 PLAYDECK_SETTINGS_SECTION=appearance
shoot settings-about PLAYDECK_OPEN_SETTINGS=1 PLAYDECK_SETTINGS_SECTION=about
shoot diagnostics PLAYDECK_SETTINGS_MODE=diagnostics
shoot game PLAYDECK_OPEN_GAME=1
shoot uninstall PLAYDECK_OPEN_UNINSTALL=1
shoot light PLAYDECK_THEME=light PLAYDECK_NO_PROFILE_PICKER=1
shoot search PLAYDECK_OPEN_SEARCH=1 PLAYDECK_SEARCH_QUERY=dota
shoot context PLAYDECK_OPEN_CONTEXT=1
shoot power PLAYDECK_OPEN_POWER=1

# Ключевые кадры v0.5 — в docs/ для просмотра (в .gitignore).
mkdir -p docs
for name in library profiles onboarding settings settings-appearance diagnostics game uninstall light search context power; do
    [ -f "$OUT/$name.png" ] && cp "$OUT/$name.png" "docs/v0.5-$name.png"
done

if [ "$fail" -eq 0 ]; then
    echo "Все экраны отрисовались: $OUT"
else
    echo "Есть упавшие экраны, смотри $OUT"
fi
exit $fail
