# Внешнее ревью dshr (разовое, независимое)

- **Дата:** 10.12.2026 · **Срез:** `main` @ `5f5e2c5` (492 коммита, один автор)
- **Ревьюер:** внешний агент-ревьюер (flash) · **Характер:** только чтение; создан единственный файл — этот отчёт

## 1. Метод и охват

Читал код и документы, продукт не запускал. Документы: `README.md`, `docs/TECH-DEBT.md`,
`docs/LIMITATIONS.md`, `docs/ARCHITECTURE.md` (выборочно), `docs/PARITY.md`, `docs/PLUGINS.md`,
`SECURITY.md`, `docs/adr/009`, `docs/adr/024`, `deny.toml`, `.github/workflows/ci.yml`,
`scripts/check.sh`, `scripts/audit-unwraps.py`, история (`git log --oneline -60`, `--stat` последних
8 коммитов, дифф `5f5e2c5`).

Код: `crates/server/src/{lib,auth,plugin_web,plugin_proxy,web_assets,fs_api,turn_api,turn_runtime}.rs`,
`crates/web/src/{main.rs,ui/slots.rs,ui/net.rs}`, `crates/cordis/src/client/{page.rs,bridge.js}`,
`crates/sandbox/src/lib.rs`, `crates/cli/src/sandbox_exec/{mod,linux}.rs`, `crates/agent/src/approval.rs`,
`crates/tools/src/{registry.rs,tools/{read,write}.rs}`, `crates/session-jsonl/src/lib.rs`,
`crates/desktop/src/{recovery,lifecycle}.rs`, выборочно `browser`, `lsp/tests`, `office`.

Запускал только безопасное: `python3 scripts/audit-unwraps.py --check` (production=0, test=1013),
подсчёты `grep`/`wc` (275 файлов / ~180k строк в `crates/*/src`, ~784 тест-атрибута), `git`.

**Осознанно не делал:** `cargo test`, `cargo clippy`, сборки, `web-e2e.py`, `plugin-smoke.py`,
сеть, живые OAuth/Chrome/LSP/Office. Поэтому поведение в рантайме либо выведено из кода и помечено,
либо отнесено в §5.

## 2. Сильные стороны

- **Процесс.** CI гоняет fmt, платформенные ветки, `repo-hygiene`, `audit-unwraps`, clippy `-D warnings`,
  nextest на macOS/Ubuntu/Windows, doc-тесты, отдельные web (host + wasm32), web-e2e, perf, `cargo-deny`,
  coverage; `scripts/check.sh` повторяет гейты локально. Для проекта одного автора это редкость.
- **Fail-closed.** `Sandbox::confine` ошибается без бэкенда (`crates/sandbox/src/lib.rs:130-141`), Windows
  выключен без `DSHR_WINDOWS_SANDBOX` (`:203-205`), Landlock-хелпер выходит с 125 при «не enforced»
  (`crates/cli/src/sandbox_exec/linux.rs:69-73`), auto-review и парсер вердикта отказывают на таймауте/
  мусоре (`crates/server/src/turn_runtime.rs:297-330`), оборванный approval = «нет» (`:253`).
- **Аудит паник работает** — проверил запуском: production=0 на 68 файлах, 1013 тестовых сайтов отдельно.
- **Журнал:** append-only + `sync_data` на батч, проверка непрерывности `seq`, починка хвоста, summary-кэш
  с валидацией по длине+mtime (`crates/session-jsonl/src/lib.rs:193-230,505-511,594-607`).
- **Разбиение монолитов честное:** `server/lib.rs` 1072, `cli/main.rs` 153, `web/main.rs` 1489,
  `desktop/main.rs` 694 (совпадает с TECH-DEBT W2); дифф `5f5e2c5` — перенос без потери поведения,
  каждый refactor пересобирает `dist`.
- **Экранирование host-страницы кадра:** `escape_script` (`<` → `\u003c`) в JSON/каталоге, `js_string`
  через JSON, бандл в base64, отказ на `</script` в плагинном runtime
  (`crates/cordis/src/client/page.rs:98-107,210-214`, `crates/server/src/plugin_web.rs:414-422`).
- **Границы названы:** TECH-DEBT W7/W8 фиксируют принятые дыры, SECURITY.md — доверительную модель
  (sidecar/MCP не песочница) и известные пробелы.
