# UI screenshot baselines

`dshr-shell-1440-dark.png` — baseline после Phase 1/2 (DSH-токены,
AppFrame-сетка, sidebar, icons). Снято при 1440×900 с пустой сессией, тёмная
тема.

`dshr-shell-1440-light.png` — та же оболочка в светлой теме.

`dshr-chat-1440-dark.png` — Phase 3 start: markdown-ответ (heading, bold,
inline code, list), composer-карточка, turn-мета в шапке.

`dshr-settings-1440-dark.png` — Phase 5: settings overlay с nav,
Connection-формой и footer.

`dshr-settings-models-1440-dark.png` — Models внутри нового overlay.

`dshr-plugins-1440-dark.png` — Plugins dialog после фикса alias-переменных
(непрозрачная поверхность, читаемый текст, внутренний скролл).

Эталонные скриншоты DSH снимаются вручную по чек-листу
[UI-PARITY-MATRIX](../../UI-PARITY-MATRIX.md) и кладутся рядом с префиксом
`dsh-`. В CI они не сравниваются с dshr пиксельно; после каждого этапа
фиксируется новый dshr-baseline и проверяются геометрия/токены в
`scripts/web-e2e.py`.
