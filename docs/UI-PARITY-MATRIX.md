# UI-паритет с DSH: матрица экранов и компонентов

**Этап:** 0 плана [UI-PARITY-PLAN](UI-PARITY-PLAN.md).
**Визуальный эталон:** установленный DeepSeek Harness `0.2.2-rc.5`
(пакеты клиентского UI лицензированы MIT).
**Важно:** upstream-пин parity в репозитории (`39163dd`) может отличаться от
установленного `rc.5`; для внешнего вида используем установленный UI, для
семантики — reference-исходники.

## 1. Базовые геометрия и токены

| Параметр | Значение DSH | Где |
|---|---|---|
| Sidebar default / min / max | 280 / 264 / 420 px | `dsh-client-ui-layout/src/client/columns.ts` |
| Sidebar collapsed | 56 px | там же |
| Sidebar auto-collapse | < 1024 px | там же |
| Sidebar drawer | < 768 px | там же |
| Center min | 400 px | там же |
| Chat content width | `min(100% − 32px, 920px)` | `ConversationRoot.module.css` |
| Composer max width | `chat + 32px` | там же |
| Composer side clearance | 16 px (8 px narrow) | там же |
| Radius scale | 4 / 8 / 12 / 16 / 20 / 28 px | `dsh-client-ui-theme/src/styles/base.css` |
| Dark theme hook | `body[data-ds-dark-theme]` | `design-platform.css` |
| Fonts | system sans + code stack; Montserrat только brand | `base.css` / `brand-font.css` |

Токены: официальные `--dsw-static-*` и `--dsw-alias-*`; shell использует их
напрямую, переходный слой `--dshr-*` — только для старых классов.

## 2. Матрица экранов

| Область | DSH reference | Текущий dshr | Главный разрыв | Этап |
|---|---|---|---|---|
| App frame | `dsh-client-ui-layout/AppFrame` (grid sidebar/center/rightbar, drag handles) | `header` + `main` + `aside#sessions` + `section#chat` | нет grid-треков, rightbar, drag/collapse | 2 |
| Sidebar | `dsh-client-ui-sidebar/SidebarRoot` (brand, new session, sessions, footer) | `aside#sessions` со списком кнопок | нет бренда, группировки, active, collapse | 2 |
| Header | `conversation/ConversationHeader` (title/actions) | глобальный `header` с token/connect/theme | неверная структура; controls не на месте | 2 |
| Status bar | `ConversationHeader`/footer status | `#status` в header | нет отдельного статуса | 2 |
| Empty hero | `conversation/skeleton/EmptyHero` | пустой `#messages` + composer | нет hero | 3 |
| Chat scroller | `chat/ChatView` (`scroll`, column 920, auto-follow) | `#messages` | нет auto-follow, column width, turn nav | 3 |
| User message | `chat/MessageItem` + `conversation/UserText` | `.chat-node.message.user > .bubble` | plain text, нет actions/layout | 3 |
| Assistant markdown | `chat/AssistantMarkdown` | `.assistant-text` (plain) | нет markdown/code/math | 3 |
| Reasoning | `chat/ReasoningRow` | `.reasoning` details | стили/поведение близки, нужен официальный вид | 3 |
| Tool process | `chat/TurnProcessNodeView`, `ui-tool` | `.tool-card` с summary/result | нет официальной карточки/diff/статусов | 3 |
| Stats/usage | `chat/StatsPills`, `TurnUsagePanel`, `TurnNavigator` | нет | нет компонентов | 3 |
| Turn tail | `chat/TurnTailNodeView` | `.turn-tail` + слоты | близко, нужна стилизация | 3 |
| Composer | `conversation/InputBar`, `ContextMeter`, editor | `textarea` + row кнопок | нет карточки, toolbar, model picker, auto-resize | 4 |
| Queue dock | `conversation/QueueDock` (`conversation.input.dock`) | `.queue-dock` над composer'ом (раунд 192) | нет переупорядочивания/редактирования очереди; очередь локальная, не durable | 7 |
| Plan dock | `conversation/TodoPanel` (`conversation.input.dock`) | `.todo-dock` по последнему `todo`-вызову (раунд 192) | нет отдельного plan-mode preview | 7 |
| Approval | `ui-approval` | модалка/строка в текущем shell | стиль/фокус/keyboard | 4 |
| Question | `ui-user-questions` | текущий question UI | стиль/фокус | 4 |
| Settings shell | `ui-settings`/`settings-shell` | `dialog.settings-dialog` | нет официального overlay/nav/cards | 5 |
| Account | `settings-account` (cloud balance/sign-in) | секция Account с локальной идентичностью: home/workspace/profile/version/license/permission (раунд 193) | облачного аккаунта у dshr нет — отличие задокументировано, не долг | 7 |
| General | `settings-general` (`ui-theme`) | тема + `ui.language` + credential-onboarding (193) + `ui.enter_to_send` (198) | desktop-канал появится вместе с updater (P0.1) | 7 |
| Agent presets | `ui-agent-preset/AgentPresetSection` (rosters, default, composition) | карточки четырёх ролей + `ui.default_preset` (раунд 194) | нет пользовательских preset'ов и редактора prompt'ов | 7 |
| Connection | `settings-general`/`settings-account` | текст статуса | нет формы server/token/status | 5 |
| Appearance | `ui-theme` | theme переехал в General (раунд 193) | — | 7 |
| Models | `ui-settings-models` | [models.rs](../crates/web/src/models.rs) | функционально близко, нужен новый shell | 5 |
| Web search | `ui-settings-web-search` | простая форма | стилизация | 5 |
| Plugins | `ui-plugin-manager`/`ui-plugin-market` | Installed: версия из манифеста, on-demand проверка обновлений через npm info, Update через `plugin npm update` (раунд 195) | нет рыночного каталога обновлений и авто-проверки | 7 |
| Onboarding | `ui-settings-account`/welcome | [onboarding.rs](../crates/web/src/onboarding.rs) | стилизация под shell | 5 |
| Theme | `ui-theme` | `data-theme` + localStorage | перейти на `data-ds-dark-theme` + совместимость | 1 |
| Icons | `ui-primitives` (204 `Icon*`) | текст/эмодзи | нужен Leptos `Icon` с SVG-путями | 1 |
| Markdown | upstream `MarkdownText` в plugin-кадрах | plain text в shell | нужен Rust-рендер в shell | 3 |
| Plugin slots | `slot-region`/`slot-frame` | уже есть | сохранить DOM-контракты | все |