- **Аккуратность с путями/командами:** `workspace_file` канонизирует и проверяет `starts_with(root)`
  (`crates/server/src/fs_api.rs:106-118`), ассеты — 32-hex capability и граница пакета, установка плагинов
  через `Command::new(current_exe())` без shell.

## 3. Находки

**P0: не найдено.** Ниже 3 × P1 и 17 × P2. P1 — то, что я бы не выпускал во внешнюю раздачу; для личного
использования это может быть принятый риск, но он должен быть записан явно.

### P1

**F1 · P1 · Плагины/токен.** Полный bearer-токен сервера уезжает в `src` каждого плагинного iframe и
доступен стороннему коду плагина.
Доказательство: `crates/web/src/ui/slots.rs:569,953` подставляют `token = encode(&ui.token.get_untracked())`
(это токен API из `?token=`/localStorage, `crates/web/src/ui/net.rs:47-57`), сервер принимает его
(`crates/server/src/plugin_web.rs:252`); рядом комментарий «The frame has no user token and no network
access» (`slots.rs:204-205`) и `docs/PLUGINS.md:993` «токен нужен только для её выдачи».
Влияние: кадр читает `location.search`; в asset-режиме и у кадров с `host_modules` CSP разрешает
`connect-src <origin>` (`plugin_web.rs:382-410,475-484`) ⇒ плагин ходит в `/v1/*` от имени пользователя в
обход моста (цепочка client half → `config-form-mutate` → host half с сетью — **предположение**).
Рекомендация: одноразовый route-scoped capability (TTL минуты) вместо bearer; токен из `src` убрать.

**F2 · P1 · Approvals.** «Путь внутри workspace» проверяется лексически, поэтому симлинк внутри workspace
обходит approval для `read`/`write`/`edit`.
Доказательство: `crates/agent/src/approval.rs:184-186,229` и `:280-292` (`normalize` складывает `..`, ФС не
трогает), инструменты используют `resolve_path` без `canonicalize` (`crates/tools/src/registry.rs:348-355`);
Seatbelt-тест симлинка (`crates/sandbox/src/lib.rs:496-512`) проверяет только `bash`.
Влияние: `ln -s ~/.ssh ws/l` + `read ws/l/id_rsa` читает `~/.ssh`, `~/.aws`, `credentials.json` **без**
подтверждения; так же пишет вне workspace — самый вероятный путь для prompt injection.
Рекомендация: резолвить реальный путь (`canonicalize`/`openat2` + `RESOLVE_BENEATH`) в политике; тест
«симлинк наружу ⇒ Ask».

**F3 · P1 · Plugin-прокси.** Upgrade/WebSocket-прокси не проверяет Origin, в отличие от HTTP-прокси.
Доказательство: `crates/server/src/plugin_proxy.rs:79` (`plugin_upgrade_proxy`) не вызывает
`plugin_route_origin_allowed` (`:38-46`), тогда как HTTP-путь вызывает её на `:240`.
Влияние: cross-site WebSocket hijacking — любая страница открывает
`ws://127.0.0.1:<port>/<plugin-upgrade-path>` и говорит с host-половиной плагина через туннель.
Рекомендация: та же origin/loopback-проверка до `http_upgrade`; не-loopback Origin ⇒ 403.

### P2

**F4 · P2 · Plugin-прокси.** `Origin: null` считается доверенным ⇒ sandbox-iframe любого сайта проходит
проверку, а ответы идут с `ACAO: *`.
Доказательство: `plugin_proxy.rs:42-44` (`origin == "null" => true`), `:59-63,:374-380`; весь API обёрнут
`CorsLayer::permissive()` (`crates/server/src/lib.rs:548`); `docs/PLUGINS.md:274-277` обещает 403 «чужому сайту».
Влияние: злонамеренная страница через `<iframe sandbox="allow-scripts">` читает plugin-маршруты (баланс/usage).
Рекомендация: привязать маршруты к frame-capability (как ассеты); CORS сузить до same-origin/loopback.

**F5 · P2 · Web-shell.** Главная страница UI отдаётся без CSP и `X-Frame-Options`; CSP есть только у кадров.
Доказательство: `crates/server/src/web_assets.rs:13-24` ставит только `Set-Cookie`; единственный CSP в
сервере — `plugin_web.rs:363`; в `crates/web/dist/index.html` meta-CSP нет.
Влияние: нет защиты в глубину от XSS в шелле (а он держит токен в localStorage) и нет анти-clickjacking.
Рекомендация: строгий CSP (`default-src 'self'`), `frame-ancestors 'none'`, `nosniff` на статику.

