# Как помочь Axel Keys

[English below](#how-to-help-axel-keys)

Помощь приветствуется, и с Windows, и с Linux. Менять ветку `main` может только автор, поэтому изменения предлагают через **pull request**: вы делаете правку в своей копии, автор смотрит её и решает, принимать или нет.

## Как это работает

1. Нажмите **Fork** на странице [Axel-Keys](https://github.com/axelsadovv/Axel-Keys): появится ваша копия проекта.
2. Скачайте её: `git clone https://github.com/ВАШ_НИК/Axel-Keys.git`. Модели уже внутри.
3. Создайте ветку от свежего `main`: `git switch -c moya-pravka`.
4. Внесите правку, проверьте её (ниже), сделайте commit и `git push -u origin moya-pravka`.
5. На странице своего форка нажмите **Compare & pull request** и заполните список.

Задумали что-то большое или новую модель? Сначала опишите идею в [Issues](https://github.com/axelsadovv/Axel-Keys/issues), чтобы не работать зря.

Хотите не менять Axel Keys, а подключить к ней свою программу? Условия и описание сигнала в [INTEGRATIONS.md](INTEGRATIONS.md).

## Что проверять

| Что вы меняли | Что запустить |
|---|---|
| Исправление: `crates/engine`, модели | **Общий тест** и тесты движка |
| Программу для Windows: `crates/app`, `crates/setup` | Тесты Windows и проверка руками |
| Версию для Linux: `linux` | Тесты Linux и проверка руками |
| Только тексты | Ничего |

Всё сразу: `python tests/all.py`, а на Windows двойной щелчок по `tests/run.cmd`. На Linux сначала соберите программу (ниже). Короткую сводку в конце скопируйте в pull request.

Движок у Windows и Linux один. Правка в нём меняет обе версии, поэтому правила для одной системы кладите в её папку, а не в движок.

## Общий тест: один для всех

```
python tests/exam.py
```

На Linux `python3`. Нужны Rust, компилятор C (на Windows Visual Studio Build Tools, на Linux GCC) и Python 3. Тест сам соберёт движок, напечатает по словам 3352 примера из [`tests/exam.tsv`](tests/exam.tsv) и сравнит результат с последней принятой версией. Сам прогон занимает меньше минуты, числа на Windows и Linux одинаковые.

**О качестве исправления мы говорим только этими числами.** Замеры на своих примерах можно приложить, но решают не они.

Главное число внизу таблицы, **SCORE**, до 100:

| Что получилось | Очки |
|---|---|
| Всё верно, как задумал человек | +1 |
| Опечатка осталась | 0 |
| Опечатка заменена на другую ошибку | −1 |
| Испорчено слово, которое было верным | −5 |

- Скопируйте таблицу целиком в pull request.
- SCORE ниже, чем в `main`: правка не принимается.
- Выросло `spoiled words`: объясните, какие слова портятся и почему это того стоит. Их покажет `python tests/exam.py --show 20`.
- **Не подгоняйте под тест.** Нельзя учить модель на его фразах и вписывать его слова в правила. Автор дополнительно проверяет правку на закрытых текстах: если лучше стало только здесь, она не принимается.
- `tests/exam.tsv` и `tests/exam.json` в pull request не меняйте. Нашли пример, которого не хватает? Напишите в Issues, автор добавит его для всех сразу.

## Правила

- **Один pull request: одно изменение.** Так его проще проверить.
- **Ничего не сломано.** Тесты проходят, программа проверена руками в настоящем поле ввода.
- **Полезно всем.** Настройки и обходные пути для одного своего компьютера или одной редкой программы оставьте у себя.
- **У каждого нового правила есть переключатель** в настройках и строка в поиске по ним: `crates/app/src/find.rs` для Windows, `linux/gui/src/find.rs` для Linux. Тексты на русском и английском.
- **Сеть только для обновлений.** Набранный текст не покидает компьютер, поля паролей и терминалы не трогаются.
- **Без лишнего в репозитории:** никаких `.exe`, `.deb`, `.rpm`, архивов, паролей, ключей, личных данных и чужих переписок.
- **Номер версии, «Что нового?» и README меняет автор.** Если правка меняет то, что сказано в README, напишите новый текст в описании.
- **Только код, который вы вправе отдать.** Отправляя pull request, вы соглашаетесь с разделом «Помощь проекту» в [LICENSE](LICENSE). Выпускать из форка свои программы нельзя.

## Windows

Нужны Windows 10 или 11 (64 бита), Git, [Rust](https://rustup.rs) (stable, MSVC), Visual Studio Build Tools с компонентами C++ и Python 3.10 или новее. Команды для PowerShell, в папке проекта:

```powershell
$env:MODEL = "$PWD\model\compact.bin"
cargo test -p engine --profile tool -- --include-ignored
cargo test -p axelkeys
cargo test -p axelkeys-setup
```

Установщик, если нужно проверить и его: `python train/build_release.py AxelKeysSetup.exe`. Он ставится поверх обычной Axel Keys.

## Linux

Что поставить для сборки и запуска, написано в [linux/README.md](linux/README.md#сборка).

```sh
MODEL="$PWD/model/compact.bin" cargo test -p engine --profile tool -- --include-ignored
cd linux
ln -sf ../model/compact.bin compact.bin
mkdir -p AxelKeys && ln -sf ../../crates/app/assets/keys.bin AxelKeys/keys.bin
cargo fetch && sh build-rust.sh
python3 -B quality.py
```

| Что вы меняли | Ещё запустить |
|---|---|
| Ввод и X11: `bridge.py`, `app_rules.py`, `layout.py` | `python3 -B test_rules.py`, `python3 -B test_ibus.py --advanced`, `python3 -B test_layout.py` |
| Wayland: `wayland.py` | `python3 -B test_wayland.py` (GNOME), `python3 -B test_wayland.py sway` |
| Обновления: `updates.py`, `launch.py` | `sh package.sh`, затем `python3 -B test_updates.py dist/AxelKeys-linux-amd64.tar.gz` |
| Окно: `gui`, `desktop.py` | `python3 -B test_ui.py` |

- Напишите систему и её версию, рабочий стол, X11 или Wayland, версию IBus.
- Правка для одной системы не должна ломать остальные. Чего нет в старых версиях библиотек, проверяйте перед вызовом, а не по названию системы.
- Запускайте тесты по одному: они открывают свой экран и мешают друг другу.

## Модели и обучение

Готовые модели лежат в `model` и `crates/engine/src`, скрипты обучения в `train`. Веса до сжатия (`model.pt`) и словари лежат в [выпусках](https://github.com/axelsadovv/Axel-Keys/releases): с них можно продолжить обучение, `train/train.py --start model.pt`. Тексты для обучения нужны свои. Для новой модели напишите ещё её размер: модель тяжелее нынешней должна быть заметно лучше.

Обновления подписаны ключом, который есть только у автора: форк не может разослать своё обновление, а на вашу сборку придёт следующая официальная версия.

---

# How to help Axel Keys

Help is welcome from Windows and Linux alike. Only the author can change `main`. Everyone else offers changes in a **pull request**, and the author decides whether to accept it.

1. **Fork** the [repository](https://github.com/axelsadovv/Axel-Keys), clone your fork and make a branch. The models are included.
2. Make one change, check it, push the branch and open a pull request. For big ideas or a new model, open an [issue](https://github.com/axelsadovv/Axel-Keys/issues) first.

To connect a program of your own instead of changing Axel Keys, see [INTEGRATIONS.md](INTEGRATIONS.md).

**One test for everybody**

```
python tests/exam.py
```

It needs Rust, a C compiler and Python 3. It builds the engine, types the 3352 examples of [`tests/exam.tsv`](tests/exam.tsv) word by word and compares the result with the last accepted version. The numbers are the same on Windows and Linux, and **they are the only ones we use to speak about correction quality**.

SCORE, out of 100: a right result +1, a slip left alone 0, a slip turned into another mistake −1, a right word spoiled −5.

- All tests at once: `python tests/all.py`; paste the summary too.
- Run it for every change in `crates/engine` or the models, and paste the whole table into the pull request.
- A SCORE below `main` is not accepted. If `spoiled words` grew, say which words and why it is worth it (`--show 20` lists them).
- Do not train on these sentences or write their words into the rules. The author also checks on private texts, and a gain that exists only here is not accepted.
- Do not change `exam.tsv` or `exam.json`. If an example is missing, open an issue.

**Rules**

- One change per pull request. Tests pass, and you have tried the program by hand in a real text field.
- Windows and Linux share one engine: rules for one system belong in its own folder. A fix for one Linux system must not break the others.
- Useful for everybody: keep workarounds for your own computer or one rare program to yourself.
- Every new rule has a switch in the settings and a line in the settings search (`crates/app/src/find.rs`, `linux/gui/src/find.rs`), with texts in Russian and English.
- Network access is for updates only. Password fields and terminals are left alone.
- No programs, packages, archives, secrets or personal data in the repository.
- The author changes the version number, "What's new" and the README. If the README becomes out of date, put the new wording in the description.
- Send only code you have the right to give, see "Helping the project" in [LICENSE](LICENSE). Do not release programs of your own from a fork.

**Commands** for the other tests are in the Russian part above. Windows: 64-bit Windows 10 or 11, Rust (stable, MSVC), Visual Studio Build Tools with C++ and Python 3.10+. Linux: the packages are listed in [linux/README.md](linux/README.md#сборка); please name your system, desktop, X11 or Wayland and the IBus version.

Updates are signed with a key only the author has: a fork cannot send updates, and your own build will be replaced by the next official version.
