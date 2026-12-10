# HTTP/SSE server

```sh
dshr serve --bind 127.0.0.1 --port 4317 --rate-limit 60
```

- Bearer auth: `Authorization: Bearer <token>`; токен генерируется, если не задан, и печатается при старте. Для `--bind` на loopback (`127.0.0.1`, `::1`) `GET /` дополнительно ставит `HttpOnly; SameSite=Strict` cookie `dshr_session` (per-process случайное значение, не bearer); same-origin Web UI и SSE используют её, поэтому токен в браузере/десктопе вводить не нужно. На LAN-bind (`0.0.0.0`) cookie не ставится — нужен bearer или `?token=…`.
- `/v1/health` не требует auth и не лимитируется; отдаёт `{status, version, language, desktop, credential_onboarding, default_preset, permission_mode, unsafe_eval, home, workspace, profile, license}`. `desktop` — маркер `DSHR_DESKTOP` (десктопная оболочка владеет онбордингом), `credential_onboarding` — `ui.credential_onboarding`, `language` читается из user-слоя на каждый запрос (Settings меняет язык без рестарта); `unsafe_eval` — включён ли opt-in `--allow-unsafe-eval` для CSP plugin-кадров; `home`/`workspace`/`profile`/`license` — локальная идентичность для секции Account и отдаются **только авторизованному** клиенту (публичное рукопожатие несёт лишь UI-переключатели).
- Rate limit: `--rate-limit N` или `DSHR_RATE_LIMIT` — N запросов/мин **на bearer-токен**; `0` отключает. Неавторизованные запросы делят bucket `anonymous`.
- При превышении: `429`, `Retry-After: 60`, JSON `{"error":"rate limit exceeded"}`.
- Счётчик — фиксированное окно 60 с в памяти процесса; несколько инстансов не координируются.

## API

`GET /openapi.json` — OpenAPI 3.1 спецификация.

`POST /v1/sessions` принимает `cwd` (абсолютный существующий проект);
`GET /v1/fs/dirs?path=…` отдаёт подкаталоги для дерева выбора папки (только
loopback-сервер),
`/v1/sessions`, `/v1/sessions/{id}`, `/v1/sessions/{id}/turns` (`preset` —
`plan`/`coding`/`question`/`orchestration`: plan/question/orchestration
read-only, coding keeps the server mode; `access` — `read_only`/
`workspace_write`/`danger_full`/`auto_review`: full access разрешён на
workspace-сервере после явного подтверждения в UI, на read-only сервере — нет;
`auto_review` отдаёт would-be approvals LLM-ревьюеру (аудит — `<home>/review-audit.jsonl`);
каждый turn выполняется в `cwd` своей сессии (папка проекта), а не в cwd
запуска сервера; `--max-steps` по умолчанию 24 (запросов к модели за ход);
`attachments` — до 5 inline вложений по 8 МиБ: PNG/JPEG/WebP/GIF идут
image-блоками, PDF извлекается в текст (текстовый слой; без слоя — 422),
текстовые файлы (txt/md/json/csv/yaml/… — по media type или расширению)
инлайнятся с заголовком `Attached file: <name>`; прочие типы — 415),
`/v1/sessions/{id}/events` (SSE; snapshot `GET /v1/sessions/{id}` несёт
aggregate `usage`/`last_input_tokens`/`steps`/`llm_ms`), `/v1/sessions/{id}/cancel`, `/v1/sessions/{id}/permission` (GET/PUT
`preset`/`access`; PUT применяется к уже идущему turn'у: следующий tool call
видит новый уровень, а переход в `danger_full` снимает ожидающий approval и
отпускает turn), approvals, `/v1/rpc`.

`/v1/config/model` (GET/POST) — активный маршрут/модель/base URL и reasoning effort (`reasoning_effort`: пустое значение убирает ключ, непустое обязано быть объявленным уровнем модели, иначе `400`). POST пишет `config.yaml` и сразу применяет его: ответ несёт `restart_required: false`, `applied`, `active_provider`, `apply_error`.

`/v1/config/providers` (GET) — каталог провайдеров, сохранённые профили и
активный выбор из `<home>/models.yaml`; блок `active` содержит `provider`,
`model` и `reasoning_effort` (уровень активной модели или `null`), а элементы
моделей — `reasoning_efforts` (объявленные уровни; значение `null` помечает
уровень неподдерживаемым) и каталоговые `reasoning_levels` (см.
[CONFIG](CONFIG.md#models-провайдеры-и-списки-моделей)). Строка профиля
отдаёт эффективную ссылку ключа с источником, `key_env_fallbacks`
(исторические переменные после неё) и `missing_variable`.

`GET /v1/config/providers/events?token=…` — SSE Models-страницы: `providers`
со свежим snapshot после успешного reload, `apply_error` с диагностикой,
`resync` при отставании. Поток открыт всё время, пока вкладка Settings жива;
события приходят и после записей другого клиента, и после внешней правки
файлов.
`POST /v1/credentials/describe` (`references`) — состояние и маска до 64
ключей (без значений); `PUT /v1/credentials/{reference}`
(`{value, expected_revision}`) — write-only запись, `DELETE` с ревизией.
`POST /v1/config/providers/welcome` (`version`) — подтверждение first-run
notice (durable, без revision-fence).
`POST /v1/config/providers/discover` (`protocol`, `base_url`, `api_key_env`) —
спрашивает endpoint о списке моделей (`data`/`models`, OpenAI и
Anthropic-форматы) и возвращает кандидатов; ключ читается только из окружения.
`PUT /v1/config/providers/{id}` заменяет профиль (`expected_revision`,
`protocol`, `base_url`, `api_key_env`, `models`, `retry`), `DELETE` с
`?expected_revision=N` возвращает каталог по умолчанию; устаревшая ревизия —
`409`, неизвестный маршрут — `404`/`400`. Все записи, меняющие провайдера
(модель, профиль, ключ), пересобирают адаптер и отвечают
`applied`/`active_provider`/`apply_error`: при ошибке reload настройки
остаются сохранёнными, а turn'ы продолжает обслуживать прежний адаптер.

## Live reload

- `dshr serve` получает reloader из `ConfigLoader` + `provider_router::build`;
  `--cassette` его не получает.
- Внешние правки `config.yaml`, `models.yaml`, `credentials.json`
  подхватываются поллером: `DSHR_SETTINGS_POLL_MS` (по умолчанию 2000 мс,
  `0` — выключить). Он сравнивает `(mtime, len)`, а не содержимое.
- Провайдер — заменяемый слот `Arc<RwLock<Arc<dyn LlmProvider>>>`: новый turn
  видит новый адаптер, начатый turn доигрывает старым.
- `run`/`tui`/`acp`/`schedule` по-прежнему собирают провайдера на старте
  команды; live apply — свойство `dshr serve`.
- Решение и границы: [ADR-044](adr/044-live-provider-reload.md).