**F6 · P2 · Токен/секреты.** Токен печатается в stdout безусловно и ходит в query-строках.
Доказательство: `crates/server/src/lib.rs:599` `println!("token: {token}")`; `?token=` в
`slots.rs:569,953`, `ui/net.rs:95` (EventSource), `sidebar.rs:264` и `palette.rs:66` (export).
Влияние: токен попадает в journald/CI-логи/историю браузера — фактическая утечка долгоживущего bearer.
Рекомендация: печатать только при TTY (или файл 0600); для SSE/export/frame — короткоживущие подписанные URL.

**F7 · P2 · Секреты на диске.** `<home>/cordis/host.json` с internal-токеном пишется без ограничения прав,
ошибки записи глотаются.
Доказательство: `crates/server/src/plugin_web.rs:172-189` — `create_dir_all` + `std::fs::write` без
`mode(0o600)`; для сравнения `credentials.json`/`models.yaml`/review-audit — 0600
(`crates/config/src/credentials.rs:194-196`, `models.rs:701-703`, `turn_runtime.rs:386-390`).
Влияние: локальный пользователь читает токен и ходит в `/v1/internal/session-snapshot`; при сбое записи
sidecar молча теряет мост (пустые проекции без диагностики).
Рекомендация: файл 0600, каталог 0700, логировать ошибки.

**F8 · P2 · Auth.** Сравнение bearer и internal-токена не constant-time.
Доказательство: `crates/server/src/auth.rs:138-141` (`==`), `:110` (`presented != expected`).
Влияние: теоретическая timing-атака; для loopback низкая, но исправление дешёвое.
Рекомендация: `subtle::ConstantTimeEq` на байтах.

**F9 · P2 · Auth/DoS.** `RateLimit` держит bucket на каждый встреченный токен и не вытесняет их.
Доказательство: `crates/server/src/auth.rs:37-60`, вставка `:49-53`, нет eviction/ёмкости; при отсутствии
заголовка ключ — `"anonymous"` (`:76-79`), т.е. все анонимные запросы делят один bucket.
Влияние: рост памяти на уникальных заголовках (ещё до авторизации) и самоблокировка анонимных 429-кой.
Рекомендация: хранить хэш с TTL, ограничить map (LRU), для анонимных — ключ по IP.

**F10 · P2 · Журнал.** Нет межпроцессной блокировки: два писателя (server + CLI/cron) могут вклиниться в
батч и продублировать `seq`.
Доказательство: `crates/session-jsonl/src/lib.rs:193-230` — `O_APPEND` + `write_all`, `seq` проверяется
только по in-memory `next_seq()`; `.lock` для сессий нигде нет.
Влияние: перемешанные/битые события или отказ при следующем открытии.
Рекомендация: `<session>/journal.lock` (`try_lock`) на писателя, внятная ошибка второму; тест «два процесса».

**F11 · P2 · Журнал.** Чтение сессии изменяет файл: `read_events` обрезает хвост при каждом открытии.
Доказательство: `crates/session-jsonl/src/lib.rs:594-607` — `set_len` + `sync_data` в read-пути; ошибка
`set_len` возвращается наверх, т.е. сессию нельзя открыть с read-only носителя/чужого uid.
Влияние: конкурентный ридер может отрезать ещё не сброшенный батч писателя; read-only архив не читается.
Рекомендация: чинить хвост только при открытии на запись, ридеру — усечение «в памяти».

**F12 · P2 · Approvals/UI.** У ожидания человека нет таймаута (в отличие от вопроса).
Доказательство: `crates/server/src/turn_runtime.rs:239-257` — `answer.await` без `timeout`; у
`HttpPrompt::ask` таймаут 300 с (`:153`).
Влияние: закрытая вкладка/сон клиента оставляет turn висеть, `busy` остаётся true, новые turn'ы — 409.
Рекомендация: таймаут (например 10 мин) ⇒ deny в журнал; watchdog на `receiver_count()==0`.

**F13 · P2 · События turn.** При отставании SSE-подписчика события turn'а молча теряются.
Доказательство: `crates/server/src/turn_api.rs:1027-1034` на `Lagged` — `continue`; лента сессий честно
шлёт `resync` (`crates/server/src/sessions_api.rs:443-445`).
Влияние: в транскрипт не попадают `tool_start`/`tool_end`; финальный текст чинится по `done`
(`crates/web/src/ui/events.rs:273-285`), карточки инструментов — нет: UI расходится с журналом.
Рекомендация: слать `resync`/«перечитать сессию» и на turn-ленте.

