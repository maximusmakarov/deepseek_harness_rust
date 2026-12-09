# Аудит реализации по формальным спецификациям

**Дата:** 09.12.2026 · **Область:** весь workspace `dshr` (36 крейтов) + desktop
**Инструменты:** TLC 2.19 (TLA+), Anneal 0.2.0-alpha.16 (Lean 4), Rust 1.100
**Статус:** аудит завершён, найденные дефекты исправлены, проверки перезапущены.

Документ отвечает на три вопроса: что именно проверено формально, где
спецификация расходилась с реализацией, и что осталось вне формальной
верификации. Он не заменяет отчёт Anneal: машинно-проверяемый результат —
это receipt, а здесь — карта покрытия и журнал находок.

## 1. Метод

Проверка шла тремя независимыми слоями:

1. **TLA+ (TLC).** Пять пар `.tla`/`.cfg` в [`formal/`](../../formal/) проверяют
   safety и liveness трёх протоколов: approval-gate, capability-билеты
   клиентских ассетов и жизненный цикл Cordis-сайдкаров.
2. **Anneal (Lean 4).** Выделенное чистое ядро политики approvals
   (`dshr-kernels::read_only_allowed_code`) проверяется на отсутствие fault'ов и
   завершаемость для всех входов профиля MIR Profile v1. Это единственный
   участок workspace, который укладывается в альфа-профиль Anneal
   (x86-64 Linux, без ссылок/структур/внешних зависимостей; аргументы — `bool`/`u8`-коды).
3. **Rust-тесты.** Для каждого действия TLA-модели есть исполняемый тест
   ([`docs/testing/test-cases.md`](../testing/test-cases.md)); для переноса
   политики в ядро добавлен матричный тест эквивалентности (4 режима × 5 access ×
   5 пресетов × 17 имён × 4 формы `path` = 6 800 случаев) плюс отдельный тест
   для ненормализованного workspace.

## 2. Находки

| ID | Где | Суть | Severity | Статус |
|---|---|---|---|---|
| **F1** | `crates/agent`, `crates/server` | Отмена turn'а во время ожидания approval не пробуждала ожидающий `Approver`: `cancel_turn` только отменял токен, а `check()` ждал oneshot. Turn мог висеть до ответа UI; `HttpApprover` оставлял запись в `approvals`. TLA `ApprovalGate!Cancel` требует очистки `pending`. | **High** | Исправлено: `check()` использует `biased select!` с `cancel.cancelled()`, повторно проверяет токен перед запуском инструмента, `cancel_turn` дренирует approvals и questions, `HttpApprover` снимает слот RAII-гардом, `ask_user` ждёт ответ через `select!` с токеном, а отмена пишет синтетический `ToolResult{cancelled}` + `TurnEnd{Cancelled}`. Тесты: agent `cancellation_clears_a_pending_approval`, `cancellation_wins_a_race_with_a_ready_approval`, server `cancel_denies_every_pending_approval`, `dropping_a_pending_http_approval_removes_its_slot`. |
| **F2** | `formal/CordisSupervisor.tla` | Модель описывала reload как «снять инструменты → подключиться», а код делает zero-downtime swap: старые инструменты остаются зарегистрированными, пока новый sidecar подключается, затем `replace_prefix` меняет их атомарно; при ошибке старый generation восстанавливается. Инвариант `RegisteredImpliesStarted` запрещал `registered` в `starting`, т.е. модель отвергала реальное (более безопасное) поведение. | **High (spec)** | Модель переписана: фаза `reloading`, действия `Retry`/`ConnectReload`/`FailReload`, инвариант `ReloadPreservesService`. TLC: 84 100 достижимых состояний, safety + liveness проходят. |
| **F3** | `formal/CordisSupervisor.tla` | `Call` и `FinishCall` одновременно присваивали `inflight'` и включали `inflight` в `UNCHANGED`. Оба действия были невыполнимы: `inflight` всегда пуст, а `InflightSound` — вакуумный. Модель «доказывала» свойство, которое не проверяло ни одного вызова. | **High (spec)** | `inflight` убран из `UNCHANGED`; `Call`/`FinishCall` satisfiable, TLC исследует 84 100 состояний. |
| **F4** | `formal/ClientAssets.tla` | Граница TTL: код принимает билет при `expires > now`, модель — при `now <= Expiry`; `LateNeverAllowed` ловила только `at > Expiry`. На границе `now == expires` модель разрешала то, что код запрещает. | **Medium (spec)** | Модель приведена к строгому `<`; добавлен комментарий о равенстве как «уже истёк». |
| **F5** | `docs/testing/test-cases.md` | AGT-08 («отмена при pending-approval очищает ожидания») был помечен ✅ без автоматического теста. | **Medium (docs)** | Добавлены два теста (F1), статус подтверждён. |
| **F6** | `formal/ApprovalGate.tla` | Политика `never` в модели разрешает всё, а `DangerFull` в коде всё ещё спрашивает для unknown-инструментов и write вне workspace. Модель — нижняя граница «спрашиваний», а не точная трассировка. | Low | Задокументировано в разделе абстракций; safety-свойство `NoUnapprovedExecution` проверяется только для `Policy="ask"`, что и является контрактом. |
| **F7** | `crates/cordis` | Модель имеет явную фазу `failed`/`Crash`, а реализация замечает смерть sidecar лениво (по ошибке вызова) и не выставляет фазу. Это абстракция, а не нарушение safety: инструменты остаются зарегистрированными, вызовы падают, reload восстанавливает. | Low | Задокументировано; `Retry` моделирует восстановление после такого отказа. |
| **F8** | `formal/anneal` | Anneal alpha проверяет только `dshr-kernels::read_only_allowed_code` (Profile v1) и свойство `True` — это safety/termination предиката, не функциональный контракт всей политики. Функциональная часть покрыта TLA и матричным тестом эквивалентности. | Boundary | Явно зафиксировано в `Spec.lean` и README; receipt содержит assumptions. |
| **F9** | `formal/anneal` | Попытка закрыть функциональный контракт (раунд 240) показала границу инструмента: `decide_code` не проходит `AutoProve` даже после inlining скалярного guard (`autoVerifyAcyclic` не равен `true`), а для `read_only_allowed_code` постусловие требует ручного `Executes`/`Runs`-вывода; наивный `unfold evalStep` не нормализует `activeFrameBody`/`mkState`. | Boundary | `Specs.property` остаётся `True`; в TECH-DEBT заведена строка, следующий шаг — ручной WP-вывод по шаблону `annotated_id` (google/anneal), с обязательным alpha.16. |

