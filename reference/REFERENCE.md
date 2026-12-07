# Референсные исходники: DSH Desktop

Локальная копия используется только как **источник архитектурных фактов и поведения**, не как зависимость сборки.

| Параметр | Значение |
|---|---|
| Репозиторий | https://github.com/anywhere-labs/dsh-desktop |
| Ветка | `master` |
| Зафиксированный коммит | `233b76c65d2a83a777a96419d798cb5582acb8f7` |
| Дата клонирования | 12.11.2026 |
| Лицензия | MIT (файл `LICENSE` в клоне) |
| Продукт | DSH Desktop 2.0.18 (`dsh-plugin-desktop`) |
| Upstream-пин | `deepseek-harness` `da0d9842537f4ce472691d53ad9467eaa5a0b0a8` = `0.2.3-alpha.4` (master, 05.12.2026) |
| Установленный DSH | 0.2.2-rc.2 (Desktop, macOS) — приложение не обновляется вместе с reference-клоном |

Официальный upstream вырос в отдельную оболочку: в `deepseek-harness` с
`0.2.2-rc.3` есть `apps/desktop` (Electron), `apps/desktop-host`,
`apps/desktop-publisher`, `apps/web`, `apps/cli`. Паритет по десктопу сверяется
с ним, а не только с community-плагином `dsh-plugin-desktop`; пин обновлён
07.12.2026 до `0.2.3-alpha.4` (`da0d984`). Матрица паритета в
[docs/PARITY.md](../docs/PARITY.md) остаётся замороженной на `39163dd`
(`0.2.2-rc.3`), а аудит производительности ведётся по свежему пину и
зафиксирован в [docs/PERF-PLAN.md](../docs/PERF-PLAN.md).

## Что склонировано

Клон community-плагина разреженный (`--filter=blob:none --sparse`), 36 МБ
вместо ~380 МБ:

- `docs/` — архитектура, гайды, FAQ;
- `dsh-plugin-desktop/` — стабильный desktop-плагин (Electron host);
- `dsh-desktop-next/`, `dsh-plugin-desktop-beta/` — следующие каналы;
- `dsh-community-fabric/`, `dsh-community-market/` — экосистема плагинов;
- `patches/`, `scripts/`, `.agents/`, `.github/`;
- корневые `package.json`, `upstream.json`, `README*.md`, `AGENTS.md`, `LICENSE`.

Исключено: `vendor/` (346 МБ предсобранных рантаймов) и submodule
`deepseek-harness/` — он читается из отдельного клона upstream.

### Официальный upstream

Второй клон — `deepseek-harness` `da0d984` (`0.2.3-alpha.4`, разреженный,
~119 МБ) в `reference/dsh-desktop/deepseek-harness` (путь игнорируется git),
используется как источник фактов по клиентской половине, официальной
десктоп-оболочке и производительности:

- `packages/session/session-persistence`, `session-persistence-jsonl`,
  `session-data-persisted`, `session-store` — handle-модель, metadata-only
  `stat`/`list`, bounded write batching, кэш проекций;
- `benchmarks/session-corpus`, `session-open`, `workspace-startup` — обязательные
  perf-гейты upstream;
- `.agents/notes/implemented|archived/architecture` — решения по batching,
  handle-based persistence и workspace startup IO;
- остальные пути, перечисленные в разделе «Что склонировано» ниже.

- `apps/desktop/` — Electron-оболочка: `src/` (single instance, login-shell
  environment, welcome, recovery, updates, browser guests), `installer/`
  (NSIS, локали, uninstall-data), `packaging/`, `publishing/`,
  `windows-signing/`;
- `apps/desktop-host/` — приватный Desktop Host, `apps/desktop-publisher/` —
  публикация релизов, `apps/web/`, `apps/cli/`;
- `packages/client/*` — UI-половина (primitives, store, locale, слоты),
  `packages/host/*` — webserver, authentication-desktop, плагины;
- `packages/extensions/cordis-client-runner` — реестр слотов;
- `packages/session/*` — persistence/handle/storage (sparse-набор);
- `benchmarks/` — session-corpus, session-open, workspace-startup (sparse).

Рантайм официальной оболочки (bundled Node/pnpm, `app.asar`, runtime
descriptor) — артефакт Electron; из него переносится поведение, а не код.

## Ключевые факты для `dshr`

