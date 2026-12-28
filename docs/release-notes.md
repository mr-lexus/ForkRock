# ForkRock releases · Выпуски ForkRock

## ForkRock 1.3.0-beta.2

### English

On Apple Silicon with macOS 15 or later, run `brew update` and `brew upgrade mr-lexus/tap/forkrock-beta`. For a first installation, run `brew install --formula mr-lexus/tap/forkrock-beta`. The stable formula stays at 1.2.0.

The [image viewer](en/images.md) now sends Kitty, iTerm2 and Sixel graphics directly in the preview pane and full screen. Try Kitty, Ghostty, iTerm2 or WezTerm on macOS. Terminal.app uses coloured blocks. If automatic detection misses a compatible terminal, set `FORKROCK_IMAGE_PROTOCOL` to `kitty`, `iterm2` or `sixel`.

### Русский

На Apple Silicon с macOS 15 или новее выполните `brew update` и `brew upgrade mr-lexus/tap/forkrock-beta`. Для первой установки выполните `brew install --formula mr-lexus/tap/forkrock-beta`. Стабильная формула по-прежнему устанавливает 1.2.0.

[Просмотрщик](user/images.md) теперь выводит графику Kitty, iTerm2 и Sixel без дополнительных программ в панели и на весь экран. На macOS используйте Kitty, Ghostty, iTerm2 или WezTerm. Стандартный Терминал показывает цветные блоки. Если ForkRock не распознал совместимый терминал, задайте `FORKROCK_IMAGE_PROTOCOL` со значением `kitty`, `iterm2` или `sixel`.

## ForkRock 1.3.0-beta.1

### English

