# HTTP API

`dshr serve` поднимает HTTP/SSE-сервер и встроенный Web UI на одном порту.

```sh
dshr serve --bind 127.0.0.1 --port 55678
# token печатается при старте; можно задать DSHR_API_TOKEN
```

Аутентификация — `Authorization: Bearer <token>`. Для SSE допускается `?token=<token>`, потому что `EventSource` не умеет задавать заголовки. `/v1/health` публичный. Поле `language` (`ru`/`en`) отдаёт `ui.language` из
`config.yaml`: веб-UI статичен и не может прочитать конфиг сам, поэтому язык
секции Models приходит вместе с рукопожатием.

## REST

| Метод | Путь | Тело / параметры | Ответ |
|---|---|---|---|
| GET | `/v1/health` | — | `{status, version, language, desktop, credential_onboarding, default_preset, enter_to_send, permission_mode, unsafe_eval}`; `home`/`workspace`/`profile`/`license` добавляются только с валидным токеном/cookie |
| GET | `/v1/tools` | — | `{tools: [{name, description, input_schema}]}` |
| GET | `/v1/plugins/search` | `?q=` | `{packages: [{name, version, description}]}` (npm registry) |
| GET | `/v1/plugins/info` | `?name=` | npm metadata (version/description/homepage/repository) |
| GET | `/v1/plugins/catalog` | `?q=&category=&limit=` | `{packages: [{name, description, category, tags, verified}], total, categories}` |
| GET | `/v1/plugins/catalog/{name}` | — | `{package, rating, reviews: {average, count}, installed}` |
| GET | `/v1/plugins/ratings` | — | `{ratings: {name: 1..5}}` |
| POST | `/v1/plugins/rate` | `{name, rating}` | `{ok}` (сохраняет локальную оценку) |
| GET | `/v1/plugins/reviews` | `?name=` | `{average,count,reviews}` или `{plugins:{name:{average,count,reviews}}}` |
| POST | `/v1/plugins/review` | `{name,rating,text}` | `{ok,average,count}` (локальный отзыв ≤2000) |
| POST | `/v1/plugins/install` | `{name}` | `{ok, output}` — запускает `plugin npm add` (bearer-token) |
| GET | `/v1/plugins/installed` | — | `{plugins: [{name, enabled, package, version}]}` (`package`/`version` — из манифеста npm-пакета; `null` для файловых плагинов) |
| POST | `/v1/plugins/toggle` | `{name, enabled}` | `{ok, output}` (enable/disable) |
| POST | `/v1/plugins/remove` | `{name}` | `{ok, output}` |
| POST | `/v1/plugins/update` | `{name}` | `{ok, output, package?, version?}` — `plugin npm update <name>` (сохраняет alias; неизвестный плагин → 404) |
| GET | `/v1/plugins/updates` | — | `{plugins: [{name, package, installed, requirement, latest, update_available, error}]}` — `latest` берётся из registry с учётом диапазона wrapper'а (`^1.0.0` не получает 2.0.0) |
| GET | `/v1/plugin-settings` | — | `{namespaces: [{plugin, namespace: {ns, autoGenerate, schema, value, base, user, secrets, revision, applies}}]}` — дескрипторы настроек запущенных плагинов; секреты уже вырезаны sidecar'ом, `401` без токена, `501` без супервизора |
| POST | `/v1/plugin-settings` | `{plugin, ns, patch, revision?}` | `{namespace}` — правка пользовательского слоя; `409 {error, revision}` при устаревшей ревизии, `404` неизвестный плагин/пространство имён, `400` отклонённое значение |
| GET | `/v1/config/model` | — | `{provider, active_provider, model, base_url, routes, note}` (`active_provider` — живой адаптер) |
| POST | `/v1/config/model` | `{provider, model, base_url?, reasoning_effort?}` | `{ok, restart_required: false, applied, active_provider, apply_error, provider, model}` (пишет user-слой `config.yaml`, 0600; ключи не принимает; reload — сразу) |
| GET | `/v1/config/ui` | — | `{language, credential_onboarding, default_preset, enter_to_send}` (`ui.*` из user-слоя) |
| GET | `/v1/desktop/update` | — | `{available, channel, status}` — read-only зеркало `<home>/desktop-update-state.json` (десктопный updater; `status.phase`, `status.errorKind` — `network`/`disk`/`checksum`/`asset`/`install`/`other`) |
| POST | `/v1/config/ui` | `{language?, credential_onboarding?, default_preset?, enter_to_send?}` | `{ok, language, default_preset}` (язык — `en`/`ru`, preset — `plan`/`coding`/`question`/`orchestration`; пишет `config.yaml`, 0600; следующее рукопожатие/перезагрузка видит новое значение) |
| GET | `/v1/config/providers` | — | `{revision, credentials_revision, active, catalog, providers[], note}`; строка несёт `key_reference`, `key_env_fallbacks`, `missing_variable`, `credential_*` |
| GET | `/v1/config/providers/events` | `?token=` | SSE: `providers` (snapshot), `apply_error`, `resync` |
| PUT/DELETE | `/v1/config/providers/{id}` | профиль / `?expected_revision=` | `{ok, revision, applied, active_provider, apply_error}` (`409` при устаревшей ревизии) |
| PUT/DELETE | `/v1/credentials/{reference}` | `{value, expected_revision?}` / ревизия | write-only ключ; та же тройка `applied`/`active_provider`/`apply_error` |
| GET | `/v1/sessions` | — | `{sessions: SessionSummary[]}` |
| POST | `/v1/sessions` | `{title?, cwd?}` — `cwd` — абсолютный существующий путь проекта; без него workspace сервера | `{session: SessionHeader}` |
| GET | `/v1/sessions/{id}` | — | `{session, messages}` |
| PATCH | `/v1/sessions/{id}` | `{title}` (1–200 chars, без control) | `{session}` — заголовок пишется в journal header и уходит в SSE-фид сессий |
| DELETE | `/v1/sessions/{id}` | — | `204` — удаляет каталог сессии (занятая сессия → `409`); строка уходит из кэша списка и SSE-фида (`{"removed": id}`) |
| GET | `/v1/sessions/{id}/export?token=…` | — | `text/markdown` (`Content-Disposition: attachment`) — транскрипт: заголовок, метаданные, реплики, tool-вызовы/результаты (результаты обрезаны до 4000 символов), reasoning в `<details>` |
| POST | `/v1/sessions/{id}/turns` | `{prompt, preset?, access?, attachments?}` | `{accepted: true}` (при `session.auto_title` заголовок генерируется в фоне); `preset` — `plan`/`coding`/`question`/`orchestration`; `access` — `read_only`/`workspace_write`/`danger_full`/`auto_review` (решения по approvals принимает LLM-ревьюер, каждое — строка в `<home>/review-audit.jsonl`) |
| GET | `/v1/sessions/{id}/events` | SSE | поток `ServerEvent` |
| GET | `/v1/sessions/{id}/queue` | — | `{turns: [{prompt, preset?, access?, attachments?}]}` — сохранённая очередь follow-up'ов |
| PUT | `/v1/sessions/{id}/queue` | `{turns: [...]}` (≤ 20, ≤ 64 МиБ) | `{turns: n}` — атомарная запись `<session>/queue.json` (0600) |
| POST | `/v1/sessions/{id}/queue/drain` | `{}` | `{started: bool}` — запускает первый сохранённый turn через собственный HTTP-вход (`x-dshr-queued`), если сессия свободна |
| POST | `/v1/sessions/{id}/cancel` | `{}` | `{cancelled}` |
| POST | `/v1/sessions/{id}/approvals/{approval_id}` | `{approved}` | `{resolved}` |
| POST | `/v1/sessions/{id}/questions/{question_id}` | `{answer}` | `{resolved}` |

