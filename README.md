# REngine

Игровой движок на Rust. Ориентир по удобству — Unity; целевая платформа сборки — Windows. Сейчас используется тулчейн `x86_64-pc-windows-gnu` (в системе нет `link.exe`); переход на `msvc` после установки Visual Studio Build Tools.

Текущее состояние: **M1 — редактор-оболочка**. Ядро, ECS, планировщик систем и wgpu-рендер работают; редактор с панелями Hierarchy / Inspector / Game / Console и режимами Play / Pause / Stop.

## Проверка окружения

```
rustc 1.91.1 (ed61e7d7e 2025-11-07)
cargo 1.91.1 (ea2d97820 2025-10-10)
rustup 1.29.3
Unity Hub: 2022.3.62f3, 6000.0.74f1 (эталон по возможностям)
egui 0.28.1 / egui-winit 0.28.1 / egui-wgpu 0.28.1 (совместимы с wgpu 0.20, winit 0.29)
```

## Быстрый старт

```powershell
cd C:\Work\REngine
cargo test --workspace              # 11 тестов
cargo run -p rengine_editor         # редактор
cargo run -p hello_window           # окно с треугольником
cargo build --release --workspace   # релизная сборка под Windows
```

## Редактор M1

- **Hierarchy** — список сущностей, создание через `+ Entity`, удаление по Delete.
- **Inspector** — реестр компонентов, редактирование Name / Transform / Velocity / Rotator, Add / Remove Component.
- **Game** — область предпросмотра: сущности рисуются по `Transform`, цвет меняется при выделении.
- **Console** — события редактора (Play, Pause, Stop, спавн/удаление), кнопка Clear.
- **Toolbar** — Play / Pause / Stop, Undo / Redo, FPS и число сущностей. Stop восстанавливает снимок сцены.

Undo/Redo работает через снимки `World` (`#[derive(Clone)]`). Компоненты должны реализовывать `Component` (Any + Clone).

## Структура

```
crates/
  rengine_core    математика, время, ошибки, Entity
  rengine_ecs     хранилище компонентов, запросы, сущности с проверкой поколения, снимки
  rengine_app     App, плагины, системы startup/update, HeadlessRunner
  rengine_render  wgpu-устройство, surface, пайплайн, uniform камеры
  rengine         фасад и prelude
  rengine_editor  редактор: egui-панели, реестр компонентов, история, Play/Stop
examples/
  hello_window    минимальное окно + рендер
```

## Принципы

- Простота использования: один `App`, плагины, системы, prelude.
- Открытые модули: каждый crate можно использовать отдельно.
- Smoke-тест без GPU: `HeadlessRunner` позволяет проверять игровую логику в CI.
- Редактор использует тот же `App`, что и игра; рантайм не знает про редактор.

План разработки и документы — в `C:\Work\FORWORK\10_REngine`.
