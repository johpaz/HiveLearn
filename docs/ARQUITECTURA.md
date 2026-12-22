# Arquitectura de HiveLearn

Un workspace Cargo con el ejecutable (`apps/hivelearn-desktop`) y doce bibliotecas (`crates/`).

## Principios
- **Sin grafo de tareas.** Cada agente recibe un encargo concreto; no hay dependencias declaradas entre tareas.
- **La clave de respuesta manda.** La opción elegida la corrige el código. La respuesta abierta se guarda, pero no se evalúa.
- **El código garantiza.** `guards.rs` valida lo que proponen los agentes; si un modelo falla, el nivel se arma con repaso.
- **Lo que se logra es formativo.** En una institución, el docente marca cada informe como aprobado o para reforzar.

## Bibliotecas

| Crate | Qué hace |
|---|---|
| `hivelearn-core` | Tipos del programa que comparten las demás |
| `hivelearn-education` | Motor del programa: tamaño, niveles, compuertas y adaptación |
| `hivelearn-agents` | Proveedores de modelos, claves en el llavero e importación desde Hive |
| `hivelearn-models` | Catálogo de modelos locales y detección del equipo |
| `hivelearn-inference` | Ejecución de modelos locales con llama.cpp |
| `hivelearn-research` | Biblioteca de documentos propios, con respuestas y citas |
| `hivelearn-storage` | HiveDB: programas, perfil e institución |
| `hivelearn-game` | Mundo del juego: islas, abeja, cámara y selección |
| `hivelearn-render` | Descripción de la escena, sin GPU: mallas, modelos y lista de dibujos |
| `hivelearn-scene` | Dibujo de la escena con Bevy, sin ventana propia |
| `hivelearn-ui` | Estado y reglas de la interfaz, sin dibujar nada |
| `hivelearn-gpui` | Ventana y paneles con GPUI, y muestra de la escena |

La interfaz entrega los trabajos a hilos de Rust. El motor habla con los agentes (Arquitecto, Adaptador y Tutor) mediante el contrato `Llm`.

## La escena en la ventana

`hivelearn-scene` recibe el `SceneFrame` del juego y devuelve una textura. En Linux y macOS comparte el dispositivo gráfico de la ventana. En Windows GPUI no admite texturas ajenas y cada fotograma se copia por memoria, a 960×540 como máximo. Los modelos GLB van dentro del binario. Para ver la escena sin ventana: `cargo run --release --locked -- --shot salida.png`.

## Datos

El modo personal y el institucional usan carpetas distintas. La institución guarda las cuentas y los informes en una base común, con una base independiente por alumno. El administrador elige los modelos, cada docente gestiona su grupo y el estudiante ve los temas asignados y sus evaluaciones. Consulta la [guía de escritorio](../apps/hivelearn-desktop/README.md).
