# Единый план развития Forma

Единственный файл планов по всему репозиторию (`Forma`, `Studio`, `Svet`, `GPU` и вычислительные
крейты) на 2026-11-26 (`29de6378`). Здесь собрана только незавершённая работа и действующие
правила выполнения; история выполненных этапов, базовые замеры, дефекты и изменения контрактов
хранятся в [ARCHITECTURE.md](refactor/ARCHITECTURE.md), [BASELINE.md](refactor/BASELINE.md),
[BUGS.md](refactor/BUGS.md), [INVENTORY.md](refactor/INVENTORY.md),
[MIGRATIONS.md](refactor/MIGRATIONS.md), [SNAPSHOTS.md](refactor/SNAPSHOTS.md),
[CAPABILITY_MATRIX.md](CAPABILITY_MATRIX.md),
[PRODUCTION_READINESS.md](../PRODUCTION_READINESS.md) и
[packages/svet/DEVELOPMENT.md](../packages/svet/DEVELOPMENT.md).

## Открытая работа

Все этапы плана развития `0.3.8` завершены; текущие 9 последовательных замеров в
[BASELINE.md](refactor/BASELINE.md) приняты как итоговая базовая линия `0.3.8`, а команды их
воспроизведения сохранены в [BASELINE.md](refactor/BASELINE.md) и
[CAPABILITY_MATRIX.md](CAPABILITY_MATRIX.md).

Открыто по итогам аудита 2026-11-29 (исправленное записано в [BUGS.md](refactor/BUGS.md) как
S-22–S-25, F-15, G-20, G-21):

- [ ] Писатель MSL: обнулять память `var<workgroup>` в начале ядра (WGSL этого требует, Metal нет)
  и переводить сдвиги, знаковое деление и деление на ноль по правилам WGSL (в Metal это
  неопределённое поведение). Шейдеры репозитория сейчас на это не опираются: счётчики в
  `var<workgroup>` обнуляются явно, переменные сдвиги ограничены 1–24. Нужен параметр
  `thread_index_in_threadgroup` у каждого ядра с `var<workgroup>`, что меняет эталоны `golden_msl`.
- [ ] `Form::sync` в режиме документа: пересборка сцены фиксируется до записей привязок, и отказ
  записи после неё оставляет новую сцену без этих записей. Атомарность потребует собирать новую
  сцену и записи вместе и подменять Runtime одним шагом.
- [ ] Svet: эффект, созданный внутри `onCleanup` удаляемого владельца, переживает этого владельца
  (родителем становится тот, кто вызвал `dispose`). Решить: запрещать или документировать.
- [ ] `Atomic::fetch_update` (3 места: `crates/forma/src/text_input.rs`,
  `crates/compute-mlx/src/native/compiled.rs`, `crates/compute-cuda/src/program/builder.rs`)
  устарел в nightly и заменяется на `try_update`, стабильный с 1.96. Заменить при подъёме
  минимальной версии workspace с 1.92.

## Действующие инварианты

- Контракты генераторов, `Runtime`, WASM-экспортов, JNI-символов и имён MCP-инструментов меняются
  только с записью в [MIGRATIONS.md](refactor/MIGRATIONS.md).
- Найденный баг фиксируется в [BUGS.md](refactor/BUGS.md) и закрывается вместе с падающим тестом.
- Счётчики предупреждений (`clippy-ratchet`, `eslint`) могут только убывать; `allow` не
  добавляются.
- После изменений в `crates/forma/src`, `Cargo.toml` или `Cargo.lock` пересобирать WASM
  (`npm run build:wasm`) перед финальным гейтом.
- В коммитах по `compute-cuda` без проверки на устройстве явно указывать, что на CUDA-железе
  запуск не выполнялся; сообщения коммитов — обычное предложение без префиксов типа.
