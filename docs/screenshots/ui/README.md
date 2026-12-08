# UI screenshot baselines

`dshr-shell-1440-dark.png` — baseline после Phase 1/2 (DSH-токены,
AppFrame-сетка, sidebar, icons). Снято при 1440×900 с пустой сессией, тёмная
тема.

`dshr-shell-1440-light.png` — та же оболочка в светлой теме.

`dshr-chat-1440-dark.png` — Phase 3 start: markdown-ответ (heading, bold,
inline code, list), composer-карточка, turn-мета в шапке.

`dshr-settings-1440-dark.png` — DSH-style settings shell: 800×800, rail 188px,
иконки разделов, header-close.

`dshr-settings-builtin-plugins-1440-dark.png` — Built-in plugins section с
тумблерами установленных плагинов.

`dshr-settings-models-1440-dark.png` — Models внутри нового overlay.

`dshr-plugins-1440-dark.png` — DSH-style Plugins page: Discover/Installed/
Built-in tabs, карточки, поиск и переключатели.

Эталонные скриншоты DSH снимаются вручную по чек-листу
[UI-PARITY-MATRIX](../../UI-PARITY-MATRIX.md) и кладутся рядом с префиксом
`dsh-`. В CI они не сравниваются с dshr пиксельно; после каждого этапа
фиксируется новый dshr-baseline и проверяются геометрия/токены в
`scripts/web-e2e.py`.

`dshr-slash-modes-1440-dark.png` — slash-меню режимов Plan/Coding/Question/
Orchestration с ролями, правами и активным chip в composer.

`dshr-access-levels-1440-dark.png` — access dropdown: Read only, Workspace
write, Full access (disabled without --danger), Auto review EXP.

`dshr-desktop-1280-dark.png` — Tauri desktop на macOS: тот же shell, mode/
access chips и DSH-настройки; окно 1280×860.

`dshr-full-access-confirm-1440-dark.png` — risk gate перед включением Full
access: предупреждение, обязательный checkbox и disabled confirm.
