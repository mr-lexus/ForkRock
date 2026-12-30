# Установка и обновление

[ForkRock](README.md) · [English](../en/install.md) / Русский

ForkRock запускает Git из `PATH`. Нужен Git 2.45 или новее. Выполните `git --version` в том терминале, где будете работать. В WSL2 используйте Linux-сборку и Linux-версию Git.

## Homebrew

[Формула forkrock](https://github.com/mr-lexus/homebrew-tap/blob/main/Formula/forkrock.rb) устанавливает **стабильную версию 1.3.0** на macOS, Linux и в WSL2. Если уже подключили `mr-lexus/tap`, сначала выполните `brew update`. Для Windows или ручной установки [выберите архив](#выбор-архива).

```sh
brew install --formula mr-lexus/tap/forkrock
forkrock --diagnose
```

Убедитесь, что в выводе есть `OK` и `forkrock 1.3.0`. Для обновления выполните `brew update` и `brew upgrade mr-lexus/tap/forkrock`. Для удаления используйте `brew uninstall mr-lexus/tap/forkrock`.

## Бета для Apple Silicon

На Mac с Apple Silicon и macOS 15 или новее [формула forkrock-beta](https://github.com/mr-lexus/homebrew-tap/blob/main/Formula/forkrock-beta.rb) добавляет вторую команду. Обе формулы используют один URL архива 1.3.0 для Apple Silicon и одну контрольную сумму SHA-256.

### Установка беты через Homebrew

```sh
brew install --formula mr-lexus/tap/forkrock-beta
forkrock-beta --diagnose
```

Обе команды показывают `forkrock 1.3.0`. Чтобы открыть проект с профилем беты, выполните `forkrock-beta ~/src/atlas`.

| Команда Homebrew | Профиль по умолчанию на macOS |
|---|---|
| `forkrock` | `~/Library/Application Support/forkrock` |
| `forkrock-beta` | `~/Library/Application Support/forkrock-beta` |

Абсолютный путь в `FORKROCK_STATE_DIR` имеет приоритет для обеих команд. Если задать один путь глобально, обе команды будут использовать общий профиль. [Вход в ChatGPT](ai.md) всегда общий.

Для обновления выполните `brew update` и затем `brew upgrade mr-lexus/tap/forkrock-beta`. Чтобы удалить только бету, выполните `brew uninstall mr-lexus/tap/forkrock-beta`.

### Установка беты из архива

Скачайте [forkrock-v1.3.0-aarch64-apple-darwin.tar.gz](https://github.com/mr-lexus/ForkRock/releases/download/v1.3.0/forkrock-v1.3.0-aarch64-apple-darwin.tar.gz) и [SHA256SUMS](https://github.com/mr-lexus/ForkRock/releases/download/v1.3.0/SHA256SUMS) в пустую папку. В списке шесть файлов. Откройте терминал в этой папке и проверьте только строку для Apple Silicon.

```sh
archive=forkrock-v1.3.0-aarch64-apple-darwin.tar.gz
awk -v file="$archive" '$2 == file' SHA256SUMS | shasum -a 256 -c - &&
  mkdir forkrock-beta &&
  tar -xzf "$archive" -C forkrock-beta &&
  ./forkrock-beta/forkrock --diagnose
```

Убедитесь, что в выводе есть `OK` и `forkrock 1.3.0`. В архиве программа называется `forkrock`. Чтобы хранить профиль беты отдельно от стабильной версии, укажите папку при запуске.

```sh
FORKROCK_STATE_DIR="$HOME/Library/Application Support/forkrock-beta" ./forkrock-beta/forkrock
```

Если macOS блокирует запуск программы без подписи, см. [Совместимость и подписи](#совместимость-и-подписи).

## Сборка из исходников

Для разработки используйте Rust 1.88 или новее. Нужны компоновщик, инструменты C/C++ и CMake. В Windows выберите Rust MSVC и установите компоненты C++ для Visual Studio Build Tools. В macOS нужны Command Line Tools. В Linux установите комплект системных инструментов сборки для своего дистрибутива.

```sh
git clone --branch v1.3.0 --depth 1 https://github.com/mr-lexus/ForkRock.git
cd ForkRock
cargo install --locked --path .
forkrock --diagnose
```

Cargo устанавливает программу под именем `forkrock`. Для проверки версии без установки выполните `cargo run --locked -- --diagnose` после `cd ForkRock`.

Обычно Cargo устанавливает программы в `~/.cargo/bin`. В PowerShell путь по умолчанию — `$HOME\.cargo\bin`. Если команда не найдена, проверьте `PATH` и откройте новый терминал.

## Выбор архива

Все шесть архивов в таблице относятся к [стабильной версии 1.3.0](https://github.com/mr-lexus/ForkRock/releases/tag/v1.3.0).

| Система | x86_64, Intel или AMD | ARM64 |
|---|---|---|
| Windows | `x86_64-pc-windows-msvc.zip` | `aarch64-pc-windows-msvc.zip` |
| macOS | `x86_64-apple-darwin.tar.gz` | `aarch64-apple-darwin.tar.gz` |
| Linux с glibc и WSL2 | `x86_64-unknown-linux-gnu.tar.gz` | `aarch64-unknown-linux-gnu.tar.gz` |

Имя архива начинается с `forkrock-v1.3.0-` и заканчивается суффиксом из таблицы. В Linux и macOS проверьте архитектуру командой `uname -m`. В PowerShell используйте `[System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture`. В WSL2 выполните проверку внутри Linux.

CI проверяет обе сборки Linux на glibc 2.39. Узнайте свою версию командой `getconf GNU_LIBC_VERSION`. Для более старых систем уточните минимальную версию для своей архитектуры в описании выпуска или [соберите программу из исходников](#сборка-из-исходников).

1. Загрузите архив и `SHA256SUMS` одного релиза. Сверьте хеш с записью для точного имени файла.
2. Распакуйте архив в новую папку. Сохраните `LICENSE`, `THIRD_PARTY_NOTICES.md` и `BUILD.txt` вместе с программой.
3. Проверьте запуск из этой папки. Добавьте её в пользовательский `PATH`. В PowerShell для текущего сеанса можно добавить путь командой `$env:Path = "$PWD;$env:Path"`. В bash и zsh используйте `export PATH="$PWD:$PATH"`. Выполняйте это только из отдельной доверенной папки с установленной программой.
4. Откройте репозиторий командой `forkrock /path/to/project`. Путь с пробелами заключите в кавычки. Проверка доверия и первый коммит описаны в [руководстве по интерфейсу](interface.md).

### Windows PowerShell

Выполните команды в новой папке с одним скачанным ZIP и файлом `SHA256SUMS`.

```powershell
& {
    $ErrorActionPreference = 'Stop'
    $archives = @(Get-ChildItem -File -Filter 'forkrock-v*.zip')
    if ($archives.Count -ne 1) { throw "Expected one ForkRock ZIP" }
    $archive = $archives[0]
    $actual = (Get-FileHash -LiteralPath $archive.FullName -Algorithm SHA256).Hash
    $checksums = Get-Content -LiteralPath .\SHA256SUMS
    if ($checksums -notcontains "$actual  $($archive.Name)") { throw "SHA-256 mismatch" }
    Expand-Archive -LiteralPath $archive.FullName -DestinationPath .\forkrock-bin
    .\forkrock-bin\forkrock.exe --diagnose
}
```

### Linux и macOS

Выполните команды в новой папке с одним скачанным архивом и файлом `SHA256SUMS`.

```sh
archive=$(echo forkrock-v*.tar.gz)
verify_forkrock_archive() {
  if command -v sha256sum >/dev/null; then
    sha256sum -c -
  else
    shasum -a 256 -c -
  fi
}
awk -v file="$archive" '$2 == file' SHA256SUMS | verify_forkrock_archive &&
  mkdir forkrock-bin &&
  tar -xzf "$archive" -C forkrock-bin &&
  ./forkrock-bin/forkrock --diagnose
```

Если проверка не прошла, остановитесь. Не отключайте системную защиту.

### Совместимость и подписи

Сборки Windows не имеют подписи Authenticode. Сборки macOS не подписаны сертификатом Developer ID и не прошли нотариализацию Apple. Контрольная сумма позволяет сверить скачанный файл с опубликованным. Она не устанавливает личность издателя. Если система блокирует запуск, используйте сборку из проверенных исходников или обратитесь к администратору.

Для macOS при компоновке задана версия 15.0. Сборки Linux рассчитаны на glibc и проходят проверку в Ubuntu 24.04. Для систем с musl или более старой glibc используйте сборку из исходников. Испытания выполняются на образах CI. Совместимость со всеми выпусками каждой ОС не подтверждена.

## Обновление и удаление

Сначала завершите активные операции, сохраните черновики и закройте клиент. Для установки через Cargo повторите сборку из обновлённого клона. Для удаления выполните `cargo uninstall forkrock`. При ручной установке сначала проверьте новую версию в другой папке, затем замените путь в `PATH`. Для удаления достаточно убрать этот путь и папку программы.

Профиль хранится отдельно. Проверьте `FORKROCK_STATE_DIR`, если задали путь вручную. По умолчанию ForkRock использует системную папку состояния или локальных данных пользователя и вложенную папку `forkrock`. Для [беты из Homebrew](#бета-для-apple-silicon) эта папка называется `forkrock-beta`. Сохраните профиль до завершения bisect и проверки журналов восстановления. В нём могут находиться исходные файлы и заметки.

Если удаляете обе установки, сначала выйдите из ChatGPT командой `forkrock ai logout chatgpt` или `forkrock-beta ai logout chatgpt`. Любая из них завершает **общий сеанс**. Данные входа хранятся в `forkrock/account` в каталоге локальных данных пользователя независимо от `FORKROCK_STATE_DIR`. Подробнее в разделе [Профили AI](ai.md).

### Если профиль не открывается

При первой записи старого профиля ForkRock оставляет исходные байты в соседнем файле `.before-v1`. Если процесс остановился между созданием копии и заменой, повторный запуск сверит её содержимое. Повреждённые или более новые профили клиент не перезаписывает.

Закройте все экземпляры приложения. Сохраните повреждённый файл отдельно. Проверьте принадлежность резервной копии по совпадающему имени до расширения. Верните её копию под исходным именем `.json`, сохранив сам резервный файл. После запуска сравните черновики, заметки и состояние `git status`. Для более новой схемы установите соответствующую версию клиента.

## Диагностика

Если приложение аварийно завершилось, откройте новую вкладку. Проверьте `git status` перед повтором команды. В Windows доступен [сценарий восстановления консоли](windows-recovery.md). Он запускается заранее и требует работающей родительской оболочки.

В Linux и WSL2, если вы уверены, что ввод принимает оболочка, наберите `stty sane && tput rmcup && reset` и нажмите `Ctrl+J`. Это вернёт стандартные режимы ввода и вывода. Если перед запуском вы сохранили свои настройки командой `saved=$(stty -g)`, верните их через `stty "$saved"`.

- `forkrock --diagnose` показывает версию программы, систему, процессор, доступность интерактивного терминала и версию Git.
- В Windows проверьте путь через `Get-Command forkrock, git`. В Linux и macOS используйте `command -v forkrock` и `command -v git`.
- Для интерфейса нужен терминал с интерактивными вводом и выводом. В скриптах используйте `forkrock --help` и отдельные команды.
- При отказе записи проверьте `git status`, `forkrock worktrees` и `forkrock --trust op recovery`. Не удаляйте блокировки активного Git-процесса.
