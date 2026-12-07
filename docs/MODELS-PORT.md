# Порт секции Models (`ui-settings-models`)

Эталон поведения: upstream `deepseek-harness@39163dd`, пакет
`packages/client/ui-settings-models` (README, `src/client` и тесты).
Цель — перенести пользовательскую поверхность в нативный web-UI `dshr`, а не
копировать React-код: у `dshr` нет React-контекста шелла, settings-движка DSH
и каталога провайдеров, поэтому эквиваленты строятся на Rust/Leptos.

> **Порт завершён в ветке `models-port-wip`.** Этапы 1–4 на `main`; раунд 161
> закрыл live-reload-срез этапа 6 (R12, R14, R15, R28–R30); раунд 162 закрыл
> этап 5 (R5, R26, R27) и этап 7: `dist` пересобран, браузерный e2e покрывает
> онбординг, live refresh и `409`, полные гейты и ручной smoke пройдены.
> [PERF-PLAN](PERF-PLAN.md) остаётся приоритетом для остальных работ.

## Статус на 07.12.2026

Раунды 140–155 закрыли основные сценарии: каталог, профили, ключи, discovery,
retry, reasoning, слоты и i18n. Это был **функциональный эквивалент**, а не
полный поведенческий паритет: сверка с README и `src/client` upstream
показывает 30 расхождений (R1–R30 ниже). Полный порт ведётся по этапам 0–7,
каждый этап — отдельный зелёный срез; таблица R1–R30 обновляется по мере
закрытия.

**Закрыто в раунде 156 (этапы 0–1):** R1–R4, R6–R9, R19; R12 частично
(эффективная ссылка и имя недостающей переменной; список env-fallback — этап 2).
**Закрыто в раунде 157 (этап 2):** R10, R11, R16–R18; R12 частично (остался
список env-fallback).
**Закрыто в раунде 158 (этап 3):** R13, R20–R24.
**Закрыто в раунде 159 (этап 4):** R25.
**Закрыто в раунде 161 (live-reload-срез этапа 6):** R12, R14, R15, R28–R30.
**Закрыто в раунде 162 (этап 5 и этап 7):** R5, R26, R27; `dist`, browser-e2e,
полные гейты.

## Что уже есть (раунды 140–155)

- Каталог из пяти провайдеров (`deepseek-account`, `deepseek-official`,
  `openai`, `openai-compatible`, `routerai`; алиас `deepseek`) с протоколом,
  endpoint'ом по умолчанию, env-переменными base URL и ключа, сводкой и
  стартовым списком моделей.
- Документ профилей `<home>/models.yaml`: `version`, монотонный `revision`,
  `providers` (protocol/base_url/api_key_env/models), атомарная запись 0600,
  revision-fence (`409`), валидация всех полей.
- API: `GET /v1/config/providers`, `PUT /v1/config/providers/{id}` (полная
  замена), `DELETE …?expected_revision=N`; `POST /v1/config/model` принимает
  кастомный маршрут с профилем и проверяет модель по списку.
- Web UI: строки провайдеров (точка ключа, теги active/defaults/protocol),
  отдельная карточка редактора (base URL, имя переменной ключа, список моделей
  с id/именем/контекстом/max output/input-типами и reasoning-уровнями),
  добавление из каталога, кастомный провайдер, активация, удаление профиля с
  подтверждением, сохранение с revision.
- Селектор reasoning effort у активной модели (раунд 148): уровень из
  `config.yaml` → `model.reasoning_effort` → значение для провайдера, обоими
  адаптерами.
- `dshr serve` резолвит профиль (endpoint, ключ, кастомный протокол, retry
  plan, reasoning effort) и честно предупреждает, если активная модель выпала
  из списка.
- Retry-policy (normal/always, maxRetries, коды, backoff) редактируется,
  хранится и исполняется адаптерами (раунды 142, 153).
- Discovery моделей endpoint'а с пикером (`Fetch available models`, чекбоксы,
  filter, Update list) — раунд 143.
- Хранилище ключей `<home>/credentials.json` (0600, write-only API, env
  важнее) и ключ в онбординге — раунд 146.
- Слоты `settings.models.provider-card` (в bridge — `settings.models.card`) и
  `settings.models.footer` — раунд 145.
- i18n ru/en секции через `ui.language` — раунд 151.
- `thinkingLevelMap`-семантика уровней, включая `null` и `minimal → low`
  (раунд 153); тумблер reasoning берёт уровни из каталога (раунд 155).

