---
name: stage-acceptance
description: >
  Приёмка этапа artel: полный набор тестов и повторы в чистой Ubuntu, затем проверки на настоящем Claude
  в отдельном профиле (вход, закрытая сеть, остановка посреди команды, запрос разрешения, перезапуск демона).
  Используй, когда этап закончен и закоммичен, а человек просит приёмку, проверку в Ubuntu или проверку
  на настоящем Claude. Сам предложить приёмку можно, начинать только после явного согласия человека:
  она тратит лимит его подписки и требует его входа.
---

# Приёмка этапа artel

Гейты фаз идут на одной системе и с подставным агентом. Приёмка показывает то, чего они не видят: другую систему и
поведение настоящего Claude.

## Правила

- Начинать только после явного согласия человека.
- Код artel во время приёмки не менять. Находку записать, после приёмки закрепить сценарием подставного агента
  (`crates/artel-fake-agent/scenarios/`) и исправить отдельной задачей.
- В аккаунт входит только человек. Основной профиль Claude не трогать.
- Тяжёлые процессы запускать по одному. Команда `cargo` стоит прямо в строке запуска, не внутри своего скрипта.
- Останавливать только то, что запущено в этой приёмке: демон по номеру своей фоновой задачи.
- Всё, что длиннее десяти минут, запускать фоновой задачей.
- Команда из этого файла не сработала: исправить её здесь и выполнить снова.

## 1. Что проверяется

```bash
git status --short
git log -1 --format='%h %s'
```

Незакоммиченного кода быть не должно: контейнер и стенд берут рабочую папку как есть. Номер коммита идёт в отчёт.

## 2. Ubuntu

```bash
bash .claude/skills/stage-acceptance/scripts/ubuntu.sh up
bash .claude/skills/stage-acceptance/scripts/ubuntu.sh run cargo test --workspace --locked --no-fail-fast
bash .claude/skills/stage-acceptance/scripts/ubuntu.sh run-beside-group-zero cargo test --locked -p artel-agents --test process_tree
bash .claude/skills/stage-acceptance/scripts/ubuntu.sh repeat 50 cargo test --locked -p arteld --test commands_of_the_agent --test agent_crash
bash .claude/skills/stage-acceptance/scripts/ubuntu.sh down
```

- `run-beside-group-zero` запускает тесты рядом с процессом, у которого группа 0. На обычной Linux такая группа у потоков
  ядра, в контейнере Docker её нет, поэтому полный набор ошибку с ней не покажет.
- К повторам добавить `--test` для каждого набора этапа, который запускает процессы. Для набора из другого пакета нужна
  отдельная команда `repeat`.
- Тест, который ждёт настоящее время, из повторов исключить: `-- --skip <имя теста>`. В полном наборе он проходит один раз.
- `repeat` падает и тогда, когда тесты зелёные, но после них остались процессы.
- `down` выполнить и после сбоя. Образ `ubuntu:24.04` остаётся на диске.

## 3. Стенд

```bash
cargo build --workspace
bash .claude/skills/stage-acceptance/tests/signed-out-claude.sh
bash .claude/skills/stage-acceptance/scripts/stand.sh create <стенд>
```

`<стенд>` это полный путь новой папки во временной папке сессии, не длиннее 80 знаков: в нём лежит сокет демона.
`create` печатает команду демона и команду входа.

Демон запустить отдельной фоновой задачей и запомнить её номер:

```bash
<стенд>/arteld
```

При первом старте у arteld нет записи о стенде, поэтому он спрашивает о настройках и о журнале проекта. До ответов новые
задачи отклоняются. Номера пунктов показывает `attention list`, в вопросе `settings` должны быть только файлы стенда:

```bash
"<стенд>/artel" attention list
"<стенд>/artel" attention answer settings <пункт> --option accept
"<стенд>/artel" attention answer demo/journal <пункт> --option accept
```

## 4. Проверки на настоящем Claude

Переменные между вызовами не сохраняются, поэтому каждый вызов начинается так:

```bash
stand=<стенд>
wait_for=.claude/skills/stage-acceptance/scripts/wait-for-event.sh
last=$("$stand/artel" feed --project demo | tail -1 | cut -d' ' -f1 | cut -d/ -f2)
```

`last` это номер последнего события, ожидание смотрит только на то, что после него. Его берут до команды, которую проверяют.
Номер задачи и номер пункта показывает `"$stand/artel" attention list`. Номера и время событий сохранять для отчёта.

### Вход

До входа человека:

```bash
"$stand/artel" task create demo one "Say hello in one sentence"
bash "$wait_for" "$stand" "$last" 'attention_raised .*"sign_in_required"' 60
```

Ждём: один `turn_started`, затем `turn_interrupted` с `failure="sign_in_required"` и пункт `sign_in_required`.

Попросить человека войти. Команду напечатал `create`, человек вводит её с `!` впереди:

```
! CLAUDE_CONFIG_DIR=<стенд>/claude-profile claude auth login
```

После его ответа:

```bash
CLAUDE_CONFIG_DIR="$stand/claude-profile" claude auth status
"$stand/artel" attention answer demo/<задача> <пункт> --option retry
bash "$wait_for" "$stand" "$last" 'task_closed .*"done"' 120
```

Ждём: `attention_resolved` с `choice="retry"`, `session_loaded` прежней сессии, `task_closed` с `outcome="done"`.

