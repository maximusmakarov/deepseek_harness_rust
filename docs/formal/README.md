# Формальные модели и верификация

Проект проверяет критические протоколы двумя независимыми формальными
слоями, а весь остальной код — тестами:

1. **TLA+ / TLC** — конкурентные протоколы (approval-gate, capability-билеты
   ассетов, жизненный цикл Cordis-сайдкаров). TLC проверяет инварианты
   (safety) и, где осмысленно, темпоральные свойства (liveness).
2. **Anneal / Lean 4** — скалярный read-only allowlist политики approvals
   (`dshr-kernels::read_only_allowed_code`), для которого доказываются
   отсутствие fault'ов, завершаемость и постусловие «возвращает `true` ровно
   когда код ≤ 5» на MIR Profile v1. Anneal — alpha-инструмент:
   x86-64 Linux, выбранные функции, без ссылок/структур/зависимостей; см.
   [`formal/anneal/README.md`](../../formal/anneal/README.md).
3. **Rust-тесты** — исполняемая проверка каждого действия моделей и
   исчерпывающая эквивалентность перенесённой политики
   ([`docs/testing/test-cases.md`](../testing/test-cases.md)).

Карта покрытия, находки и честные границы — в
[`AUDIT.md`](AUDIT.md).

## TLA+

```sh
./formal/run_tlc.sh            # все пары, локальный JDK 17+ и tla2tools.jar
TLA2TOOLS_JAR=/path/tla2tools.jar ./formal/run_tlc.sh
```

`run_tlc.sh` ищет `tla2tools.jar` в `formal/tools/`, `$TLA2TOOLS_JAR` и нескольких
стандартных местах; `JAVA_HOME` или `/opt/homebrew/opt/openjdk@21` задают JDK.

## Anneal

```sh
# x86-64 Linux, JDK не нужен
cargo install cargo-anneal --version 0.2.0-alpha.16 --locked
cargo anneal setup
./scripts/formal-verify.sh --anneal --require-anneal
```

`scripts/formal-verify.sh` без аргументов запускает TLA+ всегда, а Anneal —
только на x86-64 Linux; на macOS lane пропускается с явным сообщением (если не
передан `--require-anneal`). В CI тяжёлый Anneal-lane вынесен в
`.github/workflows/formal.yml` (schedule/manual и push в `main` при изменениях formal/kernels), а TLA+ — в тот же workflow:
он запускается на push в `main`, на PR, затрагивающие `formal/**` или
`crates/kernels/**`, и по расписанию.

## Модели

| Модель | Что формализует | Конфиги | Инварианты |
|---|---|---|---|
| `CordisSupervisor.tla` | жизненный цикл sidecar'ов, zero-downtime reload и hot-swap реестра инструментов (`CordisManager`, `ToolRegistry`) | safety (`AllowReload=TRUE`, `AllowFailure=TRUE`), liveness (`AllowReload=FALSE`, `AllowFailure=FALSE`) | `RegisteredImpliesStarted`, `StoppedHasNoTools`, `RunningGenerationMatches`, `GenerationSound`, `InflightSound`, `ReloadPreservesService`; liveness `<>[] enabled ~> <>[] running`, `<>[] disabled ~> <>[] stopped` |
| `ClientAssets.tla` | capability-билеты для ассетов клиентской половины | `MaxRequests=3`, `MaxTick=4`, `TTL=2` | `ServedIssued`, `ServedConfined`, `ServedWithinTTL`, `OutsideNeverAllowed`, `UnissuedNeverAllowed`, `LateNeverAllowed`, `OneTicketPerCapability`, `IssuedExactness` |
| `ApprovalGate.tla` | approval-gate агентского цикла, включая отмену pending-решений | safety (`Policy="ask"`), liveness (каждое pending-решение рано или поздно принято) | `NoUnapprovedExecution`, `ExecutedNotDenied`, `ApprovalDecisionDisjoint`, `PendingUndecided`, `FinishedTurnClean`; liveness `PendingEventuallyDecided` |