## Этапы

| Этап | Объём | Статус |
|---|---|---|
| 1 | Каталог, профили, список моделей, API, serve-резолв | ✅ раунд 140 |
| 2 | Кастомный провайдер в UI (id/protocol/endpoint/минимум одна модель) — ✅ раунд 141; discovery `/v1/models` с пикером — ✅ раунд 143 | ✅ |
| 3 | Редактор reasoning-уровней — ✅ раунд 141 (сохранение/валидация), отправка effort обоими адаптерами + селектор в UI — ✅ раунд 148; retry-policy (normal/always, maxRetries, коды, backoff, исполнение в адаптерах) — ✅ раунд 142 | ✅ |
| 4 | Модальные диалоги удаления и first-run notice (`welcome_version`) — ✅ раунд 144; слоты `settings.models.provider-card`/`.footer` в собственных регионах — ✅ раунд 145; DeepSeek-онбординг с ключом, i18n ru/en — ✅ раунд 151 | ✅ |
| 5 | Хранилище ключей — ✅ раунд 146; онбординг (`credential_onboarding`, desktop-маркер, два шага, any-usable, «Configure later»), слоты и `settings.models.sign-in` — ✅ раунд 162 | ✅ |
| 6 | **Полный поведенческий паритет R1–R30**: live apply/R12/R14/R15/R28–R30 — ✅ раунд 161; R5/R26/R27 — ✅ раунд 162 | ✅ |
| 7 | Закрытие: исключения записаны, все R закрыты, `dist` и доки обновлены, полные гейты | ✅ раунд 162 |

## Полный порт: остаток (аудит `39163dd`)

Это фиксированный backlog. `Сейчас` — фактическое поведение до этапа; `Этап` —
волна работ из раздела «Порядок работ».

### Каталог, документ, строки

| ID | Что осталось | Сейчас | Этап |
|---|---|---|---|
| R1 | `display_name` кастомного маршрута не сохраняется | ✅ `ProviderProfile.display_name`, запись через API и UI, шапка/тег; каталоговый маршрут переименовать нельзя | 1 |
| R2 | Порядок строк | ✅ account → official → каталог → custom (по id); активный маршрут в своём ранге | 1 |
| R3 | Ошибка одного профиля ломает всю страницу | ✅ `load_lenient` + `validate_provider`; строка с `error`, валидный профиль сохраняется; serde-ошибка файла остаётся документной | 1 |
| R4 | Каталог не несёт input-типы моделей | ✅ `CatalogModel.input` и `input_default` в строке; UI-наследование — этап 3 | 1 |
| R5 | Нет `ui.credential_onboarding` и desktop-маркера | ✅ `ui.credential_onboarding` (по умолчанию `true`) и `DSHR_DESKTOP` в `/v1/health`; десктоп подавляет оба шага, флаг — только шаг ключа | 5 |
| R6 | Строка не отдаёт `declared/editable/signed_in/usable/key_reference/missing_variable/base_url_env` | ✅ все поля в ответе `GET /v1/config/providers` | 1 |
| R7 | Account-строка редактируема | ✅ read-only: нет Edit/Delete, есть «Signed in»; «Use» оставлен как отличие | 1 |
| R8 | Удаление провайдера идёт «профиль → ключ» | ✅ ключ → профиль; account-профиль удалять нельзя | 1 |

### Ключ и API

| ID | Что осталось | Сейчас | Этап |
|---|---|---|---|
| R9 | Ключ: `NAME=value` и кавычки принимаются | ✅ `valid_api_key` на сервере и в UI; `NAME=value`, парные кавычки и пробелы отвергаются | 1 |
| R10 | Редактируемое поле «переменная ключа» | ✅ один ввод API-key; эффективная ссылка показана подсказкой с источником | 2 |
| R11 | Нет staged removal и блокировки copy/cut | ✅ Backspace/Delete копит удаление до Save, Cancel сохраняет, saved-маска блокирует copy/cut | 2 |
| R12 | Нет подсказок env-fallback и имени недостающей переменной | ✅ эффективная ссылка с источником, имя недостающей переменной и список `key_env_fallbacks` рядом с ней; тест web-разбора строки | 1, 2 |
| R13 | Discovery не переносит capacities/input из ответа | ✅ сервер парсит `context_window`/`max_tokens`/`input`, merge заполняет только новые строки | 3 |
| R14 | Нет SSE обновлений конфигурации | ✅ `GET /v1/config/providers/events` шлёт `providers`/`apply_error`/`resync`; страница подписана и мержит snapshot по ревизиям | 6 |
| R15 | Нет live apply | ✅ `RwLock`-слот провайдера, reloader из CLI, reload после записей и поллер внешних правок; `restart_required` всегда `false` | 6 |

