# Anneal: верификация решающего ядра approvals

Anneal — формальный верификатор Rust от Google: он компилирует выбранную
функцию в MIR, отдаёт её в Lean 4 и проверяет доказательство соответствия
спецификации. Это alpha-инструмент (`0.2.0-alpha.16`), и его профиль очень
узкий; этот каталог фиксирует ровно то, что он проверяет, и то, что он **не**
проверяет.

## Что проверяется

| | |
|---|---|
| Крейт | `crates/kernels` (`dshr-kernels`, без зависимостей, `#![no_std]`) |
| Функция | `read_only_allowed_code` — скалярный read-only allowlist политики approvals |
| Scope | `selected_unit`, MIR Profile v1 |
| Платформа | x86-64 Linux (glibc), Rust/Lean из закреплённого toolchain |
| Доказано | отсутствие fault'ов/UB и завершаемость предиката для всех валидных входов (`BodyVerified`); receipt: `selected_unit_verified`, `axioms=[propext]`, 0 sorry |
| Не доказано | функциональное постусловие всей политики: `Specs.property = True`; receipt даёт warning `trivial_property` и 1/59 required bodies |

Сводка последнего прогона — [`receipt-summary.json`](receipt-summary.json) (полный
receipt пишет `scripts/formal-verify.sh`/CI; в репозиторий он не коммитится из-за
абсолютных путей и digest'ов).

`read_only_allowed_code` специально сделан **call-free** и принимает только `u8`:
Profile v1 отвергает ссылки, строки, структуры и внешние вызовы, а enum-аргументы
не входят в абстрактный домен `AutoProve`. Тонкая обёртка `decide` (структуры `PolicyInputs`,
`PathState`, `Decision`) остаётся вне Anneal; её поведение проверяется
исчерпывающим тестом `kernel_matches_the_original_policy_matrix` в
`crates/agent`, который сравнивает вердикт и текст причины со старой
реализацией на полном конечном наборе классов входов.

Функциональный контракт протокола (кто и когда может исполняться) проверяет
TLA-модель [`formal/ApprovalGate.tla`](../ApprovalGate.tla). Anneal-лейн
отвечает на другой вопрос: ядро политики не падает, не зацикливается и не
имеет неопределённого поведения.

## Запуск

Требуется x86-64 Linux. На macOS lane честно пропускается (это ограничение
alpha-инструмента, а не проекта).

```sh
cargo install cargo-anneal --version 0.2.0-alpha.16 --locked
cargo anneal setup

# из корня репозитория
./scripts/formal-verify.sh --anneal --require-anneal

# эквивалент с явным request:
cargo anneal verify --request formal/anneal/request.json
```

`scripts/formal-verify.sh` не передаёт `--capture/--sysroot/--lean`: с матчащимся
`cargo-anneal` alpha.16 это позволяет использовать prebuilt Lean-кэш. Явные пути
нужны только для отладки нестандартной установки. Переменные:

- `ANNEAL_RECEIPT=/path/receipt.json` — записать Receipt Schema v3.
- `ANNEAL_ARTIFACTS=/path/artifacts` — сохранить capture/Lean-артефакты
  (каталог должен быть новым; скрипт удаляет его перед запуском).

CI-джоба `.github/workflows/formal.yml` запускает этот lane на
`ubuntu-24.04` по расписанию, вручную и на push в `main` при изменениях
`formal/**`/`crates/kernels/**`, с кэшем `~/.cache/anneal`. На Ubuntu 24.04
нужен AppArmor-профиль для `bwrap` (он включён в workflow), иначе `ExecSeal`
fail-closed.

## Пиннинг

| Компонент | Значение |
|---|---|
| `cargo-anneal` | `0.2.0-alpha.16` (crates.io) |
| Toolchain release | `anneal-toolchain-8e11dc48c59a-a9789be44093a2e1` |
| Архив | `anneal-toolchain-linux-x86_64.tar.zst` |
| SHA-256 архива | `a9789be44093a2e13e6fc375b256c9c6d1cb09325784fdaa825f4bca9e41f87c` |

Не подменяйте `cargo-anneal` более новой версией из `main`: CLI и capture
binary должны быть из одного релиза, иначе capture падает на несовпадении
флагов (проверено: `main` передаёт `--allow-foreign-exports`, которого нет в
alpha.16). Сборка `0.0.0-dev` тоже не подходит: она генерирует
`Expected.claim` в терминах `UnitTheoremV2`/`CrateV2` и отклоняет v1-
`Spec.lean` на spec-preflight. Проверяйте `cargo anneal --version` перед
прогоном.

## Структура

```
formal/anneal/
├── request.json   # что компилировать: crates/kernels, selected_unit read_only_allowed_code
├── Spec.lean      # Specs (safety=True, property=True) + границы
├── Proof.lean     # AutoProve: BodyVerified для всех тел
└── README.md
```

`Spec.lean` не импортирует `Anneal.*` (требование spec-preflight), а
`Proof.lean` использует `Anneal.AiPcc.MirPcc.AutoProve`:
`read_only_allowed_code` ациклическая и без вызовов, поэтому `autoVerifyAcyclic`
разряжает `BodyVerified` одним проходом. Если функция перестанет быть
call-free, доказательство сломается — это намеренный страж, а не случайность.

## Что дальше

1. Поднять `Specs.property` до настоящего постусловия для
   `read_only_allowed_code` («результат — `true` ровно когда числовой код
   ≤ 5») и доказать `Behavior`/`wpProg` **вручную** через
   `Anneal.MirWp.Execution` (`Executes`/`Runs`) по шаблону `google/anneal`
   `tests/corpora/scalar_specs/annotated_id`. `AutoProve` этого не умеет, а
   `decide_code` в scope не добавляется: после инаlining guard
   `AutoProve.autoVerifyAcyclic` всё равно не равен `true` (проверено в
   раунде 240). Наивный `unfold evalStep` не нормализует
   `activeFrameBody`/`mkState` – нужны inversion-леммы `Reflection.lean` или
   явные `change`/`rw` по одному шагу, как в `multi_u32_add`. Раунд 248
   собрал helper'ы (`write_i8`/`write_bool`, `evalPrimitiveOperand_move`/`_const`)
   и шаг `Le` через `Anneal.LoopInv.evalStatement_assign_binaryOp`; остался
   недостающий мост `evalStep` одного кадра (см. строку Anneal в TECH-DEBT):
   без него `match activeFrameBody …` держит `body`/`stmt` переменными и
   `evalStatement`-уравнение не применяется.
2. Расширить профиль до v2 для функций с `&str`/структурами, если Anneal
   стабилизирует v2; пока это экспериментально.
3. Не ослаблять `Specs.safety`/`property` ради прохождения proof'а. Любое
   ослабление — отдельное решение с записью в AUDIT.
