# UI-паритет с DeepSeek Harness: вариант A (Leptos, без React-переписывания)

**Статус:** ✅ завершён в рамках варианта A. Phase 0–6 закрыты; usage-статистика
и context meter исключены из-за отсутствия данных в API, view-split частично
вынесен в `ui/*` и записан в TECH-DEBT. Функциональные разрывы, не входившие в
визуальный паритет, ведутся отдельно — [POST-PARITY](POST-PARITY.md) (queue/plan
docks закрыты раундом 192, Settings Account/General — раундом 193, Agent
presets — раундом 194, версии/обновления плагинов — раундом 195, auto review —
раундом 196, PDF/текстовые вложения — раундом 197, Enter-to-send — раундом
198, desktop updater — раундом 199).
**Цель:** привести web-UI `dshr` к визуальному и поведенческому виду
DeepSeek Harness (DSH), сохранив Leptos-шелл и текущий API `dshr`.

Это **не** C-full и не перенос React-клиента. Ниже — план постепенного порта
design tokens, shell-разметки и экранов в существующий Leptos-шелл.

Текущий срез: [матрица](UI-PARITY-MATRIX.md), официальные `--dsw-*` токены в
[tokens.css](../crates/web/tokens.css), AppFrame-сетка в
[layout.css](../crates/web/layout.css), baseline-скриншот
[dshr-shell-1440-dark.png](screenshots/ui/dshr-shell-1440-dark.png).

### Прогресс

| Phase | Статус |
|---|---|
| 0. Референс/матрица | 🟡 [матрица](UI-PARITY-MATRIX.md) ✅; эталонные скриншоты DSH снимаются вручную (нужен токен/окно DSH) |
| 1. Токены/темы/иконки | ✅ `tokens.css`, `data-ds-dark-theme`, `ui/icons`, `ui/markdown`, `ui/chat` (данные/diff), `ui/layout`; view-компоненты пока в `main.rs` — техдолг |
| 2. AppFrame/sidebar/header | ✅ grid 280/56, sidebar, header, collapse, mobile drawer, width drag, date grouping, icons |
| 3. Чат/markdown | ✅ markdown, tool diff, reasoning, auto-follow, hero, turn jump; usage-статистика исключена (нет usage в API) |
| 4. Composer/tools/approval | ✅ composer card, Enter/Shift+Enter, model picker, approval/question; context meter исключён (нет token-usage в API) |
| 5. Settings | ✅ overlay/nav/cards + Connection/Appearance/Models/Web search/Plugins в новом shell |
| 6. Полировка | ✅ visual-review screenshots, финальные гейты, `dist`; pixel-gate не вводится (динамические ID) |

## 1. Границы

### Входит

- официальные design tokens: цвета, типографика, отступы, радиусы, тени,
  focus/scrollbar, light/dark;
- shell: layout, sidebar, header, chat, composer, status bar;
- чат: сообщения, streaming, reasoning, tool cards, diff, approvals,
  questions, ошибки, usage/stats;
- settings shell и основные секции (Connection, Appearance/General, Models,
  Web search, Plugins), где у `dshr` есть backend;
- responsive, keyboard shortcuts, a11y, motion;
- визуальные и e2e-проверки, скриншоты, `dist`.

### Не входит

- переписывание UI на React (ADR-040 tier D / C-full);
- полный React-контекст, SlotMap-семантика и 70 клиентских пакетов DSH;
- копирование брендинга/логотипов/фирменных ассетов DSH
  ([CONTRIBUTING](../CONTRIBUTING.md), правило 5);
- новые backend-возможности (attachments, account UI, agent-loop settings
  и т.п.), если их нет в API `dshr`;
- pixel-perfect там, где отличается backend-модель данных; критерий —
  визуальное и поведенческое совпадение, а не байтовый CSS.

### Осознанное отличие