### Редактор

| ID | Что осталось | Сейчас | Этап |
|---|---|---|---|
| R16 | Retry: наследование пустых полей | ✅ пустые поля остаются `Option::None`, placeholder показывает наследованное значение, тело шлёт `null`/опускает поле | 2 |
| R17 | Retry: custom code, bounds, backoff-fold, удаление политики | ✅ Add/Enter, bounds и кросс-правила, backoff-фолд по stored-полям, режим по умолчанию с пустыми полями = наследование | 2 |
| R18 | Нет фолдов «Customized settings»/«Model options», ошибка сохранения вне карточки | ✅ оба фолда, ошибка и `role=alert` внутри карточки, Save disabled при невалидном retry | 2 |
| R19 | Фикс-ID только у custom; display name custom теряется | ✅ ID нового провайдера редактируем, существующего — нет; display name пишется в профиль | 1 |

### Модели

| ID | Что осталось | Сейчас | Этап |
|---|---|---|---|
| R20 | Нет expand/collapse строки модели и capacity-подсказок `1M`/`128K` | ✅ строка показывает id, раскрывается в options; placeholders `1M`/`128K` | 3 |
| R21 | Input-типы всегда материализуются как `["text"]` | ✅ `Option<InputTypes>`, fallback каталога, пустой `input` при наследовании, хотя бы один тип | 3 |
| R22 | Нет reorder (drag + клавиатура) и сохранения порядка | ✅ drag-handle и ↑/↓ переносят строку целиком, порядок сохраняется в `models.yaml` | 3 |
| R23 | Reasoning-строки: алфавитный порядок, редактируемый `off`-value, смена уровня не сбрасывает value | ✅ порядок эскалации, `off`-value disabled, value следует за уровнем/сбрасывается на `off` | 3 |
| R24 | Нет inline-валидации дублей model id | ✅ дубль подсвечивается на строке до Save; запись всё равно проверяет сервер | 3 |

### Добавление, первый запуск, слоты

| ID | Что осталось | Сейчас | Этап |
|---|---|---|---|
| R25 | Add-card: две независимые кнопки вместо одной карточки с режимами | ✅ одна кнопка и карточка с режимами, панель монтируется один раз и сохраняет выбор, disabled-режим с причиной, switch заблокирован при write/interrogation | 4 |
| R26 | Первый запуск: welcome только внутри Models, один шаг вместо двух | ✅ shell-онбординг: welcome → ключ; any-usable гейт, «Configure later», desktop-suppression, durable `welcome_version` | 5 |
| R27 | Слоты: `entryKey=route`, неполные owner props, нет `settings.models.sign-in` | ✅ `entryKey=settingsNs=route`, `settingsPath=[]`, owner props с `declared`/`defaultBaseURL`/`baseURLEnv`, глобальный регион `settings.models.sign-in` | 5 |
| R28 | Нет живого обновления и сохранения черновика | ✅ live snapshot не сбрасывает открытый draft; `409` перезагружает snapshot и оставляет карточку для повторного Save | 6 |
| R29 | Тексты «applies after restart» остаются | ✅ удалены из `ModelsLabels`, UI и note; сообщения говорят «applied/применено» | 6 |
| R30 | Нет ADR на live-reload, тесты/e2e/доки не покрывают новые сценарии | ✅ ADR-044 Accepted; `live_reload` 5 серверных тестов, CLI-процесс e2e (write + внешняя правка), web-тесты merge/feed и owner props; browser-e2e 31/31 покрывает онбординг, live refresh и `409`; API/SERVER/CONFIG/ROUNDS обновлены | 6, 7 |

## Критерий закрытия полного порта

Для каждого поведения из README upstream выполнено одно из двух:

1. поведение реализовано в `dshr` и покрыто тестом (unit/integration/e2e);
2. поведение записано в «Отличия от оригинала» с причиной.

Плюс этап 5 закрыт: изменение активной модели, endpoint'а, retry и ключа
применяется в `dshr serve` без рестарта; при неудачном reload работает
предыдущий провайдер, а UI показывает диагностику.

## Порядок работ