## 3. Что проверено формально

### TLA+ (TLC)

| Модель | Проверяет | Результат |
|---|---|---|
| `ApprovalGate.cfg` | `NoUnapprovedExecution`, `ExecutedNotDenied`, `ApprovalDecisionDisjoint`, `PendingUndecided`, `FinishedTurnClean` | ✅ |
| `ApprovalGateLive.cfg` | `PendingEventuallyDecided` | ✅ |
| `ClientAssets.cfg` | `ServedIssued`, `ServedConfined`, `ServedWithinTTL`, `OutsideNeverAllowed`, `UnissuedNeverAllowed`, `LateNeverAllowed`, `OneTicketPerCapability`, `IssuedExactness` | ✅ |
| `CordisSupervisor.cfg` | `RegisteredImpliesStarted`, `StoppedHasNoTools`, `RunningGenerationMatches`, `GenerationSound`, `InflightSound`, `ReloadPreservesService` | ✅ 84 100 состояний |
| `CordisSupervisorLiveness.cfg` | `<>[] enabled ~> <>[] running`, `<>[] disabled ~> <>[] stopped` | ✅ |

### Anneal (Lean 4)

- Цель: `crates/kernels/src/lib.rs`, `selected_unit` `read_only_allowed_code`.
- Профиль: MIR Profile v1, x86-64 Linux, без `unsafe`, без вызовов.
- Доказано: `BodyVerified` (нет fault'ов/UB) и завершаемость предиката для всех
  валидных входов; `Specs.property = True` — функциональный контракт всей
  политики не заявлен. Полная `decide_code` проверяется матричным тестом и TLA.
- Receipt: `status = selected_unit_verified`, `scope.roots =
  ["read_only_allowed_code"]`, `axioms = [propext]`, `0 sorry`,
  4 760 replay'ed kernel declarations. Это **не** «весь крейт»: 1 из 59
  required bodies проверен, 117 тел/владельцев остались unverified; receipt
  содержит anti-vacuity warning `trivial_property` (свойство `True`) и
  assumptions о pinned compiler/pointer-free MIR/Tier 2 containment. Сводка —
  [`formal/anneal/receipt-summary.json`](../../formal/anneal/receipt-summary.json).
- Ограничение: `cargo-anneal` и toolchain — alpha; на macOS lane
  пропускается, CI-джоба `formal.yml` запускает его на `ubuntu-24.04`.

### Rust-тесты

- `kernel_matches_the_original_policy_matrix` — 6 800 комбинаций
  (4 режима × 5 access × 5 пресетов × 17 имён × 4 формы `path`): вердикт и
  текст причины совпадают со старой реализацией.
- `cancellation_clears_a_pending_approval` — отмена не исполняет инструмент,
  добавляет парный `ToolResult{cancelled}` и пишет `TurnEnd{Cancelled}`.
- `cancellation_clears_a_pending_question` — отмена во время `ask_user`
  освобождает turn и не оставляет вопрос. Тест сервера
  `cancel_clears_every_pending_question` очищает `questions`.
- `cancellation_wins_a_race_with_a_ready_approval` — готовый approval не
  обгоняет отмену: файл не создаётся.
- `dropping_a_pending_http_approval_removes_its_slot` — слот снимается при
  drop будущего approval.
- `cancel_denies_every_pending_approval` — сервер отклоняет все ожидающие
  approvals.
- Полный `cargo test --workspace` — 577 тестов, 0 падений (см. раздел 6).

## 4. Покрытие по крейтам

«Формальная модель» — TLA+ или Anneal; «тесты» — unit/integration/e2e.
Прочерк в формальной колонке означает «вне профиля текущих моделей», а не
«не проверено вообще».

| Группа | Крейты | Формальная модель | Тесты |
|---|---|---|---|
| Ядро политики | `kernels` | **Anneal**: safety/termination `read_only_allowed_code`; TLA `ApprovalGate` для протокола | эквивалентность + инварианты |
| Агент | `agent` | TLA `ApprovalGate` (approvals, cancel) | AGT-01…AGT-11 |
| Cordis/плагины | `cordis`, `npm` | TLA `CordisSupervisor` (reload, crash, generations) | SUP/REG + runtime/npm |
| Сервер/ассеты | `server` | TLA `ClientAssets` (scope/TTL/capability) | CLI/SRV + HTTP/SSE |
| Инструменты | `tools`, `search`, `jobs`, `schedule`, `team`, `workflow`, `skills`, `prompt`, `compaction` | — (I/O, async, внешние процессы) | unit/integration |
| LLM | `llm`, `llm-deepseek`, `llm-openai`, `llm-mock` | — (сеть, SSE) | wire/replay/mock |
| Сессии | `session`, `session-jsonl` | — (персистентность) | append/resume/fork |
| Песочница/ОС | `sandbox` | — (`unsafe`/syscalls; вне Profile v1) | platform tests |
| MCP/ACP/SDK | `mcp`, `acp`, `sdk` | — (протоколы/сеть) | integration |
| Редактор/браузер/Office | `lsp`, `browser`, `office` | — (внешние процессы/форматы) | integration/e2e |
| WASM/подпись/сборка | `wasm`, `sign`, `perf`, `attachment`, `config`, `core`, `i18n` | — | unit |
| Интерфейсы | `tui`, `cli` | — | unit/e2e |
| Desktop | `crates/desktop` | — (Tauri/ОС) | 38 тестов |

## 5. Что не проверено (честно)

- **Не доказан функциональный контракт `decide_code`.** Anneal-лейн проверяет
  только скалярный предикат `read_only_allowed_code` (safety/termination);
  полная политика проверяется матричным тестом и TLA, а не Lean-теоремой о
  возвращаемом значении. Раунд 240 проверил два обхода: `decide_code`
  (call-free после inlining) не проходит `AutoProve`, а постусловие guard требует
  ручного `Executes`/`Runs`-вывода; готовый шаблон — `annotated_id` из
  `google/anneal`, и он требует именно alpha.16 (dev-сборка генерирует v2-claim). Попытка проверить саму `decide_code` через
  `AutoProve` возвращает `false` уже на block 1 (prefix-проверка
  `checkAllBlocksCert`; точную причину AutoProve не сообщает), поэтому в
  Anneal вынесен скалярный предикат; полная функция — зафиксированный долг,
  а не «доказано».
- **Anneal не покрывает 35 из 36 крейтов.** Причины: зависимости, ссылки,
  строки, heap, async, FFI, `unsafe`; Profile v1 их отвергает. Расширение —
  Profile v2 / поэтапные spec'и, а не «прогон всего workspace».
- **TLA-модели абстрактны.** `ClientAssets` не моделирует криптографию и
  коллизии UUID; `CordisSupervisor` — реальный Node-сайдкар и тайминги;
  `ApprovalGate` — строковые аргументы инструментов и UI. Модель проверяет
  протокол, а не байты.
- **Liveness TLC** проверена для стабильного конфига (`AllowReload=FALSE` в
  liveness-конфиге); reload-шторм и падения процессов не входят в liveness.
- **Платформа Anneal.** Локально на macOS lane не запускается; результат
  получен на x86-64 Linux VM. CI-джоба `formal.yml` — scheduled/manual и push в `main` при изменениях
  formal/kernels, чтобы не качать 900 МБ на каждый PR.

## 6. Воспроизведение

```sh
# TLA+ (JDK 17+ и tla2tools.jar; путь можно задать TLA2TOOLS_JAR)
./formal/run_tlc.sh

# Anneal: x86-64 Linux, cargo-anneal 0.2.0-alpha.16
cargo install cargo-anneal --version 0.2.0-alpha.16 --locked
cargo anneal setup
./scripts/formal-verify.sh --anneal --require-anneal

# Оба слоя; на macOS Anneal честно пропускается (если не --require-anneal)
./scripts/formal-verify.sh
```

Полный прогон Rust-проверок:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## 7. История изменений моделей

Предыдущая версия `CordisSupervisor.tla` уже находила дефекты формализации
(`Start` без снятия stale-инструментов, `Stop`/`WF(Stop)`, `Cancel` без
очистки `pending`) — они исправлялись в модели, не в коде. Этот аудит добавил
F1–F5: один дефект кода (F1), три дефекта спецификации (F2–F4) и один дефект
каталога тестов (F5).