On Apple Silicon with macOS 15+, install the [pre-release](https://github.com/mr-lexus/ForkRock/releases/tag/v1.3.0-beta.1) with `brew install --formula mr-lexus/tap/forkrock-beta`. Run `forkrock-beta --diagnose` to check the version. The [beta formula](en/install.md#apple-silicon-beta) uses a separate profile by default. The `forkrock` formula and [six stable archives](https://github.com/mr-lexus/ForkRock/releases/tag/v1.2.0) still provide 1.2.0.

- Run `forkrock-beta` from anywhere in a checkout to open it. Outside Git, ForkRock opens **Repositories**. Press `F2` and click a project or press `Enter` to switch. ForkRock remembers trust per checkout. Use `:revoke-trust` to ask again next time.
- Choose **Open local repository…** to [browse folders](en/projects.md#find-a-repository-on-disk). Type to filter, press `Tab` to complete a path or `F6` to search subfolders for repositories. Press `Esc` to stop the search.
- In **Changes**, drag the divider left to shrink the list to 10% of the terminal width, with a minimum of 11 columns. In the [commit editor](en/interface.md#create-a-commit), long subjects wrap on screen and the description has more space below a divider.
- Click shortcuts in the bottom bar. **History** shows a loading indicator while reading commits. Use `:themes` to preview all 20 themes, including two new dark and two new light options.

[Quick start and shortcuts](../README.md#open-a-project)

### Русский

На Mac с Apple Silicon и macOS 15 или новее установите [предварительный выпуск](https://github.com/mr-lexus/ForkRock/releases/tag/v1.3.0-beta.1) командой `brew install --formula mr-lexus/tap/forkrock-beta`. Проверьте версию через `forkrock-beta --diagnose`. [Формула беты](user/install.md#бета-для-apple-silicon) по умолчанию использует отдельный профиль. Формула `forkrock` и [шесть архивов](https://github.com/mr-lexus/ForkRock/releases/tag/v1.2.0) по-прежнему устанавливают стабильную версию 1.2.0.

- Запустите `forkrock-beta` в любой папке рабочей копии, чтобы открыть проект. Вне Git откроется меню **Repositories**. Для смены проекта нажмите `F2` и выберите проект щелчком или клавишей `Enter`. ForkRock запоминает доверие для каждой рабочей копии. Отозвать его можно командой `:revoke-trust`.
- Откройте [навигатор](user/projects.md#найти-репозиторий-на-диске) через **Open local repository…**. Введите часть имени, чтобы отфильтровать список. Нажмите `Tab` для дополнения пути или `F6` для поиска репозиториев во вложенных папках. Клавиша `Esc` останавливает поиск.
- В **Changes** список файлов можно сузить до 10% ширины терминала. Минимальная ширина — 11 колонок. В [редакторе коммита](user/interface.md#сделайте-коммит) длинный заголовок переносится на экране. Под разделителем стало больше места для описания.
- Команды нижней панели теперь можно вызвать мышью. В **History** виден индикатор загрузки коммитов. Команда `:themes` открывает предпросмотр 20 тем, включая две новые тёмные и две светлые.

[Быстрый старт и клавиши](user/README.md#как-открыть-проект)

## ForkRock 1.2.0

ForkRock — терминальный Git-клиент для работы с несколькими рабочими копиями. Запустите `forkrock /путь/к/проекту` и проверьте путь перед подтверждением доверия. Для работы нужен системный Git 2.45 или новее. Для локальных операций регистрация не нужна.

### Что изменилось

- **History** теперь показывает три панели. Выберите коммит, затем файл и просмотрите только его патч. От 120 колонок все панели видны одновременно. В узком окне нажимайте `Enter` и `Esc` для перехода между уровнями. Можно выделить несколько коммитов и открыть суммарные изменения.
- **Branches** (`F6`) показывает текущую, недавние, локальные и удалённые ветки. Можно открыть историю другой ветки без переключения. Для быстрого перехода оставили `F3`. При смене ветки можно сохранить правки в stash и восстановить их вместе с индексом при возврате.
- **Fetch** (`F5`) обновляет сведения о сервере. Нажмите `↑` или `↓`, чтобы открыть неотправленные или входящие коммиты. Автоматический Fetch каждые пять минут включается отдельно для каждого сервера. При ошибке проверьте время последнего успешного обновления.
- **Compare** (`F7`) запоминает выбранную базу для каждой локальной ветки. Сравните свою ветку с `develop`, откройте коммиты каждой стороны и файлы, изменённые с общего предка. Сравнение с сервером сохраняет выбранную базу.
- **Merge preview** показывает возможные конфликты без изменения индекса и рабочей копии. Проверьте направление и выберите перемотку, слияние, squash или rebase. Для отправки результата используйте `F4`.
- **Resolve** (`F4` при конфликте) позволяет выбрать сторону для каждого блока или файла, принять обе версии, вызвать редактор или mergetool. Нажмите `i` для проверки индекса и `c` для продолжения. Неприменённый выбор блоков хранится до выхода из Resolve. Для символьных ссылок, подмодулей и путей вне UTF-8 используйте Git.

### Быстрый старт

- Нажмите `1`, выберите изменения клавишей `x` и откройте сообщение клавишей `c`. **Кнопка Commit to … или `Ctrl+S` сразу создаёт локальный коммит.**
- Нажмите `2` для истории, `3` для рабочих копий. Поиск регрессии доступен в **Actions → Find a regression · Bisect**.
- Для значков выберите Nerd Font Mono в настройках терминала. Команда `:icons plain` включает текстовый режим, `:icons nerd` возвращает значки.

### Установка

Выберите архив для своей системы и процессора. В WSL2 используйте Linux-архив. Сверьте его SHA-256 с записью в `SHA256SUMS` до распаковки. В каждом архиве есть сведения о сборке, краткое руководство, лицензия Apache 2.0 и уведомления о зависимостях.

[Установка и обновление](https://github.com/mr-lexus/ForkRock/blob/v1.2.0/docs/user/install.md) · [История](https://github.com/mr-lexus/ForkRock/blob/v1.2.0/docs/user/history.md) · [Ветки и сравнение](https://github.com/mr-lexus/ForkRock/blob/v1.2.0/docs/user/branches.md) · [Синхронизация](https://github.com/mr-lexus/ForkRock/blob/v1.2.0/docs/user/sync.md) · [Конфликты](https://github.com/mr-lexus/ForkRock/blob/v1.2.0/docs/user/conflicts.md) · [Сайт](https://mr-lexus.github.io/ForkRock/)

### Перед началом работы

- Сборки Windows без Authenticode. Сборки macOS без Developer ID и нотариализации. Не отключайте системную защиту. Для macOS при компоновке задана версия 15.0. Linux-архивы рассчитаны на glibc.
- Проверочная копия bisect использует общие объекты и ссылки репозитория. Тесты, хуки и фильтры выполняются с вашими правами. Запускайте только доверенный код.
- Поиск в снимках пропускает файлы больше 8 МиБ. Если вывод одной команды Git превысит 192 МиБ, сузьте запрос. Пути вне UTF-8 могут ограничить возможности работы с историей.
- Генерация сообщений отключена по умолчанию. Проверьте патч, получателя и способ оплаты перед каждым запросом. Интеграции проверялись на синтетических данных. Вход и оплата через реальные учётные записи не проверялись.
- Автоматические тесты терминала не подтверждают все сочетания ОС, терминала и физического устройства. Полная ручная приёмка, включая SSH и системный буфер обмена, не завершена.