| Этап | Содержание | Гейт |
|---|---|---|
| 0 | Зафиксировать R1–R30 в этом документе, ROADMAP и TECH-DEBT | ссылки/таблицы консистентны |
| 1 | Каталог: `display_name`, порядок, lenient-валидация, input-типы каталога; API-флаги строк, `valid_api_key`, порядок удаления, discovery-метаданные; базовая UI-строка | config/provider_settings/web тесты |
| 2 | Редактор: key UX (single field, staged removal, copy/cut, env-hint), retry-наследование/custom code/bounds/fold, фолды, inline-ошибки | web + server тесты |
| 3 | Модели: expand/collapse, capacity `1M`/`128K`, input-наследование, reorder, restore, reasoning-порядок, inline-дубли, метаданные discovery | web/e2e |
| 4 | Add-card: одна карточка, режимы, сохранение панелей, lock, disabled reasons | e2e |
| 5 | Первый запуск: `credential_onboarding`, desktop-маркер, shell-онбординг из двух шагов, account-строка, слоты (`entryKey=settingsNs`) | health/server/e2e |
| 6 | Live apply: `RwLock<провайдер>`, reloader, poller, SSE, живой UI, снятие restart-текстов, ADR-044 — ✅ раунд 161 (e2e-сценарий — этап 7) | server/web-тесты |
| 7 | Закрытие: все R ✅/исключения, доки, `dist`, полные гейты, ручной smoke | `scripts/check.sh` |

## Отличия от оригинала (осознанные)

- Модельный документ хранит только имя переменной; значение — в окружении или
  в отдельном `<home>/credentials.json` (0600, write-only API, env важнее).
- Активный маршрут один (`config.yaml` → `model`), а не набор live-адаптеров:
  `dshr serve` применяет правку без рестарта (раунд 161), остальные команды
  собирают провайдера на старте.
- Каталог отражает только адаптеры `dshr` (DeepSeek Messages и
  OpenAI-compatible), а не полный pi-ai-каталог upstream; Anthropic/Gemini
  появятся вместе с адаптерами. Поэтому не переносятся Gemini-ограничения
  уровней, `inputModalities`, native-auth цепочки (Bedrock/Vertex/OAuth) и
  Responses API.
- React-примитивы/слоты upstream не переиспользуются: секция рендерится
  Leptos-шеллом; слоты для плагинов — provider-card/footer.
- Per-model `thinkingLevelMap` перенесён по семантике upstream (раунд 153):
  стандартные уровни `off`…`high` можно не перечислять — они получают
  значение из таблицы ремапа (`minimal`→`low`), `xhigh`/`max` — opt-in, а
  `null` объявляет уровень неподдерживаемым. Осталось отличие: бюджеты
  thinking (`thinkingBudgetTokens` у старых Anthropic-моделей) и
  `output_config.effort` не ремапятся по семейству модели — значение из
  `models.yaml` уходит как есть, а OpenAI-адаптер при отсутствии effort не
  шлёт reasoning-параметр вовсе (upstream подставляет `high` и всегда шлёт
  `thinking`) — см. `docs/adr/043-reasoning-effort-wire.md`.
- Reasoning читают все команды: резолв общий (раунд 152), поэтому
  `run`/`tui`/`acp`/`schedule` больше не env-only.
- `models.yaml` — строгая схема с полной заменой профиля и revision-fence, а
  не settings-движок DSH с path-ops; неизвестные поля документа — ошибка
  схемы, а не сохраняемый хвост.
- Account-каталог статический: live-listing DeepSeek Account не переносится,
  account-строка read-only, но сохраняет действие «Use», пока в шелле нет
  composer-пикера.
- Языки — ru/en: `Lang` общий с CLI/TUI, восемь локалей upstream не
  переносятся (решение зафиксировано в PARITY/TECH-DEBT).
- Composer-пикер модели — уровень шелла, не секции; остаётся отдельной
  задачей. Settings-namespace setup-card не дублируется: первый ключ собирает
  онбординг-шаг; отсутствующий провайдер добавляется через Add.
- `settings.onboarding` не монтируется: в шелле нет координатора плагинных
  шагов; онбординг — shell-компонент `Onboarding` (welcome → DeepSeek-ключ),
  а не секция Models. `settings.models.sign-in` смонтирован глобально, поэтому
  плагин входа доступен и онбордингу, и странице Models.
- Пиксельный diff не гейт: переносятся структура, состояния и поведение;
  визуальные токены — по текущему CSS `dshr`.
