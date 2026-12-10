//! Desktop shell strings: `DSHR_DESKTOP_LANG` or the system locale choose
//! between Russian and English; unknown keys fall back to English.

/// Shell language: `DSHR_DESKTOP_LANG` wins, otherwise the system locale decides
/// between Russian and English.
pub(crate) fn ui_lang() -> &'static str {
    let explicit = std::env::var("DSHR_DESKTOP_LANG")
        .ok()
        .filter(|value| !value.trim().is_empty());
    let locale = explicit.unwrap_or_else(|| {
        ["LC_ALL", "LC_MESSAGES", "LANG", "AppleLocale"]
            .iter()
            .find_map(|key| std::env::var(key).ok().filter(|value| !value.is_empty()))
            .unwrap_or_default()
    });
    if locale.to_ascii_lowercase().starts_with("ru") {
        "ru"
    } else {
        "en"
    }
}

/// Shell strings for the current language; unknown keys fall back to English.
pub(crate) fn tr_for(lang: &str, text: &'static str) -> &'static str {
    if lang != "ru" {
        return text;
    }
    match text {
        "Show window" => "Показать окно",
        "Hide window" => "Скрыть окно",
        "Open in browser" => "Открыть в браузере",
        "Open terminal" => "Открыть терминал",
        "New profile…" => "Новый профиль…",
        "Settings…" => "Настройки…",
        "Check for updates…" => "Проверить обновления…",
        "Rollback profile" => "Откатить профиль",
        "Quit" => "Выход",
        "Set port…" => "Задать порт…",
        "Profile" => "Профиль",
        "Window" => "Окно",
        "Network" => "Сеть",
        "About dshr" => "О dshr",
        "Developer tools" => "Инструменты разработчика",
        "Open config folder" => "Открыть папку конфигурации",
        "Open project folder…" => "Открыть папку проекта…",
        "Export diagnostics…" => "Экспорт диагностики…",
        "Install CLI command…" => "Установить команду CLI…",
        "Restart in safe mode" => "Перезапуск в безопасном режиме",
        "Restart normally" => "Обычный перезапуск",
        "Download update…" => "Скачать обновление…",
        "Install downloaded update…" => "Установить скачанное обновление…",
        "Local only" => "Только локально",
        "LAN" => "Локальная сеть",
        other => other,
    }
}

pub(crate) fn tr(text: &'static str) -> &'static str {
    tr_for(ui_lang(), text)
}