## Абстракции и что не моделируется

- `CordisSupervisor`: набор инструментов плагина — один атомарный элемент
  реестра (`registered[p]`); сам реестр — множество таких элементов.
  `MaxGen` — бюджет состояний, а не ограничение реализации (u64-генерации не
  переполняются). Релоад-шторм и перезапуск процесса не моделируются:
  liveness проверяется при стабильном конфиге и выключенном триггере reload.
  Zero-downtime reload моделируется фазой `reloading`: старые инструменты
  остаются зарегистрированными, пока новый sidecar подключается, затем
  `ConnectReload` атомарно меняет generation; `FailReload` возвращает старый
  running-generation. Реальная смерть sidecar замечается лениво (по ошибке
  вызова), поэтому фаза `failed` — абстракция восстановления, а не отдельное
  состояние супервизора.
- `ClientAssets`: один плагин; `InsidePaths`/`OutsidePaths` — абстракция
  принадлежности файла пакету. Криптография билета не моделируется (билет —
  непрозрачный идентификатор; TTL и scope — моделируются). TTL строгий:
  билет действует при `now < expires`; `now == expires` — уже истёк.
- `ApprovalGate`: инструменты — атомарные действия без аргументов; политика
  `never` соответствует `DangerFull`-режиму, `ask` — approvals в UI. Политика
  `never` — нижняя граница «спрашиваний»: код может спросить для unknown-
  инструмента или write вне workspace, но safety-контракт
  `NoUnapprovedExecution` проверяется для `ask`.
- Anneal: Profile v1 поддерживает только скалярные/fieldless-enum функции без
  вызовов; `read_only_allowed_code` специально сделан call-free, а полная
  `decide_code` (`u8`/`bool`) и тонкая обёртка `decide` со структурами/строками
  покрыты тестами и TLA. Anneal-лейн доказывает safety/termination **и**
  функциональное постусловие `read_only_guard` (раунд 249); `decide_code`
  остаётся вне scope.

## Результаты

Все пять пар TLC проходят без нарушений (`./formal/run_tlc.sh` → `all models
checked`); `CordisSupervisor.cfg` проверяет 84 100 достижимых состояний.
Предупреждения TLC о совпадении fingerprint'ов в больших прогонах — артефакт
64-битных хешей, а не ошибка модели.

Anneal-лейн (x86-64 Linux) проверяет `dshr-kernels::read_only_allowed_code` —
safety/termination и постусловие `read_only_guard`; receipt содержит scope,
assumptions и digest'ы входов. На macOS lane не запускается —
это ограничение alpha-инструмента, а не проекта.

Найденные моделью дефекты формализации (исправлены в моделях, не в коде):
`Start` без снятия stale-инструментов нарушал `RegisteredImpliesStarted`;
`Stop` при включённом желании и `WF(Stop)` делали недостижимой liveness;
`Cancel` без очистки `pending` нарушал `FinishedTurnClean`.

Аудит 09.12.2026 добавил: дефект кода — отмена turn'а не очищала pending
approval (F1); дефекты спецификаций — reload-модель расходилась с
zero-downtime реализацией (F2), `Call`/`FinishCall` делали `InflightSound`
вакуумным (F3), TTL-граница `<=`/`<` (F4); дефект каталога тестов — AGT-08 без
теста (F5). Подробности и статусы — в [`AUDIT.md`](AUDIT.md).

## Связь с тестами

Каждое действие модели имеет тест-кейс в
[`docs/testing/test-cases.md`](../testing/test-cases.md) (секции `SUP`, `REG`,
`CLI`, `AGT`). Модель — источник сценариев, тест — исполняемая проверка.
Исключение — абстракции, перечисленные выше: для них тест проверяет
реализацию, а модель — протокол.