**F14 · P2 · Auto-review.** Гейт `auto_review` — LLM, которому вход инструмента передаётся дословно.
Доказательство: `crates/server/src/turn_runtime.rs:263-287` (системный промпт «разрешай/запрещай»),
`:288-296` (в промпт вставляется `Input JSON` — текст, управляемый моделью/файлами); отказ на
таймауте/парсинге есть (`:297-330`).
Влияние: indirect prompt injection может склонить ревьюера к `allow` для деструктивной команды;
детерминированной политики для `rm -rf`/force-push нет.
Рекомендация: deny-list деструктивных классов вне LLM; LLM может только сужать (allow→ask).

**F15 · P2 · Песочница.** Оба бэкенда дают чтение всего `/`; гарантия — только целостность. Linux жёстко
пинует Landlock `ABI::V1`.
Доказательство: `crates/sandbox/src/lib.rs:343` — `(allow file-read*)`;
`crates/cli/src/sandbox_exec/linux.rs:38` — `path_beneath_rules(["/"], read)`, `:27` — `ABI::V1`.
Влияние: `read-only`/`workspace-write` не мешают читать `~/.ssh`, `.env`, `credentials.json` из shell;
на новых ядрах V1 теряет классы ABI v2/v3. Утверждение «`truncate()` вне workspace не ограничен» —
**предположение** (нужен Linux-хост).
Рекомендация: документировать read-scope явно; `ABI::new_current()`; escape-тест на `truncate`.

**F16 · P2 · Гейт качества.** Аудит `unwrap` глушится комментарием и не покрывает другие паники.
Доказательство: `scripts/audit-unwraps.py:39` — строка с `unwrap-audit: allow` не считается;
`:23,28-29` — маркер `test-file` в первых 3 строках исключает файл из production; шаблон считает только
`.unwrap/.expect/panic!/unreachable!` (`:22-24`), но не `assert!`, индексацию, `unwrap_unchecked`.
Влияние: «production=0» верно для текущего дерева, но обходится одной строкой без обоснования; паники
через индексацию/`assert!` гейт не видит.
Рекомендация: гейтить количество `allow` (список с причиной), запретить `test-file` вне `*tests*.rs`,
искать `assert!`/индексацию в опасных модулях.

**F17 · P2 · Гейты/тесты.** «Живые» интеграции сами себя пропускают, и CI не отличает skip от pass.
Доказательство: `scripts/web-e2e.py:266-268` (нет Chrome ⇒ exit 0), `scripts/plugin-smoke.py:1123-1128`
(нет node/Chrome ⇒ exit 0), `crates/browser/src/lib.rs:694-696`, `crates/lsp/tests/real_server.rs:18-24`
(нет `rust-analyzer` ⇒ skip), даже Seatbelt-escape (`crates/sandbox/src/lib.rs:459,481,497`);
в `.github/workflows/ci.yml` нет установки Chrome/`rust-analyzer`.
Влияние: зелёный CI не доказывает, что e2e/браузер/LSP/escape реально прогонялись; W5 закрыт «по числу
тестов», а не по гарантии выполнения.
Рекомендация: в CI `DSHR_REQUIRE_LIVE=1` (skip ⇒ fail) и явная установка `rust-analyzer`/Chrome.

**F18 · P2 · Документация.** Дрейф и самопротиворечия в ключевых файлах.
Доказательство: `docs/LIMITATIONS.md:44` «`registerFallback`/`registerUpgrade` в sidecar не поддержаны»
против `:55` «`registerFallback` закрыт в C1.5, `registerUpgrade` — с C4.2» и `:52` «`registerUpgrade` …
остаётся явно не поддержанным»; там же «нет SSE/WebSocket/стриминга на собственном API dshr» при живых
`GET /v1/sessions/events` (`sessions_api.rs:398-446`) и `/v1/config/providers/events`;
`LIMITATIONS.md:52,55` «`dsh-skills-manager` падает и ждёт триажа» против `docs/TECH-DEBT.md:85` «не
воспроизводится»; `LIMITATIONS.md:75` референс «0.2.2-rc.2», а README — `0.2.3-alpha.4`, PARITY — `0.2.2-rc.3`;
`README.md:18` «Песочница работает … и Windows» против `README.md:28` и `SECURITY.md` (Windows fail-closed);
`README.md:20` «ADR-001…041» против «ADR 001–051» в той же таблице (фактически 51 ADR);
`README.md:31`/`docs/PARITY.md:169` «658 (+2 ignored)» против 666 `#[test]`/`#[tokio::test]` в workspace-крейтах
и 4 `#[ignore]`; `docs/TECH-DEBT.md:148` «440/440 коммитов» против 492.
Влияние: LIMITATIONS перестаёт быть источником истины — в одном файле противоположные ответы.
Рекомендация: переписать §2.4 LIMITATIONS в «текущее состояние», синхронизировать версии/счётчики из
одного источника, проверять совпадение версии референса во всех docs.

