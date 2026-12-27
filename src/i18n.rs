//! Язык интерфейса RU/EN. Переводятся основные строки UI;
//! названия игр, жанры и описания не переводятся.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Ru,
    En,
}

impl Lang {
    pub fn from_settings(code: &str) -> Lang {
        if code == "en" {
            Lang::En
        } else {
            Lang::Ru
        }
    }

    pub fn code(&self) -> &'static str {
        match self {
            Lang::Ru => "ru",
            Lang::En => "en",
        }
    }

    pub fn toggled(&self) -> Lang {
        match self {
            Lang::Ru => Lang::En,
            Lang::En => Lang::Ru,
        }
    }
}

/// Строка интерфейса по ключу. Неизвестный ключ возвращается как есть,
/// чтобы пропуск перевода был виден, а не молча пуст.
pub fn tr(lang: Lang, key: &'static str) -> &'static str {
    let (ru, en) = match key {
        // Ряды библиотеки
        "row_continue" => ("Продолжить играть", "Continue playing"),
        "row_favorites" => ("Избранное", "Favorites"),
        "row_steam" => ("Steam", "Steam"),
        "row_epic" => ("Epic Games", "Epic Games"),
        "row_gog" => ("GOG", "GOG"),
        "row_xbox" => ("Xbox", "Xbox"),
        "row_local" => ("На компьютере", "On this PC"),
        "row_browser" => ("Браузерные", "Browser games"),
        "row_search" => ("Результаты поиска", "Search results"),
        // Hero / подсказки
        "play" => ("▶  Играть", "▶  Play"),
        "hint_play" => ("Играть", "Play"),
        "hint_choose" => ("Выбрать", "Select"),
        "hint_power" => ("Питание", "Power"),
        "hint_refresh" => ("Обновить библиотеки", "Refresh libraries"),
        "hint_menu" => ("Меню игры", "Game menu"),
        "hint_search" => ("Поиск", "Search"),
        "hint_settings" => ("Настройки", "Settings"),
        "hint_back" => ("Назад", "Back"),
        "hint_delete" => ("Стереть", "Delete"),
        "hint_space" => ("Пробел", "Space"),
        "add_game" => ("+ Игра", "+ Game"),
        "add_browser" => ("+ Браузерная", "+ Browser"),
        "pad_none" => ("Геймпад не подключён", "No gamepad connected"),
        "source" => ("Источник", "Source"),
        "size" => ("Размер", "Size"),
        "gb" => ("ГБ", "GB"),
        "playtime" => ("Время в игре", "Playtime"),
        "last_launch" => ("Последний запуск", "Last played"),
        "never_played" => ("Ещё не запускалась", "Never played"),
        "today" => ("сегодня", "today"),
        "yesterday" => ("вчера", "yesterday"),
        "days_ago" => ("дн. назад", "days ago"),
        "months_ago" => ("мес. назад", "months ago"),
        "hours_short" => ("ч", "h"),
        "minutes_short" => ("мин", "min"),
        "of" => ("из", "of"),
        // Контекстное меню игры
        "ctx_play" => ("Играть", "Play"),
        "ctx_favorite_add" => ("В избранное", "Add to favorites"),
        "ctx_favorite_remove" => ("Убрать из избранного", "Remove from favorites"),
        "ctx_rename" => ("Переименовать", "Rename"),
        "ctx_cover" => ("Сменить обложку…", "Change cover…"),
        "ctx_folder" => ("Открыть папку", "Open folder"),
        "ctx_remove" => ("Убрать из библиотеки", "Remove from library"),
        // Поиск / экранная клавиатура
        "search_title" => ("Поиск игры", "Search games"),
        "search_hint" => ("Начни вводить название…", "Start typing a title…"),
        "search_empty" => ("Ничего не нашлось", "Nothing found"),
        "kb_space" => ("Пробел", "Space"),
        "kb_delete" => ("Стереть", "Delete"),
        "kb_clear" => ("Очистить", "Clear"),
        "kb_layout" => ("РУС / ENG", "ENG / РУС"),
        "kb_done" => ("Готово", "Done"),
        "rename_title" => ("Новое название", "New title"),
        // Диалоги
        "power_title" => ("Выключить PlayDeck?", "Turn off PlayDeck?"),
        "power_subtitle" => ("Приложение полностью закроется", "The app will close completely"),
        "yes" => ("Да", "Yes"),
        "no" => ("Нет", "No"),
        "cancel_hint" => ("— отмена", "— cancel"),
        // Пустая библиотека
        "empty_title" => ("Твоя библиотека пока пуста", "Your library is empty"),
        "empty_scanning" => ("Ищем установленные игры…", "Looking for installed games…"),
        "empty_subtitle" => (
            "Импортируй игры или добавь свои — всё с геймпада",
            "Import games or add your own — all with a gamepad",
        ),
        "empty_import" => ("Импортировать игры", "Import games"),
        "empty_add_local" => ("Добавить игру с компьютера", "Add a game from this PC"),
        "empty_add_browser" => ("Добавить браузерную игру", "Add a browser game"),
        // Настройки
        "settings" => ("Настройки", "Settings"),
        "close" => ("Закрыть", "Close"),
        "on" => ("Включено", "On"),
        "off" => ("Выключено", "Off"),
        "section_general" => ("Общие", "General"),
        "section_appearance" => ("Внешний вид и доступность", "Appearance & accessibility"),
        "section_sound" => ("Звук и вибрация", "Sound & vibration"),
        "section_remap" => ("Геймпад — переназначение кнопок", "Gamepad — button remapping"),
        "section_pad_check" => ("Геймпад — проверка", "Gamepad — testing"),
        "section_app" => ("Приложение", "Application"),
        "set_fullscreen" => ("Открываться во весь экран", "Open in fullscreen"),
        "set_boot" => ("Анимация запуска с логотипом", "Boot logo animation"),
        "set_autostart" => ("Автозапуск с Windows", "Start with Windows"),
        "set_kiosk" => ("Режим «приставка» (киоск)", "Console mode (kiosk)"),
        "set_monitor" => ("Монитор для полноэкранного режима", "Fullscreen monitor"),
        "monitor_auto" => ("Основной", "Primary"),
        "set_ui_scale" => ("Размер интерфейса", "Interface size"),
        "set_reduce_motion" => ("Отключить движение фона", "Reduce background motion"),
        "set_language" => ("Язык интерфейса / Language", "Language / Язык интерфейса"),
        "set_sound" => ("Звуки интерфейса", "Interface sounds"),
        "set_vibration" => ("Вибрация при смене фокуса", "Vibration on focus change"),
        "set_shortcuts" => (
            "Создать ярлыки на рабочем столе и в меню «Пуск»",
            "Create Desktop and Start menu shortcuts",
        ),
        "set_unhide" => ("Показать скрытые игры", "Show hidden games"),
        "hidden_count" => ("скрыто", "hidden"),
        "set_reset_bindings" => ("Сбросить кнопки к стандартным", "Reset buttons to defaults"),
        "set_deadzone" => ("Проверка мёртвых зон стиков", "Stick deadzone check"),
        "set_tester" => ("Проверка кнопок геймпада", "Gamepad button test"),
        "set_vibrate" => ("Проверить вибрацию", "Test vibration"),
        "set_update" => ("Проверить обновления PlayDeck", "Check for PlayDeck updates"),
        "set_version" => ("Версия PlayDeck", "PlayDeck version"),
        "set_power" => ("Выключить PlayDeck", "Turn off PlayDeck"),
        "set_close" => ("Закрыть настройки", "Close settings"),
        "settings_choose" => ("Выбрать / изменить", "Select / change"),
        "settings_close_hint" => ("Закрыть настройки", "Close settings"),
        "settings_back_hint" => ("Назад к списку настроек", "Back to settings list"),
        "settings_nav_hint" => (
            "Стик / крестовина — перемещение по списку",
            "Stick / D-pad — move through the list",
        ),
        "remap_note" => (
            "Крестовина и стики всегда листают. B / ○ всегда «назад», Menu / Options всегда открывает настройки — запереть себя вне настроек нельзя.",
            "D-pad and sticks always navigate. B / ○ is always Back, Menu / Options always opens Settings — you can't lock yourself out.",
        ),
        // Действия геймпада (переназначение)
        "action_confirm" => ("Играть / подтвердить", "Play / confirm"),
        "action_back" => ("Назад / меню питания", "Back / power menu"),
        "action_alt" => ("Обновить библиотеки", "Refresh libraries"),
        "action_context" => ("Меню игры", "Game menu"),
        "action_search" => ("Поиск", "Search"),
        "action_menu" => ("Настройки", "Settings"),
        "action_select" => ("Полноэкранный режим", "Fullscreen"),
        _ => return key,
    };
    match lang {
        Lang::Ru => ru,
        Lang::En => en,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translations_exist_and_fallback_is_visible() {
        assert_eq!(tr(Lang::Ru, "play"), "▶  Играть");
        assert_eq!(tr(Lang::En, "play"), "▶  Play");
        assert_eq!(tr(Lang::En, "row_favorites"), "Favorites");
        assert_eq!(tr(Lang::Ru, "нет_такого_ключа"), "нет_такого_ключа");
        assert_eq!(Lang::from_settings("en"), Lang::En);
        assert_eq!(Lang::from_settings("fr"), Lang::Ru);
    }
}