`dshr` остаётся Leptos-приложением. Официальный DSH-клиент — React/Electron.
Мы переносим **семантику и визуальные токены**, а не React-компоненты и не
хэшированные CSS-модули.

## 2. Референс и текущая точка

Референс: установленный DSH 0.2.2-rc.2 и reference-исходники upstream
(`deepseek-harness`, пин `39163dd` для parity и `da0d984` для perf). В
установленном приложении доступны исходники клиентских пакетов, в частности:

- `@deepseek-ai/dsh-client-ui-theme` — `design-platform.css`, `base.css`,
  `focus.css`, `scrollbar.css`, `onboarding.css`, `shiki.css`;
- `@deepseek-ai/dsh-client-ui-layout` — `AppFrame`;
- `@deepseek-ai/dsh-client-ui-sidebar` — `SidebarRoot`, header controls;
- `@deepseek-ai/dsh-client-ui-chat` — `ChatView`, `MessageItem`,
  `AssistantMarkdown`, `ReasoningRow`, `TurnProcessNodeView`, `StatsPills`,
  `TurnNavigator`, `TurnUsagePanel`;
- `@deepseek-ai/dsh-client-ui-conversation` — `ConversationRoot`,
  `ConversationHeader`, `InputBar`, `ContextMeter`, `QueueDock`, composer
  editor;
- `@deepseek-ai/dsh-client-ui-settings-shell` и `settings-*` — settings cards
  и строки;
- `@deepseek-ai/dsh-client-ui-primitives` — уже портирован в
  [primitives.js](../crates/server/assets/runtime/primitives.js).

Текущее состояние `dshr`:

- [style.css](../crates/web/style.css) — минимальная самодельная тема
  (13 КБ), не официальные токены;
- [main.rs](../crates/web/src/main.rs) — Leptos shell: `header`, `aside`,
  `#chat`, `textarea`-composer, `dialog`-settings; без официального layout;
- [models.rs](../crates/web/src/models.rs) — секция Models уже близка к
  официальной, но живёт внутри простого dialog;
- официальные примитивы/иконки и markdown уже есть в runtime для plugin-кадров,
  но shell их не использует;
- desktop Settings уже использует официальные CSS-классы (см.
  [DESKTOP.md](DESKTOP.md)), web-shell — нет.

## 3. Принципы реализации

1. **Один слой токенов.** Все цвета/размеры/радиусы/тени — CSS-переменные
   `--dshr-*` (маппинг на `--dsw-alias-*`), а не литералы по компонентам.
2. **Семантические классы.** Не копировать хэшированные CSS-modules DSH;
   переносить структуру и правила в читаемые классы (`app-shell`,
   `sidebar`, `chat-message`, `composer`…).
3. **Сохранить контракты.** `data-region`, `data-provider`, слоты
   `SlotRegion`, `data-turn`, e2e-селекторы и Cordis-кадры не ломать.
4. **Инкрементально.** Каждый этап заканчивается зелёными тестами и
   пересобранным `dist`; shell не переписывается одним PR.
5. **Без брендинга.** Логотип/имя — текущий `dshr`; официальные шрифты и
   ассеты — только если лицензия позволяет, иначе системный стек.
6. **Без новых тяжёлых зависимостей.** CSS и портированные примитивы; никаких
   npm-пакетов в web-крейте.

## 4. Этапы

Оценки — идеальные дни одного разработчика; буфер на ревью не входит.

### Этап 0. Референс и карта паритета (1–2 д)

- Зафиксировать версию DSH/upstream и экраны в скоупе.
- Собрать эталонные скриншоты 1440×900 и 1280×800, light/dark: пустой экран,
  активный чат, streaming, reasoning, tool card, diff, approval, question,
  settings (каждая секция), sidebar collapsed.
- Составить таблицу «экран → DSH-компонент → текущий Leptos-компонент →
  отличие».
- Решить юридический вопрос по CSS/шрифтам/иконкам; брендинг — вне скоупа.

