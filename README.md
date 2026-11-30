# REngine

Игровой движок на Rust. Ориентир по удобству — Unity; целевая платформа сборки — Windows. Сейчас используется тулчейн `x86_64-pc-windows-gnu` (в системе нет `link.exe`); переход на `msvc` после установки Visual Studio Build Tools.

Текущее состояние: **проектный цикл замкнут**. Лаунчер → создание проекта → редактор со сценой → сохранение в RON → сборка `.exe` с ассетами.

Репозиторий: https://github.com/WoodFrame-Games/REngine

## Проверка окружения

```
rustc 1.91.1 (ed61e7d7e 2025-11-07)
cargo 1.91.1 (ea2d97820 2025-10-10)
rustup 1.29.3
egui / egui-winit / egui-wgpu / eframe 0.28.1 (совместимы с wgpu 0.20, winit 0.29)
```

## Быстрый старт

```powershell
cd C:\Work\REngine
cargo build --release --workspace   # все бинарники в target\release
cargo run -p rengine_launcher       # графический лаунчер
cargo test --workspace              # 16 тестов
cargo run -p hello_3d               # 3D: куб, пол, свет, камера
```

## Полный цикл через CLI

```powershell
$re = 'C:\Work\REngine\target\release\rengine.exe'
& $re new MyGame          # C:\Work\REngineProjects\MyGame
& $re open MyGame         # открыть в редакторе
& $re build MyGame        # MyGame\build\MyGame.exe + scenes + assets
& $re run MyGame          # собрать и запустить
& $re list                # список проектов
```

Проекты по умолчанию лежат в `C:\Work\REngineProjects`; путь меняется переменной `RENGINE_PROJECTS`.

## Лаунчер

`rengine_launcher` — egui-окно со списком проектов, полем New project, кнопками Open in Editor / Build EXE / Run и статусной областью. Он вызывает те же `rengine.exe` и `rengine_editor.exe`, что и CLI, и ищет их рядом со своим бинарником.

## Проект

```
MyGame/
  project.ron          имя + путь к сцене
  scenes/main.ron      ECS-сцена в RON
  assets/              папка под текстуры и меши (M3b)
  src/main.rs          сгенерированный рантайм
  Cargo.toml           зависимость от REngine по path
  build/               готовый .exe + scenes + assets
```

Сцена сохраняется кнопкой **Save** в редакторе или Ctrl+S; загружается кнопкой **Load**, двойным кликом по `.ron` в Project и автоматически при открытии проекта. Формат — RON с версией (`SCENE_VERSION = 1`).

В нижнем доке вкладки **Project / Console**, панель растягивается вверх мышью. Project показывает все файлы выбранной папки рекурсивно; контекстное меню по папке создаёт сцену или папку.

## Свободная камера

- **WASD** — движение относительно взгляда, **Q/E** — вверх/вниз;
- **правый клик + тянуть мышь** — поворот (yaw/pitch);
- **колесо мыши** — скорость движения.

**Выделение и перемещение объектов**

- **левый клик в Game view** — луч из камеры, пересечение с AABB меша, выделяется ближайший объект; в Hierarchy и Inspector он подсвечивается.
- **стрелки гизмо** — у выделенного объекта рисуются три стрелки: X красная, Y зелёная, Z синяя. Нажми на стрелку и тяни мышью — позиция меняется только по этой оси в 3D. Захват создаёт точку Undo.
- **клавиатурные стрелки** — двигать выделенный объект по плоскости XZ относительно поворота камеры; **Shift+стрелки** — крупный шаг.
- **режимы гизмо** в тулбаре: Move / Rotate / Scale (клавиши 1 / 2 / 3). Гизмо — настоящая 3D-геометрия в сцене, отрисованная отдельным unlit-проходом поверх мира: Move — стержень + конус на оси и квадратные ручки в плоскостях, Rotate — три кольца по осям, Scale — стержни с кубами и центральный куб. Размер постоянен на экране (`distance * 0.2`), ось под курсором подсвечивается жёлтым, как в Unity. Перетаскивание меняет `translation` / `rotation` / `scale`.
- **цвета и поведение гизмо взяты из Unity**: sRGB-значения `Handles.s_XAxisColor` = (219, 62, 29), (154, 243, 72), (58, 122, 248) конвертируются в linear при отправке на GPU; вращение считается по изменению угла курсора вокруг центра гизмо, а не по проекции смещения.
- **Game view рендерится в свой viewport**: сцена и гизмо рисуются в прямоугольник панели через `set_viewport`/`set_scissor_rect`, поэтому `project_world`, выбор объекта и хит-тест гизмо используют одну и ту же проекцию.
- **контекстное меню в Hierarchy** по сущности: Rename, Duplicate, Delete Entity; по пустому месту — Create Entity.
- Оба способа изменяют `Transform3D` и сохраняются в сцене.

Логика вынесена в чистые функции `step_camera`, `selection_movement` и `ray_hits_box`, покрытые тестами. Камера — обычная сущность с `Camera3D` + `Transform3D`, поэтому сохраняется в сцене.

## 3D

- `rengine_render`: WGSL с направленным светом и бликом, depth32, dynamic model uniforms (256 инстансов).
- `Mesh::cube()` / `Mesh::plane()`; handle из `upload_mesh` сохраняется в `MeshRenderer`.
- `rengine_scene`: `Transform3D`, `Camera3D`, `MeshRenderer`, `Light3D`, `Material`-данные в `MeshRenderer.texture`, `collect_frame`, `save_scene`, `load_scene`, `demo_scene`.
- Тени: shadow map 2048², отдельный depth-only pass, PCF-сравнение. Позиция источника берётся из `Transform3D` сущности с `Light3D`, направление — из `Light3D.direction`. Перемещение источника гизмо сразу меняет тени в рантайме.
- Текстуры: RGBA8 загрузка PNG/JPG через `rengine_asset`, белая текстура по умолчанию, UV в вершинах меша.
- Модели: `rengine_asset::load_gltf` читает все примитивы glTF 2.0 (позиции/нормали/UV/индексы/базовая текстура).
- Редактор: в Game view жёлтый луч показывает, куда светит источник (от позиции к сцене), а окружность — цель луча.
- Редактор: в Inspector поле Import asset + кнопки **Texture** / **Model**; пути сохраняются в сцене и переимпортируются при загрузке.
- Редактор: scene pass + shadow pass + egui pass в одном кадре.

## Структура

```
crates/
  rengine_core      математика, время, ошибки, Entity
  rengine_ecs       ECS, снимки, component_types
  rengine_app       App, плагины, системы, HeadlessRunner
  rengine_render    wgpu, depth, mesh, lit pipeline
  rengine_scene     компоненты сцены, RON, collect_frame
  rengine           фасад и prelude
  rengine_editor    редактор: панели, реестр, история, свободная камера
  rengine_cli       бинарник rengine: new/open/build/run/list
  rengine_launcher  GUI-лаунчер
examples/
  hello_window      минимальный куб
  hello_3d          сцена ECS
```

План разработки и документы — в `C:\Work\FORWORK\10_REngine`.
