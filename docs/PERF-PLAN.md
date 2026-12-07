# План ускорения harness (`dshr`): только измеренные горячие пути

**Статус:** активный приоритет (07.12.2026). Порт Models отложен — см.
[MODELS-PORT](MODELS-PORT.md) и ветку `models-port-wip`.

## 1. Новые вводные

- Share-чат [`npl0dw70maiyxi8x1u`](https://chat.deepseek.com/share/npl0dw70maiyxi8x1u)
  перечисляет общие Rust-ускорения для DSH: холодный старт Node, хуки,
  локальные CLI-операции, резидентный воркер, полная переписка ядра.
- `dshr` уже Rust, поэтому применимы только пункты, которые подтверждены
  замерами. Холодный старт (`--version` < 5 мс, `serve` ~29 мс), промпт
  (p95 23 µs), поиск (p95 7.2 мс) и turn-context (p95 0.3 мс) — не проблемы.
- Оригинальный upstream обновлён с GitHub до
  `deepseek-harness@da0d984` = `dsh-v0.2.3-alpha.4` (05.12.2026). Его
  session-persistence, benchmark-набор и architecture notes — основание для
  выбора P1–P3. Пин: [reference/REFERENCE.md](../reference/REFERENCE.md),
  [reference/deepseek-harness.pin.json](../reference/deepseek-harness.pin.json).

## 2. Аудит свежего upstream

Sparse-клон: `reference/dsh-desktop/deepseek-harness` (игнорируется git).
Изучены:

- `packages/session/session-persistence` — handle-модель; `stat`/`list`
  отдают снимок header'а, ревизию и hints (`sizeBytes`), **не читая тела
  журналов**; list переиспользует закэшированные проекции; `listConcurrency=3`.
- `packages/session/session-persistence-jsonl` — bounded write-behind batch:
  фиксированное 200-мс окно от первого события, один durable append на batch,
  обязательный `flush` перед model request и tool side effects; крах теряет
  максимум текущий batch, предыдущие turn'ы целы.
- `benchmarks/session-corpus` (list 3000, search, fork), `session-open`
  (cold open/resume), `workspace-startup` (5300 header-only сессий + счётчики
  readdir/realpath) — обязательные гейты upstream.
- `perf(session-persistence-jsonl)` — первый listing переиспользует обход root;
  `perf(session)` — merge коротких SQLite-фреймов в одной append-транзакции;
  `perf(workspace)` — каждый cwd резолвится один раз с bounded concurrency.

Что не переносится:

| Upstream | Почему не в `dshr` |
|---|---|
| Node cold start / хуки | `dshr` уже нативный; замеры не показывают проблемы |
| Workspace registry и cwd-разрешение | у `dshr` один workspace, сессии не раскладываются по cwd |
| Compression/migrations/handles | формат `dshr` другой; перенос — отдельный проект |
| Client React perf | шелл на Leptos |
| Полная переписка ядра | уже Rust |

## 3. Базовая линия и слабые места

Release 0.1.0, macOS/APFS; горячие пути с тех пор не менялись.

| Замер | Сейчас | Вывод |
|---|---|---|
| prompt build (100 tools) p95 | 23 µs | не трогаем |
| session search 10k p95 | 7.2 мс | не трогаем |
| turn-context 100k p95 | 0.3 мс | не трогаем |
| append + fsync p95 | 4.0 мс/событие | **P3** |
| `serve` до health | ~29 мс | не трогаем |
| one-shot turn | ~20 мс | — |
| turn с 4 шагами/инструментами | 40–50 мс | **P3** |
| `GET /v1/sessions`, 1000 сессий × 201 событие (39 МБ) | 97–108 мс | **P1** |
| `dshr sessions list` на том же сторе | 100–260 мс | **P1** |
| `publish_session` после turn | `store.list()` + повторный `open` | **P1** |
| `grep`/`glob`/`apply_patch` | синхронный обход/`std::fs` в async | **P2** |

Проверка чтения 1000 пар `header.json`+`summary.json` на APFS: ~22–25 мс,
поэтому серверный тёплый list дополнительно кэшируется в памяти (как
cached projections upstream).

## 4. Цели

1. `GET /v1/sessions` (1000 сессий, warm): p95 ≤ 5 мс; cold после обновления
   (stale/нет sidecar) — один разовый скан ≤ 1 с, затем warm; свежий cold ≤ 50 мс.
2. `publish_session`: p95 ≤ 5 мс; без чтения чужих журналов.
3. `dshr sessions list` (1000 сессий, warm): p95 ≤ 30 мс; первый прогон на
   старом сторе делает разовый скан и прогревает sidecar.
4. Turn с 4 шагами/инструментами: p95 ≤ 30 мс.
5. Пока grep/glob/apply_patch работают, тикер/HTTP задерживается ≤ 50 мс.
6. Существующие perf-бюджеты не регрессируют; workspace/web/e2e зелёные.

## 5. P1 — metadata-only list и publish

**Sidecar.** `<session>/summary.json`:
`{"version":1,"turns":N,"events":N,"last_seq":N,"journal_len":N,"journal_mtime_ns":N}`.
Пишется атомарным rename после `TurnEnd`; при `open` пересчитывается, если
`last_seq` разошёлся. `create`/`fork`/`rewind`/`import` сбрасывают/пишут
sidecar; `set_title` его не трогает.

**`SessionStore::list`.** Читает `header.json` + `summary.json`. Доверяет
sidecar, если `journal_len` и `journal_mtime_ns` совпали с текущим `stat`
журнала; иначе — fallback-скан и best-effort перезапись sidecar. Один
`read_dir` корня. Под `#[cfg(test)]` — счётчик чтений журнала, чтобы доказать
отсутствие body-read на горячем пути.

**Сервер.**
- `publish_session`: без `store.list()`; `spawn_blocking(open(id) →
  session_summary_entry(&Session))` → broadcast.
- `session_summary_entry` принимает `&Session`, не открывает повторно.
- `list_sessions` — `spawn_blocking(store.list())`.
- Кэш списка: `Arc<Mutex<SessionListCache>> { loaded_at, summaries }`, TTL 2 с;
  publish/create/title обновляют одну запись; `GET /v1/sessions` отдаёт кэш,
  при истечении перечитывает. Внешние CLI-изменения видны в пределах TTL.
- `internal_session_snapshot` — один `spawn_blocking` на list+50 open.

**CLI.** `sessions list` ускоряется sidecar'ом без изменения вывода.

## 6. P2 — блокирующие fs-инструменты

- `GrepTool`/`GlobTool`: парсинг аргументов/`Regex`/`GlobMatcher` в async;
  `WalkBuilder`, чтение и сопоставление — в `tokio::task::spawn_blocking`.
- `ApplyPatchTool`: `parse_patch` в async; операции `std::fs` — в
  `spawn_blocking`.
- Проверка `ctx.cancel.is_cancelled()` внутри блокирующих циклов;
  `JoinError` → `ToolError::Failed("tool task panicked: …")`.
- Лимиты/формат ответов не меняются.

## 7. P3 — group commit журнала

- `SessionStore::append_batch(&mut Session, Vec<SessionEvent>)`: проверка
  непрерывности `seq`, один буфер, один `write_all`, один `sync_data`.
- Agent: `[TurnStart, UserMessage]` на старте; `[AssistantMessage,
  ToolResult…]` после инструментов перед следующим запросом; `[AssistantMessage,
  TurnEnd]` на финальном шаге; при отмене/ошибке — batch полученных событий +
  `TurnEnd`.
- Это адаптация upstream bounded batching к синхронному store: без фонового
  200-мс таймера, но с обязательным flush перед model request и на границе
  turn. Крах теряет максимум текущий шаг; предыдущие turn'ы целы.
- ADR-045 фиксирует durability-семантику.

## 8. Бюджеты и приёмка

`crates/perf/tests/budgets.rs`:

- существующие 5 бюджетов;
- list 1000×100 (cold, sidecar) p95 ≤ 30 мс;
- open одной 100k-сессии p95 ≤ 5 мс;
- batch 8 событий vs 8 отдельных append;
- серверный тёплый list — unit/integration + ручной замер;
- отмена grep/glob/apply_patch — тесты с предварительно отменённым токеном;
  изоляция подтверждается `spawn_blocking`-путём и ручным замером на
  `worker_threads=1` (детерминированный unit-тест на задержку таймера
  нестабилен на быстрых дисках).

Гейты: `scripts/check.sh`, `cargo test -p dshr-perf --release`,
workspace/web/e2e, `cargo deny`.

## 9. Результаты после реализации

Замеры на macOS/APFS, release, synthetic 1000 сессий:

| Метрика | До | После |
|---|---|---|
| `SessionStore::list` warm (perf-бюджет) | 97–108 мс | **17.7–19.5 мс p95** |
| `GET /v1/sessions` warm (сервер) | ≈ 100 мс | **0.8–0.9 мс** |
| `GET /v1/sessions` cold после обновления | ≈ 100 мс | 370 мс один раз (перезапись sidecar), затем warm |
| `dshr sessions list` warm | 100–260 мс | ~20–30 мс |
| `open` 100k-сессии | — | 2.2 мс p95 |
| append batch 8 событий | 8 × ~3.2 мс | **5.98 мс p95** (один fsync) |
| Turn 4 шага/инструменты (release) | 40–50 мс | **~30 мс** |
| web-e2e | 30/30 | **30/30** |

Примечание: 17.7 мс — p95 `SessionStore::list` по 1000 сессиям с уже
прогретым sidecar; 0.8 мс — серверный тёплый кэш. На старом сторе первый
list сканирует журналы, пересчитывает счётчики и пишет sidecar; это разовая
цена обновления.

## 10. Отложенный Models-порт

- Ветка `models-port-wip`: этап 5 (onboarding) как checkpoint; не мержится.
- `MODELS-PORT.md`: этапы 1–4 — на `main`; этап 5 — WIP; раунд 161 в ветке
  закрыл live apply и R12/R14/R15/R28–R30; этап 7 (исключения, `dist`, e2e,
  полные гейты) — дальнейшая разработка.
- На `main` в P1–P3 Models-файлы не меняются, кроме docs-статуса «Отложено».

## 11. Допущения и риски

- Цель — `dshr`, а не Node-версия DSH; upstream-пин — источник фактов, не
  зависимость сборки.
- Upstream benchmarks не запускаем целиком (1.5 ГБ Zstd-корпус, Node/pnpm);
  берём контракты, бюджеты и architecture notes.
- macOS/APFS: fsync дорог; на Linux P3 даст меньше — бюджеты platform-specific.
- Sidecar/кэш не меняют ответы API; stale-окно ограничено TTL/следующим turn.
- P3 — осознанный durability-компромисс (ADR-045); при недостижении цели
  батчи откатываются к per-event append.
- Новых зависимостей не добавляем.
