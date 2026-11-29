# REngine

Игровой движок на Rust. Ориентир по удобству — Unity; целевая платформа сборки — Windows. Сейчас используется тулчейн `x86_64-pc-windows-gnu` (в системе нет `link.exe`); переход на `msvc` после установки Visual Studio Build Tools.

Текущее состояние: **3D-прототип поверх редактора**. Есть освещённые меши, depth buffer, камера, компоненты сцены и редактор с панелями Hierarchy / Inspector / Game / Console и режимами Play / Pause / Stop.

Репозиторий: https://github.com/WoodFrame-Games/REngine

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
cargo test --workspace              # 13 тестов
cargo run -p hello_3d               # 3D: куб, пол, свет, камера
cargo run -p rengine_editor         # редактор с 3D Game view
cargo run -p hello_window           # одиночный куб, минимальная демонстрация
cargo build --release --workspace   # релизная сборка под Windows
```

## 3D

- `rengine_render`: WGSL-шейдер с направленным светом и бликом, depth32, динамические uniform-смещения для model-матриц (до 256 инстансов в кадре).
- `Mesh::cube()` и `Mesh::plane(size)` — процедурная геометрия с нормалями; меш загружается один раз, `upload_mesh` возвращает handle.
- `rengine_scene`: компоненты `Transform3D` (позиция/поворот/масштаб), `Camera3D`, `MeshRenderer`, `Light3D`; `collect_frame(world, aspect)` превращает ECS в `Frame { camera, draws }`.
- `Camera3D` использует `Quat::mul_vec3` для направления взгляда и in-place `Mat4::look_at`.
- Редактор показывает ту же 3D-сцену в Game view: scene pass (depth) + UI pass (egui) в одном `CommandEncoder`.

## Редактор

- **Hierarchy** — список сущностей, создание через `+ Entity`, удаление по Delete.
- **Inspector** — реестр компонентов: Name, Transform, Camera, Light, MeshRenderer, Velocity, Rotator; Add / Remove Component.
- **Game** — 3D-предпросмотр сцены.
- **Console** — события редактора (Play, Pause, Stop, спавн/удаление), кнопка Clear.
- **Toolbar** — Play / Pause / Stop, Undo / Redo, FPS и число сущностей. Stop восстанавливает снимок сцены.

Undo/Redo работает через снимки `World` (`#[derive(Clone)]`). Компоненты должны реализовывать `Component` (Any + Clone).

## Структура

```
crates/
  rengine_core    математика, время, ошибки, Entity
  rengine_ecs     хранилище компонентов, запросы, сущности с проверкой поколения, снимки
  rengine_app     App, плагины, системы startup/update, HeadlessRunner
  rengine_render  wgpu-устройство, surface, depth, mesh, lit pipeline
  rengine_scene   компоненты 3D-сцены и collect_frame
  rengine         фасад и prelude
  rengine_editor  редактор: egui-панели, реестр компонентов, история, Play/Stop
examples/
  hello_window    одиночный освещённый куб
  hello_3d        сцена ECS: куб, пол, свет, камера
```

## Принципы

- Простота использования: один `App`, плагины, системы, prelude.
- Открытые модули: каждый crate можно использовать отдельно.
- Smoke-тест без GPU: `HeadlessRunner` позволяет проверять игровую логику в CI.
- Редактор использует тот же `App`, что и игра; рантайм не знает про редактор.

План разработки и документы — в `C:\Work\FORWORK\10_REngine`.
