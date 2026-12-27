# Проверка ForkRock

Интеграционные тесты создают одноразовые репозитории и запускают системный Git. Тесты операций и bisect изолируют профиль ForkRock и пользовательские настройки Git в дочернем процессе. Проверка push использует локальный bare-репозиторий. Для этих сценариев не нужны сетевые учётные записи.

[Ревью палитры, настроек, тем и операций Git](review-settings.ru.md) описывает проверку на Windows, шаги воспроизведения ошибок и генерацию цветных снимков интерфейса.

## Повторить проверки

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --all-targets
```

Отдельно воспроизвести случаи с возможной потерей данных можно через `cargo test --locked --test regression`. Для точечной проверки укажите имя теста, например `cargo test --locked --test regression ignored_data_during_integration`.

22 декабря 2026 года на Windows 11 x64 с Git 2.55.0.windows.5 и Rust 1.97.1 прошли 46 тестов в семи наборах. Здесь зафиксирован локальный прогон в ходе разработки 0.1.0-dev. Это не результат проверки полного релиза.

| Набор | Пройдено | Время |
| --- | ---: | ---: |
| bisect | 5 | 30,88 с |
| discovery | 2 | 1,72 с |
| history | 6 | 25,73 с |
| navigation | 1 | 1,93 с |
| ops | 10 | 17,11 с |
| projects | 4 | 3,25 с |
| regression | 18 | 32,47 с |

Для первых шести наборов использован один прогон. Первоначально в седьмом наборе Git для Windows отказался удалить каталог, пока фоновая команда читала его. В тесте R02 между обнаружением второй копии и удалением теперь есть ожидание завершения чтения. После этого весь набор `regression` прошёл повторно. При одновременном доступе ОС всё ещё может запретить удаление. После ошибки проверьте список копий и содержимое каталога.

## Что именно проверяется

Названия в таблицах соответствуют тестам в [regression.rs](../tests/regression.rs), [ops.rs](../tests/ops.rs), [history.rs](../tests/history.rs), [navigation.rs](../tests/navigation.rs), [discovery.rs](../tests/discovery.rs), [projects.rs](../tests/projects.rs) и [bisect.rs](../tests/bisect.rs). Один тест может проверять несколько свойств. Для сценариев отказа важны видимые последствия. В частности, `protected` проверяет код ошибки, OID, содержимое HEAD, байты индекса и контрольных файлов.

### История, индекс и рабочие копии

| ID | Проверенное свойство | Тест |
| --- | --- | --- |
| G01 | Подготовка в A не меняет индекс B. Коммит в B не меняет HEAD и правки A. | `detached_worktree_repair_and_rescue` |
| G02 | Игнорируемые файлы блокируют удаление рабочей копии. Проверены файл и вложенный каталог. | `worktrees_transfer_and_ignored_guard`, `detached_worktree_repair_and_rescue` |
| G03 | После второго stash применяется выбранный OID, новая запись остаётся на месте. | `stash_selected_by_oid_after_reordering` |
| G04 | У заблокированной копии видны detached HEAD и причина блокировки. | `detached_worktree_repair_and_rescue` |
| G05 | После внешнего перемещения запись устарела. Repair сохраняет HEAD, индекс и файлы. | `detached_worktree_repair_and_rescue` |
| G06 | Фильтры заголовка и описания находят разные коммиты. | `metadata_scopes_dates_and_graph` |
| G07 | Изменение значения без изменения числа совпадений отличает diff от count. | `patch_matches_same_file_and_side` |
| G08 | После переименования доступны старое имя и содержимое. | `historical_path_blame_and_history_preserve_worktree` |
| G09 | Квадратные скобки в имени файла не захватывают соседа. | `literal_paths_first_commit_and_lock` |
| G10 | При одинаковых HEAD и файле подготовленный текст виден в предварительном просмотре и сохраняется при безопасном переключении. | `switch_preserves_three_layers`, `discovery_and_read_only_status` |
| G11 | Одинаковые добавления и конфликтующие версии дают разные прогнозы без изменения копий. | `merge_forecast_does_not_change_indexes` |
| G12 | Удаление блокируется до сохранения уникального detached-коммита в ветке. | `detached_worktree_repair_and_rescue` |
| G13 | После abort восстановимы исходные байты дополнительно подготовленного файла. | `abort_keeps_external_staging_in_snapshot` |
| G14 | Cherry-pick даёт эквивалентный патч без достижимости исходного OID. | `side_comparison_and_patch_equivalence` |
| G15 | Поиск в shallow clone указывает на неполную историю и при отсутствии совпадений. | `shallow_search_discloses_missing_history` |
| G16 | Явный устаревший lease после fetch не перезаписывает продвинувшуюся ветку. | `explicit_push_lease_and_fetch` |
| G17 | Сравнение вершин включает оба пути. При сравнении от общей базы остаётся один. | `side_comparison_and_patch_equivalence` |
| G18 | Удалённая строка указывает на прежнюю сторону патча и номер строки. | `patch_matches_same_file_and_side` |
| G19 | Два переименования сохраняют путь происхождения строки и доступ к старому blob. | `historical_path_blame_and_history_preserve_worktree` |
| G20 | Локальные строки помечены отдельно в индексе и на диске. | `worktree_layers_are_separate` |
| G21 | Порядок родителей и различие обычного и first-parent blame сохранены. | `merge_keeps_parents_and_first_parent_blame` |
| G22 | Fast-forward не добавляет новый коммит. | `fast_forward_and_squash_have_distinct_ancestry` |
| G23 | После squash деревья равны, второй родитель отсутствует. | `fast_forward_and_squash_have_distinct_ancestry` |
| G24 | После разрешения конфликта и внешнего продолжения rebase изменены OID и родитель. | `conflict_preview_detects_manual_edits` |
| G25 | Фильтр по пути сохраняет настоящего родителя и отмечает пропуск. | `filtered_graph_keeps_real_parent` |
| G26 | В истории повторно созданного файла видны два добавления и удаление. | `reintroduced_path_and_blame_whitespace` |
| G27 | `blame -w` меняет атрибуцию пробельной правки и показывает действующий флаг. | `reintroduced_path_and_blame_whitespace` |
| G28 | История первой строки не включает изменение только второй строки. | `historical_path_blame_and_history_preserve_worktree` |

### Поиск регрессии

| ID | Проверенное свойство | Тест |
| --- | --- | --- |
| B01 | Ручные оценки и соседние границы. Соседний поиск и исходный индекс не меняются. | `manual_search_preserves_source_and_handles_skips` |
| B02 | Skip вручную или код 125 дают список возможных коммитов. Неверный порядок границ отклоняется. | `manual_search_preserves_source_and_handles_skips`, `automatic_search_and_stop` |
| B03 | Коллизия с ignored и замена каталога блокируют запись. | `resume_checkout_after_ignored_collision`, `preserve_local_work_and_refuse_substitution` |
| B04 | Разовый запуск не отмечает ревизию. Серия на 17 коммитах находит девятый. | `automatic_search_and_stop` |
| B05 | Коды 101, 126–128, тайм-аут и отмена не переводят кандидата в Bad. Локальная подмена имени программы отклоняется. | `automatic_search_and_stop`, `cli_separate_invocations_and_program_resolution` |
| B06 | CLI продолжает поиск между процессами. Reset сохраняет каталог, очистка защищает посторонние файлы. | `cli_separate_invocations_and_program_resolution`, `preserve_local_work_and_refuse_substitution` |

### Межмодульные регрессии и границы покрытия

| ID | Результат и ограничение |
| --- | --- |
| R01 | `same_basename_move_and_forget` различает одноимённые проекты, псевдонимы, номер и новый путь. |
| R02 | `external_worktrees_without_focus` наблюдает добавление и удаление копии без ручного обновления. Положение курсора нужно проверить в TUI. |
| R03 | `worktrees_transfer_and_ignored_guard` переносит блок между двумя наборами правок. `mixed_transfer_conflict_and_lock` проверяет конфликт, чужие lock-файлы и журнал прерванного переноса. |
| R04 | `replaced_checkout_invalidates_selection` отклоняет старую рабочую копию даже после создания нового клона с тем же OID. |
| R05 | `switch_preserves_three_layers` различает предпросмотры до и после внешнего add. `literal_paths_first_commit_and_lock` и `mixed_transfer_conflict_and_lock` сохраняют чужой lock. Гонка в конкретной инструкции записи требует отдельного стенда. |
| R06 | `syntax_and_cancellation` проверяет отмену запроса. Искусственную задержку старой страницы после прихода новой этот тест не моделирует. |
| R07 | `historical_path_blame_and_history_preserve_worktree` проверяет два переименования, исходную версию и отсутствие записей при просмотре. |
| R08 | `partial_context_and_custom_prefixes` повторяет подготовку, снятие и откат при контексте 0, 1, 3 и 8. Соседний блок и файл без конечного LF сохраняются. |
| R09 | Тот же тест использует пробелы, квадратные скобки, настраиваемые префиксы и соседний путь. |
| R10 | `abort_keeps_external_staging_in_snapshot` проверяет отмену. `conflict_preview_detects_manual_edits` проверяет дополнительный файл перед продолжением, отказ редактора без TTY и завершение в Git. |
| R11 | `conflict_preview_detects_manual_edits` различает версии после внешней правки и сохраняет ручное разрешение. Буквальный путь проверяет G09. |
| R12 | В этом прогоне время кадра с 1 000 невидимых замечаний не измерялось. |

### Дополнительная защита данных

Ранее в изолированном тесте cherry-pick, revert и восстановление stash могли заменить локальный игнорируемый файл. После исправления `ignored_data_during_integration` и `ignored_data_during_stash_restore` требуют отказа до изменения HEAD, индекса и файлов. `ignored_intermediate_rebase_and_replay` проверяет тот же риск внутри серии и при временном появлении пути между двумя коммитами.

`hard_reset_evidence_and_no_overwrite` сверяет выгруженные копии индекса, подготовленного содержимого и отдельной дисковой версии. Повторная выгрузка в существующую папку должна отказать. `hook_change_stops_group_series` и `retry_only_uncommitted_groups` проверяют остановку после изменения хука и повтор только оставшихся групп.

Отключение питания между системными вызовами, физическое заполнение диска, обрыв SSH и серверный сбой после принятия push требуют отдельных испытаний. Успешный прогон этих тестов сам по себе не подтверждает интерактивную работу всех терминалов, установку пакетов или результаты других ОС.
