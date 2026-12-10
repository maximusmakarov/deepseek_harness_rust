# Журнал раундов паритета (1–160)

Цель: довести `dshr` до паритета с DSH 0.2.2-rc.3 / официальным `apps/desktop`
(и community-плагином `dsh-desktop`). Каждый раунд — код/документация +
проверка. Итоговая сверка: 422 root-тестов (+3 ignored), 38 desktop-тестов и
11 unit-тестов web-крейта = **471**; bridge harness 121, client-half smoke 89, `clippy`/`fmt`/`deny` чисто, release-бинарь
воспроизводим.

| Раунд | Срез | Ключевые коммиты |
|---|---|---|
| 1–7 | Фундамент: ACP audio/stdio MCP, WASM component/WIT + Ed25519, Leptos UI, Tauri shell, релизные артефакты, durable jobs, `apply_patch`/`ask_user`, onboarding, provider setup, профильные плагины, скачивание обновлений | `592a5a3` `b5e69dc` `14a4434` `49f0f54` |
| 8 | Импорт DSH v4 (`sessions import`) | `9296202` |
| 9 | Детерминированные релизные архивы | `102b7b2` |
| 10 | LLM-заголовки в `run` | `804b2d8` |
| 11 | npm-поиск плагинов (`plugin npm search/info`) | `8ab7901` |
| 12 | Safe mode (пропуск MCP/Cordis/WASM) | `fb6321a` |
| 13 | Режимы окна и macOS material | `a371647` |
| 14 | Панель Plugins в Web UI + npm discovery | `f396c38` |
| 15 | MCP elicitation (stdio) | `8b9c436` |
| 16 | Last-known-good профиль и rollback | `e454037` |
| 17 | HTTP elicitation в POST-SSE | `c152079` |
| 18 | Elicitation в фоновом GET-SSE | `9f128ed` |
| 19 | LLM-заголовки в server | `b59e879` |
| 20 | LLM-заголовки в TUI | `bf1eb2f` |
| 21 | Linux/Windows desktop packages в release CI | `67f3f32` |
| 22 | Установка скачанных macOS-обновлений | `1377a62` |
| 23 | Воспроизводимый release-бинарь; recovery-меню | `d904709` `ebefd43` |
| 24 | Network/port в трее | `20ed6dd` |
| 25 | `ask_user` в ACP через elicitation | `3918587` |
| 26 | Extended window mode | `e45032d` |
| 27 | PARITY refresh; drag-and-drop папки | `c5b0c04` `ce58cd4` |
| 28 | Каналы обновлений Stable/Beta | `fdb1c9e` |
| 29 | Тема Web UI и версия сервера | `8f3a673` |
| 30 | Recovery-окно (data URL + Tauri-команда) | `729d858` |
| 31 | ACP `session/list` | `0c73f7d` |
| 32 | ACP `session/set_mode` и режимы | `75bbe89` |
| 33 | ACP `session/close` / `session/resume` | `832c512` |
| 34 | Профили/config в recovery-окне | `63d3b48` |
| 35 | Frameless extended + кастомный titlebar | `6416cf9` |
| 36 | Tool-карточки с summary/результатом в Web | `ec72e56` |
| 37 | Developer ID/notarization-тулинг | `73f0b27` |
| 38 | Diff-детали инструментов в TUI | `40bf803` |
| 39 | Persistent bash на Unix | `aebd8ed` |
| 40 | Disable/enable всех плагинов из recovery | `56142fe` |
| 41 | Массовый импорт DSH (`--all`) | `49aebb3` |
| 42 | `plugin npm enable/disable` | `a1e5d54` |
| 43 | По-плагинные переключатели в recovery | `2c2d915` |
| 44 | Windows sandbox в CI; Homebrew-бутылки | `c878451` `e7f6b56` |
| 45 | Cordis audit-log | `cac7a35` |
| 46 | Release dry-run; блокеры; terminal-шимы | `c1af38e` `e0a9f8b` `2ce54d3` |
| 47 | Bundle-слои профиля | `0fe234a` |
| 48 | Зависимости бандлов и cycle-check | `4cd6f73` |
| 49 | Патчи профиля | `edd1747` |
| 50 | Патчи бандлов | `a38e1d7` |
| 51 | Semver-требования бандлов | `b583185` |
| 52 | Cordis fs-гранты | `44e51e2` |
| 53 | Установка плагинов из Web UI | `8b68b48` |
| 54 | Web-менеджер установленных плагинов | `08b8813` |
| 55 | npm-инфо пакета в UI | `61773b4` |
| 56 | macOS DMG | `e5225ee` |
| 57 | Featured-каталог плагинов | `fa97784` |
| 58 | Финальная проверка (build/deny/repro/DMG/UI) | `96d2a30` |
| 59 | Локальные оценки плагинов; сверка счётчиков | `1cc955f` `f6793dd` |
| 60 | Итоговая сводка и финальная проверка | `47b3496` |

## Пост-60

- GHCR: OCI-publisher бутылок (`scripts/publish-bottle-ghcr.py`), job
  `bottles-ghcr`, формула `dshr-ghcr.rb`; push проверен против mock-регистра.
- Market: локальные отзывы + агрегаты ★/count (`/v1/plugins/review(s)`).
- WASM: hot reload (fingerprint watcher + `/v1/plugins/reload`).
- GHCR: реальный push/pull OCI-бутылки подтверждён в Actions.
- Bottle: `package-bottle.sh` создаёт dist до записи; macOS build проверен.
- Desktop: Linux/Windows сборка и упаковка (tar/deb/zip) проверены в Actions;
  добавлен Windows `icon.ico`, vibrancy оставлен macOS-only.
- Windows: runtime-тест AppContainer прошёл на windows-latest (запись внутри/снаружи workspace) добавлен
  в CI; реальный Windows-хост по-прежнему недоступен.
- 61: `ToolRegistry` стал общим мутируемым handle'ом (Arc+RwLock, generation,
  `unregister`/`remove_prefix`/`register_all`), `dshr_cordis::CordisManager`
  владеет sidecar'ами и синхронизирует их с конфигом; watcher по mtime
  (пакеты плагинов + profile/user config), broadcast-события, `sync()`
  add/remove/restart. `a86b91b`
- 62: `GET /v1/plugins/status`, `POST /v1/plugins/reload`, live
  `/v1/plugins/installed`, клиентские маршруты; `dshr serve` собирает
  serving-реестр и супервизор (с тем же allow/deny), watcher включён по
  умолчанию (`--no-watch-plugins` отключает). `09d7d79`
- 63: клиентская половина `dsh.client` — sandboxed iframe (opaque origin, CSP
  без сети, bundle base64→blob), `postMessage`-мост v1, слот `panel`,
  `ctx.action(close|reload)`; панель плагинов в Web UI со статусом и Reload,
  deep link `?token=…&plugin=…`. `3aeb461`
- 64: мост v1.1 — референсная регистрация `{name,id,title,order}`,
  `ctx.slots.inject`/`ctx.effect` с dispose, `onTheme`, `deactivate` без потери
  регистраций; node-харнесс моста в `cargo test`; шелл: persistent stage с
  несколькими iframe, вкладки слотов, resize, live-тема, `immediately`-монтаж,
  действия compose/notify. `b8bf8ef` `19c83f3`
- 65: capability-ассеты для многофайловых бандлов (`/asset/{capability}/…`,
  TTL, confined, CSP по origin) и module-table шим; серверные тесты режима.
- 66: headless smoke `scripts/plugin-smoke.py` (28 проверок: слоты, resize, тема,
  действия, eager, inject-порядок, ошибки плагина, exports-карта, многофайловый и
  module-table бандлы, hot reload открытой панели); Replica-оценка клиентской
  половины 98.0/100 (must 12/12).

- 67: eval-набор (ROADMAP 2.12): `evals/tasks/*.json` (10 задач) +
  `crates/cli/tests/evals.rs`; гейт success 10/10 и бюджет токенов на задачу,
  отчёт `target/evals/report.json`, джоба `evals`.
- 68: perf-гейты §20: `crates/perf` (`cargo test -p dshr-perf --release`) —
  промпт (100 инструментов), append+fsync, поиск 10k событий, сборка
  turn-контекста и память на 100k токенов; регресс > 20 % — блокер, джоба `perf`.
- 69: live-гейт compaction 100k: `crates/compaction/tests/live_gate_100k.rs` —
  сессия > 100k токенов, сохранение последних turn'ов дословно, reopen и
  продолжение после сжатия.
- 70: браузерный e2e `scripts/web-e2e.py` (headless Chrome/CDP, stdlib) +
  джоба `web-e2e`; попутно исправлен баг Web UI: «New session» не выбирала
  созданную сессию (отправка падала с «no session»).

- 71: plugin market: каталог `crates/server/src/catalog.json` получил
  `category`/`tags`/`homepage`/`verified`; `/v1/plugins/catalog` принимает
  `q`/`category`/`limit` и отдаёт категории; новый
  `GET /v1/plugins/catalog/{name}` — карточка пакета с оценкой, агрегатом
  отзывов и признаком установки; UI показывает категорию; тесты
  `crates/server/tests/plugins_market.rs` (4).

- 72: i18n остатка CLI: 24 новых метода `Lang` + `ExportLabels`; локализованы
  рантайм-сообщения `sessions list/show/export`, `plugin npm *`, `doctor`, префикс
  ошибки (`ошибка[code]`/`error[code]`); справка `plugin npm` и `sessions import`
  (+21 ключ × ru/en); 10 новых интеграционных тестов, `--json` не зависит от языка.

- 73: слоты клиентской половины: фикстура `demo8` с DSH-именами
  (`panel`/`message.action`/`settings.action`); smoke-проверка, что все три имени
  доходят до шелла и рендерятся как вкладки/активации (29/29). Региональный
  монтаж слотов и полный React-набор — вне scope по ADR-013 §5 (в ADR записана
  причина: ленивый монтаж половины не позволяет выбрать регион до загрузки
  бандла).

- 74: Web UI diff: сервер передаёт input инструмента в событии `tool_start`,
  карточка рисует `-old`/`+new` для `edit`, `+`-строки для `write` и тело
  `apply_patch`; e2e расширен вторым ходом (`edit`) и проверяет превью и
  фактическое изменение файла (12/12).

- 75: настройки провайдера в Web UI: `GET/POST /v1/config/model` (маршрут из
  известных, модель, `base_url`; запись user-слоя `config.yaml` атомарно, 0600),
  диалог Settings с подсказкой о перезапуске и явным «ключи — из окружения»;
  e2e расширен проверками загрузки/сохранения настроек (16/16).

- 76: региональный монтаж слотов клиентской половины — отложенная фаза
  [ADR-013](adr/013-cordis-compat.md) §5 («Региональный монтаж слотов»):
  - eager registry-кадр на каждую `dsh.client`-половину (скрытый iframe
    `mode=registry`, порядок `inject`, `immediately`-половины первыми среди
    корней) — панель, сайдбар и диалоги знают о регистрациях до открытия панели;
  - по sandboxed iframe `mode=slot` на каждую регистрацию и на каждое вхождение
    повторяющегося региона (`message.action`, `tool.card`,
    `sidebar.session.action`), с `slot`/`id`/`context`;
  - полный словарь DSH 0.2.2-rc.2 (116 ключей `@deepseek-ai/dsh-client-ui-*`)
    плюс legacy `panel`/`message.action` разложен по 17 регионам шелла
    (`panel`, `sidebar.top/footer/session.action`, `settings.section/icon/action`,
    `message.action`, `tool.card`, `conversation.header`, `composer.actions`,
    `shell.leading/bottom/overlay`, `plugins.add/detail`, `approval.detail`);
    незнакомое имя — fallback в панель плагина;
  - протокол моста v1.2: токен фрейма и режим в каждом сообщении, `region` в
    `slots`/`resize`, `context` повторяющихся регионов, адресный `action-result`
    тому фрейму, который спросил; host-страница встраивает
    `window.__DSHR_FRAME__`, `/v1/plugins/{name}/host` валидирует
    `frame`/`mode`/`slot`/`id`/`context` (400 на мусор).
  - Код: `crates/cordis/src/bridge.js` (таблица `SLOT_REGIONS`, регионы,
    slot-режим), `crates/cordis/src/client.rs` (`FrameSpec`/`FrameMode`),
    `crates/server/src/lib.rs` (валидация host-запроса),
    `crates/web/src/main.rs` (`SlotRegion`/`SlotFrame`/`RegistryFrames`/
    `PanelRegion`, монтаж/снятие регионов диалогов, live-тема, resize, reload).
  - Проверки: `crates/cordis/tests/bridge_harness.mjs` (покрытие каталога,
    slot-режим, регионы), `crates/server/tests/plugins_live.rs` (валидация),
    `scripts/plugin-smoke.py` — 45 проверок в headless Chrome,
    регресс e2e `scripts/web-e2e.py` — 16/16. Replica клиентской половины —
    **98.1/100** (must 13/13, `docs/replica/client-half-parity.md`).
  - React-компоненты, `ownerProps`/hooks/chain/hoc-семантика слотов и
    произвольная инъекция в DOM шелла по-прежнему вне scope.

- 77: экспериментальный enabler React в клиентской половине —
  `dsh.client.runtime`: `package.json` половины может объявить один
  package-relative classic-скрипт; host-страница встраивает его в sandboxed-документ
  и исполняет **до** бандла, половина публикует `window.__DSHR_MODULES__`, а
  module-table бандлы (`__ModuleLoader__.load({id, factory})`) резолвят
  `require(specifier)` из этой таблицы (неизвестный id — явная ошибка с
  подсказкой про `dsh.client.runtime`). Валидация: путь confined к пакету,
  ≤ 8 МиБ, содержимое с `</script>` отклоняется (400), CSP остаётся network-free,
  отдельной подписи у runtime нет.
  - Код: `crates/cordis/src/client.rs` (`ClientHalf.runtime`/`runtime_path`,
    `host_page`/`host_page_assets` принимают байты runtime),
    `crates/server/src/lib.rs` (`plugin_client_host` читает и валидирует runtime,
    `contains_script_close`).
  - React 18.3.1 PoC проверен вручную (в репозиторий не коммитился): React UMD
    в `runtime.js` (143 197 байт) + module-table бандл — рендер в slot-iframe,
    `useState` (клик 0→1), `ctx.onTheme` (тема light) работают.
  - Проверки: cordis lib 21 (+4), server `plugins_live` 9 (+3), smoke — 48/48
    (+3: runtime discovery, host-page runtime-before-bundle, module-table
    require render); workspace 353 passed + 3 ignored (desktop 21, итого 374),
    web-e2e 16/16.
  - Границы: это enabler, а не полная React-совместимость — общей модульной
    таблицы шелла, design-system и SlotMap-семантики по-прежнему нет;
    [ADR-040](adr/040-react-client-half.md) (Proposed) фиксирует тиры A → B → C
    (D не рекомендуется), решение по B/C — за владельцем.

- 78: PoC тира B по [ADR-040](adr/040-react-client-half.md) — общая модульная
  таблица хоста `dsh.client.host_modules`:
  - половина объявляет массив id из allowlist (`react`, `react/jsx-runtime`,
    `react/jsx-dev-runtime`, `react-dom`, `react-dom/client`); незнакомый id
    отклоняется при discovery (`crates/cordis/src/client.rs`: `HOST_MODULES`,
    `HOST_RUNTIME_VERSION`, `host_runtime_url`, `PageRuntime`);
  - host-страница opt-in-кадра добавляет перед бандлом один classic-скрипт
    `GET /v1/runtime/react-18.3.1.js` — версионированный immutable-артефакт
    (React 18.3.1 UMD + ReactDOM UMD + `bootstrap.js`, ~143 КБ;
    `Cache-Control: public, max-age=31536000, immutable`), поэтому браузер
    скачивает React один раз на страницу, а не получает ~140 КБ внутри каждой
    host-страницы; кадры без `host_modules` остаются полностью network-free;
  - порядок исполнения: shared runtime → plugin-shipped `dsh.client.runtime`
    (может переопределять записи) → бандл; контракт `require` не меняется —
    рантайм публикует те же id в `window.__DSHR_MODULES__`;
  - CSP opt-in-кадра: `script-src 'unsafe-inline' blob: <origin сервера>`,
    `connect-src 'none'` и остальные директивы прежние; инъекция через
    Host-header закрыта тем же `request_origin` с валидацией, что и для assets;
  - исходники, MIT-лицензии и контрольные суммы — `crates/server/assets/runtime/`;
    `scripts/check-runtime-assets.sh` проверяет checksums и включён в
    `scripts/check.sh` и CI Linux test job;
  - JS-реалм у каждого iframe свой (изоляция не ломается), поэтому «одна версия
    на страницу» — это один артефакт и одна загрузка, а не общий JS-контекст.
  - Проверки: cordis lib 25 (+4: parse/dedup `host_modules`, отклонение
    незнакомого id, порядок shared → plugin runtime → bundle, отсутствие
    shared-скрипта без opt-in), server `plugins_live` 12 (+3: маршрут и
    заголовки/404, host-страница opt-in ссылается на рантайм и не встраивает
    React + CSP с origin, враждебный Host не инжектируется), smoke — 53/53
    (+5: discovery `host_modules`, immutable-артефакт, host-страница без
    встроенного React, реальный React рендерится из общего рантайма,
    `useState`-интерактивность); workspace 360 passed + 3 ignored (desktop 21,
    итого 381), web-e2e 16/16. Smoke-фикстура `hosted` не содержит React в
    бандле.
  - Границы тира B: design-system `@deepseek-ai/dsh-client-ui-*`, React-контекст
    и композиция шелла, SlotMap-семантика (`ownerProps`, framework-hooks,
    cardinality/scope) по-прежнему отсутствуют; версия React закреплена за
    сервером, у плагинов нет выбора версии; CSP opt-in-кадров открывает origin
    для скриптов. Решение по тиру C — за владельцем, D не рекомендуется.

- 79: C-lite PoC по [ADR-040](adr/040-react-client-half.md) — React-компоненты
  слотов поверх общего рантайма хоста, host-hooks/сервисы, частичный
  design-system шим и один реальный DSH-плагин в conformance:
  - React-режим моста: если в кадре есть host React (`host_modules` содержит
    `react`), `ctx.slots.register(entry, Component)` трактуется как
    React-компонент (референсный контракт), а не imperative-колбэк
    `render(element, props)`. Мост держит один React-root на кадр, перерисовывает
    его при смене темы/host-state/context, ловит ошибки рендера error boundary и
    сообщает их шеллу (`error`); в регионе показывается
    `Plugin render error: …` (`crates/cordis/src/bridge.js`).
  - Host-state и hooks: шелл рассылает `host-state` (`theme`, `wide`, `session`,
    `sessions`) при `ready`, смене сессии/списка и темы
    (`crates/web/src/main.rs`: `push_host_state_all`); в props компонента
    появляются `useTheme()`, `useSession()`, `useSessions(selector?)`,
    `useHostState(selector?)` и `wide` (`wide` сейчас всегда true — записанное
    ограничение). Перерисовка не ремоунтит кадр.
  - Сервисы: `ctx.get('sessions')` отдаёт подмножество референсного сервиса
    (`currentProvideInfo.getSnapshot()`/`subscribe`, `get(id)`, `list()`);
    неизвестное имя — `undefined`, поэтому простой плагин деградирует мягко.
  - Дизайн-система: общий рантайм (148 140 байт: React 18.3.1 UMD + ReactDOM UMD
    + `bootstrap.js` + новый `primitives.js`) публикует независимый **частичный**
    шим `@deepseek-ai/dsh-client-ui-primitives` (`Button`, `StateDot`, `Tooltip`,
    `Icon`, `Spinner` на host React и CSS-переменных темы; не пакет upstream);
    allowlist `HOST_MODULES` в `crates/cordis/src/client.rs` расширен этим id;
    `crates/server/assets/runtime/README.md` и `checksums.txt` обновлены.
  - Conformance: реальный MIT-плагин `@kt11/dsh-deepseek-balance@0.2.1` вендорен
    фикстурой `crates/cordis/tests/fixtures/deepseek-balance/` (upstream-клиентская
    половина без изменений, sha256 `f0a40800…` в `package.json`; host-половина —
    заглушка; в манифесте только добавлен `host_modules`). В smoke он рендерит
    React-карточку в `sidebar.footer.action`, вставляет свой CSS и открывает popup
    по клику; данные показывают ветку «查询失败», потому что host-маршрутов DSH в
    dshr нет — записанное ограничение, рендер и интерактивность не ломаются.
  - Новые smoke-фикстуры: `hooks` (host-hooks и `wide`) и `ui-kit`
    (design-system шим). Проверки: bridge harness 73 (включая
    host-state/`ctx.get`), cordis lib 26, server `plugins_live` 12, smoke —
    60/60 (+7, было 53/53), workspace 361 passed + 3 ignored (desktop 21,
    итого 382), web-e2e 16/16.
  - Границы: это C-lite, а не полный тир C. Остаются C-full: полный
    design-system `@deepseek-ai/dsh-client-ui-*` и SlotMap-семантика
    (`ownerProps`, framework-hooks, cardinality/scope/chain/hoc), React-контекст
    и состояние шелла, композиция между плагинами, host-маршруты DSH-плагинов,
    выбор версии React, настоящий `@dshr/cordis-compat`-шим и расширение
    conformance-набора (сейчас n=1). Решение — за владельцем, D не рекомендуется.

- 80: расширение C-lite conformance до **n=2** и сервисы моста, которых ждут
  референсные плагины ([ADR-040](adr/040-react-client-half.md),
  [PLUGINS.md](PLUGINS.md)):
  - `ctx.get('slots')` — тот же реестр, что `ctx.slots`
    (`inject`/`register`/`remove`/`list`), плюс `entries(key)`;
    `ctx.get('locale')` — минимальный сервис (`getSnapshot()` →
    `{active: "en", locale: "en"}`, `subscribe`); неизвестное имя по-прежнему
    `undefined` (`crates/cordis/src/bridge.js`).
  - `ctx.inject(deps, callback)` — референсный fiber-хелпер: `callback(ctx)`
    вызывается только если резолвятся **все** зависимости, иначе возвращается
    пустой dispose. Опциональные интеграции DSH-плагинов
    (`betterSidebar`/`sidebarRight`/`webTerminals`) в dshr не смонтированы —
    это ровно та штатная деградация, на которую рассчитаны плагины.
  - Диагностика: последняя ошибка кадра доступна изнутри как
    `window.__DSHR_LAST_ERROR__` (`{message, stack}`) без раунд-трипа к шеллу —
    так разбирается несовместимость реального плагина.
  - Conformance n=2: к `@kt11/dsh-deepseek-balance@0.2.1` добавлен
    `dsh-remote@1.1.2` (MIT; клиентская половина upstream без изменений,
    sha256 `5016e5d3…` в `package.json`, host-половина — заглушка, в манифесте
    только добавлен `host_modules`), фикстура
    `crates/cordis/tests/fixtures/dsh-remote/`. Плагин регистрирует React-слоты
    в `conversation.session.header.actions`/`utilities` и
    `sidebar.workspaces.directoryFlow` и активируется без ошибок при отсутствии
    опциональных сервисов.
  - Найденные ограничения conformance-набора (вне n=2, записаны в
    [TECH-DEBT.md](TECH-DEBT.md) и [LIMITATIONS.md](LIMITATIONS.md)):
    `@michengai/dsh-archive-manager` 1.3.6 использует `new Function`/eval →
    нужен `'unsafe-eval'` в CSP (сознательно не включён);
    `@michengai/dsh-skills-manager` 1.4.8 падает на инициализации бандла
    (`Object.assign` над undefined) — нужен триаж исходников.
  - Проверки: bridge harness 79 (+6: alias `ctx.get('slots')`, `register` через
    него, `entries`, `locale`, `ctx.inject`, `__DSHR_LAST_ERROR__`), cordis lib
    26, server `plugins_live` 12, smoke — 63/63 (+3: второй реальный плагин в
    discovery, его registry-кадр без ошибок, монтаж слота в регион
    `conversation.header`), workspace 361 passed + 3 ignored (desktop 21, итого
    382), web-e2e 16/16; shared runtime не менялся (148 140 байт).
  - Границы: набор всё ещё n=2 (цель M5b 5.19 — 8–12 плагинов); мостовые
    сервисы — подмножество (нет проекций `sessions`, `sessionStats` и т.п.);
    eval-based бандлы требуют ослабления CSP, SlotMap-семантика и инъекция в DOM
    шелла по-прежнему вне scope — решение по C-full за владельцем.

- 81: conformance C-lite до **n=4** и доработки React-контракта, найденные
  реальными плагинами ([ADR-040](adr/040-react-client-half.md),
  [PLUGINS.md](PLUGINS.md)):
  - Тип компонента: `React.memo`/`forwardRef` возвращают объект с `$$typeof`, а не
    функцию; `normalize` в host-React-режиме теперь принимает такие типы (раньше
    падало `slot: render is required`).
  - Keyed-регистрации: регистрация с `key` без `id` получает уникальный id
    `<slot>:<key>` (второй key того же слота больше не заменяет первый), а
    `ctx.get('slots').entries(key)` отдаёт референсную форму с `component` и
    `options` для кода, который ищет свои entries.
  - Локали: `ctx.locale.register(ns, dicts)` + `t()` в props компонента
    (английский словарь, `{name}`-подстановки); таймеры `ctx.interval`/
    `ctx.timeout` регистрируются во фрейме и снимаются вместе с ним
    (`crates/cordis/src/bridge.js`).
  - Primitives: шим расширен `JsonBlock`/`MarkdownText` (нужны genui) — теперь
    `Button`, `StateDot`, `Tooltip`, `Icon`, `Spinner`, `JsonBlock`,
    `MarkdownText`; общий рантайм-артефакт — 149 442 байта
    (`crates/server/assets/runtime/`, `checksums.txt` обновлён).
  - Conformance n=4: к `@kt11/dsh-deepseek-balance@0.2.1` и `dsh-remote@1.1.2`
    добавлены `@ruoyang/dsh-plugin-deepseek-balance@1.0.2` (MIT; клиентская
    половина upstream без изменений; плавающий бейдж в `shell.overlay`,
    `ctx.effect`/`ctx.interval`/`ctx.locale`; sha256 `ca700695…` в `package.json`)
    и `dsh-genui@0.3.3` (MIT; тумблер GenUI в `conversation.input.left`,
    регистрации через `React.memo` и keyed-слот `conversation.chat.node`; sha256
    `8f0500ad…`); фикстуры
    `crates/cordis/tests/fixtures/{ruoyang-balance,dsh-genui}/`, host-половины —
    заглушки.
  - Проверки: bridge harness 87 (+8: React-режим с memo-типом, host props/hooks,
    `t()`-место компонента, keyed-ids, форма `slots.entries`), smoke — 66/66
    (+3: discovery двух новых плагинов, рендер бейджа в `shell.overlay`, рендер
    тумблера GenUI в `conversation.input.left`), cordis lib 26, server
    `plugins_live` 12, workspace 361 passed + 3 ignored (desktop 21, итого 382),
    web-e2e 16/16.
  - Границы: набор n=4 (цель M5b 5.19 — 8–12 плагинов); по-прежнему нет полного
    design-system `@deepseek-ai/dsh-client-ui-*`, SlotMap-семантики
    (`ownerProps`/framework-hooks/cardinality/scope), React-контекста шелла и
    композиции между плагинами, host-маршрутов DSH-плагинов и выбора версии
    React; `@michengai/dsh-archive-manager` требует `'unsafe-eval'` в CSP
    (сознательно не включён), `@michengai/dsh-skills-manager` падает на
    инициализации бандла — оба вне набора и ждут триажа.

- 82: C-lite conformance до **n=6** — ещё два реальных MIT-плагина без изменений
  клиентской половины ([ADR-040](adr/040-react-client-half.md),
  [PLUGINS.md](PLUGINS.md)):
  - `dsh-session-superagent@0.10.12` коммитит composer dock
    (`conversation.composer.dock`) и активируется без ошибок; sha256
    `d58f0fa2…`, фикстура
    `crates/cordis/tests/fixtures/dsh-session-superagent/`, host-половина —
    заглушка;
  - `dsh-mnemon@0.5.46` (sha256 `d967402b…`, фикстура
    `crates/cordis/tests/fixtures/dsh-mnemon/`) — крупный multi-region плагин
    (шапка чата, composer, панель, настройки, `plugins.*`): активируется,
    публикует слоты и сверяет собственные shadow-регистрации через
    `ctx.slots.subscribe`/`getVersion`/`entriesOfSlot` — референсная поверхность
    слотов, добавленная в раунде 81, выдержала реальный плагин (правок моста не
    потребовалось).
  - Conformance-набор: 6 реальных MIT-плагинов (4 + 2), все fixture с sha256 в
    `package.json`; `@michengai/dsh-archive-manager` (`'unsafe-eval'`) и
    `@michengai/dsh-skills-manager` (падение на инициализации бандла) остаются
    вне набора.
  - Проверки: smoke — 69/69 (+3: discovery двух новых плагинов, монтаж composer
    dock `dsh-session-superagent`, активация `dsh-mnemon` с публикацией слотов),
    bridge harness 87, cordis lib 26, server `plugins_live` 12, workspace 361
    passed + 3 ignored (desktop 21, итого 382), web-e2e 16/16; общий
    рантайм-артефакт не менялся — 149 442 байта.
  - Границы: набор n=6 (цель M5b 5.19 — 8–12 плагинов); C-full по-прежнему
    открыт — полный design-system `@deepseek-ai/dsh-client-ui-*`, SlotMap-семантика
    (`ownerProps`/framework-hooks/cardinality/scope), React-контекст/состояние
    шелла и композиция между плагинами, host-маршруты DSH-плагинов, выбор версии
    React.

- 83: C-lite conformance до **n=9** — цель [ADR-013](adr/013-cordis-compat.md) §6
  (8–12 реальных плагинов) достигнута; ещё три MIT-плагина с upstream-клиентской
  половиной без изменений ([ADR-040](adr/040-react-client-half.md),
  [PLUGINS.md](PLUGINS.md)):
  - `@99galaxy/dsh-plugin-market@1.2.2` (sha256 `27abb2db…`, фикстура
    `crates/cordis/tests/fixtures/dsh-plugin-market/`) — запись в сайдбаре
    (`sidebar.panellist` → регион `sidebar.footer`), в манифесте только `react`;
  - `dsh-plugin-codegraph-panel@0.6.5` (sha256 `f834fadb…`, фикстура
    `crates/cordis/tests/fixtures/dsh-plugin-codegraph-panel/`) — панель
    `settings.section` (upstream-манифест: `immediately: true`), в фикстуре — только `react`;
  - `@goodandready/dsh-plugin-notify@0.4.9` (sha256 `7a2843fa…`, фикстура
    `crates/cordis/tests/fixtures/dsh-plugin-notify/`) — строки в `plugins.item`
    и `plugins.row.config` (регион `plugins.detail`), primitives + react.
  - Все три активируются, публикуют слоты и не оставляют ошибок; host-половины —
    заглушки, манифест фикстуры опирается на `host_modules`. Conformance-набор:
    9 реальных MIT-плагинов; `@michengai/dsh-archive-manager` (`'unsafe-eval'` в
    CSP) и `@michengai/dsh-skills-manager` (падение инициализации бандла)
    остаются вне набора.
  - Проверки: smoke — 72/72 (+3: discovery трёх новых половин, активация трёх
    плагинов с публикацией слотов, монтаж кадра market в регион
    `sidebar.footer`), bridge harness 87, cordis lib 26, server `plugins_live` 12,
    workspace 361 passed + 3 ignored (desktop 21, итого 382), web-e2e 16/16;
    общий рантайм-артефакт не менялся — 149 442 байта.
  - Границы: числовая цель ADR-013 §6 достигнута (n=9), но это по-прежнему
    C-lite. C-full (полный design-system `@deepseek-ai/dsh-client-ui-*`,
    SlotMap-семантика `ownerProps`/framework-hooks/cardinality/scope/chain/hoc,
    React-контекст/состояние шелла и композиция между плагинами, host-маршруты
    DSH-плагинов, выбор версии React) — решение владельца, а не незакрытая
    C-lite-работа.

- 84: **C1** — host HTTP-маршруты плагинов работают end-to-end
  ([ADR-040](adr/040-react-client-half.md), [PLUGINS.md](PLUGINS.md)):
  - sidecar поднимает **loopback-only** HTTP-сервер (`127.0.0.1`, случайный порт,
    per-process токен), bootstrap даёт `ctx.inject(['webServer'])` +
    `webServer.register({name, kind, path, handler})` с обычными Node
    `(req, res)` и `credentials.resolve(name)` из окружения (ключи не покидают
    sidecar); зарезервированные префиксы (`/v1`, `/dshr`, `/openapi`, UI-ассеты)
    не регистрируются;
  - менеджер после старта читает внутренний инструмент `__dshr_routes` (порт,
    токен, таблица путей), хранит её в `Running` и отдаёт `http_route(path)`
    (только exact-пути); внутренние `__dshr_*`-инструменты отфильтрованы из
    реестра инструментов агента;
  - fallback-прокси сервера: только allowlist, пробрасывает method/query/body
    (request ≤ 1 МиБ, response ≤ 8 МиБ, таймаут 15 с), reserved- и неизвестные
    пути → обычный dshr 404; permissive CORS для opaque-origin кадров (preflight
    отвечает глобальный `CorsLayer`); маршруты живые — reload/stop убирает их из
    allowlist;
  - CSP: кадры с `host_modules` получают `connect-src <origin сервера>` — реальная
    причина «Failed to fetch» в C-lite (браузерный fetch плагина к своему
    маршруту блокировался); внешняя сеть по-прежнему запрещена, кадры без
    `host_modules` остаются network-free;
  - реальная host-половина `@kt11/dsh-deepseek-balance@0.2.1` больше не
    застаблена: upstream host half вендорен дословно (host sha256 `8771ae90…`,
    client sha не менялся — `f0a4080…`); smoke через кадр плагина проверяет
    `/dsh-balance/deepseek` → `500 {ok:false, code:"not-configured"}`,
    `/dsh-usage/sessions?tz=UTC` → `200` c JSON и массивом `sessions`, неизвестный
    путь → dshr 404.
  - Проверки: smoke — 75/75 (+3: проксирование host-маршрута, query/status,
    неизвестный путь), bridge harness 87, cordis lib 26, server `plugins_live`
    14 (+2: `proxies_plugin_host_routes`, `plain_frames_stay_network_free`),
    workspace 363 passed + 3 ignored (desktop 21, итого 384), web-e2e 16/16;
    общий рантайм-артефакт не менялся — 149 442 байта.
  - Границы C1: сервисов `sessions`/`sessionProjections` нет (usage-маршруты,
    строящие статистику по сессиям, отдают пустые/ошибочные данные), нет
    SSE/WebSocket/стриминга, только exact-пути; plugin-маршруты не
    аутентифицированы (как в DSH — публичные для локального web-профиля) и в
    LAN-режиме доступны с интерфейса сервера; sidecar подключается через MCP,
    поэтому meta-инструменты MCP (`list_resources`/`read_resource`/
    `list_prompts`/`get_prompt`) по-прежнему видны в реестре инструментов
    host-only плагина. Полный C-full (design-system, SlotMap-семантика,
    React-контекст шелла, триаж отклонённых плагинов) — решение владельца.

- 85: **C2** — design-system шим расширен с 7 до 30+ экспортов по фактическим
  импортам реальных плагинов, conformance **n=11**
  ([ADR-040](adr/040-react-client-half.md), [PLUGINS.md](PLUGINS.md)):
  - компоненты `Input`, `Switch`, `Checkbox`, `Tag`, `Pill`, `Menu`,
    `MenuSurface` (forwardRef-контейнер), `Modal`, `Toast`, `SegmentedControl`
    (radiogroup + управление стрелками), `SegmentedTabs` (tablist),
    `DisclosureRow`, `PathLabel`, `TextShimmer` — семантика и props взяты из
    фактических вызовов `dsh-mnemon`/`dsh-session-superagent` (`Menu` c
    `items/onSelect/anchor/selectedId/align/side/portal`, `Modal` c
    `title/description/footer/onClose/closeLabel` и порталом, `Toast` c
    `text/tone/holdMs/onDone/icon` и авто-dismiss, `SegmentedControl` c
    `options/value/onChange`, `SegmentedTabs` c `items/value/onChange`,
    `DisclosureRow` c `title/open/expandable/collapsedContent/headerAccessory`);
    прежние `Button`/`StateDot`/`Tooltip`/`Icon`/`Spinner`/`JsonBlock`/
    `MarkdownText` сохранены, `Tooltip` стал `forwardRef`;
  - именованные `Icon*`-компоненты (close/chevron/search/settings/link/refresh/
    warning/skill/check/info/plus/trash/copy) с SVG-глифами и **Proxy-fallback**
    на генерик для любого неизвестного `Icon*`-имени — импорт больше не даёт
    `undefined` (частая причина краха бандла); плюс `writeClipboard`
    (navigator.clipboard + execCommand fallback) и хуки
    `useAnchoredPosition`/`useDismissOnOutsidePointer`;
  - conformance **n=11**: добавлены `dsh-plugin-debugging@0.8.1` (MIT, client
    sha `9b828160…`, фикстура `crates/cordis/tests/fixtures/dsh-plugin-debugging/`)
    и `dsh-plugin-studio@0.3.1` (MIT, client sha `1194c18b…`, фикстура
    `crates/cordis/tests/fixtures/dsh-plugin-studio/`) — клиентские половины
    upstream без изменений (sha256 в `package.json`), host-половины — заглушки;
    обе активируются без ошибок, но их UI, требующий host-сервисов
    (`pluginManager`/settings), остаётся несмонтированным — та же штатная
    деградация, что у `dsh-remote` с опциональными сервисами;
  - smoke: +2 проверки — дерево всех смоделированных примитивов рендерится в
    host-React кадре (12 текстовых маркеров, включая портальные Menu/Modal/Toast),
    а реальные вклады `dsh-plugin-notify`/`dsh-mnemon` монтируются в диалоге
    Plugins без `__DSHR_LAST_ERROR__`;
  - Проверки: smoke — 79/79 (+2), bridge harness 87, cordis lib 26, server
    `plugins_live` 14, workspace 363 passed + 3 ignored (desktop 21, итого 384),
    web-e2e 16/16; общий рантайм-артефакт вырос до **176 725 байт**
    (React + ReactDOM UMD + `bootstrap.js` + `primitives.js`).
  - Границы C2: полного design-system `@deepseek-ai/dsh-client-ui-*` и визуальных
    токенов нет (шим — независимая реализация по фактическим импортам, набор
    компонентов будет расти по мере роста conformance), host-сервисов
    `pluginManager`/`settings` нет (поэтому UI `dsh-plugin-debugging`/
    `dsh-plugin-studio` инертен), SlotMap-семантика, React-контекст шелла и
    композиция между плагинами остаются C-full — решение владельца.

- 86: **Хардненинг C1** — prefix-маршруты, живая таблица маршрутов в статусе,
  фильтр MCP-псевдо-инструментов и loopback-only политика для plugin-маршрутов
  ([ADR-040](adr/040-react-client-half.md) §«Хардненинг C1», [PLUGINS.md](PLUGINS.md)):
  - prefix-маршруты: `webServer.register` принимает `kind: "exact"` и
    `kind: "prefix"`; sidecar матчит exact раньше prefix, среди prefix — самый
    длинный; `CordisManager::http_route` и fallback-прокси сервера работают так
    же (`crates/cordis/src/bootstrap.mjs`, `crates/cordis/src/manager.rs`,
    `crates/server/src/lib.rs`); reserved-префиксы и неизвестные пути остаются
    404;
  - диагностика: `GET /v1/plugins/status` теперь отдаёт per-plugin `routes`
    (живая таблица host-маршрутов) рядом с `tools` — `PluginStatus.routes`
    (`crates/cordis/src/manager.rs`);
  - шум MCP: псевдо-инструменты моста `list_resources`/`read_resource`/
    `list_prompts`/`get_prompt` отфильтрованы из реестра инструментов
    Cordis-плагина (рядом с внутренними `__dshr_*`) — `crates/cordis/src/lib.rs`;
  - LAN-политика: plugin-маршруты неаутентифицированы (у iframe нет токена),
    поэтому при bind вне loopback прокси отвечает 403, пока явно не передан
    `--allow-lan-plugin-routes` / `ServerConfig.allow_plugin_routes_lan`
    (`crates/cli/src/serve_cmd.rs`, `crates/server/src/lib.rs`). Это закрывает
    записанный в TECH-DEBT пункт «plugin routes public as DSH / LAN exposure»;
  - Проверки: server `plugins_live` 15 (+1:
    `plugin_routes_are_loopback_only_unless_opted_in`; `proxies_plugin_host_routes`
    расширен проверками prefix-маршрутов, таблицы `routes` в статусе и фильтра
    meta-tools), workspace 364 passed + 3 ignored (desktop 21, итого 385),
    smoke 79/79 без изменений, bridge harness 87, cordis lib 26, web-e2e 16/16;
    общий рантайм-артефакт не менялся — 176 725 байт (React + ReactDOM UMD +
    `bootstrap.js` + `primitives.js`).
  - Остатки C1: сервисы `sessions`/`sessionProjections` (C1.1) для
    usage-маршрутов отсутствуют, нет SSE/WebSocket/стриминга через прокси;
    host-сервисов `pluginManager`/`settings` для UI `dsh-plugin-debugging`/
    `dsh-plugin-studio` по-прежнему нет. Полный C-full (design-system,
    SlotMap-семантика, React-контекст шелла) — решение владельца.

- 87: **C1.1** — сервисы `sessions`/`sessionProjections` в sidecar
  ([ADR-040](adr/040-react-client-half.md) §«C1.1», [PLUGINS.md](PLUGINS.md)):
  - сервер: `serve()` генерирует per-run внутренний токен, пишет
    `<home>/cordis/host.json` (`{url, token}`) и публикует
    `GET /v1/internal/session-snapshot` — recent ≤50 сессий
    (id/title/created_at/model/turns/steps и usage-события
    assistant/turn/step/tokens); содержимое сообщений и промпты не покидают
    сервер; без настроенного токена эндпоинт отвечает 404, при неверном
    `x-dshr-internal-token` — 401 (`crates/server/src/lib.rs`:
    `write_host_bridge`, `internal_session_snapshot`,
    `ServerConfig.internal_token`);
  - sidecar: `connect()` передаёт `DSHR_HOST_BRIDGE`
    (`<home>/cordis/host.json`), bootstrap читает файл, раз в 5 с
    (unref-таймер) обновляет снимок и транслирует его в DSH-shaped сервисы
    через `ctx.get`: `sessions` (`list()`/`get(id)`, `header.createdAt` в
    epoch ms, DSH-shaped `log` с `request/context`, `session/title`,
    `assistant/message` usage) и `sessionProjections`
    (`snapshot(session).values` с `sessionStats` turns/steps/`llmMs`=0 и
    `tokenUsage`) (`crates/cordis/src/lib.rs`, `bootstrap.mjs`:
    `refreshHostSessions`, `dshSessionFromSnapshot`);
  - эффект: usage-маршруты реального `@kt11/dsh-deepseek-balance`
    (`/dsh-usage/sessions`) перечисляют сессии dshr и считают totals; smoke
    опрашивает маршрут из кадра плагина и требует `sessions` ≥ 1 и totals;
  - Проверки: smoke — 80/80 (+1: C1.1 bridge), bridge harness 87,
    cordis lib 26, server `plugins_live` 16 (+1:
    `internal_session_snapshot_feeds_the_host_bridge`, покрывает 401/404),
    workspace 365 passed + 3 ignored (desktop 21, итого 386), web-e2e 16/16;
    общий рантайм-артефакт не менялся — 176 725 байт.
  - Границы C1.1: это снимок, а не живой RPC — данные могут отставать до 5 с,
    проекции упрощены (`llmMs`=0, без истории тредов), содержимое сессий
    намеренно не мостится; SSE/WebSocket/стриминга по-прежнему нет, полный
    C-full (design-system, SlotMap-семантика, React-контекст шелла) —
    решение владельца.

- 88: **решение по C-full и полная верификация** — записан
  [ADR-041](adr/041-c-full-decision.md): C-full (полный design-system,
  SlotMap-семантика, React-контекст шелла, host-сервисы
  `pluginManager`/`settings`, streaming) **отложен**; дальнейшие шаги —
  точечные инкременты по спросу, критерий возврата — ≥3 реальных плагина,
  которым не хватает этих возможностей (сейчас таких нет). Полный
  `scripts/check.sh` зелёный («all gates passed»), reproducible-build
  проверен, release-артефакты пересобраны и проверены (`.app` проходит smoke
  80/80).

Решение по полной React-совместимости зафиксировано в
[ADR-041](adr/041-c-full-decision.md): C-full отложен, кандидаты следующих
точечных инкрементов — host-сервисы `pluginManager`/`settings` (закрывают UI
`dsh-plugin-debugging`/`dsh-plugin-studio`), SlotMap PoC `conversation.*` и
streaming-прокси.

- 89: **C1.2** — seat-`inject`, Cordis-генераторы и `configForms`
  ([ADR-040](adr/040-react-client-half.md) §«C1.2», [PLUGINS.md](PLUGINS.md)):
  - seat `inject`: регистрация слота может отдать компоненту дополнительные
    props фабрикой `inject: () => ({...})` (framework seat); они мержатся при
    монтировании (React-режим — вместе с host-props, imperative — в props
    колбэка). Если фабрика бросила (нет host-сервиса), компонент рендерится
    деградированно, событие пишется в лог кадра, а плагин **не** помечается
    упавшим (`crates/cordis/src/bridge.js`: `injectedProps`);
  - Cordis-генераторы: `ctx.slots.inject`, `ctx.inject` и `ctx.effect`
    принимают `function*`; тело исполняется, все `yield`-disposer'ы
    собираются и вызываются на teardown в обратном порядке (`cordisDisposer`).
    Это разблокировало `dsh-plugin-studio`, который регистрирует вкладки
    генератором;
  - `configForms`: browser-bridge отдаёт `ctx.get('configForms')` и
    `ctx.configForms` с `get(entryId)` → форма `{getSnapshot, subscribe,
    mutate(ops, revision)}`; snapshot-объект стабилен между нотификациями
    (требование `useSyncExternalStore`), revision-контракт соблюдается
    (`mutate` с устаревшей ревизией возвращает `false`). Форма в кадре
    in-memory и writable — правки **не переживают reload кадра**. Host-половинам
    bootstrap даёт файловый вариант `<home>/cordis/config-forms/<entry>.json`
    (`crates/cordis/src/bootstrap.mjs`);
  - эффект: `dsh-plugin-studio@0.3.1` рендерит реальные вкладки в Settings
    (`settings.plugins.tab`, свой CSS, честные error-состояния, когда
    host-маршруты — заглушки), а `dsh-plugin-debugging@0.8.1` — карточку
    настроек в диалоге Plugins (`plugins.bundle.config`): переключатель и Save
    проходят round-trip через `configForms`;
  - Проверки: smoke — 82/82 (+2: реальная settings-вкладка studio с seat
    inject; карточка debugging рендерится и сохраняется), bridge harness
    **90** (+3: seat-props, генераторный `slots.inject`, генераторный
    `effect`), cordis lib 26, server `plugins_live` 16, workspace 365 passed
    + 3 ignored (desktop 21, итого 386), web-e2e 16/16; общий
    рантайм-артефакт не менялся — 176 725 байт.
  - Границы C1.2: browser-`configForms` in-memory (без персистентности при
    reload кадра), семантика конфигурационного движка DSH не воспроизведена
    (host-сервисы `pluginManager`/`settings` по-прежнему отсутствуют, хотя
    settings-UI теперь рендерится и деградирует честно), провалы seat-inject
    только логируются; полный C-full по [ADR-041](adr/041-c-full-decision.md)
    отложен.

- 90: **chore(perf-gate)** — `scripts/check.sh` повторяет wall-clock perf-прогон
  один раз при падении (ложные красные на загруженном хосте: Spotlight-индексация
  поднимала load average до 20–45 и p95 append выходил за 5 мс); реальная
  регрессия валит оба прогона. Полный `scripts/check.sh` — «all gates passed»,
  perf после стабилизации нагрузки зелёный (p95 append в бюджете).

- 91: **C1.3** — слот-контракт по референсному каталогу
  ([ADR-040](adr/040-react-client-half.md) §«C1.3», [PLUGINS.md](PLUGINS.md)):
  - каталог слотов больше не рукописный: `crates/cordis/src/slot-catalog.json`
    сгенерирован из `deepseek-ai/deepseek-harness` (`packages/extensions/
    cordis-client-runner/src/client/slot-catalog.ts`, коммит `39163dd`) — 122
    слота с `kind` (single 45 / list 48 / keyed 22 / chain 4 / hoc 3), `scope`
    (root 57 / session 60 / session-maybe 5), framework standard-kit и флагом
    slot-`inject`; host-страница публикует его как
    `window.__DSHR_SLOT_META__` (`crates/cordis/src/client.rs`);
  - регистрация повторяет reference `SlotCore`: undeclared-слот бросает
    (исключение — dshr extension-пространства `panel`/`message.action`/
    `custom.*`/`x-*`/`dshr.*`), `keyed` требует `key`, `list`/`hoc` — `id`,
    `chain` — `select`; вторая регистрация в ту же ячейку (`single` — слот,
    `keyed` — key, иначе id) на том же `priority` бросает, другой `priority`
    затеняет (рендерится меньший);
  - регистрация может объявлять дочерние слоты
    `children: {key: {kind, scope}}`; объявление живёт ровно столько же,
    сколько запись, и каскадно снимает свои регистрации — это разблокировало
    собственные слоты `dsh-mnemon` (`mnemon.component.*`);
  - `ctx.slots.inject(key, factory)` ждёт **объявления** слота и
    перезапускается при появлении (reference registry semantics), а не просто
    «когда сервисы готовы»; новый `ctx.slots.spec(key)` отдаёт
    `{key, kind, scope, standardProps, inject}` для интроспекции, как в
    референсе (им пользуется mnemon);
  - shell получает только shadowing-winners (`single` — один, `keyed` — по
    одному на ключ, `list`/`chain`/`hoc` — все слои в порядке
    priority → order → регистрация), а props компонента собираются в
    референсном порядке: standard-kit из каталога (нереализованные hooks
    остаются вызываемыми и возвращают `undefined`, `sessionId` — из
    host-state) → seat `inject` → ownerProps из
    `window.__DSHR_FRAME__.ownerProps` → `t`;
  - словарь регионов пополнился 6 upstream-ключами (`conversation.input.
    model.pane`, `forge.*`) — 124 ключа включая 2 legacy; synthetic
    smoke-фикстуры получили обязательный `key` для keyed-слотов;
  - Проверки: bridge harness **98** (+8: undeclared/keyed/chain/duplicate
    throws, single shadowing, catalog standard kit, ownerProps, plain values),
    smoke 82/82 (три зелёных прогона подряд; реальные плагины регистрируются по
    тем же правилам, `dsh-mnemon` проходит дочерние слоты и deferred inject),
    cordis lib 26, server `plugins_live` 16, workspace 365 passed + 3 ignored
    (desktop 21, итого 386), web-e2e 16/16; общий рантайм-артефакт не менялся —
    176 725 байт.
  - Границы C1.3: `chain` не диспатчится по `select`, а монтируется слоями;
    `hoc` не вкладывает `children` между кадрами; store-seats
    (`PropsStore`/`BoundActions`) и mounted-model сессий не реализованы;
    ownerProps поставляет только frame-seam (harness/расширения shell), реальные
    render-сайты шелла (`conversation.chat.node` и т.п.) данных пока не дают.
    Полный C-full (design-system, store/renderer, chain/hoc-рендеринг) —
    [ADR-041](adr/041-c-full-decision.md).

- 92: **C1.4** — host-сервисы webServer/baseUrl/configForms по reference-контракту
  ([ADR-040](adr/040-react-client-half.md) §«C1.4», [PLUGINS.md](PLUGINS.md)):
  - `webServer` (`packages/host/webserver/src/index.ts`): exact- и prefix-таблицы
    теперь независимы, дубликат `(kind, path)` бросает
    `webserver: duplicate <kind> route`; путь обязан быть абсолютным pathname
    без завершающего `/`, `?` и `#` и не пересекаться с reserved-префиксами
    dshr API; `getOrigin()`/`port`/`protocol` отдают origin dshr-сервера из
    `<home>/cordis/host.json` (host-bridge), а не loopback-порт
    sidecar-прокси; `registerFallback`/`registerUpgrade` в sidecar не поддержаны
    и бросают явную ошибку (`crates/cordis/src/bootstrap.mjs`: `validRoutePath`,
    `webRoutes`, `unsupportedWebServerFeature`) — реальным плагинам набора не
    нужны, долг записан;
  - `ctx.baseUrl` — loader-context свойство reference Cordis: `file://` URL
    корня пакета плагина, нужен host-половинам (например,
    `dsh-plugin-studio`), которые резолвят пути от `baseUrl`;
  - `configForms` (`packages/client/ui-settings/src/client/config-form-types.ts`):
    snapshot ровно `{status, value, base, user, revision: number, writable}` со
    стабильной идентичностью между чтениями, `mutate(ops, expectedRevision?)` с
    атомарными `set`/`unset` и числовым revision-fence, хелперы
    `set(field, value)`/`unset(field)`; форма в кадре in-memory (правки не
    переживают reload), у host-половин — файловая
    `<home>/cordis/config-forms/<entry>.json` (`bridge.js`, `bootstrap.mjs`);
  - Проверки: bridge harness **102** (+4: форма-контракт, стабильный snapshot,
    set с числовой ревизией, unset), server `plugins_live` 16 (proxy-тест
    расширен правилами duplicate-route и trailing-slash), smoke 82/82, cordis
    lib 26, workspace 365 passed + 3 ignored (desktop 21, итого 386), web-e2e
    16/16; общий рантайм-артефакт не менялся — 176 725 байт.
  - Границы C1.4: `registerFallback`/`registerUpgrade` не поддержаны в sidecar
    (нужны для чужих SPA/WS-плагинов), browser-`configForms` не персистится
    через reload кадра, живого RPC-зеркала настроек нет (in-memory/файловые
    stand-in'ы); остаток reference-работы — реальный порт `ui-primitives` из
    `packages/client/ui-primitives` (следующий кандидат), store seats/renderer,
    chain dispatch/hoc-nesting и ownerProps от реальных shell-сайтов.

- 93: **C2.1** — атомы design-system и все иконки портированы из
  reference-исходников ([ADR-040](adr/040-react-client-half.md) §«C2.1»,
  [PLUGINS.md](PLUGINS.md)). Раньше `primitives.js` был независимым «похожим»
  шимом; теперь он портирован из `deepseek-ai/deepseek-harness` @ `39163dd`,
  `packages/client/ui-primitives/src`:
  - **атомы** — `Button` (variants `primary`/`ghost`/`outline`/`toolbar`,
    sizes `md`/`sm`, leading `icon`, `forwardRef`), `Input` (wrapper + leading
    icon), `Switch` (role switch, `aria-label`, thumb без видимого текста),
    `Checkbox` (native input + label, `data-modal-autofocus`), `Tag`
    (`data-tone`: outline/solid/neutral/quiet/success/info/warning/danger),
    `Pill` (span/button по наличию `onClick`, `active`), `SegmentedControl`
    (tablist + indicator, roving tabindex, walk-клавиши, `<id>-<value>`/
    `-panel`), `SegmentedTabs` (Pill-табы, grid indicator, Left/Right/Home/End
    с переносом фокуса), `DisclosureRow` (header/row, `expandOnRowClick`,
    `previewChevron`, `collapsedContent`, `headerAccessory`, running-shimmer),
    `TextShimmer` (nested-context + decoration/sweep), `StateDot`
    (done/warning/ongoing/error/idle, SVG-spinner, `appearance: "step"`),
    `PathLabel` (directory/name split, clipped-маска, `title`), `Toast`
    (portal, `role=alert`, success check-circle, `holdMs`+fade, actions,
    anchor), `Modal` (portal, mask, Escape, focus, warning tone, headless,
    footer), `Menu` (data-rows/separators/labels, fixed-позиционирование,
    outside/Escape, `selectedId`/`selectedIds`, portal; полный
    submenu/focus-движок **не** портирован), `MenuSurface` (`forwardRef`,
    `data-menu-material`/`phase`), `Tooltip` (label-based клон якоря,
    hover/focus-бабл; placement-движок **не** портирован);
  - **иконки** — все **204** reference-экспорта `Icon*` сгенерированы из
    upstream `icons/artwork.ts` (точные SVG-пути, stroke regular 1 / medium 1.3)
    и инлайнены вместо document-спрайта; для будущих имён остаётся
    Proxy-fallback;
  - **стили** — те же `--dsw-alias-*` токены, что использует reference (с
    fallback'ами), поэтому тема dshr управляет видом;
  - **совместимость** — synthetic-фикстуры приведены к reference-контрактам
    (`StateDot` с `state:"done"`, `Tooltip` с element-child), а C2-probe теперь
    проверяет структурные признаки, а не только текст: `role=switch` с
    `aria-label`, `data-tone`, `tablist`-табы, число `svg`, `label.dshr-checkbox`,
    `textContent` у `[data-path-label]`;
  - **расширения dshr (не из reference)** — `Spinner`, упрощённые
    `JsonBlock`/`MarkdownText` (upstream зависит от shiki/katex/mdast),
    `useAnchoredPosition`; `writeClipboard` и `useDismissOnOutsidePointer`
    портированы по reference-алгоритмам;
  - Проверки: smoke **82/82** (два зелёных прогона подряд; C2-probe усилен до
    структурных проверок), bridge harness 102, cordis lib 26, server
    `plugins_live` 16, workspace 365 passed + 3 ignored (desktop 21, итого 386),
    web-e2e 16/16; общий рантайм-артефакт вырос с прежних 176 725 до
    **375 894 байт** (React + ReactDOM UMD + `bootstrap.js` + `primitives.js`;
    cached immutable один раз на страницу).
  - Границы C2.1: полный `Menu` (submenu/focus-машинерия) и полный `Tooltip`
    (placement-engine) не портированы — работают упрощённые варианты;
    `MarkdownText`/`JsonBlock` остаются упрощёнными dshr-расширениями;
    store-seats (`PropsStore`/`BoundActions`)/renderer-семантика,
    `chain`-диспетчеризация/`hoc`-вложение и `ownerProps` от реальных
    shell-сайтов остаются C-full.

- 94: **C2.2** — полный Tooltip
  ([ADR-040](adr/040-react-client-half.md) §«C2.2», [PLUGINS.md](PLUGINS.md)).
  Единственный упрощённый атом из C2.1 доведён до reference-порта
  `packages/client/ui-primitives/src/Tooltip.tsx`:
  - `Tooltip` — label-резолвер (вычисляется только при показе), независимые
    hover/focus-триггеры с `delayMs`/`focusDelayMs`, `openOnClick`-pinning с
    outside-pointer/Escape/Tab-dismiss, `onlyWhenClipped`, `maxWidth`,
    `portal`, `data-side`/`data-pinned`, nested-suppression через контекст,
    `aria-describedby` при pinning, pointer-modality (фокус после указателя не
    поднимает бабл), touch-hover исключён, forward ref сквозь клон якоря;
  - `tooltip-placement.ts` портирован как есть: requested side → opposite →
    perpendicular, viewport-clamp и overflow-fallback;
  - `input-modality.ts` (`data-input-modality`, `pointerModality`) и
    `ShortcutKeys` (keycaps с `+`-разделителями) портированы и экспортированы;
  - C2-probe дополнен узлом `Tooltip` в synthetic-фикстуре (`ShortcutKeys` экспортирован и отрисовывается внутри Tooltip);
  - Проверки: smoke **82/82**, bridge harness 102, cordis lib 26, server
    `plugins_live` 16, workspace 365 passed + 3 ignored (desktop 21, итого 386),
    web-e2e 16/16; общий рантайм-артефакт вырос с **375 894** до
    **387 613 байт**.
  - Границы C2.2: полный `Menu` (submenu/focus-машинерия) по-прежнему не
    портирован; `MarkdownText`/`JsonBlock` остаются упрощёнными
    dshr-расширениями (upstream требует shiki/katex/mdast); store
    seats/renderer, `chain`-диспетчеризация/`hoc`-вложение и `ownerProps` от
    реальных shell-сайтов — C-full.

- 95: **C2.3** — `Menu`/`MenuItemButton` по reference-ядру
  ([ADR-040](adr/040-react-client-half.md) §«C2.3», [PLUGINS.md](PLUGINS.md)).
  Последний упрощённый компонент набора переписан по
  `packages/client/ui-primitives/src/Menu.tsx`/`MenuRow.tsx`:
  - **ряды** — data-`items` и компонентные `MenuItemButton`, separators/labels,
    `reserveIcon`-колонки (contextual), selection `check`/`fill`, `danger`,
    `current`, disabled-reason через reference `Tooltip`, `shortcut` +
    `ShortcutKeys`, aria (`menuitem`/`haspopup`/`expanded`/`disabled`/
    `describedby`/`keyshortcuts`/`current`);
  - **структура** — `children`-ряды, `footer`-группа, `dense`/`compact`,
    portal-позиционирование по anchor-rect (`minWidthFromAnchor`, `anchorPoint`,
    `align`/`side`), contextual-атрибут;
  - **клавиатура** — Arrow/Home/End walk с roving focus, Escape закрывает и
    возвращает фокус (`focusWithoutRing`), Tab «settles» ряд / Shift+Tab
    уходит, ArrowRight/Left входят/выходят из submenu, `autoFocus`;
  - **submenu** — one-level панель, открывается hover/ArrowRight и
    закрывается по ArrowLeft/Escape/выбору; **не** портированы полная
    `useMenuSubmenu` машинерия (single-panel back-page, меж-уровневый grace)
    и `MenuGroup`/`observeStickyMenuGroups`;
  - **поведение** — outside-pointer dismissal, закрытие при blur в iframe,
    `closeOnPointerLeave` с 200-мс grace (`usePointerGrace`), возврат фокуса
    на триггер после выбора/Escape; экспортированы `MenuItemButton`,
    `MENU_TRANSITION_MS`, `usePointerGrace`, `focusWithoutRing`,
    `isMobileDevice`;
  - Проверки: smoke **82/82** (menu-рендер в C2-probe и реальные плагины),
    bridge harness 102, cordis lib 26, server `plugins_live` 16, workspace
    365 passed + 3 ignored (desktop 21, итого 386), web-e2e 16/16; общий
    рантайм-артефакт вырос с **387 613** до **405 323 байт**.
  - Границы C2.3: полная submenu-машинерия + `MenuGroup`/sticky-groups не
    портированы; `MarkdownText`/`JsonBlock` остаются упрощёнными
    dshr-расширениями (upstream требует shiki/katex/mdast); store
    seats/renderer, `chain`-диспетчеризация/`hoc`-вложение и `ownerProps` от
    реальных shell-сайтов — C-full.

- 96: **C2.4** — reference submenu page-layout и `MenuGroup`
  ([ADR-040](adr/040-react-client-half.md) §«C2.4», [PLUGINS.md](PLUGINS.md)).
  Закрыты оставшиеся части reference-`Menu`:
  - **submenu layout** по `menu-submenu-position.ts`: если сбоку от
    родительской карточки дочерняя не помещается ни справа, ни слева,
    включается single-page layout — дочерние ряды заменяют родительскую
    страницу, сверху non-selecting back-row (`data-menu-back`, chevron-left,
    `submenuBackLabel` или label родителя) + separator; Escape/ArrowLeft
    возвращают на родительскую страницу с фокусом на родительском ряду;
  - **focus-контракт**: hover открывает submenu без перехвата фокуса, а
    ArrowRight/клик — с фокусом на первом дочернем ряду (как в reference);
  - **hover grace**: 200-мс окно между родительской и дочерней карточками —
    уход курсора в дочернюю отменяет закрытие (`cancelSubmenuClose`);
  - **`MenuGroup` + `observeStickyMenuGroups`** портированы по
    `MenuGroup.tsx`: `section[role=group]` с `aria-labelledby`,
    `data-menu-group`/`data-menu-group-start`/`data-menu-group-heading` и
    sticky-заголовком (`data-stuck`) на IntersectionObserver/ResizeObserver;
  - C2-probe теперь рендерит `MenuGroup`, submenu-родителя и проверяет
    `menuRows >= 3`.
  - Проверки: smoke **82/82** (C2-probe с `MenuGroup`/submenu-родителем и
    `menuRows >= 3`), bridge harness 102, cordis lib 26, server `plugins_live`
    16, workspace 365 passed + 3 ignored (desktop 21, итого 386), web-e2e
    16/16; общий рантайм-артефакт вырос с **405 323** до **415 972 байт**.
  - Границы C2.4: детальная `useMenuSubmenu`-механика focus-transition/
    page-anchor остаётся упрощённой (у нас CSS/JS-позиции вместо полного
    reference-движка); `MarkdownText`/`JsonBlock` на конец C2.4 оставались
    упрощёнными dshr-расширениями (upstream требует shiki/katex/mdast); store
    seats/renderer, `chain`-диспетчеризация/`hoc`-вложение и `ownerProps` от
    реальных shell-сайтов — C-full.

- 97: **C2.5** — reference `JsonBlock` и API-совместимое подмножество
  `MarkdownText`
  ([ADR-040](adr/040-react-client-half.md) §«C2.5», [PLUGINS.md](PLUGINS.md)).
  Закрыт markdown-долг C2.1–C2.4 настолько, насколько это возможно без
  upstream-стека:
  - **`JsonBlock`** портирован из `markdown/JsonBlock.tsx`: collapsible
    (▾/▸), props `label`/`payload`/`defaultOpen`/`truncatedLabel`, cap
    20 000 символов с хвостом «truncated», безопасный `JSON.stringify` с
    fallback на `String` (циклические payload'ы и `undefined`);
  - **`MarkdownText`** получил reference-поверхность
    (`text`/`streaming`/`labels`/`fileMentions`/`pathImages`/`variant`/
    `omitHtml`/`textInteractionSource`) и dependency-free рендерер
    GFM-подмножества: заголовки 1–6, абзацы, ul/ol, fenced code, blockquote,
    hr, inline `code`/`**bold**`/`*italic*`/`~~strike~~`, ссылки и изображения
    (только `http(s)`/`mailto`; `javascript:`/`data:` отбрасываются, а относительные
    изображения не рендерятся), raw HTML не рендерится (как при `omitHtml`);
    `variant="compact"` даёт `data-markdown-variant`/`data-text-interaction-source`;
  - **не** портирован upstream-стек: micromark/mdast, shiki-подсветка, KaTeX,
    footnotes и инкрементальный streaming — записано как ограничение
    (MarkdownText — не полный рендерер DSH, а API-совместимое подмножество);
  - C2-probe теперь рендерит `MarkdownText` (заголовок, bold, fenced code,
    ссылка) и `JsonBlock` (expanded JSON) и проверяет DOM/текст
    (`.dshr-markdown h1`, `.dshr-markdown pre code`, `.dshr-json-block-body`).
  - Проверки: smoke **82/82** (C2-probe с MarkdownText/JsonBlock), bridge
    harness 102, cordis lib 26, server `plugins_live` 16, workspace 365 passed
    + 3 ignored (desktop 21, итого 386), web-e2e 16/16; общий
    рантайм-артефакт вырос с **415 972** до **424 801 байта**.
  - Границы C2.5: markdown-стек upstream (mdast/shiki/KaTeX/footnotes/
    streaming) не входит; детальная `useMenuSubmenu`-механика
    focus-transition/page-anchor остаётся упрощённой; store seats/renderer,
    `chain`-диспетчеризация/`hoc`-вложение и `ownerProps` от реальных
    shell-сайтов — C-full; `Spinner`/`useAnchoredPosition` — dshr-расширения.

- 98–101: **C2.6/C3.1/C1.5 и ownerProps**
  ([ADR-040](adr/040-react-client-half.md) §«C2.6/C3.1/C1.5», [PLUGINS.md](PLUGINS.md)).
  Четыре контракта, у которых был точный reference-ориентир:
  - **C2.6 submenu-механика** (`primitives.js`): side-card vs single-page
    выбирается по измеренной ширине дочерней карточки
    (`menu-submenu-position.ts`), submenu позиционируется `fixed` с
    flip/clamp относительно родительской карточки (right/left, top-clamp по
    viewport), клавиатура маршрутизируется через `activeList` (родительский
    список или дочерняя страница), Escape/ArrowLeft из дочерней страницы
    возвращают фокус на родительский ряд и закрывают submenu, hover grace
    200 мс между уровнями, наведение на другой ряд сворачивает открытый
    submenu, `data-menu-back`/`submenuBackLabel` — как в reference; hover
    проверяется через `menuHoverAllowed` (не touch, `any-hover: hover`);
  - **C3.1 store-seats**: в общую module-таблицу добавлен
    `@deepseek-ai/dsh-client-store` (`createSnapshotStore`, `defineStore`,
    `shallowEqual`; reference `packages/client/store`) — `zustand`/`immer`-
    семантика воспроизведена plain deep-copied draft'ом, `persist`-ключ
    принимается, но не персистится; регистрация слота может объявить
    `store: handle|factory`, фрейм владеет одним instance на scope-key
    (`session`/`session-maybe` → id сессии, остальное — root), компонент
    получает `useStore(selector, eq)` и baked `actions`, а `inject`-фабрика
    для session-scope получает reference-аргументы `(sessionId, actions)`;
    instance переиспользуется по `(id, scopeKey)`;
  - **C1.5 fallback-маршруты**: `webServer.registerFallback(handler)`
    реализован как в reference (одно fallback-место; второй владелец
    бросает `webserver: fallback already registered`), sidecar отдаёт флаг
    `fallback` в `__dshr_routes`, `CordisManager::http_fallback()` находит
    единственного владельца, dshr проксирует в fallback только
    не-зарезервированные несовпавшие пути (reserved-префиксы dshr API/UI
    по-прежнему 404); `registerUpgrade` остаётся явно не поддержанным;
  - **ownerProps plumbing**: шелл может передать render-site owner props в
    кадр (`?ownerProps={...}` в `/v1/plugins/{name}/host`) — сервер
    валидирует JSON-объект и лимит длины как у `context`, встраивает в
    `window.__DSHR_FRAME__.ownerProps`, мост мержит их в props после
    store/seat share (порядок reference `PropsRuntime`); реальные
    render-сайты шелла (`conversation.chat.node` и т.п.) данных пока не
    поставляют — нужна chat/turn-модель Leptos-шелла (записано в долг).
  - Проверки: smoke **82/82** (C2-probe получил store-engine check:
    `defineStore` → `create` → `actions.inc` → snapshot `n === 1`), bridge
    harness **105** (+3 store-seat: `useStore`/`actions` в props, мутация
    framework-owned instance, inject-аргументы `(sessionId, actions)`),
    server `plugins_live` **17** (+1 fallback-маршрут, reserved-путь не
    уходит в fallback; frame-config тест проверяет `ownerProps` и
    отклонение не-объекта), cordis lib 26, workspace **366** passed +
    3 ignored (desktop 21, итого **387**), web-e2e 16/16; общий
    рантайм-артефакт вырос с **424 801** до **430 139 байт**.
  - Границы: C2.6 закрыл submenu-механику (side-card/single-page,
    focus-transition/page-anchor, hover grace) — упрощённых остатков
    submenu больше нет; C3.1 закрыл store seats, но draft — plain deep-copy
    (без `immer`-патчей) и `persist` не персистится; C1.5 закрыл
    `registerFallback`, а `registerUpgrade` (WebSocket) остаётся явно не
    поддержанным; ownerProps работает как plumbing (frame-seam), но
    реальные shell-сайты данных не дают; upstream markdown-стек
    (mdast/shiki/KaTeX/footnotes/streaming) и chain dispatch/hoc nesting в
    frame-per-slot архитектуре остаются как записано выше.

- 102: **C4.1** — chat/turn-модель в Leptos-шелле и chain-элекция по owner
  props ([ADR-040](adr/040-react-client-half.md) §«C4.1»,
  [PLUGINS.md](PLUGINS.md)). Шелл начал поставлять реальный render-site
  owner-контекст, а мост — owner-специфичный dispatch:
  - **chat/turn-модель** (`crates/web/src/main.rs`): каждое user-сообщение
    открывает новый turn, ordinal пишется в `data-turn` каждого сообщения и в
    owner share; `SlotFrame`/`SlotRegion` получили `owner_props`, который едет
    в кадр как `&ownerProps=...` (URL-encoded JSON);
  - **реальные owner shares**: `sidebar.session.action` → `{wide:true}`;
    `message.action` для user-сообщений → `{source:{role,index}, kind:"user"}`
    (референсный `UserBeforeOwnerProps`); `composer.actions` →
    `ComposerChainProps` `{sessionId, session:{id,model,turns},
    pendingInteraction:null}`;
  - **chain-элекция** (`crates/cordis/src/bridge.js`): кадр chain-слота
    вызывает `select(ownerProps)` своей регистрации; `false` → `clear()`,
    пустой DOM и репорт `chain-unselected`, `true` → рендерится выбранная
    запись, то есть owner-специфичный dispatch без серверного JS;
  - Проверки: bridge harness **107** (+2: chain-select `false`/`true`),
    web-e2e **18** (+2: turn ordinal у сообщений, смонтированные
    `composer.actions`/`message.action` регионы), server `plugins_live` 17
    (ownerProps-валидация), smoke 82/82, cordis lib 26, workspace 366 passed
    + 3 ignored (desktop 21, итого 387); общий рантайм-артефакт не менялся —
    430 139 байт (общих правок рантайма в раунде не было).
  - Границы: owner props с функциями (например `settings.section.close`) не
    передаются — нет callback-моста; при нескольких `select === true`
    рендерятся все кадры (per-frame фильтрация, а не единый owner-renderer);
    `conversation.chat.node` и остальные conversation-слоты ждут полного
    chat-view; upstream markdown-стек, `registerUpgrade` (WebSocket) и
    детальная renderer-механика остаются как записано выше.

- 103: **C2.7** — upstream markdown-стек. Вместо dependency-free GFM-подмножества
  модульная таблица получает отдельный `markdown.js` на 814 222 байта (сборка
  `scripts/build-markdown-runtime.mjs`), который переопределяет `MarkdownText`:
  micromark/mdast, shiki, KaTeX, footnotes и инкрементальный streaming; C2-probe
  проверяет KaTeX, shiki, footnotes и streaming. Общий рантайм-артефакт вырос с
  430 139 до **1 244 361 байта**. Остаётся renderer-семантика ядра (какие слоты
  рендерит шелл и как компоненты делят состояние) — это часть C-full
  ([ADR-041](adr/041-c-full-decision.md)), а не порт библиотек.
- 104: **C4.2** — callback bridge, chain owner-renderer, hoc nesting, полный
  chat-view и `registerUpgrade`. Owner props с функциями едут маркерами
  `{"$callback":"<name>"}` и материализуются мостом в функции, которые шлют
  `ctx.action("callback", …)` в шелл (`settings.section.close`, `openFile` →
  `/v1/workspace/file`, `inspectCall`, `forkAt`, `loadImage`); большие owner
  shares идут сообщением `owner-props` после `ready`. Транскрипт проецируется в
  turn/node-модель, conversation-слоты (`conversation.chat.node`,
  assistant-actions, images, reasoning, text-interaction, turnTail, user.before,
  flow, markdown.fence, composer-chain) монтируются на узел, два core-узла чата
  рендерит шелл; `hoc` вкладывает `children` через якоря родительского кадра,
  chain-слот обслуживает единый owner-renderer. `webServer.registerUpgrade`
  поддержан: sidecar держит exact-path таблицу upgrade-маршрутов (дубликат
  бросает, путь валидируется, `x-dshr-sidecar-token`), публикует её в
  `__dshr_routes.upgrades` и per-plugin `upgrades`, dshr-сервер туннелирует
  upgraded-соединение (`plugin_upgrade_proxy`: replay request-head, handshake
  апстрима, `hyper::upgrade` + `copy_bidirectional`). Проверки: bridge harness
  **119** (+12), smoke **84/84** (+owner callback закрывает Settings), web-e2e
  **18/18**, `plugins_live` **18** (+`proxies_plugin_websocket_upgrade`).
- 105: **S1+S2 (desktop hardening по официальному `apps/desktop`)** — раунд
  начат со сверки с upstream `39163dd` (0.2.2-rc.3) и закрыл три поведения
  официальной оболочки, которые у `dshr` отсутствовали:
  - `crates/desktop/src/instance.rs`: эксклюзивный `<home>/desktop.lock` на всё
    время работы; второй запуск форвардит папку из argv через
    `<home>/desktop-pending-folder` и выходит, а работающий shell перезапускает
    сервер с этой папкой; при рестарте из трея lock ждётся до 3 с (передача
    между поколениями);
  - `crates/desktop/src/login_env.rs`: один прогон логин-шелла `<shell> -ilc
    'env -0'` между delimiters, таймаут `DSHR_DESKTOP_LOGIN_SHELL_TIMEOUT_MS`
    (1–2 147 483 647 мс, по умолчанию 10 000), фильтр `PWD`/`OLDPWD`/`SHLVL`/
    `_`, probe-переменных и owned-имён (`DSHR_*`/`TAURI_*`/`DSH_HOME`);
    окружение передаётся `dshr serve` до `desktop.env`, поэтому ключ
    провайдера из `~/.zshrc` наконец виден GUI-запуску;
  - `crates/desktop/src/cli.rs`: `<home>/bin/dshr` (+`.cmd`) — launcher к
    бинарю из бандла с `--home`/`--profile`, работает при закрытом приложении,
    перезаписывается на старте (переезд бандла подхватывается); трей
    **Install CLI command…** линкует его в `~/.local/bin/dshr`, не перезаписывая
    чужую команду.
  - Документация: пин upstream в [REFERENCE.md](../reference/REFERENCE.md)
    (`66491b05`/rc.1 → `39163dd`/rc.3, +клоны `apps/desktop`), раздел
    «Официальный `apps/desktop`» в [PARITY.md](PARITY.md), [DESKTOP.md](DESKTOP.md).
  - Проверки: desktop-тесты **38** — 35 unit + 3 интеграционных (было 21;
    +17 на lock/forward, парсер env, shim, ссылку и второй запуск бинаря), `--check` живьём: `desktop check ok`, в `desktop.log`
    `login shell environment: 54 variables from /bin/zsh`; `fmt`/`clippy -D
    warnings` чисто.
  - Отложено владельцем 16.11.2026: NSIS-инсталлятор, Windows-подпись,
    mandatory-policy и дифференциальные обновления официальной оболочки.
    Остаётся решением владельца C-full ([ADR-041](adr/041-c-full-decision.md)).

- 106: **C5.1 — затенение встроенного рендера ядра** (первый срез фазы C-full,
  [ADR-042](adr/042-c-full-phase.md)). Встроенный вид `conversation.chat.node`
  больше не захардкожен за `user`/`assistant-step`: шелл решает ячейку по
  приоритету (`CORE_RENDERER_PRIORITY = 0`), как reference SlotMap.
  - `crates/web/src/main.rs`: `chat_node_replaced_by_plugin` /
    `core_renderer_shadowed` / `keyed_registration`; плагин затеняет встроенный
    рендер только `priority < 0` (так делает реальный `dsh-genui` для
    `assistant-step`), регистрация с приоритетом по умолчанию оставляет
    встроенный вид; затеняются только `keyed`-ячейки, `single` остаются
    shell-owned.
  - Границы записаны в [PLUGINS.md](PLUGINS.md) §«Затенение встроенного рендера
    ядра»: builtin-capture невозможен (Leptos-вид нельзя отдать в iframe как
    React-компонент), поэтому `dsh-genui` деградирует до собственного рендера;
    отказ кадра-победителя → встроенный вид — следующий срез C5.2.
  - Проверки: 6 unit-тестов web-крейта (host-target, `cargo test --bins`),
    `trunk build --release`, пересборка `dshr` (dist встроен в сервер);
    client-half smoke **88/88**, browser e2e — 17/18 локально: единственный
    провал `the tool really wrote the file` — вложенный seatbelt
    (`sandbox-exec: Operation not permitted`) в текущей песочнице агента, в CI
    e2e идёт без вложенной песочницы; web-e2e получил opt-in
    `DSHR_E2E_DANGER=1` для таких окружений.
  - Открыто: C5.2 (fallback на ошибку/пустой кадр + `__DSHR_RENDERER_STATE__`),
    C5.3 (живой поток сессий), C5.4 (mounted-model в шелле), C5.5
    (`pluginManager`), C5.6 (`settings`), C5.7 (закрытие фазы).

- 107: **C5.2 — fallback упавшего рендерера** (продолжение фазы C-full,
  [ADR-042](adr/042-c-full-phase.md)). Ошибка кадра-победителя больше не
  оставляет пустой узел:
  - `crates/web/src/main.rs`: `UiState.renderer_errors` (токен кадра → текст
    ошибки) заполняется в обработчике `error` (до статус-бара и цепочной
    элекции), а `chat_node_renderer` резолвит ячейку в `Builtin`, если токен
    победителя упал; случаи «нет регистрации», «приоритет 0 у core-узла» и
    «чужая ошибка» остаются прежними.
  - Диагностика на строке сообщения: `data-renderer-state="builtin|plugin"` и
    `data-renderer-token` — видно, кто отрисовал узел и что шелл откатился.
  - Осознанное ограничение: пустой (null) рендер — решение плагина, шелл его не
    подменяет (reference тоже); fallback только на ошибку.
  - Проверки: web-тесты **8** (+2: упавший победитель → builtin, чужая ошибка
    не снимает победителя), `trunk build --release`, пересборка `dshr`,
    client-half smoke **88/88**. Browser-probe с падающим `conversation.chat.node`
    требует chat+плагин в одном сценарии — объединён с C5.3, чтобы не строить
    отдельный стенд.
  - Открыто: C5.3 (живой поток сессий), C5.4 (mounted-model), C5.5
    (`pluginManager`), C5.6 (`settings`), C5.7 (закрытие).

- 108: **C5.3 — живой поток сессий** (фаза C-full, [ADR-042](adr/042-c-full-phase.md)).
  Плагинные host-половины больше не живут на 5-секундном опросе снимка:
  - `crates/server/src/lib.rs`: `AppState.feed` (broadcast, 256) +
    `publish_session` — после создания сессии, генерации заголовка и
    завершения turn'а в поток уходит **та же запись, что в снимке**
    (`session_summary_entry` вынесен и переиспользуется снимком), поэтому
    sidecar применяет дельту без второй модели данных. Обработчик
    `GET /v1/internal/session-events` (SSE, тот же `x-dshr-internal-token`,
    404 без токена) отдаёт `event: session`; при отставании подписчика —
    `event: resync`.
  - `crates/cordis/src/bootstrap.mjs`: начальная гидратация снимком, затем
    подписка на поток (fetch-stream, парсер SSE-кадров), `mergeHostSession`
    (replace/prepend), `resync`/обрыв → перегидратация и reconnect с backoff
    (0.5→10 с). Постоянного таймера 5 с больше нет; опрос снимка остаётся
    только как восстановление. `runHostFeed` стартует после `readline` на
    stdin, чтобы unref-timer не был единственным handle и sidecar не выходил.
  - Проверки: server **+3** (`internal_session_events_require_the_bridge_token`,
    `creating_a_session_pushes_it_to_the_internal_feed`,
    `a_finished_turn_pushes_usage_to_the_internal_feed`), cordis 26+1+8+2,
    client-half smoke **88/88** (включая C1.1: usage-маршрут реального
    balance-плагина перечисляет сессии). Итог: root 369 (+3 ignored).
  - Осталось в C5.4: live-проекции в шелле (`llmMs`, thread history, ≤ 1 с) и
    замена упрощённых `sessionStats`; затем C5.5 `pluginManager`, C5.6
    `settings`, C5.7 закрытие.

- 109: **C5.4a — mounted-model сессий в шелле** (фаза C-full,
  [ADR-042](adr/042-c-full-phase.md)). Сайдбар больше не ждёт действий
  пользователя, чтобы увидеть созданную/переименованную/завершённую сессию:
  - сервер отдаёт тот же поток и обычному клиенту: `GET /v1/sessions/events`
    (bearer, `token` в query) через общий `session_feed_stream`; внутренний
    эндпоинт C5.3 использует его же;
  - шелл подключает один `EventSource` (`connect_session_feed`) и применяет
    кадры: `merge_session_summary` заменяет известный id на месте и вставляет
    новый newest-first по `created_at`; `resync` → перечитывание снимка
    `/v1/sessions`; `parse_session_feed` отбрасывает чужие типы;
  - проверки: web **11** (+3: вставка newest-first, замена на месте, парсер
    кадров), server **20** (+1: 401 без токена и событие создания в публичном
    фиде), client-half smoke **88/88**; итог root 370 (+3 ignored).
  - Осталось в C5.4b: `sessionStats.llmMs` из латентности шага (сейчас
    `llmMs=0`) и история turn'ов; отдельной thread-модели в dshr нет
    (субагентские сессии — самостоятельные сессии), это будет записано как
    отсутствие, а не как долг. Затем C5.5 `pluginManager`, C5.6 `settings`.

- 110: **C5.4b — проекции: `llmMs` и история turn'ов** (фаза C-full,
  [ADR-042](adr/042-c-full-phase.md)). `sessionStats.llmMs=0` был
  заглушкой; теперь латентность шага — факт журнала:
  - `SessionEvent::AssistantMessage` получил
    `#[serde(default, skip_serializing_if = "Option::is_none")] latency_ms`;
    старые журналы реплеятся без поля (тест backward-compat), `None` не
    сериализуется;
  - `dshr-agent` замеряет провайдерский вызов (`Instant` до `stream`, после
    `assembler.finish()`) и пишет `Some(ms)`;
  - запись сессии (`session_summary_entry`) теперь несёт `llm_ms` (сумма
    латентностей), `turns_detail` (turn → steps/llm_ms/tokens) и
    `latency_ms` в каждом `usage_events`; sidecar отдаёт
    `sessionStats.llmMs` из `llm_ms`;
  - thread-модели (DSH threads) в dshr нет: субагентские сессии — отдельные
    сессии, поэтому это **отсутствие**, а не долг; per-turn история едет в
    `turns_detail`/`log`.
  - Проверки: session 6 (+1 backward-compat/round-trip), server 20 (+поля в
    фиде), agent/session-jsonl/acp зелёные, smoke **88/88**; итог root 371
    (+3 ignored). Дальше C5.5 `pluginManager`, C5.6 `settings`, C5.7 закрытие.

- 111: **C5.5 — host-сервис `pluginManager`** (фаза C-full,
  [ADR-042](adr/042-c-full-phase.md)). Плагин больше не обязан знать про CLI:
  - `crates/cordis/src/bootstrap.mjs`: сервис `pluginManager` —
    `list()`/`listBundles()`/`status()` (GET) и
    `setPluginEnabled(name, enabled)`/`installBundle(spec)`/`removeBundle(name)`
    (POST) через `http://<host>/v1/plugins/*` с per-run внутренним токеном из
    `host.json` (таймаут 10 с, ошибки возвращаются как `{ok:false,error}`);
  - `crates/server/src/lib.rs`: plugin-эндпоинты принимают
    `x-dshr-internal-token` наравне с bearer
    (`authorize_service`), поэтому host-половина не нуждается в
    пользовательском токене;
  - conformance-фикстура `crates/cordis/tests/fixtures/plugin-manager-probe`:
    host-половина с инструментами `plugin_manager_probe` (list) и
    `plugin_manager_toggle` (setPluginEnabled); тест `manager.rs` поднимает
    stub-сервер, проверяет GET/POST и возвращаемые данные.
  - Проверки: cordis **26+1+9+2** (manager +1), server **21** (+1 internal-token
    на `/v1/plugins/installed`), smoke **88/88**; итог root 373 (+3 ignored).
  - Границы (записаны): upstream `PluginManager` — pnpm-движок (bundle-патчи,
    registry-планы, `allowBuilds`, version exemptions); dshr отдаёт фасад над
    своими CLI-операциями, а не порт pnpm-менеджера. Осталось: C5.6
    `settings`-движок (схема/слои/миграции вместо in-memory `configForms`) и
    C5.7 закрытие фазы.

- 112: **C5.6a — settings store** (фаза C-full, [ADR-042](adr/042-c-full-phase.md)).
  Конфигурационные формы получили серверный источник истины вместо
  процесса-писателя:
  - `GET /v1/config-forms/{entry}` и `POST` с `ops` (`set`/`unset`, путь
    строкой через `.` или массивом), numeric `expected_revision`
    (несовпадение → `409`), атомарная запись через `.json.tmp` + rename,
    документ `<home>/cordis/config-forms/<entry>.json` в формате host-половин
    (`{value, revision}`, легаси-объект читается как revision 0);
  - доступ — `authorize_service` (пользовательский bearer или
    `x-dshr-internal-token`), имя entry валидируется
    (`[A-Za-z0-9._:-]{1,128}`, иначе `404`);
  - проверки: server **23** (+2: round-trip с 409 на устаревшую ревизию,
    unset, сохранение между запросами; bad entry и internal-token), smoke
    **88/88**; итог root 375 (+3 ignored).
  - Осталось: C5.6b — browser-`configForms` через host-relay на этот store
    (сейчас форма в кадре по-прежнему in-memory, правки не переживают reload),
    затем C5.7 — закрытие фазы.

- 113: **C5.6b — browser-`configForms` через host-relay** (фаза C-full,
  [ADR-042](adr/042-c-full-phase.md)). Правки форм больше не теряются при
  reload кадра:
  - `crates/cordis/src/bridge.js`: форма стала представлением серверного
    store — при создании шлёт `config-form-read`, `mutate` шлёт
    `config-form-mutate` с `expected_revision` и применяет полученный
    `config-form-snapshot`; локальное состояние обновляется только из ответа,
    `useSyncExternalStore` получает стабильный snapshot;
  - `crates/web/src/main.rs`: обработчики `config-form-read`/`-mutate`
    (shell держит пользовательский токен и ходит в `/v1/config-forms/{entry}`),
    ответ — `config-form-snapshot` тому же кадру. Поймано: numeric
    `expected_revision` приходит как f64, и `0.0` сервер отвергал как float —
    теперь конвертируется в u64 до сериализации;
  - harness **121** (+2: relay-контракт и отклонение устаревшей ревизии),
    client-half smoke **89/89** (+1: после Save в карточке
    `dsh-plugin-debugging` файл `<home>/cordis/config-forms/*.json` реально
    создан с `revision >= 1`).
  - Осталось: C5.7 — закрытие фазы (сверка трёх направлений, матрица, отчёт,
    решение о complete).

- 114: **C5.7 — фаза C-full закрыта** (16.11.2026,
  [ADR-042](adr/042-c-full-phase.md)). Сведены доказательства по трём
  направлениям и зафиксированы границы:
  - **renderer-семантика ядра:** встроенный вид — запись keyed-ячейки с
    `CORE_RENDERER_PRIORITY`; плагин затеняет её только `priority < 0`;
    упавший кадр-победитель откатывается в builtin (`data-renderer-state`);
    `single`-ячейки shell-owned; builtin-capture невозможен (Leptos-вид в
    iframe) — записано как граница, а не долг (коммиты `3e563b1`, `c3e24f6`);
  - **mounted-model сессий:** серверный поток `session` (внутренний и
    публичный), sidecar без 5-с опроса (`resync` → снимок), шелл применяет
    дельты в сайдбар, `llmMs` считается из латентности шага, `turns_detail`
    даёт per-turn историю; thread-модели DSH нет (субагентские сессии
    самостоятельны) — отсутствие, не долг (коммиты `7408db2`, `2d0bf02`,
    `ab79227`);
  - **host-сервисы:** `pluginManager` (фасад над CLI-операциями, internal
    token), settings store `/v1/config-forms/{entry}` с revision-fence и
    атомарной записью, browser-формы через relay и персистентность
    (коммиты `8c8b276`, `338df29`, `ee78493`).
  - **Гейты (чистое окружение, 16.11.2026):** полный `cargo test --workspace`
    — **376 passed + 3 ignored, 0 failed**; desktop **38**, web **11**, bridge
    harness **121**, client-half smoke **89/89**, browser e2e **18/18**;
    fmt/clippy/deny чисто. Прежние 373 passed и 17/18 e2e в песочнице агента
    были ограничением вложенного `sandbox-exec`/PTY — чистый прогон это
    подтвердил.
  - **Вне объёма C5 (LIMITATIONS/TECH-DEBT):** порт pnpm-движка upstream
    `PluginManager`, семантика конфигурационного движка DSH (схемы/слои/
    миграции), builtin-capture, thread-модель.
  - «Что осталось» ниже относится к прежним трекам (Cordis-совместимость,
    дистрибутивы, блокеры), а не к C-full.

## Что осталось

Закрыто по плану 14.11.2026: eval-набор (2.12), perf-гейты §20, live-гейт
compaction 100k, браузерный e2e, plugin market (каталог/поиск/карточка),
матрица §4 для T3, синхронизация TECH-DEBT/ROUNDS. Раунды 74–102 закрыли
визуальный diff в Web UI, экран настроек провайдера, региональный монтаж
слотов клиентской половины, enabler `dsh.client.runtime` (плагин приносит свой
UI-стек, включая React, внутрь слота), PoC тира B — общую модульную таблицу
хоста `dsh.client.host_modules` (React 18.3.1 с сервера одним immutable-артефактом
на страницу) — и C-lite: React-компоненты слотов с host-hooks/`ctx.get('sessions')`,
частичный design-system шим и первый реальный DSH-плагин в conformance; раунд 80
довёл conformance до n=2 (`dsh-remote@1.1.2`) и добавил сервисы моста
(`ctx.get('slots')`/`locale`, `ctx.inject`, диагностика `__DSHR_LAST_ERROR__`);
раунд 81 довёл conformance до n=4 и закрыл пробелы React-контракта
(типы `React.memo`/`forwardRef`, keyed-ids, `locale.register`/`t()`,
`ctx.interval`/`ctx.timeout`) и расширил primitives шим до семи компонентов;
раунд 82 довёл conformance до n=6 (`dsh-session-superagent@0.10.12`,
`dsh-mnemon@0.5.46`) и подтвердил референсную поверхность слотов
(`subscribe`/`getVersion`/`entriesOfSlot`) реальным плагином; раунд 83 довёл
conformance до **n=9** — целевой диапазон ADR-013 §6 (8–12 реальных плагинов)
закрыт (`dsh-plugin-market@1.2.2`, `dsh-plugin-codegraph-panel@0.6.5`,
`@goodandready/dsh-plugin-notify@0.4.9`; смонтированы сайдбар, панель настроек и
строки plugins-страницы), а раунд 84 — **C1**: host HTTP-маршруты плагинов
работают end-to-end (loopback-сервер sidecar + allowlist-прокси dshr-сервера,
`connect-src` на origin сервера для кадров с `host_modules`; реальная
host-половина `@kt11/dsh-deepseek-balance` отвечает своим JSON через кадр
плагина), а раунд 85 — **C2**: design-system шим расширен с 7 до 30+ экспортов
по фактическим импортам реальных плагинов (компоненты, именованные `Icon*` с
Proxy-fallback, хуки, `writeClipboard`), conformance доведён до **n=11**
(`dsh-plugin-debugging@0.8.1`, `dsh-plugin-studio@0.3.1` активируются без
ошибок; их settings-UI оставался несмонтированным до раунда 89, C1.2), а раунд
86 — **хардненинг C1**: prefix-маршруты (exact выигрывает, среди prefix — самый
длинный), живая таблица `routes` в
`GET /v1/plugins/status`, фильтр MCP-псевдо-инструментов
(`list_resources`/`read_resource`/`list_prompts`/`get_prompt`) из реестра
инструментов Cordis-плагина и loopback-only политика plugin-маршрутов (403 при
bind вне loopback без явного `--allow-lan-plugin-routes`), а раунд 87 — **C1.1**:
sidecar получает DSH-shaped сервисы `sessions`/`sessionProjections` из
внутреннего снимка сервера (`/v1/internal/session-snapshot`, токен в
`<home>/cordis/host.json`, обновление раз в 5 с), поэтому usage-маршруты
реальных плагинов считают статистику по сессиям dshr (проекции упрощены,
содержимое сессий не мостится), а раунд 89 — **C1.2**: seat-`inject` для
регистраций слотов, Cordis-генераторы в `slots.inject`/`ctx.inject`/`ctx.effect`
и host-сервис `configForms` (in-memory форма в кадре и файловая у host-половин),
поэтому settings-UI `dsh-plugin-studio` и `dsh-plugin-debugging` реально
рендерится; раунд 91 (**C1.3**) перевёл слот-контракт на сгенерированный каталог
DSH (122 слота с kind/scope/standard-kit) и референсные правила `SlotCore`
(undeclared/keyed/chain/duplicate, shadowing-winners, children-декларации,
deferred inject, standard-kit + ownerProps) — bridge harness 98 (+8); раунд 92
(**C1.4**) выровнял host-сервисы `webServer`/`ctx.baseUrl`/`configForms` по
reference-контракту — правила exact/prefix-маршрутов и duplicate-throw,
origin-аксессоры из host-bridge, `file://`-baseUrl, snapshot
`{status, value, base, user, revision, writable}` с числовой ревизией и
`set`/`unset` (bridge harness 102, +4); раунд 93 (**C2.1**) заменил независимый
design-system шим портированными атомами и всеми 204 иконками из
`deepseek-ai/deepseek-harness` @ `39163dd`
(`packages/client/ui-primitives/src`), поэтому `@deepseek-ai/dsh-client-ui-primitives`
больше не «похожий» шим, а reference-порт; раунд 94 (**C2.2**) довёл до
полного reference-порта `Tooltip` (placement-engine, `ShortcutKeys`,
`input-modality`); раунд 95 (**C2.3**) портировал ядро `Menu`/`MenuItemButton`
по `Menu.tsx`/`MenuRow.tsx` (ряды, selection, aria, клавиатурный walk,
one-level submenu, dismissal; рантайм-артефакт 405 323 байта), а раунд 96
(**C2.4**) закрыл reference submenu page-layout (single-page back-row с
`data-menu-back`, Escape/ArrowLeft с фокусом на родителе), hover grace
200 мс и `MenuGroup`/`observeStickyMenuGroups` (sticky-заголовки через
IntersectionObserver/ResizeObserver; рантайм-артефакт 415 972 байта), а раунд
97 (**C2.5**) портировал `JsonBlock` из reference и заменил упрощённый
markdown-шим API-совместимым dependency-free подмножеством `MarkdownText`
(GFM-подмножество, sanitize URL, reference-поверхность props; рантайм-артефакт
424 801 байт), поэтому на конец C2.5 остаток — упрощённая детальная
`useMenuSubmenu`-механика focus-transition/page-anchor, upstream markdown-стек
(mdast/shiki/KaTeX/footnotes/streaming не входит),
store/renderer, `chain`/`hoc`, `ownerProps` от реальных
shell-сайтов. Раунды 98–101 одним блоком закрыли submenu-механику (C2.6:
side-card/single-page по измеренной ширине, `fixed`-flip/clamp,
`activeList`-маршрутизация клавиатуры, Escape/ArrowLeft, 200-мс hover grace),
store seats (C3.1: `@deepseek-ai/dsh-client-store` в module-таблице и
`store: handle|factory` в регистрациях слотов), fallback-маршруты (C1.5:
`webServer.registerFallback` с одним местом и проксированием несовпавших
не-зарезервированных путей) и ownerProps-plumbing (`?ownerProps={...}` →
`frame.ownerProps` → props компонента, порядок reference `PropsRuntime`);
рантайм-артефакт — 430 139 байт. Раунд 102 (C4.1) добавил chat/turn-модель
Leptos-шелла (user-сообщение открывает turn, ordinal в `data-turn` и owner
share), реальные owner shares трёх render-сайтов (`sidebar.session.action`,
`message.action` для user-сообщений, `composer.actions` с
`ComposerChainProps`) и chain-элекцию в мосте (`select(ownerProps)`, `false` →
пустой DOM + `chain-unselected`), поэтому owner-специфичный dispatch теперь
есть без серверного JS. Итоговый остаток: upstream markdown-стек,
renderer-семантика, `hoc`-вложение, owner props с функциями (нет
callback-моста), per-frame фильтрация цепочек (несколько `select === true`
рендерят несколько кадров) и полный chat-view для `conversation.chat.node`
(`registerUpgrade` — явно не поддержан).

Открыто и не заблокировано:

- Общая серверная база отзывов plugin market (сейчас home-scoped файл).
- Экспериментальные контракты клиентской половины (`dsh.client.runtime` и
  `dsh.client.host_modules`: classic script, без ESM и отдельной подписи, версия
  React закреплена за сервером, CSP opt-in-кадров открывает origin для скриптов и
  `connect-src` — для host-маршрутов плагина) могут поменяться до полного тира C
  по [ADR-040](adr/040-react-client-half.md).
- C-lite/C2/C2.1–C2.6-ограничения: с раунда 93 (C2.1) design-system **портирован из
  reference-исходников** (`deepseek-ai/deepseek-harness` @ `39163dd`,
  `packages/client/ui-primitives/src`): атомы `Button`, `Input`, `Switch`,
  `Checkbox`, `Tag`, `Pill`, `SegmentedControl`, `SegmentedTabs`,
  `DisclosureRow`, `TextShimmer`, `StateDot`, `PathLabel`, `Toast`, `Modal`,
  `Menu`, `MenuSurface`, `Tooltip` и **204** `Icon*` (точные SVG-пути,
  regular/medium stroke) — вместо прежней независимой реализации 30+
  экспортов с 18 иконками. Частичным остаётся: ядро `Menu` портировано в C2.3
  (раунд 95), а в C2.4 (раунд 96) — reference submenu page-layout
  (single-page back-row) с hover grace и `MenuGroup`/`observeStickyMenuGroups`
  (полный `Tooltip` закрыт в C2.2,
  раунд 94), а раунд 97 (C2.5) закрыл markdown-долг настолько, насколько это
  возможно без upstream-стека: `JsonBlock` — порт из reference, `MarkdownText` —
  API-совместимое dependency-free GFM-подмножество с reference-поверхностью
  props (upstream micromark/mdast, shiki, KaTeX, footnotes и инкрементальный
  streaming **не** входят), поэтому C2.6 (раунды 98–101) закрыл и detail-механику submenu
  (side-card/single-page по измеренной ширине, focus-transition, hover grace,
  `activeList`-маршрутизация), упрощённых остатков submenu больше нет;
  `Spinner`/`useAnchoredPosition` —
  dshr-расширения; `wide`
  в host-state сейчас всегда true, conformance-набор — **n=11**
  (цель ADR-013 §6 8–12 достигнута; остальные smoke-половины синтетические),
  host-сервисов `pluginManager`/`settings` нет, но с раунда 89 (C1.2) UI
  `dsh-plugin-debugging`/`dsh-plugin-studio` рендерится через seat-`inject` и
  `configForms`: studio отдаёт вкладки в Settings, debugging — карточку в
  Plugins с рабочим переключателем и Save; при отсутствии host-маршрутов
  плагины показывают честные error-состояния, а не молча инертны,
  SlotMap-остатки (`hoc`-вложение и renderer-семантика; `chain`-элекция по
  `select(ownerProps)` и owner shares трёх реальных сайтов поставлены в C4.1,
  раунд 102, но несколько `select === true` рендерят несколько кадров, owner
  props с функциями не передаются, а полный chat-view для
  `conversation.chat.node` ещё нужен; store seats закрыты в C3.1, раунды
  98–101; каталог слотов, регистрация, kinds, winners, `children`/deferred
  inject закрыты в C1.3) и React-контекст шелла по-прежнему отсутствуют, мостовые сервисы — подмножество референсных (проекции
  `sessionStats` упрощены: `llmMs`=0, без истории тредов), eval-based бандлы
  требуют ослабления CSP,
  а `@michengai/dsh-skills-manager` падает на инициализации бандла — нужен триаж.
  Дальнейшее расширение (полный design-system/SlotMap-остатки/React-контекст) — уже не
  C-lite, а C-full: решение владельца.
- C1.2-остатки (раунд 89): browser-`configForms` — in-memory writable-форма,
  правки не переживают reload кадра (файловая персистентность есть только у
  host-половин в `<home>/cordis/config-forms/`); семантика конфигурационного
  движка DSH (схемы, слои, миграции) не воспроизведена; провалы seat-inject
  только логируются в лог кадра — плагин при этом остаётся живым.
- C1.3-остатки (раунд 91): chain-элекция реализована в C4.1 (раунд 102):
  кадр chain-слота вызывает `select(ownerProps)` регистрации, `false` даёт
  пустой DOM и репорт `chain-unselected`, но это per-frame фильтрация —
  единого owner-renderer нет, и несколько `select === true` рендерят
  несколько кадров. `hoc` по-прежнему не вкладывает `children` между
  кадрами; store-seats
  (`PropsStore`/`BoundActions`) закрыты в C3.1 (раунды 98–101: framework-owned
  instance на scope-key, `useStore(selector, eq)`, baked `actions`,
  reference-аргументы `inject`), остаются renderer-семантика и mounted-model
  сессий; ownerProps — plumbing `?ownerProps={...}` → `frame.ownerProps` →
  props и с C4.1 (раунд 102) реальные render-сайты шелла поставляют
  `{wide:true}` (`sidebar.session.action`), `{source,kind:"user"}`
  (`message.action`) и `ComposerChainProps` (`composer.actions`), но owner
  props с функциями (например `settings.section.close`) не передаются (нет
  callback-моста), а `conversation.chat.node` и остальные conversation-слоты
  ждут полного chat-view.
- C1.4-остатки (раунд 92): `webServer.registerFallback` поддержан с C1.5
  (раунды 98–101: одно fallback-место, второй владелец бросает, dshr
  проксирует только не-зарезервированные несовпавшие пути), `registerUpgrade`
  (WebSocket) по-прежнему явно не поддержан (нужен чужим SPA/WS-плагинам;
  реальным плагинам набора не нужен); browser-`configForms` по-прежнему
  in-memory — правки не переживают reload кадра, живого RPC-зеркала настроек
  нет (in-memory/файловые stand-in'ы, семантика конфигурационного движка DSH не
  воспроизведена). Порт `ui-primitives` закрыт в C2.1 (раунд 93): атомы и все
  204 иконки портированы из reference, а в C2.2 (раунд 94) доведён полный
  `Tooltip`, в C2.3 (раунд 95) — ядро `Menu`/`MenuItemButton`, в C2.4
  (раунд 96) — submenu page-layout с hover grace и `MenuGroup`/
  `observeStickyMenuGroups`, а в C2.5 (раунд 97) — `JsonBlock` из reference и
  dependency-free GFM-подмножество `MarkdownText` с reference-поверхностью props;
  submenu-механика закрыта в C2.6 (раунды 98–101), остаются upstream
  markdown-стек (mdast/shiki/KaTeX/footnotes/streaming) и renderer; store
  seats закрыты в C3.1 (раунды 98–101), fallback-маршруты — в C1.5; C4.1
  (раунд 102) добавил chain-элекцию по owner props и owner shares трёх
  реальных сайтов, поэтому следующий кандидат reference-работы — renderer,
  `hoc`-вложение, callback-мост для функциональных owner props и полный
  chat-view.
- C2.1–C2.6-остатки (раунды 93–101): портированы атомы и все 204 иконки;
  полный `Tooltip` доведён в C2.2, а в C2.3 — ядро `Menu`
  (`MenuItemButton`, data/компонентные ряды, separators/labels, reserve-icon,
  selection `check`/`fill`, `danger`/`current`, disabled-reason через Tooltip,
  `ShortcutKeys`, footer-группа, `children`-ряды, one-level submenu, клавиатурный
  walk, outside/iframe-blur dismissal, `usePointerGrace`, `focusWithoutRing`,
  portal-позиционирование, dense/compact), в C2.4 — reference submenu
  page-layout (single-page back-row `data-menu-back`, Escape/ArrowLeft на
  родителя), 200-мс hover grace между карточками и
  `MenuGroup`/`observeStickyMenuGroups` (sticky-заголовки через
  IntersectionObserver/ResizeObserver), а в C2.5 (раунд 97) — `JsonBlock`
  (collapsible, cap 20 000 символов, `truncatedLabel`) и API-совместимое
  dependency-free GFM-подмножество `MarkdownText` (заголовки/списки/fenced
  code/blockquote/hr/inline-стили, sanitize URL, raw HTML не рендерится).
  С C2.6 (раунды 98–101) submenu-механика закрыта: side-card/single-page
  выбирается по измеренной ширине, submenu позиционируется `fixed` с
  flip/clamp, клавиатура идёт через `activeList` (родитель/дочерняя
  страница), Escape/ArrowLeft возвращают фокус на родительский ряд, hover
  grace 200 мс действует между уровнями, наведение на другой ряд сворачивает
  submenu; остаются upstream markdown-стек (micromark/mdast, shiki, KaTeX,
  footnotes, инкрементальный streaming) **не** входящий в `MarkdownText`,
  `Spinner`/`useAnchoredPosition` — dshr-расширения; store-seats
  (`PropsStore`/`BoundActions`) закрыты в C3.1 (раунды 98–101:
  `@deepseek-ai/dsh-client-store` в module-таблице, `store: handle|factory`,
  instance на scope-key, `useStore(selector, eq)` + baked `actions`,
  reference-аргументы `inject`), fallback-маршруты — в C1.5; C4.1 (раунд 102)
  закрыл chain-элекцию (`select(ownerProps)` в кадре chain-слота) и поставил
  owner shares трёх реальных сайтов шелла, так что остаются
  renderer-семантика, `hoc`-вложение, callback-мост для функциональных owner
  props и полный chat-view (`conversation.chat.node`) — C-full.
- C1-остатки (раунды 84–87): раунд 87 (C1.1) закрыл отсутствие сервисов
  `sessions`/`sessionProjections` — sidecar строит их из снимка сервера
  (задержка ≤ 5 с, упрощённые проекции: `llmMs`=0, без истории тредов,
  содержимое сессий намеренно не мостится). Остаются: нет
  SSE/WebSocket/стриминга через прокси (fallback-прокси буферизует ответ).
  Раунд 86 закрыл ограничение exact-only (появились prefix-маршруты), шум
  MCP-псевдо-инструментов в реестре и LAN-экспозицию: plugin-маршруты
  по-прежнему неаутентифицированы (как в DSH), поэтому при bind вне loopback
  прокси отвечает 403 без явного `--allow-lan-plugin-routes`
  (`ServerConfig.allow_plugin_routes_lan`).

Ожидает решения (ADR-040 Proposed, тир C/C-full):

- **Полный тир C** — C-lite PoC сделан (раунд 79: React-компоненты слотов,
  host-hooks/`ctx.get('sessions')` и частичный design-system шим; раунд 80:
  conformance n=2 и сервисы моста `ctx.get('slots')`/`locale`/`ctx.inject`;
  раунд 81: React-контракт — типы `memo`/`forwardRef`, keyed-ids, локали
  `register`/`t()`, таймеры — и conformance n=4; раунд 82: conformance n=6
  (`dsh-session-superagent@0.10.12` — composer dock, `dsh-mnemon@0.5.46` —
  multi-region и референсная поверхность слотов); раунд 83: conformance n=9 —
  цель ADR-013 §6 достигнута (`dsh-plugin-market@1.2.2`,
  `dsh-plugin-codegraph-panel@0.6.5`, `@goodandready/dsh-plugin-notify@0.4.9`);
  раунд 84: **C1** — host HTTP-маршруты плагинов работают end-to-end
  (loopback-сервер sidecar, allowlist-прокси, `connect-src` на origin сервера,
  реальная host-половина balance-плагина), с честно записанными остатками
  (сервисы `sessions`/`sessionProjections`, стриминг); раунд 85: **C2** —
  design-system шим вырос с 7 до 30+ экспортов по фактическим импортам
  (компоненты, именованные `Icon*` с Proxy-fallback, хуки, `writeClipboard`),
  conformance n=11 (`dsh-plugin-debugging@0.8.1`, `dsh-plugin-studio@0.3.1`
  рендерятся с раунда 89 через seat-`inject`/`configForms`, хотя
  host-сервисов `pluginManager`/settings по-прежнему нет); раунд
  86 — хардненинг C1: prefix-маршруты, таблица `routes` в
  `GET /v1/plugins/status`, фильтр MCP-псевдо-инструментов и loopback-only
  политика plugin-маршрутов с opt-in `--allow-lan-plugin-routes`; раунд 87 —
  **C1.1**: мост `sessions`/`sessionProjections` из внутреннего снимка сервера
  (задержка ≤ 5 с, упрощённые проекции, содержимое сессий не мостится); раунд
  89 — **C1.2**: seat-`inject`, Cordis-генераторы и `configForms` (in-memory
  форма в кадре, файловая — у host-половин), что сняло инертность
  settings-плагинов; раунд 91 — **C1.3**: слот-контракт по референсному
  каталогу (122 слота с kind/scope/standard-kit; правила `SlotCore`:
  undeclared/keyed/chain/duplicate, shadowing-winners, children-декларации,
  deferred inject, standard-kit + ownerProps); раунд 92 — **C1.4**: host-сервисы
  `webServer`/`ctx.baseUrl`/`configForms` по reference-контракту (exact/prefix-
  таблицы и правила путей с duplicate-throw, `getOrigin()`/`port`/`protocol` из
  host-bridge, `file://`-baseUrl, snapshot
  `{status, value, base, user, revision: number, writable}` с `mutate`/`set`/
  `unset` и числовым revision-fence; `registerFallback`/`registerUpgrade` в
  sidecar не поддержаны); раунд 93 — **C2.1**: атомы design-system и все 204
  иконки портированы из `deepseek-ai/deepseek-harness` @ `39163dd`
  (`packages/client/ui-primitives/src`), поэтому шим примитивов стал
  reference-портом, а не независимой реализацией (рантайм-артефакт на конец
  раунда — 375 894 байта); раунд 94 — **C2.2**: полный reference-порт `Tooltip` (`Tooltip.tsx`: label-резолвер,
  `delayMs`/`focusDelayMs`, `openOnClick`-pinning, `onlyWhenClipped`/
  `maxWidth`, portal, nested-suppression, `aria-describedby`, pointer-modality,
  forward ref; `tooltip-placement.ts` и `input-modality.ts` портированы как
  есть, `ShortcutKeys` экспортирован), рантайм-артефакт — 387 613 байт; раунд
  95 — **C2.3**: ядро `Menu`/`MenuItemButton` портировано по
  `Menu.tsx`/`MenuRow.tsx` (ряды/selection/aria, клавиатурный walk, one-level
  submenu, dismissal; `usePointerGrace`/`focusWithoutRing`/`MENU_TRANSITION_MS`/
  `isMobileDevice` экспортированы), рантайм-артефакт — 405 323 байта; раунд
  96 — **C2.4**: reference submenu page-layout (`menu-submenu-position.ts`:
  side-карточка или single-page с non-selecting back-row `data-menu-back`,
  Escape/ArrowLeft с фокусом на родителе), 200-мс hover grace между
  карточками и `MenuGroup`/`observeStickyMenuGroups` (sticky-заголовки через
  IntersectionObserver/ResizeObserver), рантайм-артефакт — 415 972 байта; раунд
  97 — **C2.5**: `JsonBlock` портирован из
  `packages/client/ui-primitives/src/markdown/JsonBlock.tsx` (collapsible,
  `label`/`payload`/`defaultOpen`/`truncatedLabel`, cap 20 000 символов,
  безопасный `JSON.stringify`), а `MarkdownText` получил reference-поверхность
  props и dependency-free рендерер GFM-подмножества (заголовки, абзацы, списки,
  fenced code, blockquote, hr, inline-стили, ссылки/изображения только
  `http(s)`/`mailto`, raw HTML не рендерится), рантайм-артефакт — 424 801 байт;
  раунды 98–101 — **C2.6/C3.1/C1.5 + ownerProps**: submenu-механика
  (`menu-submenu-position.ts`, `--dsh-submenu`-позиционирование с flip/clamp,
  `activeList`, Escape/ArrowLeft, 200-мс hover grace, `data-menu-back`),
  store-seats (`@deepseek-ai/dsh-client-store` в module-таблице:
  `createSnapshotStore`/`defineStore`/`shallowEqual`, `store: handle|factory`,
  instance на scope-key, `useStore`/`actions`, inject-аргументы
  `(sessionId, actions)`), fallback-маршруты (`webServer.registerFallback`,
  одно место, проксирование не-зарезервированных несовпавших путей) и
  ownerProps-plumbing (`?ownerProps={...}` → `frame.ownerProps` → props после
  store/seat share); рантайм-артефакт — 430 139 байт; раунд 102 — **C4.1**:
  chat/turn-модель Leptos-шелла (turn ordinal в `data-turn` и owner share),
  реальные owner shares (`sidebar.session.action`, `message.action` для user,
  `composer.actions`) и chain-элекция в мосте (`select(ownerProps)` → пустой
  DOM + `chain-unselected` при `false`), рантайм-артефакт не менялся.
  Чего по-прежнему нет: полного design-system `@deepseek-ai/dsh-client-ui-*`
  (C2.1 закрыл атомы и иконки, C2.2 — полный Tooltip, C2.3 — ядро Menu,
  C2.4 — submenu page-layout/hover grace/MenuGroup, C2.5 — reference JsonBlock и
  markdown-подмножество, C2.6 — позиционирование/`activeList`/focus-transition
  механика submenu; остаются upstream markdown-стек:
  mdast/shiki/KaTeX/footnotes/streaming),
  SlotMap-остатков (`hoc`-вложение, renderer-семантика; chain-элекция и owner
  shares трёх реальных сайтов поставлены в C4.1, раунд 102, но несколько
  `select === true` рендерят несколько кадров, owner props с функциями не
  передаются (нет callback-моста), полного chat-view для
  `conversation.chat.node` нет; store seats закрыты в C3.1),
  `registerUpgrade` (WebSocket; `registerFallback` закрыт в C1.5),
  React-контекста/состояния шелла и композиции между плагинами, выбора версии
  React и настоящего `@dshr/cordis-compat`-шима. Это вопрос объёма/приоритета
  для владельца (C-full по ADR-040 остаётся Proposed); D не рекомендуется.

Заблокировано внешним условием:

- **Windows sandbox/сеть** — нужен реальный Windows-хост; CI-шаг есть, локально
  только компиляция.
- **Notarization** — нужны Apple Developer ID, сертификат и app-specific password.

Подробная матрица и блокеры: [PARITY.md](PARITY.md), реестр долгов — [TECH-DEBT.md](TECH-DEBT.md).

## Раунд 115 — внешние треки: GHCR-индекс и release-dry-run (16.11.2026)

Внешние треки закрыты настолько, насколько это возможно без учётных данных;
остаток — действия владельца (tap-репозиторий и push тега).

Состояние внешней стороны, перепроверенное по публичному API GitHub 16.11.2026:

- тегов и релизов в `maximusmakarov/deepseek_harness_rust` нет — workflow
  `Release` ни разу не запускался на теге, то есть desktop-джобы тега ни разу
  не выполнялись;
- пакет `ghcr.io/maximusmakarov/deepseek_harness_rust/dshr` существует: тег
  `0.0.1` (одна платформа `x86_64_linux`), push и анонимный pull подтверждены
  run `43585903547`; 16.11.2026 `tags/list` (`{"tags":["0.0.1"]}`) и манифест
  индекса читаются без токена, то есть пакет публичный;
- все шесть попыток macOS-верификации GHCR 14.11.2026 (`ghcr-mac-verify`)
  упали, поэтому «push macOS-бутылки» в Actions не подтверждён;
- tap-репозитория `homebrew-dshr` нет (404) — единственный настоящий блокер
  `brew install`;
- `gh`, `GITHUB_TOKEN` и SSH-ключ в локальном окружении отсутствуют
  (`git@github.com` → `Permission denied (publickey)`), поэтому ни тег, ни tap
  отсюда создать нельзя.

Исправлено в релизном пути:

- `scripts/publish-bottle-ghcr.py`: индекс версии собирается из всех бутылок
  одним push. Прежний цикл в `release.yml` пушил бутылки по одной, а каждый push
  перезаписывает тег `<version>` индексом с единственной платформой — на реальном
  релизе 3 из 4 платформ остались бы неустановимыми;
- `release.yml`, `desktop-linux`: выгружались только `dist/*.tar.gz*`, поэтому
  обещанный `dshr_<version>_amd64.deb` не попадал ни в релиз, ни в `SHA256SUMS`;
  теперь выгружается и `dist/*.deb*`;
- `publish` больше не зависит молча от GHCR: job ждёт `bottles-ghcr`, но бинарные
  артефакты публикует и при его падении, а GHCR-формула рендерится только при
  успешном push (`needs.bottles-ghcr.result == 'success'`);
- `Release` получил `workflow_dispatch` с входом `version`: собираются
  build/desktop/бутылочные джобы, `bottles-ghcr` и `publish` пропускаются —
  desktop-трек проверяется без тега и без релиза;
- `scripts/release-version.sh` — единая нормализация версии (`v0.1.0` → `0.1.0`,
  мусор отвергается);
- `scripts/sync-homebrew-tap.sh` + `packaging/homebrew-tap/README.md` — установка
  GHCR-формулы в tap (`root_url`, bottle-`sha256`, `ruby -c`, коммит
  `dshr <version>`, `--push`, `--dry-run`) и порядок одноразовой настройки;
- формула приведена к требованиям `brew audit --strict` (Homebrew 7.0.13,
  проверено на локальном tap): блок `bottle do` сортируется
  (ARM macOS → Intel macOS → ARM Linux → Intel Linux), digests выравниваются по
  самому длинному тегу, лишняя пустая строка убрана, строка `version` удалена
  (brew сканирует её из URL) — версия в `sync-homebrew-tap.sh` читается из URL
  релиза. Заодно подтверждено, что brew выводит из
  `root_url "https://ghcr.io/v2/<owner>/<repo>"` стратегию
  `CurlGitHubPackagesDownloadStrategy` и путь `…/<formula>/manifests/<version>`,
  совпадающий с публикатором.

Тесты: `scripts/test-publish-bottle-ghcr.py` проверяет две платформы в одном
индексе (CI), `scripts/test-sync-homebrew-tap.sh` — tap-синхронизацию и
`release-version.sh` (CI и `scripts/check.sh`).

## Раунд 116 — внешние треки закрыты: релиз v0.1.0 и GHCR-tap (16.11.2026)

Оба трека, которые числились «заблокированными внешним условием», проверены на
реальных артефактах.

- Запушены `main` (`b17091e..458220d`, 12 коммитов) и тег `v0.1.0`; workflow
  `Release` (run `43832256936`, 19m59s) прошёл целиком — 5 архивов, macOS
  `.app`+DMG, Linux tar+deb, Windows zip, 4 бутылки, GHCR-push и `publish`.
- Релиз `v0.1.0` содержит 17 ассетов, в том числе `dshr_0.1.0_amd64.deb`
  (терялся до фикса раунда 115), `dshr-ghcr.rb`, `dshr.rb`, `SHA256SUMS`.
- Индекс `ghcr.io/maximusmakarov/deepseek_harness_rust/dshr:0.1.0` содержит все
  четыре платформы (`arm64_sequoia`, `sonoma`, `aarch64_linux`, `x86_64_linux`) —
  агрегирующий push проверен на реальном релизе, а не только на mock-регистре.
- Tap `maximusmakarov/homebrew-dshr` создан; формула установлена
  `scripts/sync-homebrew-tap.sh --push` (коммит `dshr 0.1.0`), `brew tap
  maximusmakarov/dshr` видит формулу, `brew audit --strict` — 0 замечаний.
- `brew fetch maximusmakarov/dshr/dshr` скачал манифест индекса и бутылку
  `arm64_sequoia` из GHCR анонимно, sha256 совпал с формулой и ассетом релиза;
  `brew install maximusmakarov/dshr/dshr` налил бутылку
  (`poured_from_bottle: true`), `brew test dshr` и `dshr --version` проходят —
  установка из GHCR проверена end-to-end.
- Найдено ограничение Homebrew 7: сторонний tap требует явного доверия —
  `brew trust maximusmakarov/dshr`, иначе `Refusing to load formula … from
  untrusted tap`. Записано в [RELEASE](RELEASE.md#tap) и
  [INSTALL](INSTALL.md#homebrew).

Остались заблокированными только Windows-хост (sandbox/сеть) и notarization
(Apple Developer ID). Полный `brew install` — одна команда владельца.

## Раунд 117 — runtime pack для Cordis: `dshr runtime` (16.11.2026)

Закрыт последний пункт M5b, который не требует решения владельца: sidecar больше
не зависит от системного Node.

- `crates/cordis/src/runtime.rs`: реестр паков `<home>/runtimes/<engine>/<version>/`
  с `receipt.json` и активной версией в `<engine>/current`. Установка
  fail-closed: обязательный sha256, опциональная Ed25519-подпись над байтами
  архива, распаковка `.tar.gz` отклоняет абсолютные пути, `..`, симлинки,
  выходящие за границы пака, и спецфайлы, ограничивает распакованный объём
  2 ГиБ, ставится через staging + rename (упавшая установка не оставляет
  половинчатый пак).
- `dshr runtime install|list|use|remove`: `--from` — локальный `.tar.gz`
  (офлайн) или `https://` (кэш в `<home>/cache/runtime`), `--sha256`
  обязателен, `--signature`/`--public-key` опциональны, `list --json` для
  скриптов.
- sidecar: `DSHR_NODE` → активный пак `node` → `node` из PATH; когда нет ничего,
  предупреждение содержит подсказку с командой установки.
- проверено вживую: настоящий `node-v22.11.0-darwin-arm64.tar.gz` (47,8 МБ,
  sha256 из `SHASUMS256.txt`) поставлен по https, `node --version` → v22.11.0,
  `npm --version` → 10.9.0 (симлинки пака распакованы и разрешаются); с активным
  паком и `PATH` без Node демо-плагин (`cordis__demo__ping`) загружается, а после
  снятия `current` sidecar падает с `No such file or directory` — бинарь
  действительно берётся из пака.
- тесты: +9 unit (установка/активация, sha256, подпись, `--force`, откат при
  неудачной замене, remove с fallback, отказ небезопасным путям и симлинкам,
  `node_program`) и +2 CLI (round-trip install/list/remove, отказ при неверном
  sha256).

Осталось по M5b: полный шим `@dshr/cordis-compat@1`, собственный npm-резолвер/CAS,
отчёт матрицы «инструменты/хуки»; C-full — решение владельца ([ADR-040](adr/040-react-client-half.md)).

## Раунд 118 — npm-резолвер и CAS вместо npm (16.11.2026)

Закрыт второй пункт M5b: установка Cordis-плагинов больше не требует бинаря
`npm`.

- Новый крейт `dshr-npm`: клиент registry v2 (abbreviated packument, кэш в
  `<home>/npm/registry`, `DSHR_NPM_REGISTRY` для зеркал), разбор спеков
  (`name`, `name@range`, `@scope/name@range`, dist-теги) и npm-синтаксиса
  диапазонов — пробелы (`>= 2.1.2 < 3.0.0` превращаются в
  `>=2.1.2, <3.0.0`), дефисные диапазоны (`1.2.3 - 2.0.0`) и `||`.
- Резолвинг графа: транзитивные `dependencies`, переиспользование совместимой
  версии наверху и вложение конфликтующей под зависимым; `optionalDependencies`
  best-effort, `devDependencies` игнорируются, `peerDependencies` — нет
  (записано в TECH-DEBT).
- Store: SRI-проверка `dist.integrity` (sha512, fallback sha1), распаковка один
  раз в `<home>/npm/cas/<digest>/`, кэш тарболов; распаковка отклоняет
  абсолютные пути, `..`, ссылки за пределы пакета и спецфайлы (потолок 512 МиБ).
- Материализация жёсткими ссылками, а не симлинками: Node разрешает симлинк в
  реальный путь, поэтому симлинк в store ломал импорты зависимостей изнутри
  пакета (ошибка воспроизведена на реальном `dsh-remote`; лечится как в pnpm —
  реальные каталоги плюс hardlink на файлы).
- `dshr plugin npm add|update` переведены на резолвер: `add` пишет
  `package.json`, ставит дерево и lock, `update` пере-резолвит из
  `package.json`; спеки `file:`/`git+` по-прежнему идут через бинарь npm.
- Lock `dshr-npm-lock.json`: `lockfileVersion`, `roots`, точные версии,
  integrity и пути; lifecycle-скрипты пакетов не выполняются вовсе.

Проверено на живом registry: `lodash` → 4.18.1 (загружается через Node и репортит
свою версию), `@kt11/dsh-deepseek-balance@0.2.1`, `dsh-mnemon@0.5.46` — 26
пакетов, из них scoped-зависимости резолвятся изнутри пакета, `dsh-remote@1.2.0`
— 12 пакетов; `npm update dsh-mnemon` пере-резолвил те же 26 пакетов.

Найденная граница совместимости: `dsh-remote` импортирует host-пакет
`@deepseek-ai/dsh-tools`, которого нет в registry-дереве — sidecar падает с
`Cannot find package '@deepseek-ai/dsh-tools'`. Это остаток шима
`@dshr/cordis-compat@1`, а не резолвера; записано в TECH-DEBT.

Тесты: +12 unit (парсинг спеков, npm-диапазоны, порядок слотов, integrity,
link-safety) и +5 интеграционных на локальном registry-стабе (транзитивные
зависимости, конфликт версий, дедупликация CAS, отказ при неверной integrity,
офлайн-переустановка из кэша) плюс CLI-тест, доказывающий, что резолвер не
вызывает `npm`.

## Раунд 119 — первая половина шима `@dshr/cordis-compat`: реальный плагин работает (16.11.2026)

Впервые опубликованный DSH-плагин с host-импортами загружается и **исполняет**
свои инструменты через sidecar.

- **peerDependencies**: `dshr-npm` ставит и их (npm ≥ 7 так делает), при этом
  peer'ы — хостовые синглтоны: ставятся на верхнем уровне, конфликтующая копия
  пропускается с предупреждением, недоступный peer не валит установку (плагины
  пинят peer к неопубликованным версиям хоста). От циклов peer'ов — лимиты графа
  (1500 пакетов, глубина 64) с типизированной ошибкой: до лимитов `dsh-mnemon`
  висел бесконечно.
- **Поверхность `ctx`**: `effect`, `on`/`emit`, `provide`, `tools.register`/
  `tools.list`, `systemPrompt.section`, `sandbox.confine`, `config`; `apply`
  получает конфиг, разрешённый из **именованного** `export const Config`
  (значения по умолчанию схемы) — раньше второй аргумент был `undefined` и
  плагины падали на `config.host`.
- **Форма инструментов**: `addTool` принимает хостовую форму `defineTool`
  (`parameters`/`execute`) наравне с dshr-формой (`inputSchema`/`handler`).
- **Точные версии**: `Requirement::parse("0.0.1-rc.1")` больше не читается как
  caret-диапазон semver — npm-семантика: голая версия точная (иначе ставился
  `rc.5` вместо запрошенного `rc.1`).

Проверено:

- `dsh-remote@1.2.0`: 59 пакетов (12 своих + peer'ы и их транзитивные), sidecar
  поднимается на node из runtime pack (PATH без Node), регистрирует **21**
  инструмент `cordis__dsh-remote__rw_*`; MCP-вызов `rw_info` вернул настоящий
  ответ плагина: «Remote host: <user>@<host>:22 … No host + workspace configured
  — call rw_connect with a host to get started.»;
- `dsh-mnemon@0.5.46`: ставится (54 пакета, один peer-конфликт пропущен с
  предупреждением), но падает на отсутствующем сервисе `subagents` и на
  `configForms.get(...).writable` — записано как граница шима в TECH-DEBT;
- регрессионный тест `exposes_the_reference_plugin_surface` проверяет
  `effect`/`on`/`provide`/`tools.register`/`systemPrompt.section`/`sandbox.confine`
  и резолвинг именованного `Config` без сети;
- в `dshr-npm` добавлен тест peer-зависимостей (required ставится, недоступный
  optional пропускается).

## Раунд 120 — сервис `subagents` в sidecar (16.11.2026)

- В `ctx` появился сервис `subagents`: `list()`, `getProvider(name)`,
  `registerProvider(provider)` (возвращает диспозер и эмитит
  `subagent/provider-added|removed` через `ctx.emit`); доступен и как
  `ctx.subagents`, и как `ctx.get('subagents')`. Это реестр, а не рантайм:
  дерево агентов живёт в процессе хоста, поэтому `start`/`startActivation`
  намеренно отсутствуют — плагины проверяют их `typeof` и деградируют.
- Config-формы создаются лениво и никогда не отдают `undefined`: реальные
  плагины читают `.writable` у снапшота без проверки на `null`. Мёртвый
  fallback-плейсхолдер, добавленный по первому впечатлению от `dsh-mnemon`,
  убран после проверки — падение было не в `configForms`, а в отсутствующем
  сервисе форм настроек.
- Проверка на живом плагине: `dsh-mnemon@0.5.46` проходит гейт `subagents`
  (ошибки `subagents.list` больше нет) и упирается в следующий сервис —
  `agents` (`agents.list`, `agents.get`, `agents.roots`, `agents.isOwnedBy`,
  `agents.getProvider`, …). Это следующий инкремент шима, записан в TECH-DEBT;
  `dsh-remote@1.2.0` по-прежнему монтируется и отдаёт 21 инструмент.
- Тест `exposes_subagent_registry_and_safe_config_forms`: регистрация
  провайдера, `list`/`getProvider`, диспозер и ленивая config-форма.

## Раунд 121 — `agents`: мост к дереву агентов хоста (16.11.2026)

- `dshr-core`: `AgentRegistry`/`LiveAgent` — реестр живых агентов (id, session,
  parent, root, depth, title, model, started_at, монотонная revision) с
  RAII-гардом на удаление; юнит-тесты на parentage/roots/root_of/revision.
- Сервер: `AppState` держит реестр, `start_turn` регистрирует корневого агента
  на время turn'а (title из сессии, model — имя провайдера) и снимает его
  гардом; новый внутренний endpoint `GET /v1/internal/agents` (тот же
  bridge-токен) отдаёт `{agents, revision}`.
- Sidecar: сервис `agents` гидратируется из этого endpoint'а раз в 2 с,
  нормализует snake_case/camelCase, эмитит `agent/created`/`agent/disposed` на
  дельте и отдаёт `list`/`roots`/`get`/`isOwnedBy`/`rootOf`/`resolveName`/
  `getProvider`. Через мост идут только метаданные.
- Заодно добавлен сервис `commands` (реестр слэш-команд: `register`/`list`/
  `get`/`run`), потому что `dsh-mnemon` регистрирует команду на старте.

Проверено:

- `dsh-mnemon@0.5.46` **монтируется** и отдаёт 3 инструмента
  (`mnemon_view_route`, `mnemon_view_action`, `mnemon_subagent_result`), без
  предупреждений; `dsh-remote@1.2.0` по-прежнему 21 инструмент. Итого два
  реальных host-плагина в conformance под sidecar.
- Тесты: `AgentRegistry` (2), серверный endpoint (`/v1/internal/agents` требует
  токен; живые агенты видны, после drop гарда список пуст) — 2, интеграционный
  тест sidecar с локальным HTTP-стабом: плагин видит `count=2`, `roots=[s1]`,
  `rootOf=s1`, `owned=true`, `parentId=s1`.
- Остаток, записанный в TECH-DEBT: сервис форм настроек (`dsh-mnemon` пишет
  не-фатальное «could not persist displayMode») и вывод команд в UI/агенту
  (реестр есть, исполнение через `commands.run`).

## Раунд 122 — сервис `settings` (16.11.2026)

- `ctx.settings` (он же `ctx.get('settings')`) реализует контракт в объёме,
  нужном плагинам: `register(ns, schema, {base, applies})` возвращает scope с
  `get`/`watch`/`update`/`replace`; сервис отдаёт `describe()`, `get(ns)`,
  `update`, `replace`, `mutate`, `writable` и `documentPath`.
- Разрешение послойное, как в DSH: умолчания схемы → композиционный `base` →
  пользовательский слой документа. Документ один —
  `<home>/cordis/settings.json`, пишется атомарно (`.part` + rename);
  `revision` в дескрипторе растёт на каждом коммите, `expectedRevision`
  отбивает устаревшую запись, `watch` получает `(next, prev)`.
- `configure()` добавлен как совместимый no-op: плагины, собранные против более
  нового API формы настроек, вызывают его на старте и получают диспозер вместо
  падения.

Проверено: `dsh-mnemon@0.5.46` монтируется **без единого предупреждения**
(3 инструмента), `dsh-remote@1.2.0` — по-прежнему 21. Регрессионный тест
`settings_service_resolves_and_persists` проверяет умолчания+base, `watch`,
`update`, дескрипторы и запись в `settings.json`.

## Раунд 123 — команды плагинов: от реестра к инструментам и HTTP (16.11.2026)

- Sidecar: `commands.register(...)` теперь регистрирует и MCP-инструмент
  `__dshr_command__<name>` (схема `{args, agent}`), который исполняет хендлер
  команды; диспозер снимает и команду, и инструмент.
- Хост: `dshr-cordis` пропускает эти инструменты в реестр агента под именем
  `cmd__<plugin>__<name>` (остальные `__dshr_*` по-прежнему скрыты) и
  подкладывает в вызов дескриптор сессии `{id, sessionId}` из `ToolCtx` —
  у sidecar'а нет доступа к контексту хоста.
- HTTP: `GET /v1/commands` отдаёт список команд (имя, описание, схема),
  `POST /v1/commands/{name}` с `{args, session_id?}` исполняет команду и
  возвращает `{output, is_error, files}`; имена не из `cmd__*` — 400.

Проверено: `dsh-mnemon` публикует команду `mnemon` как `cmd__dsh-mnemon__mnemon`
(в промпте рядом с 3 инструментами); регрессионные тесты —
`plugin_commands_become_tools` (sidecar→tool, подстановка сессии) и
`plugin_commands_are_listed_and_run_over_http` (list + run через axum).

Остаток: слэш-ввод в TUI (сейчас команды доступны агенту и HTTP, но не как
`/команда` в интерактивном терминале) — записан в TECH-DEBT.

## Раунд 124 — матрица conformance и три найденных бага (16.11.2026)

- `scripts/conformance.py`: воспроизводимый прогон по 11 плагинам набора — чистый
  home, `plugin npm add`, `prompt`, сбор инструментов/команд/предупреждений;
  результат — [CONFORMANCE.md](CONFORMANCE.md).
- Итог матрицы: **четыре плагина с host-половиной работают end-to-end** —
  `dsh-remote` (21 инструмент, 3 команды), `dsh-mnemon` (3 инструмента,
  1 команда), `dsh-plugin-debugging` (8 инструментов), `dsh-plugin-notify`
  (2 инструмента, 1 команда). Четыре — клиентские половины без host-инструментов
  (`dsh-genui`, `dsh-plugin-codegraph-panel`, `dsh-plugin-studio`,
  `@ruoyang/...balance`). `@kt11/...balance` отдаёт HTTP-маршруты (C1).
  `dsh-session-superagent` требует Node ≥ 22.15 (`zstdDecompressSync` из
  `node:zlib`) — с Node 26 монтируется. `dsh-plugin-market` не ставится по вине
  апстрима (`workspace:^`/`link:` спеки в опубликованном пакете).

Найдено и исправлено по ходу:

- **stdout ломал MCP**: `dsh-plugin-notify` печатает `[notify] …` через
  `console.log`, и JSON-RPC-канал разваливался («invalid JSON: expected ident»).
  Bootstrap теперь заворачивает `process.stdout.write` (в stdout проходит только
  JSON) и уводит `console.log/info/debug/warn` в stderr.
- **Дублирующиеся записи в tar**: установка падала с `File exists` на пакете,
  в архиве которого повторяется путь. Теперь дубликат перезаписывается (и в
  npm-store, и в runtime pack), а недокачанный CAS-каталог без `package.json`
  самолечится при следующей установке.
- **Подсказка про Node**: если плагин падает на отсутствующем экспорте
  (`does not provide an export named`), предупреждение sidecar прямо говорит,
  что нужен более новый Node, вместо голого стектрейса.

## Раунд 125 — слэш-команды в TUI и nightly-матрица (16.11.2026)

- TUI понимает `/`-ввод: `/help` печатает встроенные (`/help`, `/quit`) и все
  команды плагинов (`cmd__*`), `/quit` выходит, `/<name> args` находит
  инструмент `cmd__<plugin>__<name>` и исполняет его в контексте текущей сессии
  (cwd = workspace сессии, `session_id`, лимит вывода), результат печатается в
  транскрипт. Неизвестная команда отвечает подсказкой, а не молчанием.
- Команды плагинов теперь доступны на всех трёх поверхностях: агент
  (`cmd__*` инструменты, раунд 123), HTTP (`/v1/commands`, раунд 123) и TUI
  (`/name`, этот раунд).
- `.github/workflows/conformance.yml`: nightly-прогон матрицы на ubuntu с
  `DSHR_NODE=node` и выгрузкой `conformance.json`/Markdown артефактом;
  `scripts/conformance.py` получил `--markdown` и теперь пишет таблицу.
- Тесты: unit на разбор `/name args` и сопоставление `cmd__*` имён; expectrl-
  сценарий `tui_lists_commands_for_a_slash_input` проверяет `/help` в реальном
  терминале.

## Раунд 126 — матрица сервисов и честные заглушки (16.11.2026)

- Инвентаризация: по всем 11 плагинам набора собрано, какие сервисы они
  запрашивают (`ctx.get(...)`/`ctx.<name>`) — `sessions`, `loader`,
  `agentPresets`, `attachments`, `sessionPersistence`, `credentials`,
  `approval`, `profileContext`, `llm`, `agents`, `jobs`, `sessionQuery`,
  `pluginPackages`, `agentDefaultModel`, `workspaceRegistry` и другие.
- Добавлены честные реализации/заглушки: `loader` (`loaded: true`, `await()`
  — no-op), `profileContext`, `workspaceRegistry` (один workspace — cwd сессии),
  `agentPresets`/`pluginPackages`/`jobs`/`sessionPersistence`/`sessionQuery`
  (пустые результаты), `credentials` (пусто: keyring живёт в хосте),
  `approval` (fail-closed `deny`), `agentDefaultModel` (`null`). Это убирает
  `TypeError`-падения у плагинов, которые читают свойства сервиса сразу.
- Матрица «сервис → статус → что отдаёт» записана в
  [PLUGINS.md §Матрица сервисов](PLUGINS.md#матрица-сервисов); отсутствующие
  сервисы (`llm`, `conversation`, `attachments`, `inputTriggers`, `spillStore`,
  `sandboxPolicy`, `directoryPicker`, `configEditor`, `connection`) перечислены
  явно, чтобы не создавать иллюзию поддержки.
- Регрессия не появилась: `dsh-remote` — 21 инструмент, `dsh-mnemon` — 3,
  `dsh-plugin-debugging` — 8, `dsh-plugin-notify` — 2; предупреждений нет.
- Тест `compatibility_services_answer_honestly` проверяет формы всех заглушек.

## Раунд 127 — desktop: attach-режим по умолчанию (16.11.2026)

- `dshr-desktop` больше не является супервизором своего сервера: по умолчанию
  он **подключается** к уже работающему `dshr serve`. Настройки —
  `<home>/desktop-server.json` (`{"mode":"attach","url":…,"token":…}`),
  переопределяются `DSHR_DESKTOP_SERVER_URL`/`DSHR_DESKTOP_TOKEN`; при пустом
  URL открывается нативный диалог, позже — трей **Server setup… (attach)**.
- В attach-режиме приложение не запускает сервер, не настраивает провайдера, не
  пишет `desktop-last-good` и не останавливает сервер при выходе; проверка —
  `GET {url}/v1/health` (recovery-окно с ошибкой, если недоступен). Окно
  открывается на `{url}/?token=…`, «Open in browser» — туда же.
- Локальный режим (супервизия loopback-сервера) сохранён для dev/CI:
  `"mode":"local"`, `DSHR_DESKTOP_LOCAL=1` или `--local`; `--check` учитывает
  режим.
- Попутно починены два флакающих тест-харнесса (найдены при прогонах):
  у десктоп-крейта не было `tempfile` в dev-dependencies (тесты вообще не
  компилировались), а `temp_home()` в `single_instance` мог выдать двум
  параллельным тестам одно имя (clock-разрешение) — добавлен счётчик;
  в npm-интеграционных тестах macOS отдаёт сокеты неблокирующего listener'а
  неблокирующими, из-за чего stub иногда читал пустой запрос и отвечал 404 —
  теперь сокет переводится в blocking, а маршруты ставятся до старта accept.
  Стресс: npm 30/30, single_instance 10/10 без падений.

Проверено вживую: `desktop check ok: http://127.0.0.1:4317/?token=…` против
запущенного сервера; GUI-запуск пишет в `desktop.log` `attach to
http://127.0.0.1:4317` и не порождает дочерний `dshr serve`; после выхода из
приложения сервер продолжает отвечать 200. Ошибочные пути: пустой конфиг →
«attach mode: no server URL…», недоступный URL → «server … is not reachable».

## Раунд 128 — desktop: настройки сервера внутри приложения (16.11.2026)

- Как в официальном DSH (`Settings` внутри приложения): вместо нативных
  osascript-диалогов появилось окно **dshr server** — URL/токен attach-сервера
  и переключатель «Attach to a server» / «Run a local server (dev/CI)».
  Сохранение идёт через Tauri-команду `save_server_form`: валидация схемы
  (`http(s)://`), проверка `/v1/health` для attach, запись
  `desktop-server.json` (0600) и перезапуск shell.
- Если attach-URL не задан, приложение **сразу открывает это окно** (вместо
  блокирующего нативного диалога) — первый запуск без конфигурации больше не
  зависит от osascript и работает одинаково на macOS/Linux/Windows.
- Валидация вынесена в `validated_server_settings` и покрыта тестами
  (attach требует http(s)-URL, локальный режим игнорирует URL/токен, токен
  тримится). Десктоп-тесты: 40 bin + 3 integration.

## Раунд 129 — desktop: самодостаточное приложение и Settings как в официальном (16.11.2026)

- По умолчанию десктоп снова **самодостаточен**, как официальный DSH: сам
  поднимает встроенный `dshr serve`, ждёт `/v1/health` и открывает UI; отдельный
  сервер не нужен. Attach к внешнему серверу остался опцией.
- Нативные osascript-диалоги провайдера убраны: окно **Settings** (трей →
  Settings…, на первом запуске открывается само) содержит секции **Account**
  (провайдер, модель, account token/API key, Base URL) и **Server** (встроенный
  сервер / attach URL+токен). Сохранение — Tauri-команда `save_settings_form`:
  валидация схемы и ключа, проверка `/v1/health` для attach, запись
  `desktop.env` (0600) и `desktop-server.json` (0600), перезапуск shell.
- Валидация вынесена в чистые функции `validated_provider_form` и
  `validated_server_settings` и покрыта тестами: DeepSeek account/API-key,
  OpenAI-совместимый base URL, неизвестный провайдер, сохранение ранее
  записанного секрета при пустом поле.
- Проверено: первый запуск без креденшелов открывает Settings (в
  `desktop.log` — «provider is not configured … opening settings») и приложение
  остаётся живым; с `desktop.env` (dummy-токен) `--check` поднимает встроенный
  сервер: `desktop check ok: http://127.0.0.1:53127/?token=…`.
- Осознанное отличие от официального: нет OAuth-входа в аккаунт DeepSeek (у нас
  нет клиента официального account-сервиса) — токен/ключ вводится в Settings и
  хранится в `desktop.env` с правами 0600.

## Раунд 130 — desktop: настоящий «Sign in with DeepSeek» и секции Settings (16.11.2026)

- Найден и проверен публичный OAuth официального клиента
  (`@deepseek-ai/dsh-deepseek-account` 0.2.2-rc.3): `POST
  /auth-api/v0/dsh/auth_init` (PKCE S256, `state`, `redirect_uri`,
  `login_source: desktop`, пять заголовков `x-client-*`) и
  `POST /auth-api/v0/dsh/auth_exchange` (`code`, `code_verifier`,
  `redirect_uri`, `device_id`, `device_model`, `os_version`) →
  `{token, authorized_url}`; профиль — `GET /auth-api/v0/users/current` с
  `x-dsh-auth-token`. Живой `auth_init` вернул 200 и `authorize_url` при
  loopback-redirect.
- В десктоп добавлен модуль `signin.rs`: локальный callback-сервер, PKCE и
  `state`, открытие системного браузера, проверка callback, exchange, сохранение
  grant как `DSH_DEEPSEEK_TOKEN` в `desktop.env` (0600) и перезапуск.
  Кнопка **Sign in with DeepSeek** — в Settings.
- Settings получил секции официального приложения: **Models** (провайдер,
  модель, Base URL), **Web search** (Brave key → `BRAVE_SEARCH_API_KEY`),
  **Plugins** (список Cordis-плагинов с переключателями через
  `/v1/plugins/installed` и `/v1/plugins/toggle` — те же эндпоинты, что у
  веб-UI). Модели/ключи по-прежнему пишутся в `desktop.env`, плагины — через
  сервер в конфиг профиля.
- Тесты: 45 unit (включая конверт платформы, разбор callback с `state`,
  S256-челлендж) + 3 integration. Полный browser round-trip не прогонялся:
  нужен живой вход в аккаунт.

## Раунд 131 — Settings: Models/Web search/Plugins в веб-UI (16.11.2026)

- Веб-UI получил единый экран **Settings** с секциями официального приложения:
  Account (подсказка), **Models** (route/model/base URL — `/v1/config/model`),
  **Web search** (Brave-ключ — новый `/v1/config/search`, GET показывает
  `configured`/маску/источник, POST пишет ключ и **перерегистрирует
  `web_search` в живом сервере**), **Plugins** (переход в раздел плагинов).
  Открывается по deep-link `#settings`, поэтому десктоп может на него ссылаться.
- В схеме конфига появилась секция `search: {api_key, base_url}` (env
  `BRAVE_SEARCH_API_KEY` важнее), `AppState::new` регистрирует `web_search` с
  ключом из конфига, а POST-эндпоинт обновляет инструмент без рестарта.
- Десктопное окно Settings сокращено до **Account + Server** и кнопки
  **Open app settings** (Tauri-команда `open_app_settings` открывает
  веб-UI на `#settings`). Провайдер/модель больше не передаются флагами
  `--provider/--model`: источник — `config.yaml` (веб-UI Models), окружение
  поставляет только креденшелы.
- Тесты: серверные `search_config` (запись/маска/валидация), 45+3 десктопных,
  workspace-тесты и `check.sh quick` зелёные; `trunk build --release` для
  веб-UI проходит.
- Живая проверка контракта OAuth: `auth_exchange` с заведомо неверным кодом
  отвечает `HTTP 200 {biz_code:1, biz_msg:"INVALID_CODE"}` — формат запроса
  принят, для входа нужен только код после подтверждения в браузере.
- Смоук-тест живого сервера: `/` → 200, `GET /v1/config/search` →
  `configured:false`, `POST` с ключом → `configured:true`, маска `smok…-123`.

## Раунд 132 — Settings в официальном стиле: сайдбар секций (16.11.2026)


- Экран Settings веб-UI переделан в один экран с сайдбаром (Account / Models /
  Web search / Plugins) и телом активной секции — как в официальном приложении,
  вместо длинной страницы. Табы переключают секции, `#settings` открывает экран
  сразу, стили добавлены в `crates/web/style.css` (`.settings*`).
- Десктопное окно Settings ведёт в этот экран кнопкой **Open app settings**;
  Account/Server остаются в окне десктопа.
- Пересобраны веб-ассеты (`trunk build --release`) и `dshr-cli` (dist
  встраивается через `include_bytes!`/`include_str!`); workspace-гейт и
  `check.sh quick` зелёные.

## Раунд 133 — отмена входа, таймаут и вкладка Server (16.11.2026)

- Вход можно отменить: Tauri-команда `cancel_sign_in` выставляет флаг, цикл
  ожидания callback завершается с `sign-in cancelled`; таймаут настраивается
  `DSHR_DESKTOP_LOGIN_TIMEOUT_SECS` (5–3600 с, по умолчанию 600). Тест
  `cancellation_ends_the_flow` покрывает отмену, полный round-trip — как раньше.
- В сайдбар Settings веб-UI добавлена вкладка **Server**: origin, статус
  `/v1/health` и активная модель/провайдер из `/v1/config/model`; режим
  (встроенный/attach) по-прежнему задаётся в окне десктопа, о чём вкладка и
  сообщает. Deep-link `#settings` подгружает и её.
- Десктоп: 46 + 3 тестов зелёные; веб-ассеты пересобраны (`trunk build
  --release`), `dshr-cli` пересобран со встроенным dist.

## Раунд 134 — Node-runtime pack по умолчанию (16.11.2026)

- Cordis-sidecar перестал зависеть от системного `node`: `ensure_node` находит
  `DSHR_NODE`, затем установленный пак, затем **скачивает запиненный Node
  24.21.0** (macOS/Linux, arm64/x64) с `nodejs.org`, сверяет sha256 из таблицы
  `node_pack_spec` и активирует пак; при ошибке — предупреждение и `node` из
  PATH. Отключается `DSHR_RUNTIME_AUTO=0`. Windows (zip) остаётся на системном
  `node`.
- Живая проверка: `dshr plugin npm add @kt11/dsh-deepseek-balance` в чистом home
  + запуск `serve` → в логе `dshr: installed node 24.21.0 runtime pack at
  /tmp/pack-home/runtimes/node/24.21.0`, бинарь отвечает `v24.21.0`;
  повторный старт пак переиспользует.
- Тесты: таблица платформ (4 поддерживаемых, windows/freebsd → None),
  `download_pack` из локального `file://` (установка, `current`, удаление
  временного файла) и отказ на подменённом архиве.

## Раунд 135 — i18n оболочки, About и DevTools (16.11.2026)

- Оболочка десктопа получила ru/en: `DSHR_DESKTOP_LANG` важнее системной локали
  (`LC_ALL`/`LANG`/`AppleLocale`), переведены пункты трея и диалоги
  (`tr_for`, тест на маппинг и фолбэк). Число языков — 2, а не 8 как у
  официальной оболочки.
- В трее появились **About dshr** (версия, home, профиль, платформа) и
  **Developer tools** (`open_devtools`, включён feature `devtools` у Tauri).
- Десктоп-тесты: 47 + 3.

## Раунд 136 — origin-граница plugin-маршрутов (16.11.2026)

- Попытка ввести cookie-аутентификацию для plugin-маршрутов провалилась на
  реальности: кадры плагинов живут в `sandbox="allow-scripts"` без
  `allow-same-origin`, поэтому браузер не отправляет ни cookie, ни токен.
  Cookie-подход откатан; граница — **origin**: `Origin: null` (песочный кадр),
  loopback-origin и запросы без `Origin` разрешены, чужой сайт получает 403
  `cross-origin plugin request`; loopback-only политика сохранена.
- Тест `proxies_plugin_host_routes` проверяет 403 для `https://evil.example` и
  200 для `null`/`http://127.0.0.1:4317`; весь набор `plugins_live` — 18/18.
- Границы записаны в [TECH-DEBT](TECH-DEBT.md) и [PLUGINS](PLUGINS.md).

## Раунд 137 — SSE для plugin-маршрутов и черновик NSIS (16.11.2026)

- Plugin-маршруты теперь **стримят** ответы: если клиент просит
  `text/event-stream`, ответ плагина приходит SSE-типом или без
  `content-length`, прокси отдаёт `Body::from_stream` без буферизации и без
  15-секундного таймаута; обычные ответы остаются буферизованными с лимитом
  8 MiB. Тест `streams_server_sent_events_from_plugin_routes` проверяет, что
  первый `data: one` приходит, пока плагин держит соединение (второй — через
  300 мс), всего `plugins_live` — 19/19.
- Черновик Windows-инсталлятора: `packaging/windows/dshr.nsi` (per-user,
  ru/en, ярлыки, HKCU-uninstall, опциональный PATH, `~/.dshr` не трогается) и
  ручной workflow `windows-installer.yml`. Локально `makensis` нет, на Windows
  не прогонялось — job не входит в релизный пайплайн (см. RELEASE.md).

## Раунд 138 — Settings: ключ и сервер на одном экране (16.11.2026)

- Окно Settings десктопа снова **одна страница**: провайдер (DeepSeek /
  OpenAI-совместимый), модель, тип аутентификации, API-ключ, base URL и тут же
  сервер (встроенный/attach, URL, токен) — с одной кнопкой **Save and restart**.
  Валидатор `validated_provider_settings` пишет `desktop.env` (0600) и
  восстанавливает флаги `--provider/--model`, поэтому выбранный маршрут
  применяется сразу; `BRAVE_SEARCH_API_KEY` сохраняется при правке ключа.
- Веб-UI: вкладки Account и Server слиты в одну **Connection** (origin, health,
  активная модель + пояснение, что ключи/сервер задаются в Settings десктопа);
  сайдбар: Connection / Models / Web search / Plugins.
- Тесты: `provider_form_keeps_the_chosen_key_and_route` (deepseek + openai,
  флаги, base URL, отказ на `ftp://` и неизвестном провайдере), `free_port`
  сделан устойчивым к гонке за эфемерный порт; десктоп 46 + 3.

## Раунд 139 — пиксельный паритет Settings (16.11.2026)

- Окно Settings десктопа пересобрано на **официальных стилях**: из app.asar
  0.2.2-rc.3 извлечены `design-platform.css` (токены `--dsw-alias-*`),
  `base.css` (радиусы/шрифты) и `ModelsSection.module.css` (карточки, точки
  состояния, редактор, `keyInput`/`keyToggle`), вшиты в страницу без правок.
  Разметка повторяет официальную: `section/title/intro/rows/rowCard/rowHead/
  rowIdentity/credentialDot/rowTag/rowActions/editor/field/editorActions`.
- Ключ показывается маской сохранённого значения (как `ApiKeyInput`), поле
  черновика с кнопкой-глазом, пустое поле сохраняет прежний секрет; карточки
  DeepSeek / OpenAI-compatible / Server с точками состояния; сервер-only
  сохранение больше не перезаписывает маршрут (пустой provider = сохранить).
- Проверка: страница отрендерена headless Chrome (два скриншота в
  `docs/screenshots/`), тест `settings_ui_assets_are_the_official_design_system`
  фиксирует наличие плейсхолдеров и ключевых селекторов/токенов; десктоп
  47 + 3.

## Раунд 140 — Models: каталог провайдеров и списки моделей (16.11.2026)

- Фундамент «settings namespaces» для моделей: `dshr-config::models` —
  документ `<home>/models.yaml` (`version`, `revision`, `providers`),
  атомарная запись 0600, revision-fence (устаревшая ревизия → `409`),
  валидация маршрута/base URL/имени переменной/моделей, встроенный каталог
  `deepseek-account`/`deepseek-official`/`openai`/`openai-compatible`/`routerai`
  (алиас `deepseek`) и `resolve` с приоритетом профиль → `model.base_url` →
  env → каталог.
- Сервер: `GET /v1/config/providers` (каталог + строки + активный выбор,
  состояние ключа только как «найден/нет»), `PUT /v1/config/providers/{id}`
  (полная замена профиля, `expected_revision`), `DELETE …?expected_revision=N`;
  `POST /v1/config/model` теперь принимает кастомный маршрут с профилем и
  проверяет модель по непустому списку. Пять интеграционных тестов.
- `dshr serve` собирает провайдера из профиля: endpoint, имя переменной ключа,
  кастомный протокол (`anthropic-messages`/`openai-chat`), fallback на прежние
  env-ключи; предупреждение, если активная модель выпала из списка.
- Web UI: вкладка Models — строки провайдеров (точка ключа, теги `active`/
  `defaults`/протокол), редактор (base URL, имя переменной ключа, таблица
  моделей с input-типами, добавление/удаление/сброс списка), активация
  маршрута, удаление профиля с подтверждением, добавление из каталога,
  сохранение с revision. Официальные `--provider/--model`-флаги десктопа
  работают как раньше.
- Проверки: config 6 новых, server 5 новых; web-e2e переписан под Models
  (провайдер, профиль, добавление, удаление, `models.yaml`); браузерный прогон
  17/18 — единственный красный чек (bash-инструмент `timed out`) не связан с
  Models и воспроизводится в этой среде при любом UI.
- Осталось (следующие раунды): кастомный провайдер в UI, reasoning-уровни,
  retry-policy, модальные диалоги, discovery моделей, онбординг, слоты секции,
  ключи через хранилище; см. [TECH-DEBT](TECH-DEBT.md).

## Раунд 141 — Models: кастомный провайдер и reasoning-уровни (17.11.2026)

- **Кастомный провайдер** в web-UI: режим **Custom model API** создаёт профиль
  с произвольным маршрутом (`[a-z][a-z0-9-]*`), protocol
  (`openai-chat`/`anthropic-messages`), обязательным base URL, именем
  переменной ключа и хотя бы одной моделью; серверная валидация уже принимала
  такие маршруты, UI-форма выровнена с ней. Редактор карточки вынесен из
  строки провайдера в отдельную `models-editor-card`, поэтому одна и та же
  форма обслуживает и adopt из каталога, и правку, и создание.
- **Reasoning-уровни** per-model: переключатель off/on, строки
  уровень → API-значение (7 уровней, без дублей, непустые значения,
  `false` для выключенного), «Add level»; `draft_body` валидирует перед
  записью, `ModelEntry.reasoning_efforts` сохраняется в `models.yaml` и
  возвращается API. Рантайм-адаптеры пока не отправляют effort (в `Request`
  нет поля) — это отдельный слой.
- Проверки: web 16 тестов (+5: custom/reasoning-хелперы), web-e2e 18/19
  (новый чек «custom provider persisted with protocol, model and reasoning
  levels»; единственный FAIL — прежний bash `timed out` среды). Сервер/config
  не менялись, их наборы остаются зелёными.
- Осталось: discovery моделей endpoint'а и пикер, retry-policy, модальные
  диалоги, онбординг, слоты секции, хранение ключей.

## Раунд 142 — Models: retry-policy (17.11.2026)

- Новая политика повторов запроса в `models.yaml` (per-provider):
  `mode: normal|always`, `max_retries`, `retryable_codes`, `backoff`
  (`initial_delay_ms`/`max_delay_ms`/`jitter_ratio`). Дефолты как у upstream:
  normal, 5 попыток, пять транзиентных кодов, 500 мс / 10 000 мс / 0.1;
  `always` повторяет любую ошибку до успеха/отмены. Валидация: непустые
  уникальные коды, положительные задержки, `initial <= max`, jitter `0..1`.
- `dshr-llm` получил `RetryPlan` (чистые типы и тайминги): классификация
  `RetryCode` (429 → RATE_LIMIT, 5xx → SERVER, timeout/transport), лимит
  попыток, экспонента с потолком, детерминированный джиттер и учёт
  `Retry-After`. `llm-deepseek` и `llm-openai` больше не используют локальный
  `MAX_ATTEMPTS = 3`: оба исполняют план, поэтому `normal/always`, коды и
  backoff применяются на реальных запросах. `serve` собирает план из профиля.
- API: `retry` в строке провайдера и в `PUT /v1/config/providers/{id}`;
  серверные интеграционные тесты проверяют round-trip и отказ на
  `initial > max`. Web-UI: раскрывающийся блок **Retry policy** в карточке
  (inherit / transient / always, maxRetries, чекбоксы кодов с подписями,
  backoff-поля), клиентская валидация, сохранение в `models.yaml`.
- Проверки: `dshr-llm` 4 новых теста плана, `llm-openai` интеграционный тест
  «500 → повтор → успешный стрим», config +1, server round-trip; web 17
  тестов; web-e2e 18/19 (custom-провайдер теперь сохраняет и retry-policy;
  единственный FAIL — прежний bash timeout среды).
- Осталось: discovery `/v1/models` и пикер, модальные диалоги, онбординг,
  слоты секции, ключи, отправка reasoning effort.

## Раунд 143 — Models: discovery моделей и пикер (17.11.2026)

- Сервер: `POST /v1/config/providers/discover` (`protocol`, `base_url`,
  `api_key_env`) спрашивает endpoint о каталоге. OpenAI-формат — `{base}/models`
  с Bearer; Anthropic-формат — `{base}/v1/models` с `x-api-key` +
  `anthropic-version`, а для DeepSeek-базы с суффиксом `/anthropic` —
  `{root}/models` как fallback. Разбираются `data`/`models` (массив или карта
  id→name), дубликаты отбрасываются, лимит 500. Ключ читается только из
  окружения по имени переменной; 15-секундный таймаут, `404` пробует
  следующий URL, прочие ошибки — `502` с диагностикой.
- Web-UI: кнопка **Fetch available models** в карточке редактора; ответ
  открывает пикер с фильтром, Select all/Deselect all и **Update list**.
  Слияние: отмеченные добавляются, снятые (из перечисленных endpoint'ом)
  удаляются, настроенные, но не перечисленные строки сохраняются; попытка
  опустошить непустой список отклоняется. Помощник `merge_discovered`
  вынесен и покрыт тестами.
- Проверки: server `provider_settings` 6 (+discovery на локальном endpoint,
  отказ на `ftp://` и неизвестном протоколе); web 18 (+merge-тест); web-e2e
  **19/20** — новый чек «discovery lists the endpoint models», custom-провайдер
  получает модели через пикер; единственный FAIL — прежний bash timeout среды.
- Осталось: модальные диалоги удаления, онбординг/welcome, слоты секции,
  i18n, хранение ключей, отправка reasoning effort.

## Раунд 144 — Models: модальные удаления и first-run notice (17.11.2026)

- Удаление провайдера и строки модели идёт через **модальное подтверждение**
  (`ConfirmAction` → `.models-modal`): диалог называет провайдера/модель,
  Delete выполняет действие только после подтверждения, Cancel закрывает;
  кнопка Delete заблокирована на время записи. Inline-подтверждение удалено.
- **First-run notice**: `ModelsDocument.welcome_version` в `models.yaml`
  (durable, без revision-fence), `POST /v1/config/providers/welcome`
  (`version` 1..1000), поле в `GET /v1/config/providers`. Веб-UI показывает
  модальный «Welcome to Models», пока версия меньше текущей; Continue пишет
  версию, notice больше не появляется. Если ни у одного провайдера нет
  ключа, notice добавляет подсказку про `DEEPSEEK_API_KEY`/
  `DSH_DEEPSEEK_TOKEN`/desktop Settings. Полноценный DeepSeek-онбординг с
  вводом ключа невозможен без хранилища секретов — граница записана.
- Проверки: server provider_settings 7 (+durable welcome round-trip, отказ на
  version 0); web 18; web-e2e **21/22** (+«first-run notice acknowledged
  durably», +«model deletion names the model» с отменой; провайдерское
  удаление теперь через модалку). Единственный FAIL — прежний bash timeout
  среды.
- Осталось: слоты секции, i18n, хранение ключей, отправка reasoning effort.

## Раунд 145 — Models: дочерние слоты секции (17.11.2026)

- Секция Models объявила два extension-места из upstream-контракта:
  `settings.models.provider-card` (keyed по route, рендерится внутри каждой
  карточки провайдера) и `settings.models.footer` (после списка и Add).
  Владельцу карточки уходят `provider` (id/displayName/protocol/settingsPath/
  active/defaultBaseURL), `configured` и `keyConfigured`; context — `{provider}`.
- Регионы: bridge-таблица получила `settings.models.card` (provider-card) и
  `settings.models.footer` (footer) вместо плоских `settings.section`/
  `settings.action`, поэтому вкладка больше не смешивает карточки с общими
  панелями Settings. Harness каталога слотов обновлён (31 регион), shell CSS,
  PLUGINS-таблица регионов и счётчики в PARITY/LIMITATIONS/ROADMAP — тоже.
- Проверки: `dshr-cordis` 9 (bridge harness с новыми регионами), web-e2e
  **22/23** (+«models mounts its child slot regions»; единственный FAIL —
  прежний bash timeout среды). Web-сборка/бинарник пересобраны.
- Осталось: i18n ru/en, DeepSeek-онбординг с ключом (нужно хранилище
  секретов), отправка reasoning effort.

## Раунд 146 — Models: хранилище ключей и ключ в онбординге (17.11.2026)

- Новый `dshr-config::credentials`: `<home>/credentials.json` (0600, atomic,
  `version`/`revision`/`values`), env важнее документа, маска `abcd…wxyz`,
  валидация reference (`UPPER_SNAKE`, ≤96) и секрета (printable ASCII,
  1..4096). API: `POST /v1/credentials/describe` (до 64 refs, только
  configured/source/masked), `PUT /v1/credentials/{reference}` (write-only,
  revision-fence), `DELETE` с ревизией. Значения не возвращаются и не
  логируются.
- Строка провайдера теперь отдаёт `credential_masked`/`credential_source`;
  `dshr serve` и discovery читают ключ через `credentials::resolve` (env →
  файл). Профиль по-прежнему хранит только имя переменной.
- Web: поле **API key** в карточке редактора (пароль + Show/Hide, saved-маска,
  «Remove saved key»); при Save профиль пишется первым, затем ключ под
  выбранной/производной `<ROUTE>_API_KEY`; частичный сбой показывает
  «profile saved, but the key was not stored». First-run onboarding получил
  поле DeepSeek-ключа и сохраняет его как `DEEPSEEK_API_KEY` перед
  подтверждением notice. Удаление профиля убирает сохранённый ключ только если
  профиль называл производную `<ROUTE>_API_KEY`; кастомные/inherited
  reference'ы остаются.
- Проверки: config 25 (+3 credentials, 0600/маска/revision), server 8
  (+write-only round-trip, join в строку, 409), web 19, web-e2e **24/25**
  (+«onboarding stores the key write-only», +«the credentials file is
  private», ключ из редактора openai); единственный FAIL — прежний bash
  timeout среды.
- Осталось: i18n, отправка reasoning effort, ключи в `run`/`tui`.

## Раунд 147 — Models: ручная проверка в живом UI и два фикса (20.11.2026)

- Независимая ручная проверка (сабагент, headless Chrome + CDP) прошла 7/7
  сценариев: welcome/онбординг с ключом, список провайдеров, редактор и
  сохранение, кастомный провайдер + discovery, модальные удаления, отсутствие
  JS-ошибок, скриншоты. Репозиторий не менялся.
- Найдены и исправлены два дефекта:
  1. **HIGH:** в welcome-модалке поле ключа сжималось до ~18 px, а подсказка
     наезжала на него (grid `140px minmax(0,1fr) auto` в узкой карточке).
     Добавлено `.models-welcome .models-field { grid-template-columns: minmax(0,1fr) }`
     + подсказка отдельной строкой; копирайт welcome обновлён под
     `credentials.json`.
  2. **LOW:** jitter показывался как `0.10000000149011612` — persisted/resolved
     `jitter_ratio` переведён с f32 на f64 (serve кастует в f32 для
     `RetryPlan`), API/UI/`models.yaml` теперь пишут `0.1`.
- Повторная проверка тех же двух сценариев: PASS (input width 422 px,
  hint без overlap; jitter `0.1` в поле, после Save+reopen, в API и YAML).
- Проверки: config 25, server 9, web 19, e2e 24/25 (прежний bash timeout
  среды); clippy/fmt чисто.

## Раунд 148 — Reasoning effort на проводе + гейты `cargo deny` и doc-тестов (22.11.2026)

- Закрыт записанный техдолг «адаптеры не отправляют reasoning effort»:
  `model.reasoning_effort` в `config.yaml` (пусто = ключ убирается, значение
  обязано быть объявленным уровнем, иначе 400) резолвится `serve` в значение
  провайдера из `models.yaml` и живёт на конфиге соединения
  (`DeepSeekConfig`/`OpenAiConfig.reasoning_effort`), поэтому
  `dshr_llm::Request`, `crates/agent` и `title.rs` не тронуты —
  [ADR-043](adr/043-reasoning-effort-wire.md).
- DeepSeek: `thinking` + `output_config.effort` (при `off` только
  `thinking: disabled`); OpenAI-compatible: плоский `reasoning_effort` для
  `gpt-oss`, вложенный `reasoning.effort` для прочих `gpt-*`, ничего для
  остальных. Неподдерживаемый уровень падает до сетевого ввода-вывода; при
  отсутствии уровня reasoning-параметр не отправляется вовсе (upstream
  подставляет `high` — расхождение записано в PARITY).
- Models UI: селектор уровня активной модели с пунктом **Provider default**,
  показывается только при ≥ 2 объявленных уровнях; `GET /v1/config/providers`
  отдаёт `active.reasoning_effort`, поэтому селектор не сбрасывается после
  сохранения. `run`/`tui`/`acp` остались env-only (записано в TECH-DEBT).
- Живая проверка (headless Chrome + CDP, 14/14): уровень появляется/скрывается
  по метаданным модели, сохранение пишет `config.yaml`, «Provider default»
  убирает ключ, рестарт `dshr serve` применяет значение.
- Гейты: `scripts/check.sh` догнал CI — добавлены `cargo deny check` (с
  понятным сообщением, если бинарь не установлен: он не workspace-зависимость)
  и `cargo test --workspace --doc`. Сам `cargo deny` был красным ещё до этой
  работы: цепочка wasmtime 50.0.1 → 50.0.3 (сняты `RUSTSEC-2026-0566..0573`,
  `-0587`), yanked `wasmi` 2.0.0 → 2.0.2, unmaintained `chrono` — обоснованный
  ignore в `deny.toml`.
- Ретроспектива того же раунда закрыла четыре расхождения. `crates/web`
  исключён из workspace, поэтому ни `cargo test --workspace`, ни nextest его не
  видели, хотя `dist` вкомпилирован в сервер через `include_bytes!`: добавлены
  шаг `web_check` в `check.sh` (хост-тесты + `cargo check --target
  wasm32-unknown-unknown`, ~0.2 с) и джоб `web` в CI. `workspace_tests()`
  выбирает тот же раннер, что CI (nextest, иначе громкий откат на `cargo test`),
  чтобы не гонять набор дважды. `rust-version` поднят до реального пола 1.97
  (его задаёт `wasmtime-wasi 50.0.3`; `crates/desktop` — отдельный workspace с
  собственным lockfile, его 1.90 не тронут). Удалён мёртвый ignore
  `RUSTSEC-2024-0370` (advisory больше ничего не матчит — проверено зелёным
  `cargo deny check` без него), устаревший `chrono` заведён строкой в
  TECH-DEBT. Там же всплыл свежий `RUSTSEC-2026-0592` (`url` 2.5.8: переполнение
  стека в `Url::origin()` на вложенных `blob:`-URL) — по политике это апгрейд,
  а не ignore, `url` 2.5.9 + `form_urlencoded` 1.2.3. В `plugin-smoke.py`
  добавлен блок Models API (8 проверок:
  `active.reasoning_effort`, каталог маршрутов с уровнями, round-trip уровня,
  отказ на необъявленном уровне до рестарта, снятие ключа при «Provider
  default»).
- Инцидент этого раунда: `scripts/check.sh quick` выглядел зелёным, хотя
  `cargo fmt --all -- --check` печатал расхождения — вывод шёл через `| tail
  -40`, и статусом процесса был `tail`. Правило («код возврата берётся у самой
  команды, `set -o pipefail` + `${PIPESTATUS[0]}`») записано в
  `docs/DEVELOPMENT.md`; гейты с тех пор запускаются без пайпа.
- Проверки: config 26, llm-deepseek 15, llm-openai 13, provider_settings 10,
  web 23, wasm 11, doc-тесты 0 passed/5 suites, `check.sh quick` зелёный,
  e2e 25/25, plugin-smoke 97/97.

## Раунд 149 — Windows-only ветки: реальный `E0308` и механический гейт (22.11.2026)

- `test (windows-latest)` был красным как минимум четыре прогона подряд:
  `error[E0308]` в `crates/npm/src/install.rs`, «expected
  `Result<(), DshrError>`, found `Result<u64, DshrError>`». Баг пришёл из
  `216aedc` (резолв Cordis-плагинов без npm) и жил неделю: локальный хостинг
  `cargo clippy --workspace` его не компилирует вовсе, а Linux/macOS-ноги
  матрицы тоже. Красной была ровно одна нога из девяти.
- Причина в форме кода, а не в типе: тело
  `#[cfg(not(unix))] fn create_symlink` целиком было закрыто атрибутом, поэтому
  компилятор проверял его только на Windows. Остальные девять платформенных
  веток в воркспейсе (`crates/cordis/src/runtime.rs`, `crates/npm/src/store.rs`,
  `crates/desktop/*`) оказались типово корректны — единственная ошибка была в
  `install.rs`.
- Фикс: копирование вынесено в `copy_instead_of_link`, скомпилированный на
  каждом хосте, а `cfg` остался на однострочной обёртке. Два юнит-теста гоняют
  эту функцию на хосте, так что тип возврата теперь виден локально.
- Гейт: `scripts/check-platform-branches.py` валит сборку, если тело под
  `#[cfg(windows)]`/`#[cfg(not(unix))]` длиннее 6 строк. Он стоит первым шагом
  в `check.sh` и в каждой ноге CI, потому что Windows-раннер для этого не
  нужен; правило записано в `docs/DEVELOPMENT.md`.
- Побочно: `nextest.log is missing` в тех же логах — следствие того, что шаг
  `clippy` упал раньше `nextest`, а не отдельный баг.
- Проверки: `dshr-npm` 15+6 тестов (включая два новых), clippy/fmt чисто,
  `check-platform-branches` — 10 платформенных веток, все тела ≤ 6 строк.

## Раунд 150 — зелёная Windows-лега: фикстуры пака, копия симлинка, `file://` (22.11.2026)

- Windows-лега была красной неделю, но аннотации `nextest` показывали не больше
  двух падений из семи: `grep ... | head -30` в шаге аннотаций обрезал список.
  Корень один — `create_symlink` под `#[cfg(not(unix))]` возвращал `Err`, и
  фикстура пака с `bin/npm` роняла каждый тест, который её распаковывал.
- Фикстуры разделены: обычная (`bin/node` + `lib/npm-cli.js`) собирается
  `pack_archive`, симлинковая — `pack_archive_symlinked` под `#[cfg(unix)]`.
  Хелпер гейтится тем же `cfg`, что и его единственный вызывающий: иначе
  Windows-clippy с `-D warnings` падает на `dead_code`.
- Семантика не-unix симлинка приведена к `crates/npm`: копирование содержимого
  (`copy_instead_of_link`, скомпилировано на каждом хосте) вместо ошибки.
  Тело под `cfg` — однострочный делегат, как требует `MAX_BLOCK_LINES = 6`.
- `file://`-URL тестов собирались через `Path::display`, а на Windows это
  обратные слэши, непарсимые curl. Введён `local_url`: `file:///C:/...` для
  диска, `file:///...` для позы. Продакшн-код `file://` не строит.
- Следом Windows-лега открыла вторую ошибку — `report.path_of` и пути в
  `package-lock.json` собирались из нативного `Path`, то есть с `\` на
  Windows. Оба текста кросс-платформенные, поэтому путь теперь строится из
  прямослэшевого представления (`posix`). Воспроизведено симуляцией: обратные
  слэши в `posix` дают ровно те же два падения, что и CI.
- `web e2e` падал по гонке: `delete` пишет текст статуса до `busy.set(false)`,
  проверка кликала по ещё выключенной кнопке и теряла клик. Ожидание переведено
  с текста статуса на включённую кнопку.
- Проверки: прогон `45020562286` на `e07c38c` — все 9 джоб зелёные, включая
  `test (windows-latest)`; `dshr-npm` 6 интеграционных + юнит-тесты,
  `web-e2e` 25/25.

## Раунд 151 — i18n секции Models: ru/en через `ui.language` (22.11.2026)

- Секция Models была единственным экраном, где строки писались в разметке
  литералами. 103 подписи вынесены в `dshr-i18n` структурой `ModelsLabels` по
  образцу `ExportLabels`: одно поле `&'static str` на подпись и `match self`
  по языку, поэтому пропуск строки в одном языке не компилируется, а тест
  `models_labels_are_complete_in_both_languages` дополнительно проверяет, что в
  английском плече нет кириллицы. Ещё 27 сообщений с подстановками остались
  методами, возвращающими `String`, — `&'static str` не удержит `format!`.
- Язык берётся из `ui.language`: `Lang::parse` уже применялся в
  `crates/cli/src/tui_cmd.rs`, повторно использован здесь. Дефолт в
  `UiConfig` — `ru`, поэтому секция русская по умолчанию.
- Канал языка — `GET /v1/health`. Бандл `crates/web` собирается в статику и
  вшивается в сервер через `include_bytes!`, конфиг он прочитать не может, а
  серверного шаблонизатора в разметке нет. Поэтому `health` отдаёт
  `{status, version, language}`, UI стартует с `Ru` и переключается, когда
  ответ придёт; поле `#[serde(default)]` — чтобы старый сервер без `language`
  не ломал UI.
- `RwSignal<Lang>` передаётся в `ModelsSettings` пропом, подписи собираются
  один раз через `Signal::derive(move || lang.get().models_labels())`. Внутри
  замыканий, которые уже захватили `busy`/`editing`, императивные обработчики
  читают язык через `get_untracked()`, иначе `Lang` пришлось бы клонировать в
  каждую ветку.
- Текст не переводится там, где он не текст: ключи и значения протокола
  (`deepseek-account`, `openai-chat-completions`), имена переменных ключа,
  коды ошибок и CSS/ARIA-строки остались как есть. Заголовок активного
  маршрута сохраняет `{} · {} — {}` с непереведёнными провайдером и моделью.
- `scripts/web-e2e.py` пиннит `ui.language: en` в конфиг харнесса (иначе
  английские селекторы перестали бы совпадать) и получил отдельную проверку
  на русском home: секция должна содержать кириллицу и сохранять
  `deepseek-account`. Проверка сначала читала `innerText` до прихода
  провайдеров и падала на плейсхолдере — теперь ждёт строку каталога.
- Побочно: `busy.set(false)` перенесён перед записью статуса в четырёх
  обработчиках (`save`, `remove_saved_key`, `delete`, make-active). Гонка была
  закрыта в харнессе в раунде 150, но корень — в источнике: строка статуса
  появлялась раньше, чем кнопка снова становилась кликабельной.
- `GET /v1/health` получил собственный тест: `health_reports_the_configured_language`
  проверяет, что поле `language` доезжает до публичного рукопожатия, — раньше
  форма ответа была проверена только вручную.
- Проверки: `dshr-i18n` 8, `web` 23 (все на `Lang::En`), wasm-check чистый,
  `dshr-server --test http` 27, `web-e2e` 27/27, `plugin-smoke` 97/97,
  `check.sh` зелёный. Артефакты `crates/web/dist` пересобраны
  `trunk build --release` (wasm 1.87 МБ); дев-сборка даёт 43 МБ и в коммит не
  годится.

## Раунд 155 — тумблер reasoning включает уровни каталога (23.11.2026)

- Закрыт баг, который раунд 153 записал как границу: включение тумблера
  reasoning в редакторе модели писало `reasoning_default`
  (`off`/`low`/`medium`/`high`) независимо от модели. Для `deepseek-flash`
  это предлагало `medium`, который эндпоинт отвергает
  (`UNSUPPORTED_REASONING_EFFORT`), и молча теряло `max`, который он
  принимает. Проверка каталога действовала только на нетронутый профиль.
- `reasoning_seed` берёт список уровней из уже загруженного снапшота
  (`snapshot.catalog` → `models[].reasoning_levels`) и переводит его в ту же
  декларацию, что и сервер: заявленные уровни получают значение, остальные —
  `null`. Для модели вне каталога остаётся прежний generic-дефолт: её
  словарь неизвестен, и выдумывать ограничения хуже, чем показать четыре
  стандартных уровня.
- Побочно это делает тумблер согласованным со списком активной модели:
  селектор тоже строится из объявленных уровней, поэтому включение больше не
  создаёт декларацию, из которой нельзя выбрать ни один рабочий уровень.
- Тест `turning_reasoning_on_follows_the_catalog` проверяет три случая: модель
  каталога DeepSeek (`off`/`low`/`high`/`max`, `medium` и `minimal` — `null`),
  неизвестная модель и ещё не приехавший снапшот (generic-дефолт).
  `dshr-web` 25 тестов.
- Новый шаг гейта сразу нашёл флейк в `dshr-desktop`:
  `second_instance_cannot_own_the_same_home` изредка падал на третьей проверке
  (замок после `drop` ещё не отпущен). Проверка переведена на
  `acquire_within(.., 1s)`: ядро освобождает замок закрытого дескриптора
  асинхронно, и одиночный `acquire` с этим соревновался. 10 прогонов подряд
  зелёные.

## Раунд 154 — `chrono` → `jiff`: полный уход из дерева (23.11.2026)

- Пункт техдолга закрыт не косметически, а по существу: `cargo tree -i chrono`
  больше ничего не печатает (в `Cargo.lock` запись остаётся как *необязательная*
  зависимость `croner`; `cargo deny` резолвит фичи, поэтому она не сканируется и
  при включении снова упадёт). До правки `chrono` попадал в дерево тремя
  путями — собственные вызовы (`dshr-schedule`, `dshr-cli`, `dshr-cordis`,
  `dshr-server`, `dshr-desktop`), обязательная зависимость `cron 0.17` и
  `rusqlite` с фичей `bundled-full`.
- Выбран `jiff`, а не `time`: `time` остаётся только у `dshr-session`
  (`now_rfc3339`), а `croner` умеет бэкенды только `chrono`/`jiff`. `jiff 1.0`
  уже был транзитивно в дереве через `rusqlite`, так что новых семейств не
  появилось.
- `cron 0.17` заменён на `croner 5` (`default-features = false`, фичи
  `std`+`jiff`). Синтаксис совместим: существующие шестипольные выражения
  (`0 */5 * * * *`) продолжают разбираться, а `find_next_occurrence`
  возвращает `ZonedDateTime`, поэтому UTC-момент переводится в зону и обратно
  в `jiff::Timestamp`. Тест `adds_and_persists` по-прежнему ждёт
  `2026-01-01T00:05:00Z` — поведение то же.
- `rusqlite` переведён с `bundled-full` на `bundled`. FTS5 остаётся
  доступным (`CREATE VIRTUAL TABLE ... USING fts5` работает), это проверено
  интеграционным `sessions_reindex_and_fts_search`; вместе с фичей ушли
  `chrono`, `jiff 0.2` и `time` из поддерева `rusqlite`.
- `format_time` округляет до секунды перед печатью (`Timestamp::round`), чтобы
  `next_run` в `schedules.yaml` оставался в том же формате с целыми секундами,
  что и раньше.
- Локальный offset в Tauri-входе: `jiff::Zoned::now().offset().seconds()`.
- `deny.toml`: игнор `RUSTSEC-2026-0543` удалён, `cargo deny check` →
  `advisories ok, bans ok, licenses ok, sources ok`.
- Пойман собственный промах: `crates/desktop` — **отдельный** крейт со своим
  lockfile и `target/`, не член workspace, поэтому ни `cargo test --workspace`,
  ни `cargo clippy --workspace`, ни `cargo fmt --all` его не видят. Правка
  `chrono` → `jiff` там компилировалась только в CI-шаге `desktop check`
  (macOS), где и упала сначала на `jiff.workspace = true` (вне workspace
  наследование недоступно), затем на имени типа (`jiff::ZonedDateTime`, а не
  `Zoned`). В `scripts/check.sh` добавлен шаг `desktop_check`: на macOS гоняет
  `cargo test --manifest-path crates/desktop/Cargo.toml` и `rustfmt --check`, на
  других платформах громко пропускается (Linux-сборке нужен webkit2gtk).

## Раунд 153 — per-model `thinkingLevelMap` и таблица ремапа effort (23.11.2026)

- Отличие (а) из [ADR-043](adr/043-reasoning-effort-wire.md) закрыто:
  `reasoning_efforts` в `models.yaml` теперь читается как upstream-овский
  `thinkingLevelMap`. Стандартные уровни `off`…`high` поддержаны по умолчанию
  и получают значение из таблицы ремапа (`off`→`off`, `minimal`→`low`,
  `low`→`low`, `medium`→`medium`, `high`→`high`) — это дословно дефолтная
  ветка `mapThinkingLevelToEffort` из pi-ai. `xhigh`/`max` — opt-in: без явной
  записи уровень не предлагается и не отправляется. Значение `null` объявляет
  уровень неподдерживаемым.
- Семантика в типах: `ReasoningEfforts::Levels` стал
  `BTreeMap<String, Option<String>>`. `levels()` возвращает поддержанные
  уровни (не «все ключи карты»), `wire_value()` отличает «уровень не объявлен»
  от «объявлен как null», а `reasoning_effort_value()` даёт разные сообщения
  для этих двух случаев, чтобы `POST /v1/config/model` и `dshr serve` не
  сваливались в одну ошибку.
- Каталог пишет `null` для уровней вне своего списка (`catalog_efforts`):
  иначе новые умолчания расширили бы выбор моделей DeepSeek до `medium`,
  который эндпоинт отвергает (`UNSUPPORTED_REASONING_EFFORT`). Список
  `off`/`low`/`high`/`max` не изменился — это закреплено тестом каталога.
- Веб-редактор уровней не рисует `null`-строки, поэтому сохранение собирает
  карту через `reasoning_object_with`, который переносит неподдержанные уровни
  из исходного значения: иначе правка любой строки молча включала бы их
  обратно. Валидация драфта (`draft_body`) принимает `null` как декларацию, а
  не как пустое значение.
- Тесты: `dshr-config` 28 (новые — `null` в объявлении, раунд-трип `null`,
  opt-in `xhigh`, remap `minimal`→`low`), `dshr-web` 24 (перенос `null` через
  сохранение + принятие постом), `provider_settings` 10 (`minimal: null`
  отвергается, `xhigh` без записи отвергается), workspace 483 passed.
- Артефакты `crates/web/dist` пересобраны `trunk build --release`
  (wasm 1 867 017 Б), `index.html` обновлён вместе с SRI.
- Граница, которая осталась: переключатель reasoning в редакторе по-прежнему
  включает карту `reasoning_default` (`off`/`low`/`medium`/`high`) без учёта
  каталога, поэтому для модели DeepSeek включение тумблера вручную снова
  предлагает `medium`, который адаптер отвергает. Это было и до раунда
  (проверка каталога действует только на `Provider default`, то есть на
  нетронутый профиль); исправление требует запрашивать у сервера список
  уровней каталога в момент переключения — отдельным инкрементом. **Закрыто в
  раунде 155.**

## Раунд 152 — один резолвер провайдера для всех команд (23.11.2026)

- `<home>/credentials.json` и `<home>/models.yaml` читал только `serve`:
  `run`/`tui`/`acp`/`schedule` ходили через `from_env` адаптеров и видели
  только переменные окружения. Ключ, сохранённый в Models, и профиль
  провайдера действовали лишь на сервер.
- Резолв вынесен в `crates/cli/src/provider_router.rs` и стал общим: флаг
  `--provider`/`--model` → `config.yaml` → профиль в `models.yaml` (с
  каталогом как fallback) → секрет из окружения, затем
  `<home>/credentials.json`. Пять `build_provider` схлопнулись в один вызов,
  четыре копии `llm_error` и три копии `read_secret`/`retry_plan`/
  `default_key_reference`/`reasoning_effort` удалены.
- Побочно закрылись два пункта очереди: `model.reasoning_effort` и
  retry-policy профиля теперь доезжают до `run`/`tui`/`acp`/`schedule`, а не
  только до `serve`; пустой `--model` больше не уходит пустой строкой, а
  падает обратно на модель из конфига.
- Порядок ключей изменился осознанно: reference профиля проверяется первым,
  поэтому при одновременно заданных `DEEPSEEK_API_KEY` и `DSH_DEEPSEEK_TOKEN`
  побеждает account-грант — ровно как в `serve`. Ошибка неизвестного маршрута
  теперь одна на все команды и указывает на Settings -> Models; текст нигде
  не проверялся, так что это не контракт.
- Найден и исправлен соседний дефект: `Protocol` сериализовался как
  `open-ai-chat` (`kebab-case` разбивает `OpenAiChat`), хотя
  `docs/CONFIG.md`, API и `Protocol::id` используют `openai-chat`. Профиль,
  написанный руками по документации, не парсился. Значение закреплено
  атрибутом, разбитая форма оставлена алиасом, тест
  `the_protocol_spelling_matches_the_documented_value` проверяет обе стороны.
- Тесты: 8 юнит-тестов в `provider_router` (каталог, reference по маршруту,
  неизвестный маршрут, уровень effort объявленный/необъявленный/пустой,
  retry-plan) плюс два интеграционных — отсутствующий ключ называет свой
  reference, а сохранённый в `<home>/credentials.json` доводит запуск до
  запроса. Второй требует чистого окружения и `current_dir` вне репозитория:
  `dshr` вызывает `dotenvy::dotenv()` и иначе подхватывает реальный `.env`.
- Проверки: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets
  -- -D warnings`, `crates/config` 27, `dshr-cli` 45+1+2, workspace-тесты.

## Формализация и каталог тестов (14.11.2026)

- `formal/` — три TLA+-модели (`CordisSupervisor` safety+liveness, `ClientAssets`,
  `ApprovalGate` safety+liveness), 5 конфигов TLC; `./formal/run_tlc.sh` →
  «all models checked». Абстракции и результаты: `docs/formal/README.md`.
- `docs/testing/test-cases.md` — каталог ~150 кейсов с ID, уровнями, привязкой к
  инвариантам и статусами; baseline `cargo llvm-cov`: 72.9% строк, 66.9% функций.
- Деривированные тесты: атомарность `register_all` под читателями, symlink-escape
  в ассетах, восстановление после падения sidecar, CSP-инъекция через `Host`,
  scope/TTL capability.

## Раунд 156 — Models: полный порт, этапы 0–1 (07.12.2026)

- Этап 0: остаток порта зафиксирован как R1–R30 в
  [MODELS-PORT](MODELS-PORT.md#полный-порт-остаток-аудит-39163dd); этап 5
  разбит на «ключи — сделано» и «live apply + live refresh — этап 6»;
  ROADMAP и TECH-DEBT получили те же статусы; заведён
  [ADR-044](adr/044-live-provider-reload.md) (Proposed) на RwLock-провайдера,
  reloader, poller и SSE.
- Этап 1 (каталог/строки/ключи): `ProviderProfile.display_name` (только для
  маршрута вне каталога, trim/≤80), порядок строк account → official →
  каталог → custom, `load_lenient` + `validate_provider` + `save_preserving`
  (битый чужой профиль — диагностика строки, валидная запись проходит),
  `CatalogModel.input`/`input_default`, `credentials::valid_api_key`
  (`NAME=value`, кавычки и пробелы отвергаются), удаление профиля в порядке
  «ключ → профиль», account-строка read-only (`signed_in`, без Edit/Delete,
  «Use» сохранён), `display_name` доезжает до `models.yaml`, discovery
  переносит `context_window`/`max_tokens`/`input` из `data[]` и enriched
  `models`.
- UI: поле «переменная ключа» заменено подсказкой эффективной ссылки с
  источником (`profile`/`catalog`/`derived`) и именем недостающей переменной;
  клиентская проверка ключа зеркалит сервер; тег `declared`; 5 новых строк
  `ModelsLabels` (ru/en).
- Проверки: `dshr-config` 33 (+4: display_name, порядок, lenient, input
  каталога), `provider_settings` 14 (+4: порядок/display_name, запрет
  переименования и удаления account, отказ `NAME=value`, lenient-строка),
  `dshr-web` 27 (+2: `valid_api_key`, display_name в теле), web-e2e **27/27**
  (сценарий правки переведён с account-строки на каталожный
  `deepseek-official`, кастомный провайдер проверяет производную ссылку и
  `display_name`), workspace-тесты зелёные.
- Осталось: этапы 2–6 — key UX/staged removal, retry-наследование, модели
  (expand/capacity/input/reorder), add-card, shell-онбординг и live apply.

## Раунд 157 — Models: этап 2, ключ и retry (07.12.2026)

- Ключ: один ввод API-key (поле «переменная ключа» убрано ещё в 156), сохранённая
  маска — placeholder, Show/Hide только для непустого черновика, copy/cut на
  saved-маске блокируются. Backspace/Delete на пустом saved-поле (или очистка
  замены) копит `api_key_removal` до Save; Cancel ключ сохраняет, Apply удаляет
  credential до записи профиля (частичный сбой даёт `key removed, profile did
  not save` и retry настроек).
- Retry: `RetryDraft` переведён на `Option`-поля — пустое поле означает
  наследование, placeholder показывает 5/500/10000/0.1, тело шлёт `null` или
  опускает поле; политика «normal без изменений» уходит как `retry: null`.
  Добавлены custom code (Add/Enter, trim, дубль не создаётся, последний
  выбранный код снять нельзя), bounds и cross-field правила, backoff-фолд
  открывается только при stored-настройках, Save disabled при невалидном retry.
- Карточка: фолды «Customized settings» (base URL/reference/ключ/retry) и
  «Model options» (список моделей), `role=alert` внутри карточки, Cancel
  очищает диагностику.
- UI-логика теперь создаёт retry-черновик при открытии редактора; все-пустой
  черновик по-прежнему сериализуется в `null`, поэтому наследование не
  материализуется.
- Проверки: `dshr-web` 27 (retry-тест переписан на Option-семантику и
  наследование; +staged-removal сценарий в e2e), web-e2e **29/29** (+2:
  «cancel preserves a key staged for removal», «saving a staged removal deletes
  the credential»), `dshr-i18n` 8 (116 строк ModelsLabels), workspace-тесты
  зелёные.
- Осталось: этапы 3–6 — модели (expand/capacity/input/reorder), add-card,
  shell-онбординг и live apply; список env-fallback ссылки (R12).

## Раунд 158 — Models: этап 3, список моделей (07.12.2026)

- `ModelDraft` получил стабильный локальный `key` (не уходит на сервер) и
  `Option<InputTypes>`: `None` наследует input-типы каталога, правка чекбоксов
  материализует явный набор, пустой набор отвергается. Пустой `input`
  сохраняется как `[]`, поэтому открытие и сохранение карточки больше не
  превращает наследование в text-only override.
- Строка модели: collapsed показывает id и действия, expand раскрывает имя,
  capacity-поля с placeholders `1M`/`128K`, input-типы и reasoning; состояние
  раскрытия живёт в `expanded_models` по `key` и переживает reorder.
- Reorder: drag-handle (HTML5 DnD, `DragEvent`) и ↑/↓ на handle переносят
  строку целиком; `move_model` сохраняет порядок в `models.yaml`.
- Reasoning: строки в порядке эскалации, `off`-value disabled, смена уровня
  переносит value по правилу upstream (значение, совпадающее с уровнем,
  меняется; custom переносится только между thinking-уровнями, к/от `off` —
  сбрасывается).
- Discovery: `DiscoveredModel` несёт capacities/input, merge заполняет только
  новые строки; pending key removal блокирует Fetch.
- Дубли model id подсвечиваются inline до Save.
- Проверки: `dshr-web` 31 (+4: input-наследование, reorder, reasoning-порядок,
  discovery-метаданные), `dshr-i18n` 8 (123 строки), web-e2e **29/29**
  (сценарии раскрывают строку перед правкой имени/reasoning), workspace-тесты
  зелёные; `dist` пересобран.
- Осталось: этапы 4–6 — add-card, shell-онбординг и live apply; env-fallback
  ссылки (R12).

## Раунд 159 — Models: этап 4, карточка добавления (07.12.2026)

- Вместо пары «select + Add» и отдельной кнопки custom появилась одна кнопка
  **Add model provider** и карточка с сегментами `Catalog provider` /
  `Custom model API`, однострочным назначением под переключателем и
  disabled-режимом с причиной, когда все каталожные провайдеры уже добавлены.
- Каталог показывает только ещё не настроенные записи; выбор переживает
  переключение режимов (панель монтируется один раз и остаётся в DOM),
  переключатель блокируется при `busy`/discovery; custom-панель открывает
  create-форму отдельной кнопкой, после чего карточка закрывается.
- e2e: +1 проверка «add card keeps the catalog draft across modes», сценарии
  добавления переведены на новую карточку (ожидание открытия и enabled-кнопки
  Add); web-e2e **30/30**.
- Осталось: этапы 5–6 — shell-онбординг/слоты и live apply; env-fallback ссылки
  (R12).

## Раунд 160 — Perf: свежий upstream, metadata-only list, group commit (07.12.2026)

- P0: Models-порт отложен; этап 5 сохранён в ветке `models-port-wip`, остаток
  R26–R30/stages 5–7 зафиксирован в [MODELS-PORT](MODELS-PORT.md). Reference-клон
  `deepseek-harness` обновлён до `dsh-v0.2.3-alpha.4` (`da0d984`, 05.12.2026):
  `reference/REFERENCE.md`, `reference/deepseek-harness.pin.json`, `PARITY`/
  `README` получили пометку, что матрица паритета остаётся на `39163dd`, а
  perf-аудит — на новом пине. Новый [PERF-PLAN](PERF-PLAN.md) фиксирует
  upstream-аудит (handle-based persistence, metadata-only `stat`/`list`,
  bounded write batching, benchmarks session-corpus/session-open) и три
  выбранные цели.
- P1: `<session>/summary.json` (v2: created/provider/model/title/turns/events/
  last_seq/journal_len/mtime/header_mtime) пишется после `TurnEnd`; `list`
  читает только sidecar, при staleness/отсутствии — fallback-скан и
  перезапись. `open` лечит sidecar; `set_title` обновляет. `publish_session`
  больше не вызывает `store.list()`, открывает одну сессию в `spawn_blocking`;
  `GET /v1/sessions` — двухсекундный серверный кэш с точечным обновлением после
  create/turn/title. `internal_session_snapshot` — один `spawn_blocking`.
- P2: `grep`/`glob`/`apply_patch` перенесены в `tokio::task::spawn_blocking`,
  проверяют `CancellationToken` в цикле, `JoinError` → `ToolError::Failed`;
  добавлены тесты отмены для glob/grep/apply_patch.
- P3: `SessionStore::append_batch` — один `write_all` + один `sync_data`;
  агент батчит `[TurnStart, UserMessage]`, `[AssistantMessage, ToolResult…]`,
  финальный `[AssistantMessage, TurnEnd]`, ошибки — `[AssistantAttempt,
  TurnEnd]`. ADR-045 фиксирует durability-семантику (теряется максимум
  текущий шаг, предыдущие turn'ы целы).
- Замеры (macOS/APFS, release): `SessionStore::list` warm 1000 сессий —
  **17.7–19.5 мс p95** (было 97–108 мс); `GET /v1/sessions` warm — **0.8–0.9 мс**;
  cold после обновления — 370 мс один раз (перезапись sidecar); `dshr sessions
  list` warm — ~20–30 мс; open 100k — 2.2 мс; append batch 8 событий — 5.98 мс
  p95; turn 4 шага/инструменты — ~30 мс (было 40–50 мс).
- Проверки: `dshr-session-jsonl` 11, `dshr-tools` 38, `dshr-agent` 26,
  `dshr-server` все, `dshr-perf` 8 бюджетов PASS, workspace-тесты, clippy,
  web-e2e **30/30**.
- Осталось: измерить эффект на реальном большом сторе; при необходимости —
  bounded list concurrency (как upstream `listConcurrency=3`); Models-порт — по
  отдельному решению.

## Раунд 161 — Models: live apply, SSE и R12/R14/R15/R28–R30 (07.12.2026)

- Сервер: `AppState.provider` стал `Arc<RwLock<Arc<dyn LlmProvider>>>` с
  чтением через `AppState::provider()`; `start_turn` берёт один снимок, поэтому
  начатый turn доигрывает старым адаптером. `dshr_server::Reloader` —
  замыкание из CLI (сервер не зависит от `provider_router`),
  `serve_with_reloader` — вход `dshr serve`, `serve` остаётся без reloader'а
  для тестов/встраивания.
- Записи, меняющие провайдера (`POST /v1/config/model`,
  `PUT/DELETE /v1/config/providers/{id}`, `PUT/DELETE /v1/credentials/{reference}`),
  после commit вызывают `models_api::apply_settings`: settings-mutex,
  пересборка в `spawn_blocking`, swap слота и broadcast. Ответ несёт
  `restart_required: false`, `applied`, `active_provider`, `apply_error`; при
  ошибке файлы остаются записанными, старый провайдер жив.
- `GET /v1/config/providers/events?token=…` — SSE с `providers` (свежий
  snapshot), `apply_error` и `resync`. Поллер сравнивает `(mtime, len)`
  `config.yaml`/`models.yaml`/`credentials.json`; интервал —
  `DSHR_SETTINGS_POLL_MS` (2000 мс по умолчанию, `0` выключает). Cassette не
  получает reloader.
- CLI: `build_reloader` перечитывает `ConfigLoader` и вызывает
  `provider_router::build`; сохранённый `config.yaml` выигрывает у
  `--provider`/`--model`, флаги остаются fallback'ом для пустой конфигурации.
- Web: секция Models подписана на поток, snapshot применяется только при
  неубывающей паре `(revision, credentials_revision)` и не трогает открытый
  `editing`-draft. `409` перезагружает snapshot и оставляет карточку
  открытой — повторный Save идёт с новой ревизией. Ошибка `applied: false`
  показывается отдельным баннером; `key_env_fallbacks` выводится рядом с
  эффективной ссылкой ключа (R12).
- R29: из `ModelsLabels`, UI и note удалены тексты «applies after restart»;
  сообщения сохранения/активации говорят «applied/применено». Note в
  `GET /v1/config/providers` описывает live apply.
- R30: ADR-044 переведён в Accepted с разделом реализации; обновлены
  API/SERVER/CONFIG/ROADMAP/TECH-DEBT/MODELS-PORT/PERF-PLAN. Новый
  `crates/server/tests/live_reload.rs` — 5 тестов (swap, ошибка reload,
  SSE `providers`, SSE `apply_error`, внешняя правка через поллер);
  `crates/cli/tests/live_reload.rs` — процессный e2e: настоящий `dshr serve`
  применяет POST модели и внешнюю правку `config.yaml` без рестарта; web —
  тесты merge ревизий, разбора `providers`-кадра и списка фолбэков.
- Проверки: `cargo fmt --all -- --check`, clippy для `dshr-server`,
  `dshr-cli` и web-крейта, `live_reload` 5, `model_config` 4,
  `provider_settings` 14, `dshr-web` 35, `dshr-i18n` 8.
- Граница: `run`/`tui`/`acp`/`schedule` по-прежнему собирают провайдера на
  старте; `dist` не пересобран, browser-e2e live-reload отложен вместе с
  этапом 7.

## Раунд 162 — Models: онбординг, слоты и закрытие порта (07.12.2026)

- R5: `UiConfig.credential_onboarding` (по умолчанию `true`) и маркер
  `DSHR_DESKTOP` отдаются в `GET /v1/health`; десктопная оболочка выставляет
  маркер для встроенного сервера и подавляет оба first-run шага, флаг других
  нативных оболочек выключает только шаг ключа.
- R26: welcome и ключ переехали из секции Models в shell-компонент
  `Onboarding` — два шага, any-usable гейт (шаг ключа пропускается, если хоть
  один провайдер уже `usable`), «Configure later», durable
  `welcome_version`; неудачный boot завершает шаг без диагностики поверх
  страницы.
- R27: `settings.models.provider-card` снова адресуется `entryKey =
  settingsNs = route`, `settingsPath = []`; owner props несут `declared`,
  `defaultBaseURL`, `baseURLEnv`; регион `settings.models.sign-in`
  смонтирован глобально и доступен онбордингу. Ошибочный family-namespace
  (`llm-deepseek`/`llm-pi-ai`) убран.
- Этап 7: `crates/web/dist` пересобран `trunk build --release` (wasm
  2 054 722 Б), SRI обновлён. Browser-e2e: онбординг проходит welcome → ключ,
  ключ пишется write-only и 0600; добавлены сценарии live refresh (внешний
  `PUT` доходит по SSE, открытый draft не сбрасывается) и `409` (SSE
  заблокирован, конфликт перезагружает snapshot, второй Save сохраняет
  draft) — **31/31** на хосте с nested-sandbox skip, 32/32 в обычном
  окружении.
- Гейты: `cargo test --workspace` (98 suites ok), doc-тесты, web-тесты 36,
  clippy workspace + web + wasm-check, desktop 47+3 и rustfmt,
  evals 10/10, perf budgets PASS, plugin-smoke 97/97. `cargo deny check`
  проходит с writable `CARGO_HOME`; дефолтный `~/.cargo/advisory-dbs`
  read-only в агентской песочнице (окружение, не код). Тесты
  `sandbox_allows_workspace_write`, `seatbelt_confines_writes` и TUI-pty
  пропускаются только при недоступном nested `sandbox-exec`, в CI
  выполняются.
- Доки: MODELS-PORT (все R ✅, этапы 5–7 ✅), ROADMAP, TECH-DEBT, PERF-PLAN,
  CONFIG/SERVER (health и `credential_onboarding`).

## Раунд 163 — UI parity A: Phase 0–2, первый срез (08.12.2026)

- Phase 0: зафиксирован визуальный референс DSH `0.2.2-rc.5` (пакеты
  `@deepseek-ai/dsh-client-ui-*`, MIT); создана
  [UI-PARITY-MATRIX](UI-PARITY-MATRIX.md) — экран → официальный компонент →
  текущий Leptos-компонент → разрыв → этап. Эталонные скриншоты DSH требуют
  токена/окна установленного приложения и снимаются вручную; для dshr снят
  baseline `docs/screenshots/ui/dshr-shell-1440-dark.png`.
- Phase 1: в web-шелл добавлен официальный token-слой
  `crates/web/tokens.css` (design-platform/base/focus/scrollbar из
  ui-theme rc.5, MIT): `--dsw-static-*`, `--dsw-alias-*`, радиусы, шрифтовые
  стеки, light/dark через `body[data-ds-dark-theme]`. Старые CSS-переменные
  (`--bg`, `--panel`, …) стали алиасами; `apply_theme` выставляет официальный
  маркер тёмной темы рядом с прежним `data-theme` для plugin-кадров.
- Phase 1: добавлен `src/icons.rs` — Leptos `Icon` с нужными shell'у
  stroke-путями вместо React `Icon*`; иконки подключены к sidebar-кнопкам.
- Phase 2 (частично): глобальный header заменён на AppFrame-подобный
  `app-shell` (grid 280px + center), sidebar с брендом, New session, списком
  сессий (title/model/turns, active), footer и статусом; conversation header
  показывает title/model; кнопка collapse (56px rail) с сохранением в
  localStorage; token/connect перенесены в Settings → Connection.
  `tokens.css`/`layout.css` раздаются сервером отдельными маршрутами.
- Границы: механический split `main.rs` → `ui/*` ещё не сделан (делается вместе
  с Phase 3/4), drag ширины sidebar и группировка сессий по датам — следующие
  шаги Phase 2; чат/composer/settings-визуал — Phase 3–5.
- Проверки: web 36, server `http` 28 (добавлен тест CSS-маршрутов и SRI-ссылок),
  web-e2e **34/34** (+3: токены загружены, collapse 56px, reopen 280px),
  fmt/clippy/wasm-check; `dist` пересобран; baseline-скриншот обновлён.

## Раунд 164 — UI parity A: markdown и chat-каркас (08.12.2026)

- Assistant-сообщения больше не plain text: добавлен безопасный
  markdown-рендер `crates/web/src/markdown.rs` на `pulldown-cmark` (таблицы,
  footnotes, strikethrough, tasklists, math-события). Raw HTML из ответа
  экранируется, ссылки/картинки проходят allowlist (`http(s)`, `mailto`, `#`),
  поэтому `inner_html` получает только сгенерированную разметку.
- `pulldown-cmark 0.13.6` и `pulldown-cmark-escape 0.11.0` вендорены в
  `vendor/` (MIT): registry-cache в агентской песочнице read-only, а vendored
  path-зависимость делает сборку воспроизводимой. `unicase` пришпилен к
  закэшированной 2.8.1.
- Добавлены `chat.css` (markdown-типографика, user/assistant, tool cards,
  reasoning, turn tail) и `composer.css` (карточка ввода 952px, textarea,
  primary Send/ghost Cancel); CSS раздаётся сервером и проверяется
  `serves_pwa_assets`.
- Baseline: `docs/screenshots/ui/dshr-chat-1440-dark.png` — heading, bold,
  inline code, list, composer-card.
- Проверки: web 40 (+4 markdown-теста: commonmark/table/code, raw HTML,
  unsafe links, empty), server http 28, web-e2e **35/35** (+1: assistant
  answers render through markdown), fmt/clippy/wasm-check; `dist` пересобран.
- Остаток Phase 3: официальные tool-карточки/diff, reasoning, stats/turn
  navigator, auto-follow/scroll-to-bottom, empty hero; Phase 4 composer
  toolbar/model picker/approval, Phase 5 settings.

## Раунд 165 — UI parity A: mobile drawer, tool diff, auto-follow (08.12.2026)

- Sidebar: мобильный drawer (<768px) с fixed-кнопкой меню и классом
  `sidebar-open`; на desktop кнопка скрыта. Убран тупик, где на узком окне
  sidebar уезжал за экран без способа открыть его.
- Tool cards: summary diff теперь рендерится построчно (`diff-added`/
  `diff-deleted`/`diff-hunk`/`diff-context`) с токенами
  `--dsw-alias-code-diff-*`/`file-diff-*`, а не одной строкой.
- Chat: эффект auto-follow прокручивает `#messages` к низу, только если
  читатель уже у нижней границы (scroll distance < 120px), поэтому стрим не
  выдёргивает вверх.
- Проверки: web 40, web-e2e **35/35**, fmt/clippy/wasm-check; `dist`
  пересобран. Остаток Phase 3: reasoning-вид, stats/turn navigator, empty
  hero; Phase 4 composer toolbar/model picker/approval, Phase 5 settings.

## Раунд 166 — UI parity A: settings overlay (08.12.2026)

- Settings переведён с маленького `dialog` на DSH-подобный overlay:
  1040×760, flex-колонка с header/footer, grid `208px + body`, nav-кнопки с
  active-состоянием, карточки/поля, mask-backdrop. Footer Close больше не
  обрезается.
- Connection-секция получила API token/Connect (перенос из старого header);
  Models/Web search/Plugins остаются встроенными секциями.
- Baseline: `docs/screenshots/ui/dshr-settings-1440-dark.png`.
- Проверки: web 40, server http 28 (settings.css), web-e2e 35/35, fmt/clippy;
  `dist` пересобран. Остаток Phase 5: Appearance/General-секции и более
  точные DSH-карточки; Phase 4 composer/approval и Phase 3 stats/hero.

## Раунд 167 — UI parity A: approval, hero, Appearance, Enter-to-send (08.12.2026)

- Composer: Enter отправляет сообщение, Shift+Enter оставляет перенос строки;
  IME-композиция не отправляет. Это поведение reference input bar при
  сохранённом native textarea.
- Approval/question: собственные `approval-dialog`/`question-dialog` с
  DSH-подобной карточкой, backdrop, primary Allow и ghost Deny.
- Chat: пустой transcript показывает hero «What can I help you with?»;
  e2e проверяет его появление.
- Settings: добавлена секция Appearance с переключением Dark/Light,
  использующая тот же `apply_theme`, что и sidebar.
- Проверки: web 40, web-e2e **36/36** (+hero), fmt/clippy/wasm-check;
  `dist` пересобран. Остаток Phase 3: reasoning-вид, stats/turn navigator;
  Phase 4: model picker/context meter; Phase 5: точные DSH-карточки секций.

## Раунд 168 — UI parity A: composer model picker (08.12.2026)

- Shell подгружает `GET /v1/config/providers` при connect: активный маршрут и
  дерево провайдер/модели. В composer появился select с optgroup-ами
  (`DeepSeek Flash`, …), отражающий активную модель.
- Смена модели вызывает существующий `POST /v1/config/model` (provider/model,
  без новых API), после успеха обновляет active-state и статус; ошибка
  показывается в статусе.
- Baseline `docs/screenshots/ui/dshr-chat-1440-dark.png` обновлён — в
  composer виден model picker.
- Проверки: web 40, web-e2e **37/37** (+model picker options),
  fmt/clippy/wasm-check; `dist` пересобран. Остаток Phase 4: context meter,
  очередь; Phase 3: reasoning/stats/turn navigator; Phase 5: точные карточки.

## Раунд 169 — UI parity A: sidebar width drag (08.12.2026)

- Sidebar получил resize-ручку: pointer drag меняет ширину в диапазоне
  264–420px (reference clamp), значение сохраняется в
  `localStorage:dshr-sidebar-width`; collapse/mobile ручку прячут.
- Ширина колонки задаётся CSS-переменной `--dshr-sidebar-width`, поэтому
  collapse (56px) и media-query остаются приоритетнее inline-значения.
- Проверки: web 40, web-e2e **39/39** (+2: drag 280→360 и обратно),
  fmt/clippy/wasm-check; `dist` пересобран. Остаток Phase 2 — группировка
  сессий по датам.

## Раунд 170 — UI parity A: сессии по датам, Phase 2 закрыт (08.12.2026)

- Sidebar-список сессий группируется по дате (`session-group`), заголовок
  показывается один раз на календарный день; ключом `For` остаётся id сессии,
  поэтому live-обновление списка не теряет active/selection.
- Этим закрыт Phase 2: grid 280/56, sidebar, header, collapse, mobile drawer,
  width drag (264–420), date grouping и icons.
- Проверки: web 40, web-e2e **40/40** (+grouping), fmt/clippy/wasm-check;
  `dist` пересобран. Остаток: Phase 3 stats/turn navigator, Phase 4 context
  meter, Phase 5 точные карточки, Phase 6 visual regression/полировка.

## Раунд 171 — UI parity A: Models в settings overlay (08.12.2026)

- Models-секция адаптирована под новый settings shell: карточки провайдеров
  на `bg-layer-1`, нормальный вес текста, tag-чипы без border, кнопки
  ghost-стиля, поля с `input-major`; классы и revision-fence не менялись.
- Baseline: `docs/screenshots/ui/dshr-settings-models-1440-dark.png`.
- Проверки: web 40, web-e2e **40/40**, `dist` пересобран. Остаток Phase 5:
  Web search/Plugins карточки и Appearance-полировка; Phase 3/4 — stats и
  context meter; Phase 6 — visual regression/полировка.

## Раунд 172 — UI parity A: секции settings, Phase 5 закрыт (08.12.2026)

- Web search и Plugins получили `settings-section`-карточки с заголовками,
  нормальными label/input-стилями и ghost-кнопками; Connection/Appearance/
  Models уже были в новом shell.
- Phase 5 закрыт: overlay, nav, карточки и все текущие секции оформлены;
  «General»/agent-loop не добавляются, потому что их нет в API `dshr`.
- Проверки: web 40, web-e2e **40/40**, `dist` пересобран. Остаток: Phase 3
  stats/turn navigator (нужны usage-данные, которых пока нет в SessionResponse),
  Phase 4 context meter, Phase 6 visual regression/полировка/финальные гейты.

## Раунд 173 — UI parity A: visual review screenshots (08.12.2026)

- `scripts/web-e2e.py --screenshots DIR` снимает `01-empty`, `02-chat`,
  `03-settings` через CDP `Page.captureScreenshot` после соответствующих
  состояний. Это ручной visual review, не pixel-gate: динамические ID/время
  не делают пиксельный diff стабильным.
- Phase 6 начат; остались финальная полировка, полный `scripts/check.sh` и
  обновление docs/скриншотов.
- Проверки: web 40, web-e2e **40/40**, `dist` пересобран. Stats/turn navigator
  и context meter остаются вне реализации: в `SessionResponse`/`Message` нет
  usage-данных, а API по плану не меняем.

## Раунд 174 — UI parity A: scroll-to-latest (08.12.2026)

- Chat отслеживает `at_bottom` по scroll-событию `#messages`; если читатель
  ушёл вверх, появляется круглая кнопка «Scroll to latest» (chevron-down),
  возвращающая к последнему сообщению. Auto-follow при этом по-прежнему не
  дёргает пользователя, который читает историю.
- Проверки: web 40, web-e2e **40/40**, `dist` пересобран.

## Раунд 175 — UI parity A: turn jump, Phase 3/4 закрыты (08.12.2026)

- Turn tail получил `turn-jump`: кнопка «Turn N» прокручивает к первому
  узлу соответствующего turn через `[data-turn]` (`scroll_into_view`).
- Phase 3 закрыт в доступном объёме: markdown, tool diff, reasoning,
  auto-follow, hero, turn jump. Usage-статистика и turn usage panel исключены:
  `SessionResponse`/`Message` не несут usage, а API по плану не меняем.
- Phase 4 закрыт в доступном объёме: composer card, Enter/Shift+Enter, model
  picker, approval/question. Context meter/queue исключены по той же причине
  (нет token-usage в API).
- Проверки: web 40, web-e2e **41/41** (+turn navigator), `dist` пересобран.
  Остаток: Phase 6 — финальные гейты и полировка.

## Раунд 176 — UI parity A: финальные гейты и baselines (08.12.2026)

- После переноса Plugins в sidebar обновлён `scripts/plugin-smoke.py`:
  кнопка ищется среди всех `button`, а не внутри `header`; smoke снова
  **97/97**.
- Обновлены финальные baselines: shell (dark/light), chat, settings, Models;
  `--screenshots` в web-e2e снимает empty/chat/settings для ручного review.
- Финальные гейты: workspace-тесты (98 suites) и doc-тесты, web 40,
  clippy workspace/web, wasm-check, desktop 47+3, evals 10/10, perf budgets
  PASS, plugin-smoke 97/97, web-e2e **41/41**, `cargo deny` (advisories/bans/
  licenses/sources ok) с writable `CARGO_HOME`.
- Phase 6 закрыт. Остаточные пункты: механический split `main.rs` → `ui/*`
  (техдолг, не влияет на поведение), usage-статистика/context meter исключены
  из-за отсутствия данных в API, эталонные скриншоты DSH — ручной чек-лист.

## Раунд 177 — UI parity A: модульный split (08.12.2026)

- Создан `crates/web/src/ui/`: `icons.rs` и `markdown.rs` перенесены как есть;
  `ui/chat.rs` получил projection (`ChatNode`, `ToolCallView`,
  `build_chat_nodes`, `tool_diff_preview`, `diff_line_class`), `ui/layout.rs` —
  `scroll_messages_to_bottom`/`session_day`.
- `main.rs` уменьшился примерно на 300 строк и импортирует данные/хелперы из
  `ui/*`; view-компоненты (`ChatNodeRow`, settings, composer) пока остаются в
  `main.rs` — это записано в TECH-DEBT и не меняет поведение.
- Проверки: web 40, web-e2e **41/41**, fmt/clippy/wasm-check; `dist`
  пересобран.

## Раунд 178 — UI parity A: завершение (08.12.2026)

- Все фазы варианта A закрыты в оговорённом объёме; результат и ограничения
  зафиксированы в [UI-PARITY-PLAN](UI-PARITY-PLAN.md#13-результат-и-границы).
- Финальные проверки после split: web 40, web-e2e **41/41**, plugin-smoke
  **97/97**, fmt/clippy/wasm; server/desktop/evals/perf/cargo-deny прогнаны
  ранее в этом же срезе.
- Осознанно вне скоупа: React C-full, usage-статистика/context meter (нет
  данных в API), полный вынос view-компонентов из `main.rs` (TECH-DEBT),
  ручные эталонные скриншоты DSH.

## Раунд 179 — loopback auto-auth без токена в UI (08.12.2026)

- `GET /` на loopback-bind ставит `HttpOnly; SameSite=Strict` cookie
  `dshr_session=<per-process random>`; `authorize` принимает её наравне с bearer/query, а
  rate-limit ключуется тем же cookie. Для `0.0.0.0` cookie не ставится.
- Web UI: убран ввод API token из Settings → Connection и кнопка Connect в
  sidebar; `get_json`/`post_json`/plugin-запросы/SSE добавляют bearer только
  при явном токене. При пустом токене same-origin запросы идут по cookie.
- `refresh_sessions`/`new_session`/Onboarding больше не требуют непустой токен;
  `?token=` и localStorage остаются для remote/attach сценариев.
- Проверки: server `http` 29 (loopback cookie, no-cookie 401), web 40,
  ручной headless smoke без `?token` (`session-visible True`, `status
  connected`), curl cookie jar 200/401. Остальные гейты — в предыдущих раундах.

## Раунд 180 — фикс нечитабельного Plugins dialog (08.12.2026)

- Причина: compatibility-aliases (`--panel`, `--fg`, …) были объявлены на
  `:root`, а DSH-токены — на `body`. CSS custom property подставляется в месте
  объявления, поэтому на `:root` `var(--dsw-…)` был пустым, aliases
  наследовались пустыми, и старый `dialog` становился прозрачным с чёрным
  текстом.
- Aliases перенесены на `body`; Plugins dialog получил класс `plugins-dialog`,
  непрозрачную surface, `max-height: 86vh` и внутренний скролл, аккуратные
  h3/h4/ul/button.
- Baseline: `docs/screenshots/ui/dshr-plugins-1440-dark.png`.
- Проверки: web 40, server http 29, web-e2e 41/41, plugin-smoke **98/98**
  (+opaque surface check), clippy/fmt; `dist` пересобран.

## Раунд 181 — settings/plugins как в DSH (08.12.2026)

- Settings shell приведён к reference-геометрии: 800×min(800, vh−48), rail
  188px, radius panel 28, mask, title/close в header, nav-иконки, активная
  ячейка 40px/r12; на <768px — fullscreen с горизонтальным rail.
- Plugins из raw-диалога стал страницей с DSH-структурой: заголовок/intro,
  tabs **Discover / Installed / Built-in**, поиск, карточки пакетов (install/
  info/review), карточки установленных с Switch, client panels с Open/Reload,
  Built-in — tools; слоты `plugins.add`/`plugins.detail` сохранены.
- Settings → Built-in plugins получил список установленных плагинов с теми же
  Switch-тумблерами.
- Baselines: settings, settings-builtin-plugins, plugins.
- Проверки: web 40, web-e2e 41/41, plugin-smoke **99/99** (+3 tabs),
  clippy/fmt; `dist` пересобран.

## Раунд 182 — режимы Plan/Coding/Question/Orchestration (08.12.2026)

- Composer получил slash-подсказку: `/` открывает меню из четырёх режимов с
  ролью (Planner/Engineer/Researcher/Orchestrator), описанием прав и
  клавиатурной навигацией; выбор также доступен через chip в composer.
- `POST /v1/sessions/{id}/turns` принимает optional `preset`; сервер валидирует
  ключ, добавляет role prompt и применяет allowlist:
  - Plan: read/glob/grep/todo/present/ask_user, read-only;
  - Coding: полный tool surface, mode сервера;
  - Question: read/glob/grep/ask_user, read-only;
  - Orchestration: read/glob/grep/todo/present/ask_user + subagent/workflow/team/schedule,
    read-only.
  Out-of-role tools отклоняются до approval-policy (`Denied`), а не просто
  требуют подтверждения.
- Выбор сохраняется в `localStorage:dshr-preset`; `TurnRequest.preset`
  отсутствует у старых клиентов и не меняет их поведение.
- Проверки: agent 2 preset-теста, server http 30 (+preset validation),
  web-e2e **45/45** (+slash/roles/chip), clippy/fmt; `dist` пересобран.

## Раунд 183 — реальная оркестрация через subagent (08.12.2026)

- Orchestration больше не только read-only роль: сервер регистрирует
  `SubagentTool` для turn'а с этим preset. Родитель остаётся без правок/shell,
  а ребёнок запускается в новой сессии с **Coding**-правами (workspace-write/
  server mode) и базовым tool set без вложенного `subagent`.
- `ApprovalPolicy` разрешает `subagent`/`workflow`/`team`/`schedule` только в
  Orchestration; иначе эти инструменты по-прежнему требуют approval.
- Ребёнок использует тот же provider/store и несёт role prompt Coding;
  результат возвращается родителю как tool result.
- Проверки: server `http` **31/31** (+orchestration делегирует и получает
  `child result`), agent presets, web 40, e2e 46/46, plugin-smoke 99/99,
  workspace clippy/fmt.

## Раунд 184 — уровень доступа как в DSH (08.12.2026)

- Composer получил отдельный access-chip и меню из четырёх уровней:
  **Read only**, **Workspace write**, **Full access**, **Auto review EXP**.
  Полный доступ/gated by `--danger`; auto review показан disabled.
- `POST /v1/sessions/{id}/turns` принимает optional `access`; сервер
  валидирует уровень, запрещает `danger_full` без `--danger`, `auto_review`
  не реализован (400). Read-only — жёсткий deny мутаций, не approval.
- `/v1/health` отдаёт `permission_mode`; UI выставляет доступные уровни и
  клампит сохранённый выбор под серверный режим. Access применяется к Coding
  и delegated workers; Plan/Question/Orchestration parent остаются read-only.
- Проверки: server http 31, agent access test, web 40, web-e2e **50/50**
  (+access menu/disabled full/read-only chip), plugin-smoke 99/99, clippy/fmt.

## Раунд 185 — desktop bundle с текущим UI (08.12.2026)

- `scripts/package-desktop.sh 0.1.0` пересобрал `dist/dshr.app` с новыми
  `dshr` и `dshr-desktop`; встроенный loopback-сервер отдаёт актуальный
  `crates/web/dist`.
- Проверено живым запуском `dshr-desktop --local` на временном `DSH_HOME`:
  окно 1280×860 показывает тот же shell, DSH-settings, mode/access chips;
  скриншот `docs/screenshots/ui/dshr-desktop-1280-dark.png`.
- Desktop tests: 47 + 3; bundle ad-hoc signed, `.zip` для передачи рядом в
  `dist/` (артефакт не коммитится).

## Раунд 186 — Full access через risk gate (08.12.2026)

- Full access больше не требует перезапуска с `--danger`: пункт доступен на
  workspace-сервере, но открывает DSH-style предупреждение. Confirm disabled,
  пока не отмечен checkbox «I understand the risks…».
- Сервер принимает `access: danger_full` на workspace-bind после подтверждения;
  read-only сервер по-прежнему отвечает `403`. Для такого turn'а `bash`
  пересобирается с `SandboxMode::DangerFull` (network остаётся Deny), поэтому
  full access не подменяется policy-only.
- Default desktop/CLI остаются workspace-write, пока пользователь явно не
  подтвердит full access в composer.
- Проверки: web 40, e2e **53/53** (+gate unchecked/ack/chip), server http 31,
  manual API 200 для `danger_full` на workspace, manual curl 403 для read-only
  ветки; clippy/fmt.

## Раунд 187 — per-session preset/access persistence (08.12.2026)

- Runtime сессии хранит последние `preset`/`access`; turn без явных полей
  наследует их, поэтому reload/второй клиент не сбрасывает режим.
- `GET/PUT /v1/sessions/{id}/permission` отдают/сохраняют выбор; invalid
  уровень → 400, read-only сервер не принимает workspace/full.
- Web UI: при открытии сессии подтягивает permission, при выборе режима/
  уровня и подтверждении Full access сохраняет через PUT; на новой сессии
  фиксирует текущие значения.
- Проверки: server http **32/32** (+permission round-trip), web 40, e2e 53/53,
  clippy/fmt; OpenAPI/API docs обновлены.

## Раунд 188 — image attachments и permission persistence (08.12.2026)

- `POST /v1/sessions/{id}/turns` принимает до 5 inline-изображений
  PNG/JPEG/WebP/GIF (до 8 МиБ каждое); agent получает их как
  `ContentBlock::Image`, текст может быть пустым.
- Composer: paperclip + hidden file input, drag&drop, preview-полоса,
  удаление; отправка очищает вложения. Server валидирует media type/base64 и
  отклоняет неизвестные/огромные файлы.
- `GET/PUT /v1/sessions/{id}/permission` сохраняет preset/access в runtime
  сессии; turn без явных полей наследует их. UI загружает значения при
  открытии сессии и сохраняет при каждом выборе/подтверждении Full access.
- Проверки: server http **33/33** (+image +permission), web 40, e2e **55/55**
  (+attachment preview/remove), clippy/fmt; OpenAPI/API обновлены.

## Раунд 189 — usage и context meter (08.12.2026)

- `GET /v1/sessions/{id}` отдаёт aggregate `usage` (input/output/cache,
  `last_input_tokens`, `steps`, `llm_ms`); live `done` event обновляет totals.
- Composer показывает context meter (`used / context_window`, progress bar) и
  `ctx`-fallback; шапка сессии — суммарные tokens. Окно контекста берётся из
  `context_window` активной модели в `/v1/config/providers`.
- Проверки: server http 33 (+usage keys), web 40, e2e **56/56** (+context
  meter), clippy/fmt; `dist`/binary пересобраны.

## Раунд 190 — permission переживает рестарт сервера (08.12.2026)

- `SessionHeader` получил `preset`/`access` (serde default), запись идёт в
  `session.json` через `SessionStore::set_permission`.
- `GET/PUT /v1/sessions/{id}/permission` читают header как fallback и пишут его
  при изменении; `start_turn` также наследует header, если runtime пуст.
- Проверки: server http 33 (+restart: новый AppState видит plan/read_only),
  web 40, e2e 56/56; clippy/fmt.

## Раунд 191 — plugin detail sheet (08.12.2026)

- Info в Plugins page теперь открывает detail sheet: имя, версия, описание,
  homepage/repository, Install/Close; статус-строка сохраняется.
- Модалка использует тот же mask/поверхность, что Settings/Full access.
- Проверки: web 40, e2e 56/56, plugin-smoke 99/99, server http 33,
  workspace clippy/fmt.

## Раунд 192 — queue dock и plan dock (08.12.2026)

- Composer больше не теряет сообщение, отправленное во время turn'а: `send`
  кладёт его в локальную очередь (`QueuedTurn`), а эффект по `turns_finished`
  (done/cancelled/error) отправляет ровно один элемент после завершения
  текущего turn'а. Кнопка меняет подпись Send ↔ Queue, над composer'ом
  появляется полоса очереди (текст, режим, число изображений, снять элемент,
  Clear). Смена сессии очищает очередь: она принадлежит прежнему разговору.
- Plan dock: последний `todo`-вызов из транскрипта (в том числе восстановленный
  после reload/переключения сессии) рендерится над composer'ом сворачиваемой
  панелью `Plan` с прогрессом done/active/pending и статус-точками; раскрытие
  показывает пункты, completed — зачёркнут.
- Проверки: web 42 (+2 unit: последний todo-вызов и malformed input), e2e
  **62/62** (+5: очередь держит follow-up, Send→Queue, отправка после
  завершения, turn'ы не смешиваются, plan dock), clippy/fmt; `dist` и binary
  пересобраны.

## Раунд 193 — Settings Account и General (08.12.2026)

- В Settings появились секции **Account** и **General** (Appearance переехал в
  General): Account показывает локальную идентичность — version, profile, home,
  workspace, permission, license, desktop-маркер, кнопки Open Models/Connection;
  явно сказано, что облачного аккаунта у dshr нет.
- `/v1/health` отдаёт `home`/`workspace`/`profile`/`license` и читает
  `ui.language` из user-слоя на каждый запрос, поэтому смена языка применяется
  без рестарта.
- `GET/POST /v1/config/ui`: `{language, credential_onboarding}` с валидацией
  (`en`/`ru`), записью user-слоя через temp+rename (0600) и live-применением.
  General: тема, язык (Models перерисовывается сразу), переключатель
  credential onboarding (применяется к следующей загрузке страницы).
- Проверки: server http 33 (+identity-поля и live language), новый
  `tests/ui_config.rs` 3 (round-trip, 400 на `fr`/пустое тело, 401), web **44**
  (+2: проекция старого health-reply, em-dash), e2e **66/66** (+4: Account
  home/workspace/version, General читает `en`, live переключение на `ru` и
  обратно с записью в config.yaml), fmt/clippy; OpenAPI (`/v1/config/ui`)
  и docs/API/SERVER обновлены; `dist` и binary пересобраны.

## Раунд 194 — Settings Agent presets и default_preset (08.12.2026)

- В Settings появилась секция **Agent presets**: четыре карточки (Plan,
  Coding, Question, Orchestration) с ролью, описанием, режимом доступа
  (read-only / access level) и отметкой текущего default; «Make default»
  пишет `ui.default_preset`.
- `ui.default_preset` (по умолчанию `coding`) — новый ключ user-слоя;
  `/v1/config/ui` читает/валидирует/пишет его рядом с языком и onboarding,
  `/v1/health` отдаёт его live. Новая сессия открывается с этим режимом,
  открытая сохраняет свой (per-session `session.json`).
- Клиентский `localStorage:dshr-preset` убран: режим больше не разъезжается
  между браузером и сервером; выбор в composer’е по-прежнему сохраняется в
  сессии через `/permission`.
- Проверки: server http 33 (+default_preset в health), `tests/ui_config.rs` 3
  (+round-trip `plan`, 400 на `reviewer`), config 33, web 44, e2e **70/70**
  (+4: четыре роли в списке, default-бейдж `coding`, запись `plan` и перенос
  бейджа, после reload composer показывает Plan), fmt/clippy; `dist`, binary,
  OpenAPI/CONFIG/API/SERVER обновлены.

## Раунд 195 — версии и обновления плагинов (08.12.2026)

- `/v1/plugins/installed` теперь отдаёт `package`/`version`: wrapper
  `package.json` → dependency → `node_modules/<pkg>/package.json`; каталог
  профиле-зависимый (`packages[/profile]/<name>`), имя валидируется от
  traversal, файловые плагины дают `null`.
- Новый `POST /v1/plugins/update {name}`: проверяет имя и наличие плагина в
  конфиге (400/404), запускает `plugin npm update <name>` (alias сохраняется,
  это не reinstall) и возвращает output + новый version/package.
- Plugins → Installed: карточка показывает `package vX.Y.Z`; кнопка
  **Check for updates** опрашивает npm info по каждому package и показывает
  Up to date / Update to X / Update check failed; **Update** вызывает новый
  endpoint, обновляет список и live-статусы. Ошибка сети не блокирует список.
- Проверки: server http **34** (+version из манифеста, update 404/400), web
  **48** (+4 `update_state`), e2e **72/72** (+2: seeded `demo` с v1.4.2 и
  кнопка проверки), fmt/clippy; OpenAPI/API обновлены, `dist`/binary.

## Раунд 196 — auto review (08.12.2026)

- `PermissionMode::AutoReview` (`auto_review`) стал настоящим уровнем доступа:
  sandbox ведёт себя как workspace-write, но would-be approval уходит не
  человеку, а ревьюеру.
- В `dshr-agent` добавлены `Reviewer`/`ReviewDecision` и `ReviewAudit`;
  `ApprovalPolicy` при наличии reviewer'а не вызывает `Approver`, а пишет
  запись аудита на каждое решение. Ошибка ревьюера/непарсибельный ответ —
  **deny**, не «молча allow».
- Сервер: `LlmReviewer` одним коротким вызовом провайдера просит строгий JSON
  `{decision, reason}` (промпт: разрешать чтение/обычные правки, запрещать
  деструктив, секреты, сетевую утечку и запись вне workspace); `FileReviewAudit`
  пишет `<home>/review-audit.jsonl` и отдаёт `review` в SSE. Read-only сервер
  по-прежнему отвечает 403.
- Web: уровень **Auto review** доступен на workspace-сервере (бейдж EXP),
  SSE-событие `review` показывается в статусе; битых approval-диалогов нет.
- Проверки: agent **32** (+3: allow/deny/read не доходит до ревьюера), server
  http 34 (+stored auto_review), новый `tests/auto_review.rs` **2** (audit
  `allow:true` + read-only 403), web **49** (+1 доступность), e2e **74/74**
  (+2: tool без approval-диалога, запись аудита; EXP-проверка обновлена),
  fmt/clippy; OpenAPI/API, `dist` и binary обновлены.

## Раунд 197 — вложения: текст и PDF (08.12.2026)

- Turn attachments расширены до `{name?, media_type, data}` (до 5 файлов по
  8 МиБ). Изображения идут прежним путём; **PDF** извлекается в текст
  (`pdf-extract`, `spawn_blocking`), скан без текстового слоя → 422;
  **текстовые файлы** (`text/*`, json/xml/yaml/toml/csv и расширения
  `.md`/`.rs`/`.log`/… ) инлайнятся как `Attached file: <name>` с cap
  128 КиБ символов; прочие типы → 415 вместо молчаливого отбрасывания.
- Composer принимает те же типы (file input + drag&drop); не-изображения
  рендерятся чипом с именем и типом (без `<img>`), `name` уходит в запрос.
- `deny.toml`: `RUSTSEC-2026-0192` (`ttf-parser` через `lopdf`/`pdf-extract`,
  unmaintained без уязвимости) игнорируется с обоснованием; долг записан в
  TECH-DEBT вместе с границей «сканированные PDF не поддерживаются».
- Проверки: server http **35** (+текст и PDF реально доходят до сессии, 415
  для binary), web **52** (+3: классификация типов и метки чипов), e2e
  **76/76** (+2: текстовый чип и его удаление), `cargo deny` зелёный,
  fmt/clippy; `dist` и binary пересобраны.

## Раунд 198 — Enter-to-send в General (08.12.2026)

- `ui.enter_to_send` (по умолчанию `true`) добавлен в user-слой: `GET/POST
  /v1/config/ui` и `/v1/health`; Settings → General получил переключатель.
- При `false` Enter в composer'е вставляет перевод строки, `Ctrl/Cmd+Enter`
  всегда отправляет; Shift+Enter — всегда newline, IME-композиция не
  отправляет. Значение применяется live, без reload.
- Проверки: server http **35** (+health), `ui_config` 3 (+persist), web **53**
  (+1 матрица `sends_on_enter`), e2e **78/78** (+2: Enter не отправляет при
  выключенном тумблере, round-trip в `config.yaml`), fmt/clippy; OpenAPI/API/
  CONFIG обновлены, `dist` и binary пересобраны.

## Раунд 199 — desktop updater: статус, типизированные ошибки, Updates UI (08.12.2026)

- `UpdateStatus` (channel/phase/version/detail/errorKind/updatedAt) пишется в
  `<home>/desktop-update-state.json` на каждом шаге check/download/install;
  трей-действия переведены на те же обёртки, поэтому состояние больше не
  теряется между окнами.
- Ошибки типизированы: `network`/`disk`/`checksum`/`asset`/`install`/`other`.
  Перед скачиванием — preflight свободного места (`df -k`, минимум 250 МиБ),
  чтобы полный диск давал `disk`, а не обрезанный архив.
- Settings → **Updates** в десктопной оболочке: канал Stable/Beta, Check now /
  Download / Install и строка статуса; команды `update_state`,
  `save_update_channel_form`, `update_check`, `update_download`,
  `update_install` (блокирующая работа — в `spawn_blocking`).
- Сервер: read-only `GET /v1/desktop/update` (auth) отдаёт канал и статус из
  файла; веб General показывает строку «Desktop update», когда файл есть.
- Проверки: desktop **50** unit (+3: типы ошибок, round-trip статуса, `df`) +
  3 integration; server http **36** (+endpoint); web 53; e2e **79/79** (+1:
  строка скрыта без desktop-оболочки), fmt/clippy; `dist` и binary
  пересобраны. Notarization не требуется (решение владельца, личное использование).

## Раунд 200 — ревью раундов 192–199 и исправления (08.12.2026)

Независимое ревью `1a1ec45...HEAD` по двум осям (Standards и Spec, отдельные
субагенты). Подтверждённые находки исправлены:

- **Безопасность/данные:** `/v1/health` больше не отдаёт `home`/`workspace`/
  `profile`/`license` без авторизации (LAN-клиент не видит раскладку ФС);
  `plugin_manifest` проверяет ключ dependency перед `node_modules/<pkg>` (нельзя
  выйти из каталога); аудит auto review пишется с 0600, ошибка записи логируется;
  ревьюер получил таймаут 30 с (fail-closed).
- **Семантика:** `ui.default_preset` теперь применяется сервером при
  `POST /v1/sessions` (не только веб-шеллом); сохранённый `auto_review` не
  обходит read-only сервер после рестарта (403 на turn); `POST /v1/config/ui`
  сериализуется тем же settings-мьютексом.
- **Вложения:** лимит тела turn'а поднят до 64 МиБ (дефолтные 2 МиБ axum делали
  «8 МиБ» недостижимыми); не-изображения больше не дают пустой `<img>` и
  `imageCount`; отклонённый файл показывает причину в composer'е.
- **Плагины:** проверка обновлений идёт через новый `GET /v1/plugins/updates`,
  который резолвит registry-версию **в диапазоне wrapper'а** (`^1.0.0` не
  получает 2.0.0), а не по `latest` dist-tag; очередь сообщений считает `img`
  и `file` раздельно.
- **E2E-детерминизм:** `web-e2e` пиннит `--profile default` и сеет
  `packages/demo`, поэтому не зависит от `DSH_PROFILE` хоста (раньше проходил
  локально только с `desktop`).
- **Документы:** ADR-046 (auto review), ARCHITECTURE §7.3; решение по
  notarization разнесено в README/PARITY/RELEASE/REL-05; сняты устаревшие
  утверждения TECH-DEBT про `registerUpgrade`/C5.6.

Проверки: server http **39** (+3: default preset, 3 МиБ вложение, escape
manifest), auto_review 3 (+1 stored-level 403), lib 6 (+1 semver-diff), web
**54** (+1 previews), e2e **80/80** (+1 unsupported-file note), desktop 50+3,
`cargo deny` зелёный, fmt/clippy чисто; `dist` и binary пересобраны.
Мелочи-смелы (дубликация таблиц типов, 9–10 сигналов) записаны в TECH-DEBT P3.

## Раунд 201 — `wide` по геометрии и актуализация C1-долга (после ревью)

- `host-state.wide` больше не константа `true`: шелл считает его как
  `!sidebar_collapsed && sidebar_width >= 200` (`host_wide`), поэтому
  адаптивные компоненты плагинов видят реальный layout; unit-тест на границы
  (280/200/150/collapsed).
- TECH-DEBT приведён в соответствие с кодом: SSE/chunked-стриминг
  plugin-маршрутов закрыт ещё в раунде 137 (строка «без стриминга» помечена
  Done), строка C1 больше не утверждает обратное; `wide`-строка сужена до
  реального остатка (статический `owner_props` у `sidebar.session.action`).
- Проверки: web **55** (+1 `host_wide`), web-e2e 80/80, plugin-smoke не
  затрагивался (его `wide: true` при дефолтном сайдбаре остаётся верным),
  fmt/clippy; `dist`/binary пересобраны.

## Раунд 202 — owner props `sidebar.session.action` следуют за `wide`

- Слот действия в сайдбаре больше не получает константу `{wide:true}`: при
  свёрнутом или узком (<200 px) сайдбаре кадр получает `{wide:false}`.
- Булев `Memo` (`wide_layout`) вычисляется один раз на пересечение границы,
  поэтому перетаскивание ширины не перемонтирует кадры на каждом тике; смена
  значения пересоздаёт регион один раз.
- Проверки: web 55, e2e 80/80, fmt/clippy; `dist`/binary пересобраны.

## Раунд 203 — поиск по сессиям в сайдбаре (post-plan UX)

- Причина выбора: host-сервисы (`llm`/`conversation`/`attachments`/…)
  по-прежнему не запрашивает ни один из n=11 реальных плагинов, поэтому
  следующий видимый для личного использования разрыв — навигация по сессиям.
- В сайдбар добавлен поиск: фильтр по заголовку, id и модели (case-insensitive),
  кнопка очистки, пустое состояние «No matching sessions»; фильтрация
  клиентская через `visible_sessions` (Memo), серверный API не менялся.
- Проверки: web **56** (+1 `session_matches`), e2e **82/82** (+2: поиск скрывает
  сессии, очистка возвращает список), fmt/clippy; `dist`/binary пересобраны.

## Раунд 204 — очередь follow-up'ов переживает reload (durable queue)

- Сервер: `GET/PUT /v1/sessions/{id}/queue` — очередь PUT'ится шеллом целиком
  и атомарно пишется в `<session>/queue.json` (0600, temp+rename), лимиты 20
  turn'ов / 64 МиБ; GET отдаёт её после рестарта.
- Web: очередь восстанавливается при открытии сессии (локальные элементы,
  добавленные до ответа, сохраняются после восстановленных), каждое изменение
  PUT'ится; при 409 после reload (сервер ещё занят) элемент возвращается в
  начало очереди, а `queue_paused` ждёт следующего завершённого turn'а вместо
  цикла 409.
- Проверки: server http **40** (+persistence/validation), web **58** (+2
  round-trip/дефолты), e2e **84/84** (+2: файл очереди появляется и пустеет),
  fmt/clippy; OpenAPI/API обновлены, `dist`/binary пересобраны.
- Граница: очередь исполняется, пока открыт шелл; без открытого клиента
  запись ждёт в файле.

## Раунд 205 — вставка изображений/файлов из буфера обмена

- В composer добавлен `paste`-обработчик: если в `clipboardData.files` есть
  файлы, они идут в тот же `read_attachment_files`, что picker и drag&drop —
  валидация типов/размера, лимит 5, чипы и сообщение об отказе работают
  одинаково; текстовая вставка не перехватывается.
- Проверки: e2e **85/85** (+1: ClipboardEvent с PNG становится вложением),
  web 58, fmt/clippy; `dist`/binary пересобраны.

## Раунд 206 — граница аутентификации plugin-маршрутов (ADR-047)

- Зафиксировано решение **не** добавлять per-request auth на host-маршруты
  плагинов: кадр имеет opaque origin и вызывает `fetch` без обёртки, поэтому
  capability-токен пришлось бы класть в URL или патчить `window.fetch` (ломает
  чужие половины). Граница — loopback-bind + `Origin: null`/loopback +
  sidecar-токен на upstream; LAN — явный `--allow-lan-plugin-routes`.
- ADR-047 + индекс; TECH-DEBT/PLUGINS больше не называют это «незакрытым
  дефектом», а принятой границей. Для внешней раздачи потребуется новый дизайн.
- Проверки: docs-only (+`cargo fmt`/ссылки); поведение не менялось.

## Раунд 207 — переименование сессии

- `PATCH /v1/sessions/{id} {title}`: 1–200 символов, без control-символов;
  заголовок пишется в journal header и публикуется в SSE-фид сессий, поэтому
  второй клиент видит новое имя.
- Web: кнопка карандаша в строке сессии (по hover/focus), prompt с текущим
  именем, оптимистичное обновление списка и статус; `For`-ключ теперь включает
  title, иначе Leptos переиспользовал строку и старое имя оставалось в DOM
  (поймано e2e).
- Проверки: server http **41** (+rename/валидация/рестарт), e2e **86/86**
  (+1 посчитанный check: persisted title; DOM-имя проверяется отдельным
  `wait_until` без отдельного check), fmt/clippy; OpenAPI/API обновлены,
  `dist`/binary пересобраны.

## Раунд 208 — очередь исполняет сервер, а не вкладка

- После каждого завершённого turn'а сервер сам забирает первый элемент из
  `<session>/queue.json` и запускает его через собственный HTTP-вход
  (`POST /turns` с `x-dshr-queued: 1`), поэтому очередь продолжается даже без
  открытого шелла. Завершение turn'а и явный `POST /queue/drain` запускают её
  (с раунда 218 PUT только сохраняет список — см. ниже).
- `draining` AtomicBool закрывает гонку «busy ещё false, а self-POST уже в
  пути»; при ошибке запуска элемент возвращается в начало файла.
- Новые SSE-события: `queue` (очередь изменилась — шелл перечитывает файл) и
  `turn_started` (серверный turn — шелл добавляет user-узел, который сам не
  отправлял). Клиентский drain и 409-retry удалены.
- Проверки: server http **41** (+drain без self-endpoint не теряет turn),
  e2e **86/86** (queue-сценарий теперь проходит через серверный запуск), web
  58, fmt/clippy; OpenAPI/API обновлены, `dist`/binary пересобраны.

## Раунд 209 — удаление сессии

- `DELETE /v1/sessions/{id}`: занятая сессия → `409`, иначе удаляется каталог
  journal'а; строка убирается из тёплого кэша списка и в SSE-фид сессий уходит
  `{"removed": id}` (второй клиент не ждёт resync).
- Web: кнопка-корзина рядом с карандашом (hover/focus), подтверждение,
  оптимистичное удаление; если удалена открытая сессия — закрывается SSE и
  очищается чат.
- Проверки: server http **42** (+delete/повторный 404/кэш/рестарт), e2e
  **89/89** (+3: строка, закрытый чат, список сервера), web 58, fmt/clippy;
  OpenAPI/API обновлены, `dist`/binary пересобраны.

## Раунд 210 — экспорт транскрипта в Markdown

- `GET /v1/sessions/{id}/export` (auth через header или `?token=`) отдаёт
  `text/markdown` с `Content-Disposition`: заголовок, id/created/model/turns,
  реплики User/Assistant, reasoning в `<details>`, tool-вызовы в `json`-блоках,
  результаты — в fenced-блоках с обрезкой 4000 символов, изображения — пометкой типа (base64 не встраивается).
- В сайдбаре ссылка **Export** для открытой сессии (`download`), работает без
  JS-сборки blob'а.
- Проверки: server http **43** (+markdown, content-type/disposition), e2e
  **91/91** (+экспорт и ссылка), web 58, fmt/clippy; OpenAPI/API обновлены,
  `dist`/binary пересобраны.

## Раунд 211 — копирование сообщения

- На каждой строке чата (user/assistant) появилась кнопка Copy по hover/focus:
  текст узла копируется через `navigator.clipboard.writeText`, результат
  (`copied` / `copy failed`) уходит в строку статуса сайдбара.
- `UiState` получил `status`, чтобы строка чата не тащила лишний проп;
  web-sys features `Clipboard`/`Navigator`.
- Проверки: e2e **92/92** (+1: подменённый clipboard и статус), web 58,
  fmt/clippy; `dist`/binary пересобраны.

## Раунд 212 — палитра команд (Cmd/Ctrl+K)

- Глобальный `keydown`-листенер открывает палитру; в ней: New session,
  Settings, Plugins, Toggle theme, Toggle sidebar, Export session и все
  загруженные сессии (динамически из списка).
- Фильтр по подстроке, навигация ↑/↓ с переносом, Enter запускает выбранный
  пункт, Escape закрывает, клик по фону — тоже.
- e2e поймал гонку теста: Enter сразу после ввода уходил в старый список;
  тест теперь ждёт отфильтрованный пункт (поведение для пользователя обычное —
  список обновляется до нажатия).
- Проверки: e2e **95/95** (+3: открытие, запуск Settings, Escape), web 58,
  fmt/clippy; `dist` пересобран.

## Раунд 213 — черновик composer'а переживает reload

- Текст composer'а пишется в `localStorage` под ключом `dshr-draft:<session>`
  на каждый input, восстанавливается при открытии сессии, очищается при
  отправке и удалении сессии; при переключении сессий подставляется её
  собственный черновик.
- Заодно open/new session очищают вложения и note (раньше выбранный файл мог
  «переехать» в другую сессию); вложения не персистятся — только текст.
- Проверки: e2e **96/96** (+1: draft → reload → открытие сессии), web 58,
  fmt/clippy; `dist` пересобран.

## Раунд 214 — порядок элементов очереди

- В очереди появились кнопки ↑/↓ (на границах disabled): swap элементов,
  эффект персиста PUT'ит новый порядок в `<session>/queue.json`.
- Проверки: e2e **99/99** (+DOM-порядок, порядок в файле, Clear), web 58,
  fmt/clippy; `dist` пересобран.

## Раунд 215 — вернуть элемент очереди в composer

- Кнопка-карандаш в строке очереди убирает элемент и восстанавливает его
  текст, preset, access и вложения в composer (draft обновляется); очередь
  персистится без этого элемента.
- Проверки: e2e **100/100** (+1: edit → composer и очередь уменьшилась),
  web 58, fmt/clippy; `dist` пересобран.

## Раунд 216 — README: пост-паритетные возможности

- §9 перечисляет срезы 200–215 (server-side очередь, поиск/rename/delete,
  экспорт, copy, палитра, черновики, paste) и фиксирует, почему host-сервисы
  отложены; индекс ADR обновлён до 001–047.
- Проверки: docs-only; код и `dist` не менялись.

## Раунд 217 — ревью Standards по 200–216: ADR и чистка

- Независимое ревью `b4d4e6f...HEAD` (ось Standards) нашло устаревший
  ARCHITECTURE §13.2 (`wide` «всегда true», `{wide:true}` у
  `sidebar.session.action`) — обновлено.
- Server-executed очередь — архитектурное решение, зафиксировано в
  [ADR-048](adr/048-server-executed-queue.md) (self-POST вместо рефакторинга
  runner'а, `draining`, `queue`/`turn_started`, границы).
- Мелочи: `plugin_updates` больше не тащит неиспользуемый `enabled`;
  `delete_session` не дублирует `status.set` в обеих ветках.
- Проверки: fmt/clippy, server http 43, web 58; поведение не менялось.

## Раунд 218 — ревью Spec по 200–216: гонки очереди и честность доков

- **Цикл failed-drain:** PUT больше не запускает очередь (только завершение
  turn'а и явный `/queue/drain`). Иначе на read-only рестарте self-POST
  получал 403, элемент возвращался, `queue`-событие заставляло шелл снова PUT —
  и цикл повторялся.
- **Кросс-сессионная гонка:** restore-ответ и `queue`-refresh теперь проверяют
  `current == id` перед записью в глобальный `queue`; `queue`-SSE событие
  сверяет `session_id` со своим потоком. Раньше медленный GET прошлой сессии
  мог подставить её очередь новой и запустить чужой prompt.
- **Self-POST host:** вместо жёсткого `127.0.0.1` — фактический bind
  (`0.0.0.0`→`127.0.0.1`, `::`→`[::1]`, конкретный IPv4/IPv6 как есть), иначе
  `--bind ::1`/LAN-биндинг молча не запускал очередь. Unit-тест
  `self_base_host`.
- **E2E:** восстановлен `Page.reload` в cold-start retry (потерялся при
  правке), чтобы детерминизм действительно проверялся.
- **Доки:** экспорт изображений — «пометка типа», не ссылка; тест обрезки
  `clip_for_export`; счётчики раунда 207 исправлены (посчитан один check).
- **Self-POST теперь покрыт интеграционным тестом:** TCP-listener на случайном
  порту, `/queue/drain` → сервер сам POST'ит turn, в журнале появляются prompt
  и ответ, `queue.json` пуст (http **44**).

## Раунд 219 — TECH-DEBT/PERF-PLAN: perf-план помечен закрытым

- Строка `P1 Perf` в TECH-DEBT описывала работу, уже сделанную в раунде 160
  (summary sidecar v2, metadata-only list, TTL-кэш, `spawn_blocking`,
  `append_batch`/ADR-045). Переведена в Done со ссылкой на замеры.
- PERF-PLAN больше не называется «активным приоритетом».
- Проверки: docs-only; код не менялся.

## Раунд 220 — C3.2: `persist` slot-store через шелл

- Долг `P2 Store-seat draft — plain deep-copy, persist не персистится` закрыт:
  `defineStore({ persist: { key } })` действительно хранит снапшот, а
  `clearPersisted()` его снимает. Решение — [ADR-049](adr/049-slot-store-persistence.md).
- **Рантайм** (`bootstrap.js`): ключ storage = `<key>` или `<key>:<scope>`,
  гидрация асинхронная (кадр с opaque origin своего storage не имеет) и
  уступает локальной мутации, запись debounce'ом 120 мс; без `persist` или без
  адаптера поведение прежнее. Артефакт: `bootstrap.js` 4 216 → 7 397 байт,
  общий артефакт 1 247 542 байта, `checksums.txt` пересчитан.
- **Мост** (`bridge.js`): `window.__DSHR_STORAGE__` (`read`/`write`/`remove`),
  сообщение `store` (`op`/`store_key`/`value`/`id`) в конверте v1.2 и ответ
  `store-result` адресно спрашивающему кадру.
- **Шелл** (`crates/web/src/main.rs`): арм `store`, ключ
  `dshr.store.<plugin>.<key>`, отказ на пустые/длинные/содержащие control-имена,
  лимит значения 64 КиБ, ошибка storage возвращается плагину, а не роняет кадр.
- **Попутно снят устаревший долг-текст:** `sessionStats.llmMs` давно не 0 —
  сервер суммирует латентность шагов из журнала с C5.4b; строка в TECH-DEBT и
  parity-доке исправлена (C5.4b уже была сделана, документация отставала).
- Проверки: web **61** (+3: namespace и лимиты имени, cap значения), bridge
  harness **125** (+3: адаптер, write→read, remove), smoke **99/99**
  (C2-probe: две мутации → свежий handle гидратируется `n === 2` →
  `clearPersisted()` → новый handle пуст), web-e2e **100/100**, cordis 9,
  fmt/clippy, `scripts/check-runtime-assets.sh`, `dist` пересобран.
- Попутная чистка: `cargo fmt --check` на trunk падал на трёх хунках
  `crates/server/tests/http.rs` (дрейф с раунда 218) — файл отформатирован,
  гейт зелёный; http 44.
- Доки: [ADR-049](adr/049-slot-store-persistence.md), TECH-DEBT (строка → Done),
  PLUGINS, LIMITATIONS, DEVELOPMENT, ROADMAP, client-half-parity,
  test-cases (CLI-57).

## Раунд 221 — runtime pack: `.zip` и Windows-пины Node

- Долг `P3 Runtime pack поддерживает только .tar.gz и Unix-симлинки` закрыт:
  `dshr runtime install` принимает и `.zip`, а пин `node@24.21.0` дополнен
  Windows-дистрибутивами.
- **Контейнер по байтам:** `ArchiveKind::detect` (gzip `1f 8b` → `.tar.gz`,
  `PK` → `.zip`), поэтому не имеет значения, как назван файл — локальный архив
  или скачанный по URL. Загрузчик берёт расширение из `NodePackSpec.archive`.
- **Zip-распаковка повторяет правила tar:** `enclosed_name` отсекает абсолютные
  пути и `..`; симлинк (unix-mode в zip) проверяется `link_target_is_safe` и
  отклоняется, если выходит за пак; специальные файлы отклоняются
  (`zip_special_entry`), распакованный объём ≤ 2 ГиБ, дубликаты имён
  перезаписываются, права берутся из `unix_mode` (0o755 при любом `x`).
- **Windows-пины:** `node_pack_spec("windows", "x86_64"|"aarch64")` отдаёт
  `win-x64.zip`/`win-arm64.zip` с sha256 из `SHASUMS256.txt` Node 24.21.0 и
  `bin = node.exe` (в Windows-архиве нет `bin/`); fallback на системный Node
  остаётся, когда пак не поставить.
- **Баг, найденный по пути:** `download_pack` всегда собирал
  `InstallRequest::new` с `bin` по умолчанию (`bin/node`) и игнорировал
  `NodePackSpec.bin` — на Windows-зипе установка падала бы на «archive has no
  executable at bin/node». Теперь `request.bin = spec.bin`, покрыто
  `download_pack_installs_a_zip_pack_with_its_own_bin`.
- Проверки: cordis runtime **26** (+6: zip-пак с раскладкой Windows,
  traversal-отказ, симлинк за пределы пака, классификация special-mode,
  определение контейнера, `download_pack` с собственным `bin`), cli
  `runtime_install_accepts_a_zip_pack`
  (установка `--from *.zip --bin node.exe` и проверка `node.exe` на диске,
  cli-harness 3/3 по фильтру `runtime`), fmt/clippy. Живьём запуск Node на
  Windows не проверялся — нужен Windows-хост (остаётся в LIMITATIONS).
- Доки: TECH-DEBT (строка → Done), PLUGINS (ограничения и `--from`),
  CONFORMANCE (команда), PARITY (строка про Node-runtime).

## Раунд 222 — триаж `@michengai/dsh-skills-manager` (запись не воспроизводится)

- Долг `P2 Падение @michengai/dsh-skills-manager на инициализации бандла`
  закрыт как **не воспроизводимый**; вместо него записан настоящий разрыв —
  отсутствующий сервис `skills`.
- Что проверено на текущем дереве:
  - `dshr plugin npm add @michengai/dsh-skills-manager@1.4.8` — ставится
    (357 пакетов в прогретый home, 395 в чистом; ~4 мин из-за peer-конфликтов
    `@deepseek-ai/cordis`, `@opentelemetry/api`);
  - `dshr serve` + `GET /v1/plugins/status` — `running: true`, tool
    `cordis__@michengai/dsh-skills-manager__create_skill`;
  - `printf 'say ok\n' | dshr prompt` — тот же `create_skill` в списке
    инструментов.
- Падения нет и в тексте бандла: все `Object.assign` в `lib/client.js` зовутся с
  объектом-целью, а client-половина требует только `react` и
  `@deepseek-ai/dsh-client-ui-primitives` — оба даёт общий рантайм.
- **Реальный разрыв:** в `lib/index.js` плагин делает
  `ctx.effect(() => ctx.skills.registerProvider(control => ({name, list, get})))`.
  Сервиса `skills` в sidecar нет (`serviceMap` в `bootstrap.mjs`), поэтому
  `apply` бросает `TypeError`; `ctx.effect` логирует его (`[cordis] effect failed`)
  и глотает, после чего плагин продолжает применяться и регистрирует свой
  инструмент — но внешние skill-провайдеры не появляются. Это тихая
  функциональная дырка, а не краш.
- **Побочное наблюдение:** `scripts/conformance.py` на «холодном» home даёт для
  этого плагина `tools=0`, хотя на прогретом home `dshr prompt` печатает
  `create_skill`; причина не выяснена, набор матрицы (n=11) не менялся.
- Доки: TECH-DEBT (строка → Done; `skills` добавлен в строку отсутствующих
  сервисов с потребителем и контрактом), PLUGINS (матрица сервисов + пояснение),
  CONFORMANCE (раздел «Триаж вне матрицы» с командами). Код не менялся.

## Раунд 223 — C6.1: плагинные skill-провайдеры (`ctx.skills`)

- Долг `P2 Нет сервисов ... skills` закрыт по [ADR-050](adr/050-plugin-skill-providers.md):
  плагин регистрирует провайдера, его навыки видны агенту, тело грузится по
  запросу. `@michengai/dsh-skills-manager@1.4.8` больше не теряет внешние
  skill-провайдеры молча.
- **Sidecar** (`bootstrap.mjs`): `ctx.skills.registerProvider(factory)` (disposer
  возвращается, фабрика вызывается лениво с `control = { invalidate }`) и
  control tool `__dshr_skills` — `{action:"list"}` отдаёт `index`/`name`/
  `description`/`candidate`, `{action:"get", index, candidate}` — тело
  (`body`/`content`/`text`/`markdown`, иначе JSON). Тела не кэшируются, ошибки
  провайдера логируются и не ломают остальные регистрации.
- **Менеджер** (`crates/cordis`): `PluginSkill` + `skill_candidates()`/
  `skill_body()`; provider id — `<plugin>#<index>`, обход идёт по копии
  backend-хендлов, поэтому `.await` не держит lock; упавший sidecar не скрывает
  чужие навыки.
- **Реестр** (`dshr-skills`): `ExternalSkill` + `trait ExternalSkills`, `set_external`
  (одна подмена), `attach_source`; `catalog()`/`listing()` отдают файловые навыки,
  затем внешние — файл выигрывает при совпадении имени; `skill` без `name`
  печатает список, промах по файлам уходит в источник, `is_empty()` учитывает
  pending-источник.
- **Мост** (`crates/server/src/skills_bridge.rs`): `SidecarSkills` (late-bound,
  т.к. tool регистрируется до фильтрации serving-таблицы) и
  `refresh_plugin_skills`; `serve` привязывает источник после `manager.sync`,
  обновляет один раз и далее на каждое `PluginEvent` (дебаунс — дренаж канала).
- Проверки: skills **8** (+4: каталог/затенение, список и загрузка из плагина,
  отсутствие источника, pending-источник), cordis lib **45**, sidecar **10**
  (+1: `__dshr_skills` list/get/unknown-index против живого плагина), manager
  **10** (+1: namespacing `<plugin>#<index>`, тело, остановка плагина),
  server lib **11** (+3: пустой менеджер, unattached источник, очистка при
  уходе плагинов), http 44, smoke 99/99, fmt/clippy. `dist` не менялся — UI
  не тронут.
- Доки: [ADR-050](adr/050-plugin-skill-providers.md) (Accepted), TECH-DEBT
  (строка про `skills` → в «Закрыто»), PLUGINS (матрица сервисов).

## Раунд 224 — C5.6a: `Config` плагина как settings-namespace

- Долг `P2 settings-движка нет` сдвинут: плагинный конфиг больше не живёт
  отдельно от настроек. Появилось:
  - **namespace из пакета**: после импорта модуля `Config` (named export) или
    `config` регистрируется как settings-namespace с id = `name` из
    `package.json` (fallback — имя каталога);
  - **слои доезжают до плагина**: `apply(ctx, config)` получает разрешённое
    значение (defaults схемы → base → user-секция `settings.json`), а не только
    дефолты схемы; при отсутствии схемы поведение прежнее
    (`resolvePluginConfig`);
  - **`configure({auto})`** больше не заглушка: политика авто-страницы
    записывается (`autoGenerate` в `describe()`), повторный `configure` на том же
    инстансе отклоняется, disposer снимает политику; `applies` остаётся `live`;
  - **починен латентный баг загрузки**: `require` (createRequire) создавался
    ниже первого синхронного чтения документа, ошибка глоталась `try/catch`, и
    `<home>/cordis/settings.json` на каждом старте читался как пустой —
    настройки переживали запись, но не перезапуск. Теперь `require` объявлен до
    загрузки; pre-seeded `level: debug` действительно доезжает до плагина.
- Проверки: sidecar **11** (+1: `plugin_config_is_a_settings_namespace` —
  namespace, слои, `autoGenerate:false`, отказ второго `configure`), cordis lib
  45, manager 10, server 11, skills 8, http 44, smoke 99/99, fmt/clippy.
  `dist` не менялся.
- Границы C5.6 (остаток записан в TECH-DEBT): legacy-импорт `settings.yaml`,
  redaction секретов в `describe()`, генерация страниц форм, миграции схем.

## Раунд 225 — npm-резолвер: `workspace:`/`link:` спеки в опубликованном пакете

- Долг `P2 Conformance: dsh-plugin-market` закрыт по факту установки:
  `dshr plugin npm add dsh-plugin-market@1.3.0` завершается успехом (15
  пакетов), а под `serve` host-половина регистрирует маршруты
  `/plugin-market/{config,packages,curated,client.js}`.
- Причина прежнего отказа — испорченный апстрим-манифест:
  `dependencies` опубликованного пакета содержат `@deepseek-ai/cordis:
  "workspace:^"` и `@deepseek-ai/schemastery: "link:..\..\vendor\schemastery"`.
  npm на таких спеках падает; из registry ни workspace, ни vendor-каталога нет.
- Правило резолвера (осознанно терпимое, не молчаливое): в зависимостях
  *опубликованного* пакета `workspace:*`/`^`/`~` и `workspace:` без диапазона,
  а также `link:`/`file:`/`portal:` переписываются в registry-latest
  (`Requirement::Tag("latest")`) и сопровождаются WARN с именем и спекой;
  `workspace:<range>` сохраняет диапазон; `npm:`-алиасы и git-URL остаются
  `Invalid` — у них другое значение, а не потерянное место.
- Проверки: `dshr-npm` **+3** unit-теста (workspace-спеки, path-спеки,
  обычные спеки не тронуты), живая установка market (15 пакетов,
  `@deepseek-ai/cordis@4.1.0`, `@deepseek-ai/schemastery@3.19.0`),
  `serve` + `/v1/plugins/status` (running, маршруты), conformance для market
  (`install_code 0`, `mount_code 0`), fmt/clippy, smoke 99/99.
- Доки: CONFORMANCE (строка матрицы и вывод), TECH-DEBT (строка).

## Раунд 226 — P3: мелкая дубликация после ревью 200

- Долг `P3 UI/тесты: мелкая дубликация` закрыт по всем трём пунктам.
- **Общий источник типов вложений:** новый `crates/attachment` (`dshr-attachment`,
  без зависимостей, компилируется и нативно, и в wasm) знает `is_image`,
  `is_pdf`, `is_text`, `accepted`, `kind_label`. Сервер зовёт `is_text`
  (`fn is_text_attachment` удалён), web-шелл — `accepted`/`kind_label`
  (`attachment_accepted`/`attachment_kind` удалены вместе с их тестами, тесты
  переехали в крейт и остались те же + граничные). Web-специфика «pdf без
  media-type принимается» живёт в `accepted` и покрыта тестом.
- **`scripts/web-e2e.py`:** восемь инлайн-блоков «найти пункт меню и кликнуть»
  свернуты в `choose_menu_option(smoke, dt, selector, label, prelude=...)`;
  `prelude` держит ввод текста и клик по чипу в том же скрипте, потому что меню
  пересобирается при открытии. Заодно харнесс стал строгим: отсутствующий пункт
  бросает ошибку (раньше молчаливый `return false` оставлял UI в чужом режиме —
  именно этот флак всплыл при первом прогоне: чип оставался в Plan, turn уходил
  в plan mode, bash получал отказ и диалог approval не появлялся), а проверка
  чипа теперь ждёт перерисовку (`wait_until`), а не читает текст в том же тике.
- **`apply_health`/`dispatch_turn`:** вместо 9–10 позиционных сигналов —
  `HealthSignals` (строится один раз рядом с сигналами, три call-site'а
  передают одно значение) и `TurnSubmission` + `TurnSignals` (один call-site,
  литералы с именами полей). Поведение не менялось.
- Проверки: `dshr-attachment` **4**, web **59** (было 61: два теста переехали),
  server 11, web-e2e **100/100**, fmt/clippy; `dist` пересобран и проверен
  прогоном e2e против финальной сборки.

## Раунд 227 — P3: chat-rendering вынесен из `main.rs`

- Первый срез долга `P3 UI: view-компоненты shell в main.rs`: новые
  `crates/web/src/ui/chat_node.rs` (547 строк) и `main.rs` 7092 → **6486** строк.
- Переехали: `ChatNodeRow`, `ChatTurnTail`, `ToolCallCard`, `ToolCallList`,
  `ChatReasoning`, `ChatImages`, `ChatNodeRenderer` с `chat_node_renderer`/
  `is_core_chat_kind`/`CORE_RENDERER_PRIORITY`, `chat_node_owner`,
  `copy_node_text` и тесты выборов рендерера (`renderer_tests`).
- Компоненты уже читали снапшот из `expect_context::<UiState>()` и принимали
  только `index`/`turn`, поэтому вынос — перемещение кода: ни классы, ни
  `data-*`, ни имена слотов (`conversation.chat.node`, `chat.turnTail`,
  `chat.assistant-actions`, `message.action`) не менялись. Видимость:
  `UiState`/`ClientSlot`/`SlotRegion`/`slot_token` стали `pub(crate)`.
- Попутно снят дубль импортов в шапке `main.rs` (`ToolCallView` теперь нужен
  только основному модулю, `diff_line_class`/`Markdown` — новому).
- Проверки: web **59** (тесты рендерера едут с модулем), web-e2e **100/100**
  против пересобранного `dist`, `cargo check --tests` без предупреждений;
  `main.rs` по-прежнему проходит корневой `fmt`-гейт (crates/web вне workspace,
  дрейф в 31 хунке остаётся прежним и не в этом модуле).
- Остаток долга записан в TECH-DEBT: composer, settings-секции, plugin-панели,
  слот-фреймы, `UiState`.

## Раунд 228 — P3: слот-фреймы вынесены из `main.rs`

- Второй срез долга `P3 UI: view-компоненты shell в main.rs`: новый
  `crates/web/src/ui/slots.rs` (1156 строк), `main.rs` 6486 → **5346** строк.
- Переехали: `ClientSlot`, `SlotAnchor`, `ChainInstance`, `UiState`;
  token- и id-хелперы (`encode`, `token_hash`, `sanitize_id`, `frame_dom_id`,
  `registry_token`, `slot_token`, `frame_for_token`); чтение кадрового
  протокола (`field_of`, `number_of`, `read_anchor`, `read_strings`,
  `read_slots`); ответы моста (`post_message`, `post_to_token`,
  `post_action_result`, `post_config_snapshot`, `post_store_result`,
  `store_*`); host-state (`host_wide`, `push_theme_all`, `push_host_state_all`);
  `apply_frame_height`; компоненты `SlotFrame`, `NestedSeat`, `ChainHost`,
  `SlotRegion`, `RegistryFrames`, `PanelRegion`; `apply_clients`,
  `refresh_plugin_views`, `registry_order`, `child_slot_keys`,
  `chain_candidates`.
- Правило то же: только перемещение. Имена слотов, классы, `data-*`-атрибуты и
  frame-токены не менялись; `main.rs` подключает модуль через `use ui::slots::*`,
  `chat_node.rs` импортирует `UiState`/`SlotRegion`/`slot_token` из нового модуля.
  Пришлось открыть `pub(crate)` поля `ClientSlot`/`SlotAnchor`/`ChainInstance`/
  `UiState` (раньше они были видны всему крейту как приватные поля корневого
  модуля) — это единственная правка видимости.
- Проверки: web **59**, web-e2e **100/100** против пересобранного `dist`,
  `cargo check --tests` без предупреждений; корневой `fmt` зелёный.
- Остаток долга: composer, settings-секции, plugin-панели, `App`-цикл;
  `UiState` пока в `slots.rs` (кандидат на отдельный `ui/state.rs`).

## Раунд 229 — P3: DTO и режимы composer'а вынесены из `main.rs`

- Третий срез долга `P3 UI: view-компоненты shell в main.rs`: `main.rs`
  5346 → **4791** строк.
- **`crates/web/src/ui/api.rs` (405 строк)** — весь request/response-слой и
  мелкие view-модели: `SessionSummary`/`SessionsResponse`, `UsageView` с
  `format_tokens`, `Message`/`ToolInfo`, `HealthResponse`/`AccountInfo`/
  `UiConfigResponse`, плагинные (`InstalledPlugin`, `PluginUpdate*`, `UpdateState`
  с `update_state`, рейтинги/отзывы), `ClientHalfInfo`/`ClientsResponse`/
  `LivePlugin`/`PluginStatusResponse`, `SessionHeader`, `FilePreview`,
  `ApprovalInfo`, `QuestionInfo`. Поля стали `pub(crate)`, потому что модули
  крейта читают друг друга.
- **`crates/web/src/ui/modes.rs` (165 строк)** — таблицы `PresetOption`/
  `AccessOption` с `preset_options`/`preset_label`/`preset_role`/`preset_icon`,
  `access_label`/`access_available`, `initial_preset`/`initial_access`/
  `store_access`, `sends_on_enter`, `or_dash`, `enabled_by_default`,
  `coding_preset` (последние два — дефолты serde у DTO).
- `apply_health` сознательно остался в `main.rs`: это шелл-логика (reply →
  сигналы), а не данные; `api.rs` — чистые данные, без `leptos`.
- Проверки: web **59**, web-e2e **100/100** против пересобранного `dist`,
  `cargo check --tests` без предупреждений, корневой fmt зелёный.

## Раунд 230 — P3: сетевой слой и проекция событий вынесены из `main.rs`

- Четвёртый срез долга `P3 UI: view-компоненты shell в main.rs`: `main.rs`
  4791 → **3910** строк.
- **`crates/web/src/ui/net.rs` (304 строки)** — всё, что ходит по сети и в
  хранилище: типы SSE-листенеров и `thread_local`-слоты (`PANEL_LISTENER`
  теперь `pub(crate)`, `SOURCE`/`SESSION_FEED` внутри модуля), `close_events`,
  `initial_token`, `merge_session_summary`/`parse_session_feed`/
  `connect_session_feed`, `events_url`, черновики (`DRAFT_PREFIX`, `load_draft`/
  `save_draft`/`clear_draft`), `stored_token`/`store_token` и HTTP-обёртки
  (`with_auth`, `get_json`, `post_json`, `put_json`, `patch_json`,
  `delete_request`).
- **`crates/web/src/ui/events.rs` (608 строк)** — проекция событий и модели
  composer'а: `current_turn`, `push_text`, `running_assistant`,
  `push_tool_start`/`push_tool_end`, `connect_events` (SSE чата), `UiAttachment`
  с `attachment_previews`/`read_attachment_files`, очередь
  (`QueuedTurn`, `SessionQueueResponse`, `queued_turn_value`/
  `queued_turn_from_value`), `TodoItemView`/`current_todos`,
  `TurnSubmission`/`TurnSignals`/`dispatch_turn`.
- Импорты между модулями: `slots.rs` берёт `get_json` из `net`, `events.rs` —
  `events_url`/`post_json`/`SOURCE` из `net`, таблицы режимов из `modes` и DTO
  из `api`. `dock_tests` в `main.rs` подключают `ToolCallView` явно (раньше он
  приходил из корневого пространства имён).
- Проверки: web **59**, web-e2e **100/100** против пересобранного `dist`,
  `cargo check --tests` без предупреждений, корневой fmt зелёный.

## Раунд 231 — P3: `UiState`, health и `PackageCard` — по модулям

- Пятый (завершающий структурный) срез долга `P3 UI: view-компоненты shell в
  main.rs`: `main.rs` 3910 → **3806** строк.
- **`ui/state.rs` (34)** — `UiState` вынесен из `slots.rs`: теперь состояние
  шелла отдельно от слот-механики. `slots.rs` и `chat_node.rs` импортируют его
  из нового модуля (поля остались `pub(crate)`).
- **`ui/health.rs` (82)** — `HealthSignals` + `apply_health` переехали из корня
  в свой модуль с явными зависимостями (`AccountInfo`/`HealthResponse` из
  `api`, `PRESET_OPTIONS`/`access_available` из `modes`).
- **`ui/plugins.rs` (42)** — `PackageCard` (карточка каталога) с `PackageHit` и
  `Icon`; заодно восстановлен `#[component]` у `App`, который съехал при вырезании
  соседнего блока.
- `main.rs` теперь — `main()`, `App` и `session_matches` плюс тесты; всё
  остальное живёт в `ui/*`.
- Проверки: web **59**, web-e2e **100/100** против пересобранного `dist`,
  `cargo check --tests` без предупреждений, корневой fmt зелёный.
- Следующий шаг по этому долгу — уже не перемещение, а разбиение `view!`-дерева
  `App` на компоненты с props (сайдбар, чат, composer, settings/plugin-диалоги);
  это отдельный срез с e2e-контролем.

## Раунд 232 — C5.6b: redaction секретов в settings-дескрипторе

- Долг C5.6 (конфигурационный движок) продвинут: `describe()` больше не отдаёт
  значения полей с `role('secret')`.
- Портирован reference `@deepseek-ai/dsh-settings/src/redact.ts` (sidecar,
  `bootstrap.mjs`): обход живой schemastery-ноды (`object`/`dict`/`array`/
  `union`/`intersect`/`transform`, `meta.role === "secret"`), вырезание поля из
  `value`, `base` и `user`, плюс запись позиций `secrets: [{path, set}]` с
  дедупликацией путей (поле «известно, даже если пусто»).
- `describe()` теперь отдаёт `{ns, autoGenerate, schema, value, secrets, base,
  user, revision, applies}` — форма может рисовать write-only input, никогда не
  получая секрет.
- Проверки: sidecar **12** (+1: `settings_descriptors_redact_secret_fields` —
  живой плагин с `Config`-схемой и `api_key`; секрет отсутствует в выводе
  тула, `secrets[0]` = `{path:["api_key"], set:true}`, `user` тоже очищен),
  cordis 45, manager 10, server 11, skills 8, smoke 99/99, fmt/clippy.
- Остаток C5.6: legacy-импорт `settings.yaml`, генерация страниц форм,
  миграции схем.

## Раунд 233 — P3: список сессий вынесен из `App` в `ui/sidebar.rs`

- Начало разбиения `view!`-дерева `App`: `main.rs` 3806 → **3747** строк,
  новый `crates/web/src/ui/sidebar.rs` (97 строк).
- Вынесен блок `<For>` со списком сессий: группировка по дням, строка сессии,
  кнопки rename/delete, слот `sidebar.session.action` с `owner_props`
  `{wide:true|false}`. Классы, ключи (`(id, title)`, чтобы rename
  перерисовывал строку) и occurrence'ы не менялись.
- Приём, который снял прошлую сложность: список — **обычная функция**
  `session_list(visible, sessions, current, wide, open, rename, delete) ->
  impl IntoView`, а не `#[component]`. Замыкания `open_session`/
  `rename_session`/`delete_session` захватывают только сигналы, поэтому они
  `Copy`; понадобились лишь бounds `Copy + Send + Sync + 'static` — конверсия в
  `Callback` не нужна. Вызов в `view!` — выражение `{session_list(...)}`.
- Проверки: web **59**, web-e2e **100/100** против пересобранного `dist`,
  `cargo check` без предупреждений, корневой fmt зелёный.
- Остаток: шапка/поиск/действия сайдбара, чат-скролл, composer, settings- и
  plugin-диалоги.

## Раунд 234 — P3: шапка сайдбара вынесена из `App`

- Продолжение разбиения `App`: `main.rs` 3747 → **3723** строки, `ui/sidebar.rs`
  147 строк. `main.rs` по-прежнему держит только `App` и `session_matches`.
- Вынесены `<header class="sidebar-head">` (слот `shell.leading`, toggle,
  бренд, Settings, Theme), кнопка `sidebar-new` и блок поиска сессий с
  кнопкой-крестиком. Инлайн-обработчики стали `open_settings`/`toggle_theme`
  (`Copy`-замыкания в `App`), поиск — параметр `query`.
- Сигнатура: `sidebar_head(query, toggle, open_settings, toggle_theme,
  new_session) -> impl IntoView`; все действия — `Copy + Send + Sync`,
  поэтому `view!`-детям не нужны `Callback`.
- Проверки: web **59**, web-e2e **100/100** против пересобранного `dist`,
  `cargo check` без предупреждений, корневой fmt зелёный.
- Остаток: экшены/статус/resize сайдбара, чат-скролл, composer, диалоги
  настроек и плагинов.

## Раунд 235 — P3: хвост сайдбара вынесен из `App`

- Разбиение `App` продолжается: `main.rs` 3723 → **3702** строки,
  `ui/sidebar.rs` 198 строк.
- Вынесены `<SlotRegion region="sidebar.footer" />`, блок `sidebar-actions`
  (кнопка Plugins и ссылка Export с `download`), `sidebar-status`
  (строки `#status` и `#version`) и `sidebar-resize` с `pointerdown`-хэндлером.
  `</aside>` и кнопка `sidebar-drawer-toggle` остаются в шелле, потому что
  закрывающий тег нельзя отдать отдельным `view!`.
- Сигнатура: `sidebar_tail(current, token, status, version, sidebar_width,
  resize_start_x, resize_start_width, resizing, open_plugins)` — девять
  параметров, все `Copy` (сигналы и замыкание), поэтому `Callback` не нужен.
- Проверки: web **59**, web-e2e **100/100** против пересобранного `dist`,
  `cargo check` без предупреждений, корневой fmt зелёный.
- Остаток: чат-скролл (лента, «Load older», turn-tail), composer, диалоги
  Settings/Plugins, `session_matches`.

## Раунд 236 — P3: чат-лента вынесена из `App`

- Разбиение `App` продолжается: `main.rs` 3702 → **3664** строки, новый
  `crates/web/src/ui/chat_feed.rs` (62 строки).
- В `ui/chat.rs` появился `ChatRow` (session, index, key, turn, seq,
  message_id, tail) — строка ленты вместо безымянного 7-кортежа; `node_rows`
  в `App` собирает `Vec<ChatRow>`.
- `chat_feed(rows, current, at_bottom)` рендерит `#messages`: `on:scroll`
  (пересчёт `at_bottom` по дистанции до низа), пустой hero, слот `chat.flow`,
  `<For>` по строкам с `ChatNodeRow`/`ChatTurnTail`; ключ — `(session, key)`,
  чтобы смена сессии перемонтировала ленту. Классы, селекторы и слоты не
  менялись.
- Проверки: web **59**, web-e2e **100/100** против пересобранного `dist`,
  `cargo check` без предупреждений, корневой fmt зелёный.
- Остаток: composer, queue-dock, диалоги Settings/Plugins, `session_matches`.

## Раунд 237 — P3: queue-dock вынесен из `App`

- Разбиение `App` продолжается: `main.rs` 3664 → **3559** строк, новый
  `crates/web/src/ui/queue_dock.rs` (141 строка).
- В модуль ушёл блок очереди над composer'ом: заголовок с `Clear`, список
  `<li data-queue-id>` с режимом/превью/счётчиками вложений и кнопками
  ↑/↓/edit/remove. Логика осталась той же — док получает сигналы
  (`queue`, `current`, `prompt`, `preset`, `access`, `attachments`,
  `attachment_note`) и мутирует их на месте, поэтому `Callback`-обёртки и
  переписывание обработчиков не понадобились.
- Проверки: web **59**, web-e2e **100/100** против пересобранного `dist`
  (в e2e очередь проверяется отдельно: send/queue, edit вернёт текст в
  composer), `cargo check` без предупреждений, корневой fmt зелёный.
- Остаток: composer (форма, вложения, чипы, отправка), todo-dock, диалоги
  Settings/Plugins, `session_matches`.

## Раунд 238 — P3: composer вынесен из `App` (долг закрыт)

- Последний срез разбиения `App`: `main.rs` 3559 → **3164** строки, новый
  `crates/web/src/ui/composer.rs` (482 строки).
- В модуль ушла вся форма composer'а: textarea с автоувеличением и
  Enter-семантикой, полоса вложений с чипами и drag&drop, file-input, меню
  режима (слэш-поиск + клавиатура) и доступа (включая full-access
  подтверждение), селектор модели, счётчик контекста, кнопки Send/Queue и
  Cancel, слоты `composer.actions`/`composer.chain`.
- Модуль получает 20 сигналов (`prompt`, `attachments`, `attachment_note`,
  `attachment_next_id`, `busy`, `preset`, `access`, `preset_menu_open`,
  `access_menu_open`, `preset_index`, `server_access`, `full_access_confirm`,
  `full_access_ack`, `visible_presets`, `slash_query`, `providers`,
  `enter_to_send`, `active_model`, `token`, `status`, `usage`,
  `context_window`) и три `Copy`-замыкания (`show_preset_menu`, `send`,
  `cancel`, `save_permission`). Обработчики не переписывались — это тот же код
  с теми же классами и `data-*`.
- Долг `P3 UI: view-компоненты shell в main.rs` **закрыт**: `main.rs`
  7092 → 3164 строки (−55%), в нём остались `main()`, композиция `App`,
  `session_matches` и тесты.
- Проверки: web **59**, web-e2e **100/100** против пересобранного `dist`,
  `cargo check` без предупреждений, корневой fmt зелёный.

## Раунд 239 — C5.6c: сгенерированные страницы настроек плагинов

- Долг «генерация страниц форм» из C5.6 закрыт вертикальным срезом:
  - **sidecar**: control-tool `__dshr_settings` — `list` отдаёт те же
    `describe()`-дескрипторы (schema/`value`/`secrets`/`revision`/`applies`),
    `update` принимает `ns`, `patch` и `expectedRevision`; устаревшая ревизия
    возвращает `{code:"revision", revision}`, неизвестное пространство имён —
    `{code:"missing"}`. Секреты в дескриптор не попадают (redaction раунда 232),
    поэтому пустое поле «не перетёрло» сохранённый секрет: он просто не входит
    в патч.
  - **manager**: `CordisManager::settings_namespaces` (обходит все запущенные
    sidecar, сортирует plugin → ns, сломанный плагин ничего не скрывает) и
    `update_settings` с `SettingsError` (`UnknownPlugin`/`UnknownNamespace`/
    `Revision`/`Rejected`/`Transport`).
  - **server**: `GET /v1/plugin-settings` и `POST /v1/plugin-settings`
    (auth как у `/v1`, `409` с текущей ревизией, `404` на неизвестные имена,
    `400` на отклонённое значение, `502` на сбой моста).
  - **web**: `crates/web/src/ui/plugin_settings.rs`, вкладка Settings →
    Built-in plugins. Разбирает schemastery `{uid, refs}` (и plain JSON schema)
    в дерево полей (string/number/boolean/union-const; вложенное — JSON-текст),
    рисует secret-поля write-only, отправляет только изменённые поля с
    ревизией, показывает «Nothing to save», `409` → «refresh and retry».
    Секрет внутри JSON-группы сопровождается предупреждением, потому что правка
    группы заменяет его целиком.
- Попутно исправлена идентичность плагина из подкаталога: sidecar получает
  `DSHR_CORDIS_PACKAGE_DIR` (`CordisPluginSpec::package_dir`), поэтому
  `Config`-namespace берётся из `package.json` самого пакета, а не из
  basename рабочего каталога (для `entry: nested/plugin.mjs`).
- Проверки: sidecar **14** (+2: list/update/409 и имя пакета из подкаталога),
  `plugins_live` **20** (+1: дескриптор, update, 409, 404, auth), web **65**
  (+6: refs-граф, plain schema, write-only secret, changed-only patch,
  malformed number/JSON, wire-shape), web-e2e **102/102** (+2: страница
  рисует поля схемы и сохранённое значение доезжает до `settings.json`),
  workspace `cargo test` зелёный, fmt/clippy, `dist` пересобран
  (`trunk build --release`).
- Остаток C5.6: legacy-импорт `settings.yaml` и миграции схем.

## Раунд 240 — Anneal: граница функционального контракта

- Прогнан закреплённый Anneal-lane на x86-64 Linux VM
  (`cargo-anneal 0.2.0-alpha.16`, toolchain `19cba5…`): receipt снова
  `selected: 1/59 required crate bodies`, теорема
  `Trusted.MirSemantics.UnitTheorem`, `axioms=[propext]`, 0 `sorry`,
  warning `[anti-vacuity: trivial_property]`. То есть baseline воспроизводится,
  а долг `Specs.property = True` остаётся.
- Попытка закрыть этот долг упёрлась в две реальные границы, обе зафиксированы
  вместо ослабления спеки:
  1. **`decide_code` не становится Anneal-юнитом.** Inlining скалярного guard
     (`tool > TOOL_ASK_USER` вместо вызова) убирает call-препятствие, но
     `AutoProve.autoVerifyAcyclic` для `decide_code` не сводится к `true`
     (`rfl` в `Proof.lean` падает на `autoVerifyAcyclic … = true`). Правка
     откатана, `read_only_allowed_code` остаётся единственным юнитом.
  2. **Постусловие guard требует ручного вывода.** По шаблону
     `tests/corpora/scalar_specs/annotated_id` (google/anneal) собран
     `Executes`-вывод по шагам (storage-live, copy аргумента, `Le`, return);
     запись `u8`/`bool` идёт через `write_i8`/`write_bool` с
     `checkVal_int_iff`/`checkVal_bool_iff`, но шаг сравнения не нормализуется
     наивным `unfold evalStep`/`change` — в цели остаётся большой `match` на
     `activeFrameBody`/`mkState`, который `rfl` не сводит. Нужны
     inversion-леммы `Reflection.lean` или явные `change`/`rw` на каждый шаг
     (`multi_u32_add`), а не `AutoProve`. Эксперимент откатан; `formal/*` и
     `crates/kernels` не изменились.
- Попутная операционная находка: dev-сборка `cargo-anneal 0.0.0-dev`
  генерирует `Expected.claim` в терминах `UnitTheoremV2`/`CrateV2` и отклоняет
  v1-`Spec.lean` на spec-preflight; для этого репозитория обязателен pinned
  alpha.16.
- Документация: `TECH-DEBT` (P2-строка с границей и следующим шагом),
  `docs/formal/AUDIT.md` (F9 и уточнение раздела 5), ADR-051 (попытка и
  сохранение долга), `formal/anneal/README.md` (конкретный следующий шаг +
  предупреждение о dev-сборке).
- Проверки: Anneal-receipt воспроизведён; код и формальные файлы не менялись;
  Rust-гейты не затронуты.

## Раунд 241 — реестр техдолга разобран по разделам

- Цель раунда — сделать `docs/TECH-DEBT.md` честным: «Открыто» больше не
  смешивает живые долги с уже закрытыми. Реестр разделён на:
  - **Закрыто** — 58 кратких записей (как было), плюс новый раздел
    **Закрыто (детальные записи)** на 20 строк: 17 Done-строк, перенесённых из
    «Открыто», и 2 двухколоночные записи (`skills` и `Config`), которые первый
    проход потерял из-за формата в 2 колонки — восстановлены с пометкой Done;
  - **Открыто** — 6 живых P2: projections thread history, C5.6-остаток
    (`settings.yaml`/миграции), Anneal-постусловие, config-engine semantics,
    CSP `unsafe-eval` opt-in, PDF/`ttf-parser`;
  - **C-full — решение владельца (ADR-041/042)** — 9 строк, переоформленных
    как осознанная граница (design-system, SlotMap, host-сервисы, C1-routes,
    React pin и т.д.);
  - **Deferred / Won't fix / принятые компромиссы** — 6 строк (NSIS, Windows
    sandbox, notarization, центральные отзывы, CSP opt-in-кадров, `external`).
- Заодно помечены `Done` три строки, которые описывали закрытую работу, но
  несли живой приоритет (`Owner props`/C4.2, `Conformance: market`,
  `UI main.rs`/227–238); у C-full-строки убран вводящий в заблуждение
  приоритет «C5 закрыта».
- Кода не касались; проверка — повторный парсинг реестра: все 40 строк
  прежнего «Открыто» присутствуют ровно по одному разу, таблицы валидны,
  в «Открыто» не осталось Done/Deferred/C-full.

## Раунд 242 — C5.6d: legacy-импорт `settings.yaml`

- Новый модуль `crates/cordis/src/settings_import.rs` конвертирует
  `<home>/cordis/settings.yaml` в `settings.json` **до** старта sidecar
  (`connect` вызывается и `CordisManager`, и one-shot командами, поэтому одного
  хука достаточно):
  - YAML 1.2 через `yaml-rust2`; вложенные scalars/arrays/null/real,
    якоря разрешаются лоадером; нестроковые ключи и неразрешённые `Alias` —
    явная ошибка;
  - запись атомарная (`.part` + rename), на Unix 0600; исходный YAML
    переименовывается в `settings.yaml.imported` (с уникальным суффиксом, если
    имя занято), поэтому повторный старт видит `Nothing`;
  - существующий `settings.json` всегда выигрывает и YAML не трогается;
  - битый YAML логируется (`tracing::warn`) и не блокирует плагины.
- Зависимость `yaml-rust2 0.13.2` (pure Rust, MIT/Apache-2.0). `cargo deny`
  попутно поймал yanked `serde 1.0.229` (был в lock до раунда): обновлён до
  `1.0.230`, advisories снова зелёные.
- Проверки: cordis lib **49** (+4: nested/arrays/null, JSON-wins, broken YAML,
  anchors/sequence), sidecar **15** (+1: YAML-слой доезжает до `Config`
  плагина, `settings.json` создан, `settings.yaml.imported` на месте),
  `cargo test -p dshr-cordis` 49+1+11+15, clippy/fmt, `cargo deny check`.
- Реестр: C5.6d — Done; открытый C5.6-остаток теперь только миграции схем.

## Раунд 243 — C5.6 закрыт, configForms scoped-entry исправлен

- **Reference-проверка «миграций схем».** Сверился с DSH-пакетами:
  `@deepseek-ai/dsh-settings` 0.0.1-rc.1 (seam `register/describe/update/
  replace/mutate`, без версии/миграций), `dsh-settings-file` 0.0.1-rc.3
  (raw-секции в одном YAML/JSON, комментарии, atomic write, **без** API
  миграций) и `dsh-config-editor` 0.1.7-alpha.1 (profile patches, миграций
  нет). `grep -i migrat` по всем трём — пусто. ADR-042 при этом прямо
  относит «семантику конфигурационного движка DSH (схемы, слои, миграции)» к
  сознательно вынесенному за C5 и помечает **не долгом**. Поэтому строка
  C5.6/`pluginManager` закрыта как Done: C5.6a/c/d плюс C5.5 — сделано;
  оставшаяся parity-часть переоформлена в C-full (ADR-042), а не оставлена
  «вечным P2».
- **Найден и исправлен реальный дефект configForms (C5.6b):** sidecar писал
  файл под `encodeURIComponent(entry)`, а сервер принимал только
  `[A-Za-z0-9._:-]`, поэтому scoped id (`@scope/name`) не адресовался из
  web-relay. Теперь обе стороны используют один percent-encoder
  (`config_form_file_name`, `encode_path_segment` в web), whitespace/control
  отклоняются, `@scope/name` → `%40scope%2Fname.json`; тест
  `config_forms_address_scoped_entries` проверяет GET/POST и файл на диске.
  Остаток строки C5.6b — два писателя (sidecar напрямую и server relay) без
  общего lock; записан в TECH-DEBT.
- Проверки: server `http` config-form тесты 3/3 (+1), web 65, `cargo check`
  server/web, dist пересобран; полный workspace/clippy/fmt — перед коммитом.


## Раунд 244 — projections/thread-модель переоформлены в C-full

- Строка «Мост `sessions`/`sessionProjections` — проекции упрощены, истории
  тредов нет» проверена по reference, а не по памяти:
  - ADR-042 прямо выносит thread-модель DSH за C5: «thread-модель DSH —
    субагентские сессии самостоятельны»; это сознательная граница, не долг;
  - `@deepseek-ai/dsh-session-turn-outline` 0.1.2-alpha.3 — projection unit
    (`turnOutline`) над реестром `sessionProjections` DSH; у dshr мост отдаёт
    синтетические `sessionStats`/`tokenUsage` из метаданных и usage-событий,
    а содержимое сообщений/промпты намеренно не покидают сервер;
  - живой RPC/стриминг проекций — часть C1-остатков (C-full).
- Итог: строка ушла из «Открыто» в C-full с обоснованием и ссылкой на
  reference-пакет; локального P2 в ней не осталось. «Открыто» теперь 4:
  Anneal-постусловие, configForms-два-писателя, CSP `unsafe-eval` opt-in, PDF.
- Кода не касались; проверка — повторный парсинг реестра (4 открытых строки,
  C-full 11, дублей нет).

## Раунд 245 — C5.6b: один lock на два писателя configForms

- Server (`mutate_config_form`) и sidecar host-половина пишут один документ,
  поэтому read-modify-write сериализован общим `<file>.lock`:
  - сервер: `ConfigFormLock` через `create_new` + pid, ожидание до 2 с, затем
    `503`; каталог создаётся до захвата (иначе первый POST падал `500`);
  - sidecar: тот же sentinel, бюджет `DSHR_CONFIG_FORM_LOCK_MS` (по умолчанию
    2 с, в тестах 50 мс), при занятом lock mutate возвращает `false`, а не
    пишет поверх;
  - sidecar перед mutate **перечитывает** документ с диска и сверяет
    `expectedRevision` с реальной ревизией, поэтому внешняя запись
    host-половины не теряется; запись атомарная (`tmp-<pid>` + rename).
- Починен тип ревизии: sidecar писал `revision` строкой, а сервер читал только
  `u64` (после sidecar-записи fence сбрасывался в 0). Теперь sidecar пишет
  число, сервер принимает и число, и старую строку — существующие документы
  сохраняют ревизию.
- Проверки: server `config_forms_*` **4** (+`config_forms_wait_for_the_writer_lock`:
  мутация ждёт lock и завершается после освобождения), sidecar **16**
  (+`config_forms_adopt_external_writes_and_share_the_lock`: stale fence,
  adopt внешнего значения, общий lock), web 65, workspace/clippy/fmt.
- Реестр: строка C5.6b закрыта; «Открыто» — 3 (Anneal, CSP, PDF).

## Раунд 246 — CSP `unsafe-eval` как opt-in, не по умолчанию

- `ServerConfig.allow_unsafe_eval` + CLI `--allow-unsafe-eval` (default
  `false`): флаг добавляет `'unsafe-eval'` только в `script-src` **plugin-кадра**
  (`client_host_csp` для inline и `asset_host_csp` для assets), shell не
  затрагивается. При включении `serve` печатает предупреждение; публичный
  `/v1/health` отдаёт `unsafe_eval`, чтобы ослабление было видно в аудите.
- Регистр флага — явный: 20 литералов `ServerConfig` в тестах/CLI обновлены;
  `--allow-unsafe-eval` без значения не влияет на поведение.
- Проверки: `plugin_frame_unsafe_eval_is_opt_in` — default CSP без
  `unsafe-eval` и `health=false`; с флагом — `script-src 'unsafe-inline' blob:
  'unsafe-eval'` и `health=true`; server unit-тест asset CSP обновлён.
- `@michengai/dsh-archive-manager` теперь можно запустить флагом (в conformance
  n=11 не входит); `docs/PLUGINS`, `LIMITATIONS`, `COMPATIBILITY`, `PARITY`,
  `API`, `SERVER` больше не говорят «сознательно не включён».
- Реестр: строка CSP закрыта; «Открыто» — 2 (Anneal-постусловие, PDF).

## Раунд 247 — PDF: ttf-parser убран через lopdf 0.48/skrifa

- `pdf-extract 0.12.1` пинит `lopdf = "0.42"`, а `lopdf 0.48` уже перешёл с
  unmaintained `ttf-parser` на `skrifa` (RUSTSEC-2026-0192). Upstream
  `pdf-extract` (master, 09.12.2026) всё ещё на 0.42, поэтому крейт
  вендорен в `vendor/pdf-extract` как есть (MIT, `LICENSE`) и исправлен
  единственный `Cargo.toml` (`lopdf = "0.48"`).
- Один code-fix под 0.48: `Document::get_page_content` больше не возвращает
  `Result`, поэтому `.unwrap()` в `src/lib.rs` убран. Остальные изменения —
  только механика зависимости; `README.dshr.md` фиксирует происхождение и
  процедуру обновления.
- `crates/server` использует path-зависимость; `cargo tree -i ttf-parser`
  пуст, `deny.toml` больше не игнорирует RUSTSEC-2026-0192, `cargo deny check`
  зелёный без адвизори-исключения.
- Проверки: `text_and_pdf_attachments_reach_the_session` (PDF → текст в
  транскрипте) проходит на lopdf 0.48; workspace-тесты/clippy/fmt — перед
  коммитом.
- Реестр: строка PDF закрыта; «Открыто» — 1 (Anneal-постусловие).

## Раунд 248 — Anneal: шаг к постусловию guard'а и точная граница

- Собран ручной `Executes`-вывод для `read_only_allowed_code` по шаблону
  `annotated_id`, с учётом символических шагов:
  - `write_i8`/`write_bool` через `checkVal_int_iff`/`checkVal_bool_iff`;
  - `evalPrimitiveOperand_move`/`_const` (иначе `evalPrimitiveOperand` не
    сводится `rfl` из-за `isPrimitiveReadableTy`);
  - шаг `Le` — через `Anneal.LoopInv.evalStatement_assign_binaryOp` и
    `evalRvalue_binaryOp`, а не `change`/`unfold evalRvalue`;
  - move-семантика исправлена: `_2 = Le(move _2, 5)` даёт `liveUninitSlot`
    (`immediate none`), а не прежнее значение; `storageDead` затем даёт
    `.dead`.
- Оставшаяся граница: шаг `evalStep` не нормализуется. После
  `unfold mkState; simp [evalStep, bodyProg, activeFrameBody]` цель всё ещё
  содержит `match activeFrameBody … with | some body => … | some stmt => …`,
  где `body`/`stmt` — переменные, поэтому уравнение `evalStatement` не
  применяется `rw`. В бандле нет леммы «evalStep одного кадра»
  (`activeFrameBody = some body` + `getElem?` block/stmt → `evalStep`);
  это следующий конкретный шаг. `--fast-check` доходит до этой точки;
  proof не закоммичен, `formal/*` и `crates/kernels` не менялись.
- Реестр: строка Anneal дополнена точной границей; «Открыто» остаётся 1.

## Раунд 249 — Anneal: постусловие guard'а доказано, техдолг закрыт

- `Specs.property` больше не `True`: `Spec.read_only_guard` утверждает, что для
  любого in-range `u8` тело возвращает `true` ровно когда
  `decodeScalar(code) ≤ 5`. Доказательство ручное, шагами `Executes`:
  - `write_i8`/`write_bool` через `checkVal_*_iff`;
  - `evalPrimitiveOperand_move`/`_const` (rfl не проходит из-за
    `isPrimitiveReadableTy`);
  - шаг `Le` — `Anneal.LoopInv.evalStatement_assign_binaryOp` +
    `evalRvalue_binaryOp`, с корректной move-семантикой (`liveUninitSlot`,
    затем `.dead`);
  - недостающий мост — локальная лемма `evalStep_of_single_frame`
    (`activeFrameBody`/`getElem?` block+stmt → `evalStep = evalStatement`),
    закрывающая `match`-обёртку, которая не нормализуется под символическим
    кадром.
- Полный прогон на x86-64 Linux с pinned alpha.16:
  `status = selected_unit_verified`, `axioms = [propext]`, 0 sorry,
  `spec_warnings = []` (warning `trivial_property` исчез), 1/59 required
  bodies, `UnitTheorem`. Receipt-summary обновлён фактическими числами
  (2 037 replay'ed kernel declarations).
- `decide_code` остаётся вне Anneal scope: после inlining guard
  `AutoProve.autoVerifyAcyclic` не равен `true` (раунд 240); его поведение
  покрыто матричным тестом и TLA. Это граница, а не «доказано».
- Доки: `formal/anneal/README`, `docs/formal/README`, `AUDIT` (F8/F9 → Closed),
  ADR-051 (постусловие guard'а доказано), TECH-DEBT (последняя открытая строка →
  Done). Реестр: «Открыто» — **0**.
- Rust не менялся; гейты Rust не затрагивались.

## Раунд 250 — первое сообщение из пустой сессии создаёт её

- Симптом (desktop и web): после старта приложения `current = None`; композер
  принимает текст, но `send` выходил на `no session`, и запрос молча терялся.
  Пользователь лечил это переключением сессий: `open_session` выставлял
  `current`.
- `send` теперь при `current = None` создаёт сессию (`POST /v1/sessions`),
  усыновляет её, подключает SSE и только затем отправляет уже набранный ход;
  повторный Enter во время создания не плодит вторую сессию
  (`creating_session`). `busy` сбрасывается при смене/создании сессии, чтобы
  новый чат не парковал сообщение в очередь старого.
- Regression в `scripts/web-e2e.py`: первый submit из пустой оболочки →
  сессия в сайдбаре, user-узел с текстом; затем probe-сессия удаляется, чтобы
  остальной сценарий оставался с одной сессией. **104/104** checks.
- `crates/web`: 65 unit, clippy/fmt — зелёные. `crates/web/dist` пересобран
  (trunk release), поэтому сервер/desktop-бандл получают фикс после
  пересборки; текущий `dist/dshr.app` пересобран отдельно.

## Раунд 251 — первый ход в новой сессии не теряет approval-события

- После авто-создания сессии (раунд 250) запрос отправлялся, но ответа не
  было: сервер принимал turn, модель просила approval на инструмент, а
  диалог «Approval required» не появлялся, и turn навсегда оставался busy
  (повторный POST — 409). Переключение сессий перечитывало сообщения, но не
  pending approval.
- Причина: `connect_events` создаёт `EventSource` асинхронно, а
  `dispatch_turn` шёл сразу же. Серверный `/v1/sessions/{id}/events` не
  отыгрывает прошлые события (только `broadcast::Receiver::recv`), поэтому
  первый `approval`/`text`, отправленный до подписки, терялся навсегда.
- `connect_events` теперь принимает `on_open` и возвращает `bool`; в
  new-session пути первый ход хранится в `Rc<RefCell<Option<…>>>` и
  отправляется из `EventSource::onopen`, то есть после того, как сервер уже
  подписал receiver. Если `EventSource` не создался — fallback на немедленную
  отправку. Остальные вызовы передают `None`.
- Проверено на живом провайдере (Chrome, реальный DeepSeek key):
  «live ui ping» → диалог **Approval required** (`bash: pwd && ls -la`) →
  Allow → tool output отрисован; обычный «Reply with the single word: pong» →
  ответ в UI за ~1 с. Серверный журнал подтверждает assistant-сообщение.
- `web-e2e` **104/104**: probe авто-создания перенесён в конец сценария, чтобы
  не расходовать cassette-последовательность основного flow; web unit 65,
  clippy/fmt зелёные. `dist/dshr.app` пересобран, `--check` — ok.
- Остаётся границей: если SSE оборвётся во время turn'а, pending approval не
  восстанавливается до перезапуска/нового события; отыгрыш состояния на
  `/events` — отдельная задача.

## Раунд 252 — Full access применяется на горячую

- `ApprovalPolicy` получил `live_access` reader; `decide` читает текущий
  уровень на каждом tool call, а не только снимок `start_turn`. Сервер держит
  sync-зеркало `Runtime.live_access`, обновляемое из `PUT /permission` и из
  `start_turn` (read-only preset'ы остаются read-only, `auto_review` — как
  workspace-write для sandbox-решений).
- Переход в `danger_full` на идущем turn'е **снимает parked approval**
  (`approve_pending`): oneshot-ы получают allow, turn продолжается, а UI по
  локальному подтверждению закрывает устаревший диалог (`approval.set(None)`).
- `tools_for_access` по-прежнему выбирает DangerFull-bash на старте turn'а;
  hot-путь меняет политику approvals, а не уже созданный sandbox инструмента —
  это зафиксировано как граница.
- Проверки: `live_access_switches_the_policy_without_a_new_turn` (ReadOnly →
  Full без нового turn'а; plan остаётся read-only),
  `full_access_releases_pending_approvals`, ручной live-прогон: turn с
  `bash` висел на approval, `PUT access=danger_full` отпустил его, turn
  завершился (assistant + usage). Workspace tests, clippy/fmt, web 65,
  web-e2e 104/104; desktop bundle пересобран.

## Раунд 253 — компактные tool-карточки, терминальный ответ, сессия в папке

- Tool-карточки стали `<details>`: заголовок (имя, статус) — `summary`,
  технический diff/output — в сворачиваемой части, output `max-height: 300px`
  со скроллом. При выполнении и после него карточки закрыты, раскрываются
  кликом; несколько bash-вызовов больше не занимают экран.
- У turn'а всегда есть видимый финал: `error` добавляет assistant-узел
  `Turn failed: <message>` (а не только статус), а `done` без текста —
  `Turn finished without a text answer.` Это делает MaxSteps/сбой явными.
- `--max-steps` для `serve` поднят с 8 до 24: вопросы по проекту с чтением
  нескольких файлов больше не упираются в лимит до ответа.
- Сессии привязаны к папке: `start_turn` берёт `session.header.cwd` (если
  абсолютный и существует) для policy и bash-sandbox; при другом workspace
  создаётся sandbox с этим cwd. Desktop: трей **Open project folder…**
  (нативный `rfd`-диалог) сохраняет `<home>/desktop-folder` и перезапускает
  сервер; drag&drop папки работал и раньше. Та же настройка есть в окне
  Settings (трей → Settings…): строка **Project folder** с текущим путём и
  кнопкой **Choose…** (нативный диалог, затем рестарт). В веб-UI Settings →
  Connection добавлена строка **Project folder** с текущим workspace; в
  desktop-оболочке рядом кнопка **Choose folder…**, вызывающая тот же
  Tauri-команду через `window.__TAURI__` (в браузере она скрыта). Старые
  сессии при открытии выполняются в своей папке.
- Проверки: live-сессия с cwd `/private/tmp/desk-fresh-ws` при сервере,
  запущенном из `DeepSeekHarnessRust`, `bash pwd` вернул `/tmp/desk-fresh-ws`;
  `a_session_runs_in_its_recorded_folder`; web 65, e2e 104/104, workspace
  tests/clippy/fmt; desktop tests и `--check` (бандл пересобран).
- Граница: браузерная (не desktop) оболочка не умеет выбирать папку; новые
  сессии там используют workspace сервера, пока не появится API `cwd`.

## Раунд 254 — Workspaces в сайдбаре, как в DSH

- `POST /v1/sessions` принимает `cwd` (абсолютный существующий путь);
  заголовок сессии сохраняет папку, turn выполняет инструменты в ней. Это
  позволяет открывать проект без перезапуска сервера.
- В сайдбаре появился блок **Workspaces**: имя текущей папки, `+` и кнопка
  выбора папки в правом нижнем углу (рядом со status/version). В desktop
  кнопка вызывает Tauri-команду `pick_project_folder` (нативный `rfd`-диалог)
  и сразу создаёт сессию в выбранной папке; в браузере — `window.prompt` с
  абсолютным путём и тот же `POST /v1/sessions {cwd}`. Перезапуск не нужен.
- Settings → Connection по-прежнему показывает путь; native Settings/tray
  сохраняют папку для последующих запусков.
- Проверки: API `POST /v1/sessions {"cwd":"/tmp"}` → header `cwd=/tmp`;
  Chrome-прогон: `+` → prompt `/tmp` → workspace row `tmp`, новая сессия с
  `cwd=/tmp`; нижняя иконка папки присутствует; web 65, e2e 104/104.
- Ограничение: список workspace'ов пока один текущий (нет истории папок);
  DSH-подобная группировка сессий по workspace — следующий шаг.

## Раунд 255 — история Workspaces и фильтр сессий

- `SessionSummary` получил `cwd` (sidecar v3 пересоздаётся сам): сайдбар
  знает папку каждой сессии, а не только заголовок.
- Сайдбар хранит до 8 последних workspace'ов в `localStorage`
  (`dshr.workspaces`, активный — `dshr.workspace`), показывает список под
  «Workspaces», активный подсвечен; клик по строке выбирает папку для новых
  сессий. Текущий workspace добавляется автоматически.
- Список сессий сгруппирован **под проектом**: заголовок проекта (папка,
  имя, полный путь), внутри — дни и сессии. Все проекты видны сразу;
  открытие сессии подставляет её `cwd` в активный workspace, а turn выполняется
  в папке сессии. Первый prompt подписывает сессию (обрезка до 48 символов),
  даже если `session.auto_title` выключен.
- `+` и иконка папки в правом нижнем углу выбирают новую папку (desktop —
  нативный picker, браузер — prompt), добавляют её в список и создают сессию
  в ней. **New session** и первый Send наследуют выбранный workspace.
- Проверки: Chrome — два workspace'а, `+ /tmp` добавляет и активирует `tmp`,
  сессии фильтруются (7 в /tmp, 1 в репозитории), active переключается;
  web 65, e2e 104/104, workspace tests/clippy/fmt.
- Ограничение: список локальный (браузер/профиль), без серверной синхронизации
  и без вложенных/поиска по workspace'ам.

- Fallback: если нативный picker недоступен/ошибка, открывается встроенный диалог с полем абсолютного пути (webview prompt не используется).

## Раунд 256 — дерево каталогов в выборе Project folder

- `GET /v1/fs/dirs?path=…` (только loopback, auth) отдаёт подкаталоги
  (до 500, отсортированы); файлы не показываются.
- В диалоге Project folder, помимо строки пути, появилось дерево: корни
  **Home** (`/Users/<you>`, раскрыт по умолчанию) и `/`; раскрытие узлов
  подгружает детей лениво, клик по имени выбирает папку и подставляет путь в
  поле; **Use folder** создаёт сессию в выбранной папке. `~` в
  `/v1/fs/dirs?path=~` резолвится в home процесса.
- Это же дерево работает, когда нативный Tauri-picker недоступен; fallback
  больше не зависит от `window.prompt`.
- Проверки: Chrome — раскрыть `Users` → `maksim` → выбрать `Orlan`, поле
  заполнилось `/Users/maksim/Orlan`, workspace стал активным, сессия создана;
  `/v1/fs/dirs` вернул ожидаемые каталоги; web 65, e2e 104/104.

## Раунд 257 — сессии сгруппированы под проектами и подписаны

- `session_list` группирует по `cwd`: заголовок проекта (имя + путь), затем
  дни и сессии; фильтр по активному workspace убран, поэтому видны все
  проекты. Клик по сессии открывает её и выставляет активный workspace в её
  `cwd`; сервер уже выполняет turn в папке сессии.
- Первый prompt сессии становится её заголовком (до 48 символов), если
  `session.auto_title` выключен; так сессии не безымянные.
- Проверки: Chrome — заголовки `run-test`, `DeepSeekHarnessRust`, `Orlan`,
  `tmp`, `/`, `desk-fresh-ws`; клик по сессии из `desk-fresh-ws` переключил
  активный workspace на `/private/tmp/desk-fresh-ws`; API создал заголовок
  «How many tasks are done in this project?»; web 65, e2e 104/104.

## Раунд 258 — удаление и переименование через встроенные диалоги

- Иконки delete/rename больше не зависят от `window.confirm`/`window.prompt`
  (в Tauri-webview они могут не работать): удаление открывает диалог
  «Delete session?» с Cancel/Delete, переименование — диалог с полем имени.
- Удаление по-прежнему проверяет занятость сессии на сервере (409 → статус
  `delete error`), чистит draft/SSE/текущую сессию и строку в списке.
- e2e обновлён: rename заполняет поле и жмёт primary; delete подтверждает
  диалог. **104/104**, web 65, clippy/fmt.

## Раунд 259 — процесс одной строкой, ответ после него

- Каждый assistant-step с reasoning/инструментами рендерит один свёрнутый
  блок **Process**: summary — типы (`Reasoning · bash ×2 · edit`), внутри —
  reasoning и tool-карточки. Все технические шаги не разворачиваются.
- Ответ (assistant-text) рендерится **после** Process. Стрим текста после
  tool-вызова открывает новый assistant-узел (`push_text` больше не
  дописывает текст в узел с calls), поэтому финальный ответ не появляется
  сразу после вопроса, а идёт в конце.
- Проверки: Chrome с живым DeepSeek — tool-turn: `process` summary `bash`,
  DOM-порядок `process-before-answer`, tool-карточки закрыты, ответ ниже;
  e2e 104/104, web 65, clippy/fmt.

## Раунд 260 — реестр слабых сторон и первые P0-исправления

- В TECH-DEBT добавлен раздел **«Слабые стороны (внешний аудит 10.12.2026)»**:
  W1 bus factor/ревью, W2 монолиты, W3 два UI-стека, W4 unwrap/expect,
  W5 перекос покрытия, W6 дрейф документации, W7 хрупкая совместимость,
  W8 остаточная безопасность, W9 гигиена репозитория, W10 риск паритета —
  с приоритетами и честным статусом.
- P0-срез: README/PARITY синхронизированы с фактом (**591 passed + 3
  ignored**, desktop 53, web 65, e2e 104); `.openidea/` добавлен в
  `.gitignore` (`.DS_Store` уже игнорируется и не в индексе).
- P0 sandbox: добавлены escape-тесты Seatbelt — read-only запрещает запись в
  workspace, symlink-выход из workspace блокирует запись наружу; тесты
  пропускаются при недоступном nested `sandbox-exec`.
- Остальные приоритеты зафиксированы для следующих раундов: W2 — вынос
  модулей server/cli/cordis, W4 — baseline unwrap-аудита, W5 — browser/office/
  lsp/search, W6 — сокращение ROUNDS/повторов, W1/W10 — решения владельца.

## Раунд 261 — W2: первые модули вынесены из server/lib.rs

- `config_forms.rs` — весь C5.6a store (документ, ревизия, операции,
  cross-process lock, read/mutate handlers).
- `plugin_control.rs` — status, settings namespaces/update, reload plugins.
- `server/src/lib.rs` 5 676 → 5 268 строк; поведение и маршруты не менялись
  (`config_forms::*`, `plugin_control::*`), тесты HTTP 46/46.
- Дальше по W2: аналогичный вынос из `cli` и `cordis`; пока один модуль за
  раунд, чтобы не смешивать поведенческие правки с перемещением.

## Раунд 262 — W4: production unwrap-аудит и гейт

- `scripts/audit-unwraps.py` считает `.unwrap()/.expect()` вне `#[cfg(test)]`
  по файлам; `--check` падает при любом production-сайте (аннотация
  `// unwrap-audit: allow` для осознанных инвариантов).
- Production-сайты сведены к **0**: убраны паники в rate limiter/server config,
  config-forms ops, CLI plugin config, schema JSON, web client, bash shell,
  web assistant-node, tui runtime, browser session, MCP token, LSP mock,
  desktop startup/update helper. Тестовые `unwrap` (888) разрешены.
- `scripts/check.sh` теперь запускает аудит после clippy; TECH-DEBT W4
  переведён в «начато/гейт».

## Раунд 263 — W2: fs_api и тесты файловых маршрутов

- `server/src/fs_api.rs` — `workspace_file` и `list_dirs` (loopback/workspace
  ограничения) вынесены из `lib.rs`; lib.rs 5 268 → 5 159.
- Добавлены HTTP-тесты: `/v1/fs/dirs` возвращает только каталоги;
  `/v1/workspace/file` с `../` за пределы workspace отвечает 403.
- Дальше W2: cli/cordis; W5-тесты для browser/office/lsp/search выполняются
  параллельно сабагентом.

## Раунд 264 — W2: auth/rate-limit вынесены из server/lib.rs

- `server/src/auth.rs`: bearer/cookie/query auth, service internal-token auth,
  rate limiter и HTTP middleware; `lib.rs` ре-экспортирует `authorize`/
  `authorize_service`, маршрут использует `auth::rate_limit`.
- `server/src/lib.rs` 5 159 → 5 041; модули: config_forms, plugin_control,
  fs_api, auth.
- HTTP 48/48 (включая fs-тесты), workspace tests/clippy/fmt.

## Раунд 265 — W5: +62 теста для browser/office/lsp/search

- browser: 10 новых unit-тестов (URL schemes, ошибки инструментов, схемы,
  fallback скриншота) — 11 всего; реальный Chrome остаётся `#[ignore]`.
- office: 26 тестов (docx/xlsx/pptx чтение/создание, ошибки, пустые
  документы, tools) — 29 всего; реальные Office-fixtures не добавлены.
- lsp: 9 unit + 7 integration against `mock_lsp` (framing, hover/definition/
  references, diagnostics, spawn/read errors) — 17 всего; реальный сервер и
  30-с таймаут не покрыты.
- search: 10 тестов FTS (index dir, короткие запросы, rebuild, limit,
  snippets, операторы, ошибки) — 10 всего; benchmark остаётся ignored.
- Workspace suite: **655 passed + 3 ignored**; web 65, desktop 53, e2e 104;
  clippy/fmt зелёные. W5 по числу закрыт, остатки зафиксированы в TECH-DEBT.

## Раунд 266 — финальный ответ после пустого tool-completion и индикатор работы

- Причина «Turn finished without a text answer»: модель завершала tool-loop
  пустым assistant-сообщением (без text-блоков). Теперь при `tool_calls > 0`
  и пустом тексте агент делает один дополнительный запрос **без инструментов**
  с инструкцией «ответь пользователю текстом»; полученный текст сохраняется
  как финальный assistant-message. Если и он пуст — остаётся прежний явный
  fallback.
- Тест `an_empty_completion_after_tools_asks_for_a_final_answer`: tool → пустой
  ответ → финальный текст, `tool_calls=1, steps=3`.
- Composer показывает **вращающийся ∞ + Working** пока `busy` (модель или
  инструменты работают); CSS-анимация, не занимает место.
- Workspace 656 passed +3 ignored; web 65; e2e 104/104; clippy/fmt.

## Раунд 267 — Full access отменяет режим вопроса/плана

- `ApprovalPolicy.decide`: `access == danger_full` — явный override, он
  снимает read-only ограничение role-preset (Question/Plan/Orchestration) и
  `preset_denies`, а mode становится DangerFull. Поэтому Full access,
  выбранный в начале диалога, не оставляет последующие bash/write за
  approval-диалогом.
- Обновлён reference-матрикс-тест (full override учитывается) и добавлен
  snapshot-кейс: `mode=ReadOnly, preset=Question, access=DangerFull` → bash
  Allow.
- Live-проверка: сессия `preset=question, access=danger_full`; модель вызвала
  bash (`pwd`), turn завершился без approval-запроса.
- Workspace tests/clippy/fmt зелёные.

## Раунд 268 — ползунки ширины поля вывода

- По бокам контентной колонки появились два вертикальных ползунка
  (`chat-resize-left/right`): перетаскивание меняет CSS-переменную
  `--dshr-chat-width` (560–1600px), `#messages` и composer пересчитывают
  отступы, текст переносится. Двойной клик возвращает 920px.
- Ширина сохраняется в `localStorage` (`dshr.chat-width`).
- Markdown-таблицы теперь `display: table; width: 100%` с
  `overflow-wrap: anywhere` вместо горизонтального скролла фиксированной
  ширины — они подстраиваются под колонку.
- e2e +3 проверки (два ползунка, drag меняет ширину, double-click
  сбрасывает): **107/107**; web 65, clippy/fmt.