`ServerEvent` (JSON, поле `type`): `text`, `tool_start`, `tool_end`, `approval`, `review`, `question`, `queue`, `turn_started`, `done`, `cancelled`, `error`.

`attachments` элемента: `{name?, media_type, data}` (base64). До 5 штук по
8 МиБ: изображения PNG/JPEG/WebP/GIF уходят image-блоками; PDF
(`application/pdf`) извлекается в текст (сканированный PDF без текстового
слоя → `422`); текстовые файлы (`text/*`, json/xml/yaml/toml/csv и
расширения вроде `.md`/`.rs`/`.log`) инлайнятся как
`Attached file: <name>` (≤ 128 КиБ символов на файл); остальные типы → `415`.

Пример:

```sh
TOKEN=... BASE=http://127.0.0.1:55678
SID=$(curl -s -X POST $BASE/v1/sessions -H "Authorization: Bearer $TOKEN" \
  -H 'content-type: application/json' -d '{}' | jq -r .session.id)
curl -s -X POST $BASE/v1/sessions/$SID/turns -H "Authorization: Bearer $TOKEN" \
  -H 'content-type: application/json' -d '{"prompt":"hello"}'
curl -N "$BASE/v1/sessions/$SID/events?token=$TOKEN"
```

## JSON-RPC

`POST /v1/rpc` принимает JSON-RPC 2.0. Реализованы методы:

- `session.list` → `{sessions}`
- `session.get` `{id}` → `{session, messages}`
- `session.create` `{title?}` → `{session}`

Ошибки — стандартный объект `error` с кодами `-32601` (метод не найден), `-32602` (параметры), `-32000` (внутренняя ошибка).

## Web UI

`GET /` отдаёт Leptos CSR-приложение: список сессий, чат со стримом, карточки инструментов, approvals, панель Plugins (tools + поиск npm), переключатель темы light/dark
(localStorage, `?theme=light`) и версия сервера. Исходник — `crates/web` (trunk + wasm-bindgen), собранный `dist/` встроен в сервер. Пересборка: `cd crates/web && trunk build --release`.

| GET | `/v1/fs/dirs?path=…` | — | подкаталоги для дерева выбора папки (loopback only) |
