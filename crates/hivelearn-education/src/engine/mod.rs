//! Motor del programa formativo, dentro de la app: abre la sesión, corrige las respuestas, decide en la
//! compuerta y hace que los agentes creen o adapten el nivel siguiente. Sin gateway ni servidor.
pub mod core;
pub mod def;
pub mod guards;
pub mod llm;
pub mod sizing;