## 3. Эталонные скриншоты (ручной чек-лист)

Снять в установленном DSH (или в его `dsh web` с валидным токеном) при
1440×900 и 1280×800, light/dark:

- [ ] пустой экран / hero, sidebar expanded;
- [ ] sidebar collapsed (rail 56 px);
- [ ] активный чат с user + assistant + tool card;
- [ ] streaming assistant (курсор/статус);
- [ ] reasoning row открыт/закрыт;
- [ ] tool card collapsed/expanded + diff;
- [ ] approval dialog;
- [ ] question card;
- [ ] turn usage/stats;
- [ ] settings: Connection / Appearance / Models / Web search / Plugins;
- [ ] onboarding welcome + credential;
- [ ] узкое окно 900 px и 700 px (auto-collapse/drawer).

Скриншоты кладутся в `docs/screenshots/ui/` (не в `dist`). В CI они не
сравниваются пиксельно с DSH; для dshr после каждого этапа фиксируются свои
baseline-скриншоты и проверяются геометрия/токены в web-e2e.

## 4. Контракты, которые нельзя ломать

- `data-region` у всех `SlotRegion` (плагины и e2e).
- `data-provider` у строк/редакторов Models.
- `data-turn`, `data-chat-flow-key`, `data-renderer-state/token`.
- `.models-row`, `.models-editor-card`, `.models-*`, `.onboarding-modal`,
  `.settings-nav`, `.tool-card`, `.message`.
- `SlotRegion` для `settings.models.provider-card` keyed по route.
- Порядок `shell.leading`/`sidebar.*`/`conversation.header`/`chat.*`/
  `composer.*`/`settings.*`.
- API `dshr`: не меняется.

## 5. Источники в установленном DSH

Пути внутри `app.asar` (для чтения, не для копирования брендинга):

- `dsh/node_modules/@deepseek-ai/dsh-client-ui-theme/src/styles/*.css`
- `dsh/node_modules/@deepseek-ai/dsh-client-ui-layout/src/client/AppFrame.*`
- `dsh/node_modules/@deepseek-ai/dsh-client-ui-sidebar/src/client/SidebarRoot.*`
- `dsh/node_modules/@deepseek-ai/dsh-client-ui-chat/src/client/chat/*`
- `dsh/node_modules/@deepseek-ai/dsh-client-ui-conversation/src/client/skeleton/*`
- `dsh/node_modules/@deepseek-ai/dsh-client-ui-settings-*`

CSS-модули официального клиента не копируются как есть: они завязаны на
React-разметку и хэшированные классы. Переносим токены и семантику.
