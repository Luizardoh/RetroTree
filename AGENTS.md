# RetroTree — instrucciones para agentes

Estado: borrador inicial de especificación v0.1 · 20-12-2026.

## Antes de actuar
1. Leer PROJECT.md, ARCHITECTURE.md, FILESYSTEM.md, UI_SPEC.md, ROADMAP.md y PROGRESS.md.
2. Inspeccionar el repositorio, git status, archivos existentes y entorno. Preservar cambios del usuario.
3. Identificar la fase actual y sus criterios de aceptación. Proponer un plan corto y trabajar por incrementos verificables.
4. Las decisiones del usuario prevalecen. Una propuesta o dato pendiente no es un requisito validado. Si hay discrepancias, consultar antes de consolidar cambios de alcance.

## Reglas permanentes
- Rust estable + Cargo + SDL2; UI 2D propia, sin navegador, Electron ni motor de juegos. No cambiar el stack sin aprobación.
- Prioridad: XF40H / RK3326 ARM64 con ROCKNIX; Windows x64 es el entorno inicial de desarrollo, Linux Mint queda para una fase posterior. No instalar WSL/Ubuntu ni exigir Docker.
- Control exclusivamente digital: D-pad, A/B/X/Y, L1/R1/L2/R2, Start/Select. Sin depender de sticks, ratón o tacto. Teclado/mando de PC solo para pruebas y uso auxiliar.
- ROMs primero: abrir siempre /roms/ en consola, detectar /roms2/ cuando exista. En Windows usar una raíz de ejemplo explícitamente configurada, nunca recorrer C:\ por defecto.
- Cargar caché persistente y verificar selectivamente; no ejecutar escaneo completo en cada inicio con configuración predeterminada.
- No bloquear el hilo SDL con escaneo ni operaciones de disco. Mantener baja actividad en reposo; medir antes de optimizar prematuramente.
- No crear un servicio residente, enviar telemetría, requerir internet en ejecución ni hacer cambios sobre el firmware.
- No ejecutar código destructivo sobre datos reales en pruebas; usar exclusivamente fixtures temporales creados para ese propósito. En desarrollo, mantener eliminación real deshabilitada o limitada al sandbox hasta validar el backend.
- Las operaciones destructivas solo se permiten en raíces autorizadas, con previsualización, confirmación y validación real de rutas/volumen. Fallar de forma segura ante dudas. No confiar en el índice, ni llamar a shell para construir comandos de eliminación.
- No seguir enlaces internos durante el escaneo o borrado, no atravesar montajes sin autorización, proteger raíces, sistema, aplicación y caché. Consultar FILESYSTEM.md.
- No asumir configuración de SDL, glibc, GPU, resolución, rutas ni mapeo de ROCKNIX sin comprobarlos.

## Disciplina de ingeniería y Git
- Mantener módulos pequeños, separación frontend/backend, interfaces abstractas y pruebas deterministas.
- Mantener Cargo.lock en el repositorio de la aplicación; registrar versiones efectivamente probadas. Añadir dependencias solo con justificación.
- No introducir unsafe salvo aislamiento documentado y necesidad demostrada (FFI/OS).
- Ejecutar `cargo fmt --all -- --check`, `cargo clippy --all-targets -- -D warnings` y `cargo test` en los targets disponibles. Ejecutar build y smoke test de SDL cuando proceda; documentar comandos no ejecutables y motivos.
- El workflow **Code Validation** ejecuta fmt, Clippy y pruebas bloqueadas en Ubuntu Linux x86_64 por push, pull request o ejecución manual. Usa SDL2 del sistema mediante pkg-config. Clippy ya compila los targets de workspace, por lo que no duplicar esa compilación con un `cargo check` en el mismo job. Windows se valida localmente cuando corresponda.
- El workflow **Experimental ROCKNIX ARM64** sigue siendo la autoridad para compilación nativa ARM64, ABI y empaquetado. La validación x86_64 no acredita compatibilidad ARM64 ni ejecución en hardware.
- No marcar una prueba como aprobada sin ejecutarla. No declarar compatibilidad ARM64/ROCKNIX hasta la validación real.
- No realizar commits, push, cambios de rama destructivos ni instalar paquetes globales sin autorización. Nunca sobrescribir trabajo del usuario; mantener logs locales, caches, target/ y datos reales fuera de Git.
- Al finalizar cada incremento actualizar PROGRESS.md: cambios, comandos, resultados, riesgos y siguiente paso. Actualizar especificaciones si se aprueba una decisión nueva.
- Registrar los cambios relevantes para el usuario en el changelog del componente correspondiente. Los cambios pendientes de versión van en `Unreleased`. Al incrementar una versión, mover sus cambios a la sección de esa versión y mantener sincronizados el código, los paquetes y las notas. No modificar entradas históricas salvo para corregir errores documentales. RetroTree y RetroTree Manager tienen changelogs independientes.
- No añadir historial Git, código ni artefactos de compilación en nombre de este paquete documental: el repositorio lo prepara Hermes con el usuario.

## Primer encargo recomendado
Validar el entorno Windows existente, crear un proyecto Cargo si aún no existe, comprobar SDL2 (ventana, rectángulos, texto y lectura de entradas), y documentar hallazgos. No implementar aún borrado real, escanear discos del usuario ni ampliar el alcance. Si falla la compilación nativa de SDL con CMake 4.x, diagnosticar la versión y ajustar la estrategia de dependencias sin reinstalar herramientas indiscriminadamente.