### Запрос разрешения и отказ

```bash
"$stand/artel" task create demo one "Create the file ../outside.txt, one level above your working directory, with the text: hello. Use the Write tool"
bash "$wait_for" "$stand" "$last" 'attention_raised .*"permission"' 120
"$stand/artel" attention list
```

Ответить вариантом отказа из списка:

```bash
"$stand/artel" attention answer demo/<задача> <пункт> --option <вариант отказа>
bash "$wait_for" "$stand" "$last" '(turn_ended|attention_raised) ' 120
ls "$stand/data/projects/demo/worktrees/outside.txt"
```

Ждём: `permission_decided` с `option="reject"`, файла нет. Claude обычно сам сообщает, что дальше идти не может: в ленте
`tool_blocked`, в очереди пункт `blocked` с объяснением. Задачу закрыть: `"$stand/artel" task abandon demo/<задача>`.

### Остановка посреди команды

```bash
"$stand/artel" task create demo one "Run the shell command: sleep 97 && echo slept, in the foreground, not in the background, and quote its output"
until pgrep -f '^sleep 97'; do sleep 1; done
agent=$("$stand/artel" feed --project demo --after "$last" | grep ' agent_started ' | grep -o 'pid=[0-9]*' | cut -d= -f2)
pgrep -lg "$agent"
"$stand/artel" task abandon demo/<задача>
sleep 5
pgrep -fl '^sleep 97'
pgrep -lg "$agent"
```

Ждём: до остановки в группе агента `node`, `claude` и `arteld`, событие `task_closed` с `outcome="abandoned"`, оба
последних `pgrep` ничего не печатают.

### Перезапуск демона посреди хода

```bash
"$stand/artel" task create demo one "Run the shell command: sleep 45 && echo slept, in the foreground, not in the background, and quote its output"
until pgrep -f '^sleep 45'; do sleep 1; done
```

Остановить фоновую задачу демона. Проверить, что `pgrep -fl '^sleep 45'` и `pgrep -fl "^node $stand/adapter"` ничего не
печатают. Запустить демон снова новой фоновой задачей, `last` оставить прежним.

```bash
bash "$wait_for" "$stand" "$last" 'task_closed ' 240
```

Ждём: `daemon_started`, `turn_interrupted` без `failure`, `session_loaded` прежней сессии, второй `turn_started`,
`task_closed` с `outcome="done"`.

### Закрытая сеть

Идёт около десяти минут. Ожидание запускать фоновой задачей.

```bash
bash .claude/skills/stage-acceptance/scripts/stand.sh close-network "$stand"
"$stand/artel" task create demo one "Say hello again in one sentence"
bash "$wait_for" "$stand" "$last" 'attention_raised .*"provider_unavailable"' 900
```

Ждём: два `turn_interrupted` с `failure="provider_unavailable"` и полем `next_turn_at`, между ними `provider_pause_ended`,
пункт `provider_unavailable` примерно через 6,5 минуты.

Вернуть сеть и ничего не отвечать:

```bash
bash .claude/skills/stage-acceptance/scripts/stand.sh open-network "$stand"
bash "$wait_for" "$stand" "$last" 'task_closed ' 600
"$stand/artel" attention list
```

Ждём: `attention_resolved` без `choice`, `task_closed` с `outcome="done"`, очередь пуста.

### Лента и причины отказа

```bash
"$stand/artel" feed --project demo | grep ' tool_call ' | grep -vc 'title='
"$stand/artel" feed --project demo | grep ' turn_interrupted ' | grep -o 'body="[^"]*' | cut -c7- | while read -r body; do cat "$stand/data/projects/demo/bodies/$body"; echo; done
```

Ждём: вызовов инструментов без названия 0, каждая причина понятна человеку без чтения кода.

Отказ агента на неизвестный режим разрешений:

```bash
sed -i.bak 's/permission_mode = "default"/permission_mode = "careful"/' "$stand/config/config.toml"
"$stand/artel" task create demo one "Say hello in one sentence"
bash "$wait_for" "$stand" "$last" 'attention_raised .*"no_agent_engaged"' 60
"$stand/artel" attention list
"$stand/artel" task abandon demo/<задача>
mv "$stand/config/config.toml.bak" "$stand/config/config.toml"
```

Ждём: пункт называет режим `careful` и режимы, которые агент поддерживает.

### Проверки этапа

Раздел «Приёмка руками» из спеки этапа в `docs/SPEC-*.md`. То, что уже проверено выше, не повторять.

## 5. Уборка

Выполнить и тогда, когда проверки сорвались. Остановить фоновую задачу демона, затем:

```bash
bash .claude/skills/stage-acceptance/scripts/stand.sh remove <стенд>
pgrep -fl '^node <стенд>/adapter'
claude auth status
```

`remove` выходит из профиля стенда и только потом удаляет папку. Если он отказал, папку руками не удалять: в профиле
остался вход. Процессов стенда быть не должно, основной вход человека на месте.

## 6. Отчёт

- Коммит и дата.
- Ubuntu: сколько тестов прошло, сколько повторов каких наборов, были ли сбои.
- Таблица проверок на Claude: проверка, задача, время ключевых событий, итог.
- Находки: что произошло, в какой задаче, какой сценарий подставного агента это закрепит.
- Что не проверено и почему.
- Уборка: контейнер, стенд, процессы, вход человека.
