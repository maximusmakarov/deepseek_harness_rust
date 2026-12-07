# 045. Group commit журнала сессий: батчи на границах шага

- **Статус:** Accepted
- **Дата:** 2026-12-07
- **Уточняет:** [PERF-PLAN](../PERF-PLAN.md) P3, [MODELS-PORT](../MODELS-PORT.md) (не связано)
- **Влияет на:** session-jsonl, agent, ARCHITECTURE §20, PERF-PLAN

## Контекст

`SessionStore::append` пишет одну строку и вызывает `sync_data` на каждое
событие. На macOS/APFS замер p95 — **4.0 мс** на append; turn с 4 шагами и
тремя инструментами пишет 8 событий, то есть ~30 мс только на fsync. Это
самый заметный фиксированный overhead harness после сканирования истории.

Upstream `deepseek-harness` `0.2.3-alpha.4` решает то же место bounded
write-behind batching: фиксированное окно, один durable append на batch,
обязательный `flush` перед model request и tool side effects; крах теряет
максимум текущий batch, предыдущие turn'ы целы
(`.agents/notes/archived/architecture/2026-08-08-bounded-session-persistence-write-batching.md`).

## Решение

Добавлен `SessionStore::append_batch(&mut Session, Vec<SessionEvent>)`:
проверка непрерывности `seq`, сериализация всех строк в один буфер, один
`write_all`, один `sync_data`, затем `events.extend`. `append` делегирует в
`append_batch` с одним событием.

Агент батчит события на границах шага:

- `[TurnStart, UserMessage]` — на старте turn;
- `[AssistantMessage, ToolResult…]` — после выполнения инструментов, до
  следующего запроса к модели;
- `[AssistantMessage, TurnEnd]` — на финальном шаге;
- при отмене/ошибке/бюджете — уже полученные события шага плюс `TurnEnd`
  одним batch'ем;
- ошибка провайдера — `[AssistantAttempt, TurnEnd]` одним batch'ем.

Это адаптация upstream к синхронному store: фонового 200-мс таймера нет,
потому что `append` синхронный и возвращает ошибку вызывающему; границы
flush'а совпадают с model request и концом turn, как mandatory barriers
upstream.

## Последствия

- Turn с 4 шагами пишет 3–4 batch'а вместо 8+ отдельных append; на APFS
  экономия ~15–25 мс.
- Предыдущие turn'ы остаются durable; построчная целостность журнала и
  восстановление torn-tail не меняются. При падении теряется максимум
  незавершённый шаг/батч, а не весь журнал.
- `derive_messages` видит события после batch'а; порядок и `seq` не меняются.
- На Linux, где fsync дешевле, выигрыш меньше; бюджет в `crates/perf`
  сравнивает batch с индивидуальными append, а не абсолютное время.

## Альтернативы

- **Оставить fsync на каждое событие** — отклонено: измеренный overhead 30 мс
  на turn.
- **Фоновый writer с 200-мс таймером** — отклонено: требует async-очереди,
  меняет обработку ошибок и добавляет таймер; step-batch даёт основной выигрыш
  без новой архитектуры.
- **Писать только в конце turn** — отклонено: слишком большое окно потери и
  ломает наблюдаемость незавершённого turn'а.
