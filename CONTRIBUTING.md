# Как помочь Axel Keys

[English below](#how-to-help-axel-keys)

**[Telegram](https://t.me/AxelTech9)** · **[TikTok](https://www.tiktok.com/@axelsadov)** · **[Сайт](https://axelsadovv.github.io/axelkeys/)** · **[Чат разработчиков](https://t.me/+OKs-Pjg9V2E3MmQy)**

> **Интеграция, коллаборация, движок или модель для своего проекта?** Только с разрешения автора: напишите через [Telegram-канал](https://t.me/AxelTech9). Без разрешения брать ничего нельзя. Условия: [INTEGRATIONS.md](INTEGRATIONS.md).

Помощь приветствуется, с Windows и с Linux. Ветку `main` меняет только автор, поэтому изменения предлагают через **pull request**: вы делаете правку в своей копии, автор проверяет её и решает.

## Правило приёма

Изменение или новая модель принимается, только если выполнено всё:

1. **Ни одно число ни в одном тесте не стало хуже**, чем у `main`, и хотя бы одно стало лучше. Это общий тест и все большие наборы.
2. **Все тесты проходят:** движок, программа, установщик, а если менялся Linux, то и тесты Linux.
3. **Программа в фоне занимает не больше 100 МБ оперативной памяти.** Задержку исправления и нагрузку на процессор держите как можно меньше: на разных процессорах числа разные, поэтому жёсткого предела нет, но заметное замедление без пользы не принимается.
4. **Проверено руками** в настоящем поле ввода.

Для исправления ошибки или изменения интерфейса, где качество не меняется, числа должны остаться теми же.

## Одна команда

```
python tests/all.py
```

На Linux `python3`, на Windows можно двойным щелчком по `tests/run.cmd`. Команда собирает проект и запускает всё: тесты движка и программы, общий тест, большие наборы и замер памяти и скорости, а на Linux ещё живые тесты набора, окна и обновлений (для обновлений сначала `sh package.sh`). Это всё, чем проверяет версии сам автор, кроме обновления установщика с прошлых версий. Всё вместе идёт долго, потому что наборы большие. Сводку в конце и обе таблицы скопируйте в pull request.

| Что | Команда | Что показывает |
|---|---|---|
| Общий тест, меньше минуты | `python tests/exam.py` | SCORE по 3352 примерам |
| Большие наборы | `python tests/sets.py` | сообщения целиком и отдельные слова, сравнение с [`tests/sets.json`](tests/sets.json) |
| Память и скорость | `python tests/load.py` | мегабайты и миллисекунды на слово, только Windows |

Нужны Rust, компилятор C (на Windows Visual Studio Build Tools, на Linux GCC) и Python 3.10 или новее.

### Общий тест

| Что получилось | Очки |
|---|---|
| Всё верно, как задумал человек | +1 |
| Опечатка осталась | 0 |
| Опечатка заменена на другую ошибку | −1 |
| Испорчено слово, которое было верным | −5 |

Посмотреть ошибки: `python tests/exam.py --show 20`.

### Большие наборы

Лежат в [`tests/sets`](tests/sets). Наборы `dev-*` и `lines-dev`, `lines-devbig`, `lines-clean` нужны, чтобы искать ошибки. Наборы `test-*` и `lines-test` только для итогового числа: **по ним ничего не подбирайте**.

**Не подгоняйте под тесты.** Нельзя учить модель на их фразах и вписывать их слова в правила. Такая правка не принимается, даже если числа выросли. `tests/exam.*`, `tests/sets*` в pull request не меняйте. Нашли пример, которого не хватает? Напишите в Issues.

## Как прислать правку

1. **Напишите в [чате разработчиков](https://t.me/+OKs-Pjg9V2E3MmQy), что берёте**, чтобы двое не делали одно и то же. Большую задумку или новую модель сначала опишите в [Issues](https://github.com/axelsadovv/Axel-Keys/issues).
2. Нажмите **Fork** на странице [Axel-Keys](https://github.com/axelsadovv/Axel-Keys) и скачайте свою копию: `git clone https://github.com/ВАШ_НИК/Axel-Keys.git`. Модели уже внутри.
3. Ветка от свежего `main`: `git switch -c moya-pravka`.
4. Внесите правку, запустите `python tests/all.py`, сделайте commit и `git push -u origin moya-pravka`.
5. Нажмите **Compare & pull request**, заполните список и вставьте таблицы.

## Правила

- **Один pull request: одно изменение.** Большую работу присылайте кусками.
- **Языки: Rust и Python.** Движок и программа на Rust, обучение и тесты на Python (в Linux на Python также ввод и окно GTK).
- **Полезно всем.** Обходные пути для одного своего компьютера оставьте у себя.
- **У каждого нового правила есть переключатель** в настройках и строка в поиске по ним: `crates/app/src/find.rs` для Windows, `linux/gui/src/find.rs` для Linux. Тексты на русском и английском.
- **Движок общий** для Windows и Linux. Правила для одной системы кладите в её папку.
- **Сеть только для обновлений.** Набранный текст не покидает компьютер, поля паролей и терминалы не трогаются.
- **Сомневаешься, не трогай:** испорченное верное слово хуже пропущенной опечатки.
- **Без лишнего в репозитории:** никаких `.exe`, пакетов, архивов, паролей, ключей, личных данных и чужих переписок.
- **Номер версии, «Что нового?» и README меняет автор.**
- **Только код, который вы вправе отдать.** Отправляя pull request, вы соглашаетесь с разделом «Помощь проекту» в [LICENSE](LICENSE). Выпускать из форка свои программы нельзя.

## Меньше кода, больше пользы

Желательно, чтобы правка не только добавляла новое, но и делала программу лучше изнутри:

- **Пишите коротко.** Самое простое решение, которое работает, лучше большого.
- **Не плодите код.** Перед тем как писать новую функцию, поищите готовую и переиспользуйте её.
- **Убирайте лишнее:** мёртвый код, повторы и обходные пути, которые больше не нужны.
- **Переписывайте неудачные участки,** если так они станут понятнее, быстрее или легче для памяти.
- **Оптимизируйте:** меньше памяти и процессора, быстрее исправление.

Правило приёма при этом то же: ни одно число не хуже. Большую переделку сначала обсудите в [чате разработчиков](https://t.me/+OKs-Pjg9V2E3MmQy) и присылайте кусками.

## Windows

Windows 10 или 11 (64 бита), Git, [Rust](https://rustup.rs) (stable, MSVC), Visual Studio Build Tools с C++, Python 3.10+. Установщик для проверки: `python train/build_release.py AxelKeysSetup.exe`.

## Linux

Что поставить, написано в [linux/README.md](linux/README.md#сборка).

```sh
cd linux
ln -sf ../model/compact.bin compact.bin
mkdir -p AxelKeys && ln -sf ../../crates/app/assets/keys.bin AxelKeys/keys.bin
cargo fetch && sh build-rust.sh
cd .. && python3 tests/all.py
```

`python3 tests/all.py` запустит и живые тесты (`test_ibus.py`, `test_wayland.py`, `test_ui.py` и другие). Им нужны пакеты из [linux/README.md](linux/README.md), Xvfb, а для Wayland GNOME Shell и sway. Напишите систему и версию, рабочий стол, X11 или Wayland, версию IBus.

## Модели и обучение

Готовые модели лежат в `model` и `crates/engine/src`, скрипты обучения в `train`. Веса до сжатия (`model.pt`) и словари лежат в [выпусках](https://github.com/axelsadovv/Axel-Keys/releases). Тексты для обучения нужны свои. Для новой модели напишите её размер, память и скорость.

Обновления подписаны ключом, который есть только у автора: форк не может разослать своё обновление.

---

# How to help Axel Keys

**[Telegram](https://t.me/AxelTech9)** · **[TikTok](https://www.tiktok.com/@axelsadov)** · **[Website](https://axelsadovv.github.io/axelkeys/)** · **[Developers' chat](https://t.me/+OKs-Pjg9V2E3MmQy)**

> **An integration, a collaboration, the engine or the model for a project of yours?** Only with the author's permission: write through the [Telegram channel](https://t.me/AxelTech9). Nothing may be taken without it. Conditions: [INTEGRATIONS.md](INTEGRATIONS.md).

Only the author can change `main`; everyone else sends a **pull request**.

**A change or a new model is accepted only if all of this holds**

1. No number in any test is worse than on `main`, and at least one is better: the exam and all large sets. A bug fix or interface change that does not touch quality keeps the numbers as they are.
2. All tests pass.
3. The program takes no more than 100 MB of memory in the background. Keep the delay of a correction and the processor load as low as you can: processors differ, so there is no hard limit, but a noticeable slowdown without a gain is not accepted.
4. You have tried it by hand in a real text field.

**One command:** `python tests/all.py` builds and runs everything: unit tests, `tests/exam.py`, `tests/sets.py`, on Windows `tests/load.py`, and on Linux the live typing, window and update tests. Paste the summary and both tables into the pull request.

`dev-*`, `lines-dev`, `lines-devbig` and `lines-clean` in [`tests/sets`](tests/sets) are for finding mistakes; `test-*` and `lines-test` only give the final number, do not tune on them. Do not train on any test sentence or write its words into the rules, and do not change the test files.

**Rules**

- Say in the [developers' chat](https://t.me/+OKs-Pjg9V2E3MmQy) what you take; describe big ideas in an [issue](https://github.com/axelsadovv/Axel-Keys/issues) first.
- One change per pull request. Languages: Rust and Python.
- Every new rule has a switch and a line in the settings search, with Russian and English texts.
- Network access is for updates only. Password fields and terminals are left alone.
- No programs, packages, archives, secrets or personal data in the repository.
- Preferably leave the code smaller and better than you found it: the simplest solution that works, reuse before writing new, remove dead and repeated code, rewrite weak parts, save memory and processor time.
- The author changes the version number, "What's new" and the README.
- Send only code you have the right to give, see "Helping the project" in [LICENSE](LICENSE). Do not release programs of your own from a fork.