**Гейт:** скриншоты и таблица в `docs/`; список экранов согласован.

### Этап 1. Токены, типографика, темы (2–3 д)

- Заменить `crates/web/style.css` на слои: tokens → reset → typography →
  layout primitives → components.
- Перенести `design-platform.css`/`base.css`/`focus.css`/`scrollbar.css`
  в семантические правила; светлая/тёмная темы через `data-theme`.
- Подключить системный шрифт (или официальный, если лицензия позволяет).
- Проверить `prefers-reduced-motion`, focus-visible, scrollbar.

**Гейт:** токены в одном месте, light/dark скриншоты, web-тесты зелёные.

### Этап 2. Shell: layout, sidebar, header, статус (3–5 д)

- `AppFrame`-layout: sidebar + main + composer dock + status.
- Sidebar: логотип/заголовок, сессии с группировкой и active-состоянием,
  footer; сохранить `sidebar.top`, `sidebar.session.action`, `sidebar.footer`.
- Header: название/статус, модель, действия; убрать «API token» из шапки в
  Connection settings (или оставить dev-режим, но стилизовать).
- Пустое состояние/hero.
- Responsive: сворачивание sidebar, узкие окна.

**Гейт:** e2e (`web-e2e`) проходит; скриншоты shell; слоты на местах.

### Этап 3. Чат: transcript и streaming (5–7 д)

- `ChatView`: группировка по turn, user/assistant, streaming-курсор,
  автоскролл и кнопка «вниз».
- `AssistantMarkdown`: upstream markdown (или `markdown.js`) с code blocks,
  copy, math, footnotes, shiki.
- `ReasoningRow`, `TurnProcessNodeView`, `StatsPills`, `TurnUsagePanel`,
  `TurnNavigator`.
- Состояния: running/empty/error/cancelled/compaction.
- Сохранить `data-turn` и `conversation.chat.node`-слоты.

**Гейт:** e2e чат/стрим; скриншоты сообщений; markdown-фикстуры.

### Этап 4. Инструменты, approvals, composer (4–6 д)

- Tool cards: bash/read/write/edit/apply_patch/glob/grep, diff preview,
  collapsed/expanded, exit/status.
- Approval card + question card: официальная модалка/строка, фокус, keyboard.
- Composer: официальный InputBar (textarea/contenteditable), Enter/Shift+Enter,
  Stop, queue dock, context meter, slash-команды, model picker.
- `composer.actions`/`composer.chain` сохранить.

**Гейт:** e2e approval/diff/tool; keyboard-сценарии; a11y-фокус.

### Этап 5. Settings shell (3–5 д)

- Официальный settings dialog/панель: навигация, карточки, строки, поля,
  переключатели.
- Секции: Connection, Appearance/General, Models (переставить в новый shell),
  Web search, Plugins; только реально поддержанные backend'ом.
- Сохранить `settings.models.*` слоты и текущие revision-fence формы.

**Гейт:** все settings-e2e; скриншоты каждой секции; Models не регрессирует.

### Этап 6. Полировка и приёмка (3–5 д)

- Motion/transitions, skeleton/loading, empty/error states.
- Keyboard shortcuts, focus trap, ARIA, contrast.
- Визуальный регресс: расширить `scripts/web-e2e.py` скриншотами
  (`Page.captureScreenshot`) и проверками ключевых DOM-боксов.
- Пересобрать `dist`, обновить `docs/screenshots`, `DESKTOP.md`/`PARITY.md`.
- Полные гейты: web-тесты, e2e, `scripts/check.sh quick`, ручной smoke.

**Гейт:** скриншоты совпадают с эталоном в согласованном допуске; все тесты
и gейты зелёные; `dist` обновлён.

## 5. Оценка

| Этап | Дни |
|---|---:|
| 0. Референс и карта | 1–2 |
| 1. Токены и темы | 2–3 |
| 2. Shell | 3–5 |
| 3. Чат | 5–7 |
| 4. Инструменты/composer | 4–6 |
| 5. Settings | 3–5 |
| 6. Полировка/приёмка | 3–5 |
| **Итого** | **21–33** |

