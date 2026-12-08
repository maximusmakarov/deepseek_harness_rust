# UI screenshot baselines

`dshr-shell-1440-dark.png` — baseline после первого среза Phase 1/2
(DSH-токены, AppFrame-сетка, sidebar, icons). Снято при 1440×900 с пустой
сессией, тёмная тема.

Эталонные скриншоты DSH снимаются вручную по чек-листу
[UI-PARITY-MATRIX](../../UI-PARITY-MATRIX.md) и кладутся рядом с префиксом
`dsh-`. В CI они не сравниваются с dshr пиксельно; после каждого этапа
фиксируется новый dshr-baseline и проверяются геометрия/токены в
`scripts/web-e2e.py`.
