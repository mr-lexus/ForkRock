# Установка и обновление

ForkRock запускает Git из `PATH`. Нужен Git 2.45 или новее. Выполните `git --version` в том терминале, где будете работать. В WSL2 используйте Linux-сборку и Linux-версию Git.

## Сборка из исходников

Для разработки используйте Rust 1.88 или новее. Нужны компоновщик, инструменты C/C++ и CMake. В Windows выберите Rust MSVC и установите компоненты C++ для Visual Studio Build Tools. В macOS нужны Command Line Tools. В Linux установите комплект системных инструментов сборки для своего дистрибутива.

```sh
git clone --branch develop https://github.com/mr-lexus/ForkRock.git
cd ForkRock
cargo install --locked --path .
forkrock --diagnose
```

Обычно Cargo устанавливает программы в `~/.cargo/bin`. В PowerShell путь по умолчанию — `$HOME\.cargo\bin`. Если команда не найдена, проверьте `PATH` и откройте новый терминал. Ветку разработки можно проверить без установки через `cargo run --locked -- --diagnose`.

## Выбор архива

На странице [GitHub Releases](https://github.com/mr-lexus/ForkRock/releases) выберите опубликованную версию. Если страница пуста, используйте сборку из исходников. Файлы отдельных заданий CI предназначены для проверки разработки.

| Система | x86_64, Intel или AMD | ARM64 |
|---|---|---|
| Windows | `x86_64-pc-windows-msvc.zip` | `aarch64-pc-windows-msvc.zip` |
| macOS | `x86_64-apple-darwin.tar.gz` | `aarch64-apple-darwin.tar.gz` |
| Linux с glibc и WSL2 | `x86_64-unknown-linux-gnu.tar.gz` | `aarch64-unknown-linux-gnu.tar.gz` |

Имя начинается с `forkrock-v` и номера версии. В Linux и macOS проверьте архитектуру командой `uname -m`. В PowerShell используйте `[System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture`. В WSL2 выполните проверку внутри Linux.

1. Загрузите архив и `SHA256SUMS` одного релиза. Сверьте хеш с записью для точного имени файла.
2. Распакуйте архив в новую папку. Сохраните `LICENSE`, `THIRD_PARTY_NOTICES.md` и `BUILD.txt` вместе с программой.
3. Проверьте запуск из этой папки. Добавьте её в пользовательский `PATH`. В PowerShell для текущего сеанса можно добавить путь командой `$env:Path = "$PWD;$env:Path"`. В bash и zsh используйте `export PATH="$PWD:$PATH"`. Выполняйте это только из отдельной доверенной папки с установленной программой.
4. Откройте репозиторий командой `forkrock /path/to/project`. Путь с пробелами заключите в кавычки.

В PowerShell, из пустой папки с одним скачанным архивом и файлом сумм

```powershell
$archive = Get-Item -Path .\forkrock-v*.zip
$actual = (Get-FileHash -LiteralPath $archive.FullName -Algorithm SHA256).Hash
$expected = Get-Content .\SHA256SUMS | Where-Object { $_.EndsWith("  " + $archive.Name) }
if (-not $expected -or ($expected -split " ")[0] -ne $actual) { throw "SHA-256 mismatch" }
Expand-Archive -LiteralPath $archive.FullName -DestinationPath .\forkrock-bin
.\forkrock-bin\forkrock.exe --diagnose
```

В Linux или macOS, из папки с одним архивом и файлом сумм

```sh
archive=$(echo forkrock-v*.tar.gz)
grep -F "  $archive" SHA256SUMS | shasum -a 256 -c - &&
  mkdir forkrock-bin &&
  tar -xzf "$archive" -C forkrock-bin &&
  ./forkrock-bin/forkrock --diagnose
```

Если проверка не прошла, остановитесь. Не отключайте системную защиту.

### Совместимость и подписи

Сборки Windows не имеют подписи Authenticode. Сборки macOS не подписаны сертификатом Developer ID и не прошли нотариализацию Apple. Контрольная сумма позволяет сверить скачанный файл с опубликованным. Она не устанавливает личность издателя. Если система блокирует запуск, используйте сборку из проверенных исходников или обратитесь к администратору.

Для macOS при компоновке задана версия 15.0. Сборки Linux рассчитаны на glibc и проходят проверку в Ubuntu 24.04. Для систем с musl или более старой glibc используйте сборку из исходников. Испытания выполняются на образах CI. Совместимость со всеми выпусками каждой ОС не подтверждена.

## Homebrew

Проверьте наличие `Formula/forkrock.rb` в [tap автора](https://github.com/mr-lexus/homebrew-tap). После публикации формулы на macOS или Linux используйте `brew install --formula mr-lexus/tap/forkrock`. Для обновления выполните `brew update` и `brew upgrade mr-lexus/tap/forkrock`. Для удаления используйте `brew uninstall mr-lexus/tap/forkrock`.

## Обновление и удаление

Сначала завершите активные операции, сохраните черновики и закройте клиент. Для установки через Cargo повторите сборку из обновлённого клона. Для удаления выполните `cargo uninstall forkrock`. При ручной установке сначала проверьте новую версию в другой папке, затем замените путь в `PATH`. Для удаления достаточно убрать этот путь и папку программы.

Профиль хранится отдельно. Проверьте `FORKROCK_STATE_DIR`, если задали абсолютный путь вручную. По умолчанию ForkRock использует системную папку состояния или локальных данных пользователя и вложенную папку `forkrock`. Не удаляйте её до завершения bisect и проверки журналов восстановления. В ней могут находиться исходные файлы, заметки и данные входа. Для отключения учётной записи см. [профили AI](ai.md).

### Если профиль не открывается

При первой записи старого профиля ForkRock оставляет исходные байты в соседнем файле `.before-v1`. Если процесс остановился между созданием копии и заменой, повторный запуск сверит её содержимое. Повреждённые или более новые профили клиент не перезаписывает.

Закройте все экземпляры приложения. Сохраните повреждённый файл отдельно. Проверьте принадлежность резервной копии по совпадающему имени до расширения. Верните её копию под исходным именем `.json`, сохранив сам резервный файл. После запуска сравните черновики, заметки и состояние `git status`. Для более новой схемы установите соответствующую версию клиента.

## Диагностика

- `forkrock --diagnose` показывает версию программы, систему, процессор, доступность интерактивного терминала и версию Git.
- В Windows проверьте путь через `Get-Command forkrock, git`. В Linux и macOS используйте `command -v forkrock` и `command -v git`.
- Для интерфейса нужен терминал с интерактивными вводом и выводом. В скриптах используйте `forkrock --help` и отдельные команды.
- При отказе записи проверьте `git status`, `forkrock worktrees` и `forkrock --trust op recovery`. Не удаляйте блокировки активного Git-процесса.
