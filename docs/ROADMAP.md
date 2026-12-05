# Единый план развития Forma

Единственный файл планов по всему репозиторию (`Forma`, `Studio`, `Svet`, `GPU` и вычислительные
крейты) на 2026-12-05. Здесь собрана только незавершённая работа и действующие
правила выполнения; история выполненных этапов, базовые замеры, дефекты и изменения контрактов
хранятся в [ARCHITECTURE.md](refactor/ARCHITECTURE.md), [BASELINE.md](refactor/BASELINE.md),
[BUGS.md](refactor/BUGS.md), [INVENTORY.md](refactor/INVENTORY.md),
[MIGRATIONS.md](refactor/MIGRATIONS.md), [SNAPSHOTS.md](refactor/SNAPSHOTS.md),
[CAPABILITY_MATRIX.md](CAPABILITY_MATRIX.md),
[PRODUCTION_READINESS.md](../PRODUCTION_READINESS.md) и
[packages/svet/DEVELOPMENT.md](../packages/svet/DEVELOPMENT.md).

## Открытая работа

Этапы плана развития `0.3.8` и аудит 2026-11-29 завершены.
Исправленное записано в [BUGS.md](refactor/BUGS.md) как `S-22`–`S-28`, `F-15`–`F-20`,
`G-20`–`G-24`, изменения контрактов — в [MIGRATIONS.md](refactor/MIGRATIONS.md), разделы `40`–`47`,
а времена GPU-ядер (`compute-core` `bench`, `bench_scan_compact`) и `vector.wgsl` (`gpu_scene_bench`)
после `G-22`–`G-24` зафиксированы в [BASELINE.md](refactor/BASELINE.md). Команда контрольного
переснятия всех 9 замеров на свободном хосте (`vm.loadavg < 1.0`) сохранена в
[BASELINE.md](refactor/BASELINE.md) и [CAPABILITY_MATRIX.md](CAPABILITY_MATRIX.md).

Повторная проверка 2026-12-05 выявила восемь пунктов. Изменения G-01–G-06 и результаты
предметных проверок описаны в [разделе 48](refactor/MIGRATIONS.md#48-проверка-studio-mcp-и-нативного-хоста-2026-12-05).

- [x] G-04. Обмен MCP `initialize` через stdio прошёл на [Windows Server 2022 в GitHub CI](https://github.com/themoretheless/forma/actions/runs/47439343281).
- [x] G-07. Скриншот положения списка кандидатов системного CJK IME на 1× экране macOS снят
  2026-12-06: [окно `native_input_probe` на дисплее M27P6, `scale 1.00`](refactor/evidence/2026-12-05/ime-candidate-list-1x.png).
  Подтверждение Enter, отмена Escape и одинаковый `firstRectForCharacterRange` на 2×/1× описаны
  в [разделе 48](refactor/MIGRATIONS.md#48-проверка-studio-mcp-и-нативного-хоста-2026-12-05).
- [x] G-08. Сохранить девять последовательных результатов на свободном Mac с Metal
  при `vm.loadavg < 1.0` вместе с ревизией и показаниями нагрузки.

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
