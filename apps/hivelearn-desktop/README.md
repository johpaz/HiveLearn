# HiveLearn de escritorio

La ventana, los agentes, el motor educativo, la base de datos, la escena 3D y el audio se ejecutan en un proceso Rust. El binario incluye los modelos [Polyfork](../../assets/models/CREDITS.md). Usa las bibliotecas gráficas y de sonido del sistema. En Linux se necesitan los paquetes de desarrollo de ALSA, D-Bus, Wayland, xkbcommon (con su parte X11), XCB, Fontconfig y FreeType para compilar.

La ventana usa GPUI y la escena, Bevy (`crates/hivelearn-gpui` y `crates/hivelearn-scene`). En Linux y macOS comparten el dispositivo gráfico. En Windows, GPUI no admite texturas ajenas: cada fotograma se copia por memoria, con menos resolución. `HIVELEARN_SCENE_COPY=1` usa esa misma vía en Linux y macOS. **La ventana solo se ha probado en Linux.**

En Linux también hacen falta las cabeceras de Vulkan y SPIR-V y `glslc` para compilar los modelos locales.

## Ejecutar desde la raíz

El archivo `rust-toolchain.toml` selecciona Rust 1.100.0. Para la primera compilación Cargo descarga las dependencias.

```bash
cargo run --release --locked
cargo run --release --locked -- --personal
cargo run --release --locked -- --institution
```

En **Mi espacio personal**, elige un modelo o importa los proveedores disponibles desde una copia temporal de la base de Hive. En ajustes puedes indicar modelos diferentes para Arquitecto, Adaptador y Tutor dentro del mismo proveedor. Un campo vacío usa el modelo general. Las claves y cabeceras se guardan en el llavero del sistema. Si está bloqueado, desbloquéalo antes de importar la configuración anterior.

En **Mi institución**, el primer acceso crea la institución y el administrador. Configura el modelo y crea docentes. Cada docente puede añadir alumnos, asignar temas y marcar informes como aprobados o pendientes de refuerzo. La importación de Excel utiliza la primera hoja con las columnas `usuario` y `contraseña`, hasta 250 filas. Revisa la lista antes de confirmar. El archivo contiene contraseñas en claro. Usa cuentas de prueba hasta disponer de activación individual y recuperación de acceso.

El alumno selecciona un tema o elige Estudiar. Los programas activos se reanudan automáticamente. Al acabar, cierra la aplicación para cambiar de alumno. Los roles limitan el acceso en la aplicación. Quien tiene acceso directo al directorio de datos del sistema puede leer las bases locales.

## Instalar en Linux

```bash
packaging/linux/appimage.sh             # crea dist/hivelearn_<versión>_linux-<arquitectura>.AppImage
packaging/linux/appimage.sh --install   # además lo copia a ~/AppImages y lo añade al menú
```

## Datos

En `~/.hivelearn/desktop/` o `HIVELEARN_DESKTOP_HOME` se guardan los siguientes datos.

- `config.json` contiene preferencias y una referencia al llavero.
- `hivedb/` contiene el perfil personal, el programa activo y el historial. Al abrir por primera vez se importan los programas de `programa.json` e `historial/` en un lote atómico. Los originales quedan como respaldo. Si hay un conflicto se detiene la importación. El perfil anterior se lee de `perfil.json`.
- `institution/db/` contiene cuentas, temas e informes. Cada estudiante tiene un almacén independiente en `institution/students/`.

El Arquitecto usa resúmenes de hasta tres programas relacionados como contexto del proveedor configurado. La búsqueda de texto funciona por defecto. Para añadir embeddings locales usa `HIVELEARN_EMBEDDER=local cargo run --release --features embeddings`. La primera ejecución del modelo requiere descargar unos 470 MB.

Variables de entorno (mandan sobre el archivo): `HIVELEARN_LLM_KIND` (`openai_compatible`, `anthropic`,
`gemini`, `hiveagents`), `HIVELEARN_LLM_BASE_URL`, `HIVELEARN_LLM_MODEL`, `HIVELEARN_LLM_API_KEY`,
`HIVELEARN_LLM_STRUCTURED=0` (no pedir esquema JSON al proveedor) y `HIVELEARN_DESKTOP_HOME` (otra carpeta
de datos).

## Controles

WASD o flechas mueven la abeja · `E`, Enter o Espacio abren la celda cercana (y comprueban la respuesta
elegida) · `1`–`9` eligen opción · `[` `]` cambian de celda · Esc cierra el panel · clic en una celda o en el
suelo. `Mayús` vuela rápido · `Z`/`X` o arrastrar giran la cámara · rueda o `+`/`−` hacen zoom · `C` cambia de
cámara (Seguir, Cerca, Cenital) · `R` la restablece · `V` vista general · `B` cambia el color de tu abeja · `M`
silencia el sonido.

## Pruebas

```bash
cargo test --workspace --locked
cargo run --release --locked -- --play-check --wrong-level 1
cargo run --release --locked -- --shot escena.png --overview
cargo run --release --locked -- --scene welcome
```

`--scene <nombre>` abre una pantalla de ejemplo, sin datos ni red. `--shot` guarda una imagen de la escena 3D sin abrir ventana; con `--bench` mide además el tiempo por fotograma.

El recorrido usa respuestas simuladas. Añadir `--live` consume tokens del proveedor configurado. Las pruebas del SDK usan servidores locales. Para liberar artefactos de desarrollo conservando el ejecutable optimizado, usa `cargo clean --profile dev`.

## Diferencias con la plataforma web

Las cuentas y programas del portal anterior siguen separados. Quedan pendientes la migración de esas bases, los currículos completos, la activación y recuperación de cuentas, la evaluación externa de evidencias y la edición docente del plan. La revisión actual registra el resultado del docente en el informe. Las abejas usan las animaciones de esqueleto de sus modelos.