**F19 · P2 · Desktop/recovery.** Имя профиля вставляется в inline-JS без экранирования, хотя ошибка и
имена плагинов экранируются.
Доказательство: `crates/desktop/src/recovery.rs:94` — `onclick="…invoke('recovery_action',{action:'profile:{profile}'})"`;
`profile` — произвольное имя каталога из `crates/desktop/src/lifecycle.rs:182-195`; сравните `escape_html`
для ошибки (`recovery.rs:118,153-159`) и charset-фильтр для плагинов (`:102-106`).
Влияние: каталог `profiles/x'); <js> //` даёт исполнение JS в Tauri-вебвью с `__TAURI__.core.invoke`.
Нужен локальный доступ к `<home>/profiles` — поэтому P2.
Рекомендация: экранировать имя (JSON-строка/HTML-escape), валидировать `list_profiles` через
`valid_profile_name`.

**F20 · P2 · Server/память.** Карта runtime'ов на сессию не вытесняется, кроме удаления сессии.
Доказательство: `crates/server/src/lib.rs:141` (`runtimes: HashMap<String, Arc<Runtime>>`), `:243`
(`forget_runtime` только при delete), `Runtime::new` держит `broadcast::channel(512)`
(`turn_runtime.rs:54-69`).
Влияние: долгоживущий сервер копит `Runtime` (и буферы каналов) на каждую когда-либо открытую сессию.
Рекомендация: LRU/TTL на runtime (эвиктить при `busy=false` и без approvals).

## 4. Быстрые выигрыши (до дня каждый)

1. **Убрать bearer из `iframe src`** (F1): capability на `/v1/plugins/{name}/host` + правка
   `slots.rs:569,953`; тест «плагин не видит серверный токен».
2. **Origin-check в `plugin_upgrade_proxy`** (F3): вызов `plugin_route_origin_allowed` до `http_upgrade`.
3. **Канонизация пути в approval** (F2): `canonicalize`/отказ на симлинк-компонент + два теста.
4. **Секреты в логах/на диске** (F6, F7): `println!` только при TTY; `host.json` — 0600 + лог ошибки.
5. **CI: skip ⇒ fail** (F17): `DSHR_REQUIRE_LIVE=1` для e2e/smoke и `rustup component add rust-analyzer`.
6. **RateLimit: TTL и лимит размера** (F9): 5–10 строк + тест «много разных Authorization не растят map».

## 5. Что осталось непроверенным

- **Windows/Linux в рантайме.** AppContainer и Landlock/seccomp не запускались; вывод про `truncate()` при
  `ABI::V1` — из устройства Landlock, а не воспроизведение.
- **Живой OAuth DeepSeek** (человек нажимает «Разрешить») — по документам не проверял и сам проект.
- **Реальные docx/xlsx** и Linux/Windows escape-кейсы — в Deferred у владельца; я не проверял.
- **Парк реальных плагинов в asset-режиме.** Насколько широк F1, зависит от того, у скольких половин есть
  относительные импорты; проверен механизм, а не набор (сети нет).
- **`dist` vs исходники.** Wasm не собирал, SRI-хэши в `index.html` не пересчитывал.
- **Perf-бюджеты и формальные модели.** `crates/perf`, `formal/`, Anneal/Lean не запускались — приняты на
  веру из документов.
- **macOS Seatbelt.** Профиль прочитан, `sandbox-exec` не исполнялся; «read-only читает весь диск» — из
  текста профиля (`file-read*`).
- **W1 (bus factor).** Этот отчёт — одно разовое чтение, а не второй maintainer; риск W1 им не закрывается.