Без этапов 0 и 6 «только визуальный shell» — примерно 2–3 недели; полный
скоуп — 4–6 недель. Это оценка, а не обязательство; после этапа 0 она
уточняется.

## 6. Риски и меры

| Риск | Мера |
|---|---|
| Официальный CSS завязан на React-разметку/хэши | переносить семантику в свои классы; сверять скриншотами, не копировать modules |
| Рефакторинг shell ломает Cordis-слоты и e2e | не менять `data-region`/селекторы; e2e после каждого этапа |
| Composer: caret/focus/IME в Leptos | отдельный spike contenteditable vs textarea; тесты клавиатуры |
| Большой объём 70 пакетов | скоуп только shell + chat + settings; plugin-экраны не трогать |
| Лицензия/брендинг | не копировать бренд-ассеты; юридическая проверка CSS/шрифтов на этапе 0 |
| Производительность | бюджет CSS/JS, без тяжёлых шрифтов, markdown лениво |
| «Бесконечный паритет» | фиксированный список экранов и допуск визуального diff |

## 7. Проверки

- `cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test --manifest-path crates/web/Cargo.toml`
- `python3 scripts/web-e2e.py` (с новыми скриншот-проверками)
- `CARGO_INCREMENTAL=0 cargo check --manifest-path crates/web/Cargo.toml --target wasm32-unknown-unknown`
- `trunk build --release` → `crates/web/dist`
- `scripts/check.sh quick`
- ручной smoke: `dshr serve` + основные экраны в Chrome, light/dark, узкое окно.

## 8. Первый срез (можно делать сразу)

1. Снять эталонные скриншоты DSH и зафиксировать версию.
2. Вынести `style.css` в `tokens.css` + `base.css` + `components.css`
   (Trunk поддерживает несколько `rel=css`).
3. Перенести `design-platform.css`/`base.css`/`focus.css` в семантические
   переменные и подключить light/dark.
4. Переверстать `header`/`aside`/`main`/`form` в `AppFrame`-layout, не меняя
   API и слоты.
5. Прогнать e2e и сделать скриншоты «до/после»; зафиксировать визуальный
   baseline.

После этого станет видно фактическую стоимость этапов 3–5, и план можно
уточнить.

## 13. Результат и границы

Закрыто:

- Phase 0: [матрица](UI-PARITY-MATRIX.md), DSH-референс `0.2.2-rc.5`, ручной
  чек-лист скриншотов, dshr baselines.
- Phase 1: официальные `--dsw-*` tokens, light/dark, `ui/icons`,
  `ui/markdown`, `ui/chat` (projection/diff), `ui/layout`.
- Phase 2: AppFrame-сетка 280/56, sidebar, header, collapse, mobile drawer,
  width drag 264–420, группировка сессий по датам, иконки.
- Phase 3: markdown-рендер, tool diff, reasoning, auto-follow, empty hero,
  turn jump; usage-panel исключён (нет usage в `SessionResponse`).
- Phase 4: composer card, Enter/Shift+Enter, model picker, approval/question;
  context meter/queue исключены (нет token-usage в API).
- Phase 5: settings overlay/nav/cards, Connection/Appearance/Models/Web search/
  Plugins.
- Phase 6: visual-review screenshots, baselines, `dist`, финальные гейты.

Осознанные ограничения:

- полный React-шелл/C-full не делался — это вариант A;
- view-компоненты (`ChatNodeRow`, composer, settings, plugin-панели) пока в
  `main.rs`; вынос в `ui/*` — TECH-DEBT P3;
- пиксельный diff с DSH не гейт: динамические ID/время; сравнение ручное по
  baseline-скриншотам;
- API `dshr` не менялся, поэтому stats/context meter недоступны.
