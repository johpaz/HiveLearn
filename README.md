# HiveLearn

Aprendizaje personalizado con agentes de IA, en una app de escritorio con forma de juego. La persona dice qué quiere aprender y los agentes crean un programa por niveles que se adapta según sus respuestas.

Está escrita en Rust: GPUI para la interfaz, Bevy para la escena 3D, Rodio para el sonido, Hive SDK para los agentes y HiveDB para los datos. Todo corre en un solo proceso, sin servidor. La ventana solo se ha probado en Linux; el código también compila para Windows y macOS.

## Usar

```bash
cargo run --release --locked              # abrir la app
packaging/linux/appimage.sh --install     # instalarla en Linux
cargo test --workspace --locked           # pruebas
```

- [Guía de escritorio](apps/hivelearn-desktop/README.md): requisitos, datos, controles y pruebas.
- [Arquitectura](docs/ARQUITECTURA.md): crates, principios y límites.

## Portal web anterior

El portal en TypeScript se retiró el 2026-12-21. Su código está en el historial de git, hasta el commit `e810692`.
