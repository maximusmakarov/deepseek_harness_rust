# 044. Live apply настроек Models: RwLock-провайдер, reloader и события

- **Статус:** Accepted (реализовано в раунде 161; этап 6 [MODELS-PORT](../MODELS-PORT.md))
- **Дата:** 2026-12-07
- **Уточняет:** [043](043-reasoning-effort-wire.md) (effort живёт на конфиге соединения), [MODELS-PORT](../MODELS-PORT.md) этап 5
- **Влияет на:** CONFIG.md, API.md, SERVER.md, PARITY.md, MODELS-PORT.md, TECH-DEBT.md, ROUNDS.md

## Контекст

`dshr serve` собирает провайдера один раз на старте: `crates/cli/src/serve_cmd.rs`
→ `provider_router::build` → `AppState.provider: Arc<dyn LlmProvider>`. Поэтому
правка профиля, ключа, retry или активной модели в Settings → Models
записывается в `models.yaml`/`credentials.json`/`config.yaml`, но применяется
только после рестарта. Это последний незакрытый пункт этапа 5 порта
`ui-settings-models`: upstream применяет настройки в живом процессе через
settings-события и пересборку соединения.

Ограничения:

- `AppState` — `Clone` и передаётся в каждый turn; провайдер читается в 11
  местах (`models_api`, `set_model_config`, `start_turn`, title, session create).
- `provider_router::build` живёт в `crates/cli`; `dshr-server` не должен
  зависеть от CLI (циклическая зависимость), поэтому сервер получает не
  реализацию, а **reloader-замыкание**.
- Встроенный server может быть запущен с `--provider/--model` (desktop
  передаёт их) и с cassette (`ReplayProvider`); live apply не должен ломать
  эти режимы.
- Настройки уже revision-fenced; конкурентные записи из двух вкладок
  отвергаются `409`.

## Решение

1. **Провайдер — заменяемый слот.** `AppState.provider` становится
   `Arc<RwLock<Arc<dyn LlmProvider>>>`; все места чтения используют
   `state.provider()` (клон Arc под кратким read-lock). In-flight turn
   продолжает работать со старым `Arc`; новый turn видит новый провайдер.

2. **Reloader — замыкание из CLI.** В `AppState` добавляется
   `Option<Arc<dyn Fn() -> Result<Arc<dyn LlmProvider>, String> + Send + Sync>>`.
   `serve_cmd` собирает его из `ConfigLoader::new(home, profile)` и
   `provider_router::build`; `--provider/--model` остаются fallback'ом, если в
   `config.yaml` нет выбранного маршрута. Cassette-режим reloader не получает.

3. **Применение после записи.** `POST /v1/config/model`,
   `PUT/DELETE /v1/config/providers/{id}`, `PUT/DELETE /v1/credentials/{reference}`
   после успешного commit вызывают reload под `settings_mutex`:
   - успех — swap и `applied: true`;
   - ошибка — настройки остаются записанными, старый провайдер продолжает
     работать, ответ получает `applied: false` + `apply_error`.

   Rollback настроек не делается: пользователь видит сохранённое состояние и
   диагностику, следующий успешный reload или правка чинит процесс.

4. **Внешние правки.** Фоновый poller (`DSHR_SETTINGS_POLL_MS`, по умолчанию
   2000, `0` — выключен) сравнивает `(mtime,len)` `models.yaml`,
   `credentials.json`, `config.yaml`; изменение → reload + broadcast. Ошибка
   парсинга → событие `apply_error`, старый провайдер жив.

5. **События.** `GET /v1/config/providers/events?token=…` (SSE, тот же bearer)
   шлёт `providers` при успешном применении и `apply_error` при неудаче;
   `resync` — при отставании. Web-секция подписана на поток, обновляет
   snapshot, не сбрасывая открытый черновик; `409` запускает перезагрузку
   snapshot с диагностикой.

6. **Контракт API.** `restart_required` остаётся полем ответа для старых
   клиентов, но всегда `false`; новые поля — `applied`, `active_provider`,
   `apply_error`. Тексты «applies after restart» удаляются из UI/i18n, note в
   `GET /v1/config/providers` меняется на описание live apply.

## Реализация (раунд 161)

- `AppState.provider` — `Arc<RwLock<Arc<dyn LlmProvider>>>`, чтение через
  `AppState::provider()`; в `start_turn` снимок берётся один раз, поэтому
  turn доигрывает старым адаптером.
- `dshr_server::Reloader` — замыкание из CLI; `serve_with_reloader` — вход
  `dshr serve`, `serve` остаётся без reloader'а для тестов и встраивания.
  `build_reloader` (`crates/cli/src/serve_cmd.rs`) перечитывает
  `ConfigLoader` и отдаёт `provider_router::build`; cassette-режим reloader
  не получает.
- `models_api::apply_settings` берёт `settings`-mutex, пересобирает
  провайдера в `spawn_blocking`, меняет слот и рассылает snapshot или
  `apply_error`. Его вызывают `POST /v1/config/model`,
  `PUT/DELETE /v1/config/providers/{id}` и `PUT/DELETE /v1/credentials/{reference}`.
- `AppState::spawn_settings_watch` сравнивает `(mtime, len)` `config.yaml`,
  `models.yaml`, `credentials.json`; интервал — `DSHR_SETTINGS_POLL_MS`
  (по умолчанию 2000 мс, `0` выключает).
- `GET /v1/config/providers/events?token=…` — SSE под тем же bearer-token;
  события `providers`, `apply_error`, `resync`.
- Web-секция подписана на поток, применяет snapshot только при неубывающей
  `(revision, credentials_revision)`, не трогает `editing`-draft; `409`
  перезагружает snapshot и оставляет карточку открытой.
- R12: строка отдаёт `key_env_fallbacks` — исторические переменные, которые
  `provider_router::read_secret` пробует после эффективной ссылки; UI
  показывает их рядом с ней.

## Последствия

- Закрывается live apply-срез этапа 6 `MODELS-PORT` (критерий закрытия этапа 5): смена модели, endpoint'а, retry и ключа
  применяется без рестарта; при ошибке reload старое соединение продолжает
  обслуживать turn'ы.
- `run`/`tui`/`acp`/`schedule` не меняются: они по-прежнему собирают
  провайдера на старте команды.
- Платим: `state.provider` читается через lock (быстрый read-clone), и
  reloader — `Fn`, а не сериализуемый конфиг; тесты без reloader сохраняют
  прежнее поведение.
- Платим: poller — компромисс вместо `notify`; интервал настраивается, ошибки
  не роняют сервер.
- Платим: удаление активного провайдера/ключа фиксируется в настройках, но
  runtime сохраняет старый провайдер до следующего успешного reload; UI обязан
  показать `apply_error`, иначе пользователь решит, что удаление применилось.

## Альтернативы

- **Новый crate `dshr-provider` и прямой вызов из сервера** — чище по
  зависимостям, но переезд `provider_router` затрагивает пять CLI-команд;
  reloader-замыкание даёт тот же live apply без переезда.
- **Пересоздавать `AppState`/сервер** — теряются сессии, агенты и SSE;
  отклонено.
- **`notify`-watcher** — новая зависимость и платформенные различия ради
  задержки <2 с; poller достаточен и тестируется без гонок.
- **Rollback записи при ошибке reload** — гонка с конкурентной вкладкой и
  потеря пользовательской правки; отклонено в пользу `applied: false`.