1. **Desktop — тонкая оболочка, а не второй harness.** Electron main запускает официальный DSH Host, Host поднимает HTTP/WS Web carrier на loopback, renderer — обычный Web UI. Отдельного renderer-IPC для плагинов нет, Electron API в страницу не отдаётся.
2. **Всё — плагин.** Desktop-возможности (окно, трей, профили, терминал, обновления) — Cordis-плагины рядом с upstream; сторонние плагины подключаются тем же механизмом.
3. **Границы generation.** Смена профиля/режима уничтожает текущую generation (сервисы, окна, subprocess-хендлы) и поднимает новую; кэшировать объекты между generation нельзя.
4. **Carrier — единственный канал.** Web UI общается с Host по HTTP/WS; desktop не добавляет второй протокол. Это же решение подходит `dshr`: Tauri-оболочка над `dshr serve` на loopback.
5. **Платформенный seam.** Различия macOS/Windows/Linux собраны в `ElectronPlatformStrategy`, выбираемый один раз при старте.
6. **Профили и pnpm.** `desktopProfiles.current` — единственный источник имени/каталога профиля; `desktopPnpm` и `runPlugin()` работают в рамках generation.
7. **Официальная оболочка — Electron + встроенный рантайм.** `apps/desktop`
   запускает Host в Electron RunAsNode, несёт собственную копию dsh и pnpm,
   поэтому shell и рантайм обновляются одной единицей. Наш аналог — Tauri +
   `dshr serve` из того же бандла: версии жёстко связаны, отдельного
   runtime pack нет.
8. **Владение профилем.** Официальная оболочка держит single-instance lock до
   чтения профиля и единолично владеет `$DSH_HOME/profiles/desktop`; наш
   аналог — `desktop.lock` в home и `--home` у дочернего сервера.
9. **Login-shell env.** GUI-запуск не наследует rc-файлы; оболочка один раз
   читает `env -0` логин-шелла и передаёт Host. У `dshr` это
   `crates/desktop/src/login_env.rs`.

## Что нового в 0.2.3-alpha.4 для производительности

- `session-persistence` перешёл на handle-модель: `stat`/`list` отдают снимок
  header'а, ревизию и hints (`sizeBytes`), не читая тела журналов; list
  переиспользует закэшированные проекции и ограничивает параллелизм
  (`listConcurrency=3`).
- JSONL-backend пишет bounded write-behind batch: фиксированное 200-мс окно от
  первого события, один durable append на batch, обязательный `flush` перед
  model request и tool side effects; крах теряет максимум текущий batch.
- Появились обязательные benchmark-гейты `benchmarks/session-corpus`
  (list 3000 сессий, search, fork), `session-open` (cold open/resume) и
  `workspace-startup` (cold list 5300 header-only сессий + call-count gates
  readdir/realpath).
- `perf(workspace)` резолвит каждый уникальный cwd один раз с bounded
  concurrency; `perf(session-persistence-jsonl)` переиспользует обход root для
  первого listing; `perf(session)` мержит короткие SQLite-фреймы в одной
  append-транзакции.

Эти изменения — источник наших P1–P3; они не являются зависимостью сборки
`dshr`.

## Как обновлять

```sh
# community-плагин (поведение Desktop-оболочки)
git -C reference/dsh-desktop fetch --depth 1 origin master
git -C reference/dsh-desktop checkout FETCH_HEAD
git -C reference/dsh-desktop rev-parse HEAD   # обновить таблицу выше

# официальный upstream (клиентская половина, apps/desktop, session, benchmarks)
git -C reference/dsh-desktop/deepseek-harness fetch --depth 1 origin master
git -C reference/dsh-desktop/deepseek-harness checkout FETCH_HEAD
git -C reference/dsh-desktop/deepseek-harness rev-parse HEAD  # обновить таблицу и pin-json
```

После обновления — сверить `reference/deepseek-harness.pin.json`, перечитать
`docs/architecture.md` и `.agents/notes/**/architecture`; расхождения с
`docs/ARCHITECTURE.md`, `docs/PARITY.md` и `docs/PERF-PLAN.md` фиксировать в
ADR. Клон upstream разреженный и живёт в игнорируемом `reference/dsh-desktop/`,
потому что не нужен сборке.

## Ограничения использования

- Код референса не копируется в `dshr`; переносятся только идеи и контракты (MIT это позволяет, но проект остаётся самостоятельной реализацией). Целевые улучшения и метрики — [docs/IMPROVEMENTS.md](../docs/IMPROVEMENTS.md).
- Клон upstream читается только как источник фактов: из него не берутся
  npm-зависимости, сборочные скрипты и рантайм; `apps/desktop` — референс
  поведения, а не шаблон (у нас Tauri и нет Node/pnpm).
- `reference/` исключён из будущего git-репозитория проекта (вложенный `.git`).
