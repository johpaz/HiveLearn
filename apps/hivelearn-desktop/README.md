# HiveLearn de escritorio

La ventana, los agentes, el motor educativo, la base de datos, la escena 3D y el audio se ejecutan en un proceso Rust. El binario incluye los modelos [Polyfork](../../assets/models/CREDITS.md). Usa las bibliotecas gráficas y de sonido del sistema. En Linux se necesitan los paquetes de desarrollo de ALSA, D-Bus, Wayland, xkbcommon (con su parte X11), XCB, Fontconfig y FreeType para compilar.

En Linux la ventana usa GPUI y la escena, Bevy (`crates/hivelearn-gpui` y `crates/hivelearn-scene`). Con `--rune` se abre la interfaz anterior. Windows y macOS siguen usando Rune, porque la ventana nueva no se ha comprobado allí.

## Ejecutar desde la raíz

El archivo `rust-toolchain.toml` selecciona Rust 1.100.0. Para la primera compilación Cargo descarga las dependencias y la revisión de Rune fijada en el workspace.

```bash
cargo run --release --locked
cargo run --release --locked -- --personal
cargo run --release --locked -- --institution
```

En **Mi espacio personal**, elige un modelo o importa los proveedores disponibles desde una copia temporal de la base de Hive. En ajustes puedes indicar modelos diferentes para Arquitecto, Adaptador y Tutor dentro del mismo proveedor. Un campo vacío usa el modelo general. Las claves y cabeceras se guardan en el llavero del sistema. Si está bloqueado, desbloquéalo antes de importar la configuración anterior.

En **Mi institución**, el primer acceso crea la institución y el administrador. Configura el modelo y crea docentes. Cada docente puede añadir alumnos, asignar temas y marcar informes como aprobados o pendientes de refuerzo. La importación de Excel utiliza la primera hoja con las columnas `usuario` y `contraseña`, hasta 250 filas. Revisa la lista antes de confirmar. El archivo contiene contraseñas en claro. Usa cuentas de prueba hasta disponer de activación individual y recuperación de acceso.

El alumno selecciona un tema o elige Estudiar. Los programas activos se reanudan automáticamente. Al acabar, cierra la aplicación para cambiar de alumno. Los roles limitan el acceso en la aplicación. Quien tiene acceso directo al directorio de datos del sistema puede leer las bases locales.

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
cargo run --release --locked -- --snap portada.png --scene welcome
```

`--scene <nombre>` abre una pantalla de ejemplo, sin datos ni red. `--snap` y `--shot` guardan una imagen sin abrir ventana, pero dibujan la interfaz de Rune y la escena anterior, no las nuevas. La escena de Bevy se captura con `cargo run --release -p hivelearn-scene --example shot -- salida.png`.

El recorrido usa respuestas simuladas. Añadir `--live` consume tokens del proveedor configurado. Las pruebas del SDK usan servidores locales. Para liberar artefactos de desarrollo conservando el ejecutable optimizado, usa `cargo clean --profile dev`.

## Diferencias con la plataforma web

Las cuentas y programas del portal anterior siguen separados. Quedan pendientes la migración de esas bases, los currículos completos, la activación y recuperación de cuentas, la evaluación externa de evidencias y la edición docente del plan. La revisión actual registra el resultado del docente en el informe. En Linux las abejas usan las animaciones de esqueleto de sus modelos; con Rune se mueven como piezas rígidas.
