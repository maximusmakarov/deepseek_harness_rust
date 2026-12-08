# Пост-паритетный план: P0/P1 после варианта A

**Статус:** открыт 08.12.2026 после закрытия визуального паритета
([UI-PARITY-PLAN](UI-PARITY-PLAN.md), раунды 172–191). Вариант A закрыт как
визуальный/поведенческий паритет Leptos-шелла; этот план закрывает
функциональные разрывы, которые в него осознанно не входили.

Правило прежнее: каждый срез — код + тесты + запись в
[ROUNDS](ROUNDS.md) + пересобранный `dist`, зелёные `fmt`/`clippy`/web/server/
e2e. Внешние блокеры (Apple Developer ID) не считаются «сделано» и остаются
записанными как блокер.

## P1 — следующий функциональный слой

| № | Задача | Статус | DoD |
|---|---|---|---|
| P1.1 | **Settings: Account** | ✅ раунд 193 | Локальная идентичность: home, workspace, profile, версия, лицензия, permission, desktop-маркер; пустое состояние/текст объясняют, почему account-модели DSH нет. CLI-launcher остаётся в desktop-настройках. |
| P1.2 | **Settings: General** | ✅ раунды 193, 198 | Тема, `ui.language` (live), credential-onboarding и `ui.enter_to_send` (Enter = newline при off, Ctrl/Cmd+Enter всегда шлёт). Desktop-канал естественно входит в P0.1 (updater), потому что без него нечего показывать. |
| P1.3 | **Settings: Agent presets** | ✅ раунд 194 | Четыре роли с описанием/режимом доступа и серверный default (`ui.default_preset`) для новых сессий; `/v1/config/ui` валидирует `plan`/`coding`/`question`/`orchestration`, открытая сессия сохраняет свой режим. Редактирование prompt'ов остаётся вне среза. |
| P1.4 | **Плагины: версии и обновления** | ✅ раунд 195 | Installed показывает package + версию из манифеста; «Check for updates» сравнивает с npm latest и показывает Update/Up to date/failed; Update идёт через `POST /v1/plugins/update` (`plugin npm update`, alias сохраняется). Ошибка сети — заметка на карточке, список не блокируется. |
| P1.5 | **Queue / plan docks** | ✅ раунд 192 | Очередь follow-up'ов во время turn'а (Send ↔ Queue, снятие, Clear, очистка при смене сессии) и панель `Plan` по последнему `todo`-вызову. Границы: очередь локальная, не durable; порядок/редактирование очереди — нет. |
| P1.6 | **Auto review (EXP)** | ✅ раунд 196 | `auto_review` принимается на workspace-сервере: would-be approvals решает `LlmReviewer` (строгий JSON, fail-closed), каждое решение — строка `<home>/review-audit.jsonl` + SSE `review`; read-only сервер отвечает 403. Граница: ревьюер — тот же провайдер, без отдельной модели/политики. |
| P1.7 | **Вложения: PDF и произвольные файлы** | ✅ раунд 197 | Изображения — как раньше; PDF извлекается в текст (скан без текстового слоя → 422), текстовые файлы инлайнятся с заголовком (cap 128 КиБ), прочее → 415. Composer: чипы для не-изображений и drag&drop. Границы: PDF только текстовый слой, `ttf-parser` unmaintained (TECH-DEBT). |

## P0 — desktop

| № | Задача | Статус | DoD |
|---|---|---|---|
| P0.1 | **Updater** | ✅ раунд 199 | Канал Stable/Beta, Check/Download/Install в Settings → Updates (desktop) и в трее; SHA256SUMS, helper-замена `.app`; статус в `<home>/desktop-update-state.json`, read-only зеркало в веб General (`/v1/desktop/update`); ошибки типизированы (`network`/`disk`/`checksum`/`asset`/`install`/`other`), диск проверяется до скачивания. Границы: установка — macOS `.app`, без notarization. |
| P0.2 | **Notarization** | ❌ не требуется | Решение владельца: продукт для личного использования, распространяется ad-hoc-подпись. Тулинг (`scripts/notarize-app.sh`) остаётся на случай смены решения. |

## Порядок

1. Все P1 закрыты раундами 192–198, P0.1 — раундом 199.
2. P0.2 (notarization) снят решением владельца: личное использование, ad-hoc
   подпись достаточна. Открытых пунктов плана нет.
