# Conformance: реальные плагины DSH под sidecar dshr

Матрица снята 16.11.2026 прогоном [scripts/conformance.py](../scripts/conformance.py):
для каждого пакета создаётся чистый `<home>`, ставится `dshr plugin npm add`,
затем `dshr prompt` монтирует host-половину через sidecar, а из вывода
собираются имена инструментов (`cordis__<plugin>__*`) и команд
(`cmd__<plugin>__*`) и все предупреждения.

Node: pack `node@22.11.0` (кроме случая, отмеченного ниже). Установка идёт из
публичного registry, поэтому числа пакетов включают peer'ы и транзитивные
зависимости.

| Плагин | Установка | Пакетов | Инструменты | Команды | Итог |
|---|---|---|---|---|---|
| `dsh-remote@1.2.0` | ok | 59 | **21** (`rw_*`) | 3 (`remote`, `remote-forget-key`, `remote-ignore`) | работает |
| `dsh-mnemon@0.5.46` | ok | 54 | **3** (`mnemon_view_route`, `mnemon_view_action`, `mnemon_subagent_result`) | 1 (`mnemon`) | работает |
| `dsh-plugin-debugging@0.8.1` | ok | 36 | **8** (`dsh_diagnose_plugin_load`, `dsh_dump_config`, `dsh_hot_reload`, …) | — | работает |
| `dsh-session-superagent@0.10.12` | ok | 12 | — | — | нужен Node ≥ 22.15: плагин импортирует `zstdDecompressSync` из `node:zlib`; на node 22.11 sidecar подсказывает про Node, с Node 26 монтируется |
| `@kt11/dsh-deepseek-balance@0.2.1` | ok | 1 | — | — | host-половина без инструментов: отдаёт HTTP-маршруты (`/v1/plugins/...`), проверено в C1 |
| `@ruoyang/dsh-plugin-deepseek-balance@1.0.2` | ok | 1 | — | — | host-половина без инструментов |
| `dsh-genui@0.3.3` | ok | 122 | — | — | клиентская половина (UI), host-инструментов нет |
| `dsh-plugin-codegraph-panel@0.6.5` | ok | 2 | — | — | клиентская половина (панель), host-инструментов нет |
| `dsh-plugin-studio@0.3.1` | ok | 14 | — | — | клиентская половина (настройки), host-инструментов нет |
| `dsh-plugin-notify@0.1.1` | ok | 467 | **2** (`notify_user`, `user_activity`) | 1 (`notify`) | работает (большое дерево: ~6,5 мин на установку) |
| `dsh-plugin-market@1.3.0` | ok | 15 | — | — | клиентская половина (сайдбар) + HTTP-маршруты `/plugin-market/*`; в опубликованном пакете `workspace:^` и `link:` спеки — с раунда 225 резолвер переписывает их в registry-latest с WARN (`@deepseek-ai/cordis` 4.1.0, `@deepseek-ai/schemastery` 3.19.0) |

## Что это значит

- **Четыре плагина с host-инструментами работают end-to-end** (`dsh-remote`,
  `dsh-mnemon`, `dsh-plugin-debugging`, `dsh-plugin-notify`): sidecar поднимает их половину, отдаёт
  инструменты агенту и исполняет их; `dsh-remote` дополнительно публикует
  команды, которые видны агенту (`cmd__dsh-remote__*`) и по HTTP
  (`/v1/commands`).
- **Четыре плагина — клиентские половины** без host-инструментов: их UI
  монтируется отдельным треком C-lite (React/слоты), в этой матрице проверяется
  только то, что host-половина не ломает запуск.
- **Один плагин требует более новый Node** (`dsh-session-superagent`): sidecar
  теперь подсказывает это в предупреждении («the plugin needs a newer Node»),
  а `dshr runtime install node@24 …` закрывает требование.
- **Плагин с испорченным апстрим-манифестом теперь ставится**
  (`dsh-plugin-market`): в опубликованном пакете остались `workspace:^` и
  `link:` спеки, которые из registry не разрешить. С раунда 225 резолвер
  подставляет registry-latest для `workspace:*`/`^`/`~` и `link:`/`file:`/
  `portal:`, печатает WARN с именем и спекой, а `workspace:<range>` сохраняет
  диапазон; `npm:`-алиасы и git-URL по-прежнему отклоняются.

## Триаж вне матрицы (раунд 222)

`@michengai/dsh-skills-manager@1.4.8` раньше значился падающим на инициализации.
Проверка на текущем sidecar:

```sh
dshr plugin npm add @michengai/dsh-skills-manager@1.4.8   # 357–395 пакетов
dshr serve --port <port>                                  # GET /v1/plugins/status
printf 'say ok\n' | dshr prompt                           # список инструментов
```

Плагин применяется и регистрирует `cordis__@michengai/dsh-skills-manager__create_skill`
(видно и в `/v1/plugins/status`, и в выводе `dshr prompt`). Настоящий разрыв был
не в падении: sidecar не давал сервис `skills`, поэтому
`ctx.skills.registerProvider(...)` бросал TypeError, `ctx.effect` логировал его
(`[cordis] effect failed`) и продолжал — внешние skill-провайдеры не
регистрировались. Закрыто в раунде 223 ([ADR-050](../adr/050-plugin-skill-providers.md)):
провайдеры плагина теперь доезжают до tool-а `skill` (список без аргументов,
тело — по запросу).

Отдельное наблюдение по харнессу: на «холодном» home `conformance.py` показал
для этого плагина `tools=0`, хотя на прогретом home тот же `dshr prompt` печатает
`create_skill`; причина не выяснена, поэтому набор матрицы (n=11) не менялся.

## Как повторить

```sh
# один раз: runtime pack (или DSHR_NODE с системным node)
dshr runtime install node@22.11.0 --from <tar.gz|zip> --sha256 <hex>
# матрица
python3 scripts/conformance.py --dshr ./target/debug/dshr \
    --node-pack ~/.dshr/runtimes --out /tmp/conformance
```

Скрипт пишет `conformance.json` (машинный формат) и печатает таблицу; для
регулярного прогона его стоит вызывать в nightly-CI с `DSHR_NODE` вместо пака.
