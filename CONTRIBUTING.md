# Как помочь Axel Keys

[English below](#how-to-help-axel-keys)

Помощь приветствуется. Менять ветку `main` может только автор, поэтому изменения предлагают через **pull request**: вы делаете правку в своей копии, автор смотрит её и решает, принимать или нет.

## Как это работает

1. Нажмите **Fork** на странице [Axel-Keys](https://github.com/axelsadovv/Axel-Keys): появится ваша копия проекта.
2. Скачайте её: `git clone https://github.com/ВАШ_НИК/Axel-Keys.git`. Модели уже внутри, отдельно ничего качать не нужно.
3. Создайте ветку: `git switch -c moya-pravka`.
4. Внесите правку, проверьте её (ниже), сделайте commit и `git push -u origin moya-pravka`.
5. На странице своего форка нажмите **Compare & pull request** и заполните список.

Задумали что-то большое или новую модель? Сначала опишите идею в [Issues](https://github.com/axelsadovv/Axel-Keys/issues), чтобы не работать зря.

## Правила

- **Один pull request: одно изменение.** Так его проще проверить.
- **Ничего не сломано.** Тесты проходят, программа проверена руками в настоящем поле ввода.
- **Качество не хуже, чем в `main`.** Если по замерам исправление стало хуже, pull request отклоняется.
- **Файлы проверены на VirusTotal,** ссылки на отчёты есть в описании.
- **README обновлён,** если правка меняет то, что в нём сказано. Его текст нарисован на картинках, поэтому напишите новый текст в описании pull request, картинку сделает автор.
- **У каждого нового правила есть переключатель** в настройках и строка в поиске по ним (`crates/app/src/find.rs`). Тексты на русском и английском.
- **Сеть только для обновлений.** Набранный текст не покидает компьютер.
- **Без лишнего в репозитории:** никаких установщиков и других `.exe`, паролей, ключей, личных данных и чужих переписок.
- **Только код, который вы вправе отдать.** Отправляя pull request, вы соглашаетесь с разделом «Помощь проекту» в [LICENSE](LICENSE). Выпускать из форка свои программы нельзя.

## Что нужно для сборки

Windows 10 или 11 (64 бита), Git, [Rust](https://rustup.rs) (stable, MSVC), Visual Studio Build Tools с компонентами C++ и Python 3.10 или новее. Команды ниже для PowerShell, запускать в папке проекта.

**Тесты**

```powershell
$env:MODEL = "$PWD\model\compact.bin"
cargo test -p engine --profile tool -- --include-ignored
cargo test -p axelkeys
cargo test -p axelkeys-setup
```

**Качество: короткая проверка**

```powershell
cargo build --profile tool -p prep
python train/smoke_accuracy.py --bench target/tool/bench.exe --model model/compact.bin
```

В разделе `all` сейчас: `repaired` 18 из 18, `matched` 8 из 8, `spoiled_clean` и `changed_literal` по 0. Хуже быть не должно; смотрите на сами числа, ошибку скрипт показывает не всегда. Свою фразу можно проверить так: `target\tool\bench.exe try model/compact.bin превет как дила`.

Это всего 51 пример. Большие наборы текстов в репозиторий не входят, поэтому `strict.py`, `score.py`, `messages.py` и `versions.py` у вас не запустятся. Полные замеры автор делает сам, и решают именно они.

**Модели и обучение.** Готовые модели лежат в `model` и `crates/engine/src`, скрипты обучения в `train`. Веса до сжатия (`model.pt`) и словари лежат в [выпусках](https://github.com/axelsadovv/Axel-Keys/releases): с них можно продолжить обучение, `train/train.py --start model.pt`. Тексты для обучения нужны свои.

**Установщик**

```powershell
python train/build_release.py AxelKeysSetup.exe
```

На [VirusTotal](https://www.virustotal.com) проверьте три файла: `AxelKeysSetup.exe`, `target\clean\release\axelkeys.exe` и `target\clean\release\uninstall.exe`. Если есть срабатывания, честно напишите о них.

Собранный установщик ставится поверх обычной Axel Keys. Обновления подписаны ключом, который есть только у автора: форк не может разослать своё обновление, а на вашу сборку придёт следующая официальная версия.

---

# How to help Axel Keys

Only the author can change `main`. Everyone else offers changes in a **pull request**, and the author decides whether to accept it.

1. **Fork** the [repository](https://github.com/axelsadovv/Axel-Keys), clone your fork and make a branch. The models are included.
2. Make one change, check it, push the branch and open a pull request. For big ideas or a new model, open an [issue](https://github.com/axelsadovv/Axel-Keys/issues) first.

**Rules**

- One change per pull request. Tests pass, and you have tried the program by hand in a real text field.
- If correction quality gets worse than in `main` by the measurements, the pull request is declined.
- The setup, the program and the uninstaller are checked on VirusTotal, with links to the reports.
- If the change makes the README out of date, put the new wording in the description: the README text is drawn as pictures, and the author redraws them.
- Every new rule has a switch in the settings and a line in the settings search (`crates/app/src/find.rs`), with texts in Russian and English.
- Network access is for updates only. No `.exe` files, secrets or personal data in the repository.
- Send only code you have the right to give, see "Helping the project" in [LICENSE](LICENSE). Do not release programs of your own from a fork.

**Commands** are the same as in the Russian part above: tests, a short quality check, the setup. You need 64-bit Windows 10 or 11, Rust (stable, MSVC), Visual Studio Build Tools with C++ and Python 3.10+. The large test sets are not in the repository, so the author runs the full measurements, and those decide. The ready models and the training scripts are in the repository; the weights before compression (`model.pt`) and the dictionaries are in the releases. The training texts are not published.

Updates are signed with a key only the author has: a fork cannot send updates, and your own build will be replaced by the next official version.
