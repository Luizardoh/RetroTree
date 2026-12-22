# RetroTree — progreso y registro de decisiones

Fecha de inicialización documental: 20-12-2026.
Estado: fase 3 cerrada provisionalmente por autorización del usuario. Fase 2 cerrada provisionalmente. La validación visual manual Windows sigue pendiente. Fase 1 aceptada en Windows con pruebas de mando físico aplazadas.

## Estado confirmado por el usuario
| Elemento | Resultado |
|---|---|
| Windows x86_64-pc-windows-msvc | Toolchain stable activo |
| rustup | 1.29.0 |
| rustc | 1.97.1 |
| Cargo | 1.97.1 |
| Visual Studio Community 2022 | Componente VC x64/x86 detectado |
| Git | 2.55.0.windows.3 |
| CMake | 4.4.4; disponible desde PowerShell |
| rustfmt/clippy | Instalados, al día según rustup |
| rust-analyzer | Instalado correctamente |
| Hello World Rust | cargo new rust_test + cargo run; «Hello, world!»; compilación reportada 18.12 s |
| WSL2 | Existe docker-desktop; no se usará Ubuntu/WSL para este proyecto |
| Linux Mint | Laptop disponible; preparación y recuperación de acceso pospuestas |

## Estado de fases
- [x] Fase 0: preparación entorno básico Windows.
- [x] Fase 1: proyecto Cargo y diagnóstico SDL2 en Windows (debug/release, fmt, clippy, test aprobados; WASD/F11/redimensionado vertical/cierre manual probados; mando/botones físicos pendientes).
- [x] Fase 2: cierre provisional del escáner y diagnóstico SDL en Windows. Validación manual pendiente.
- [x] Fase 3: cierre provisional de caché e indexación incremental. Validaciones de plataforma y hardware pendientes.
- [ ] Fase 4: Treemap/UI.
- [ ] Fase 5: borrado seguro en fixtures.
- [ ] Fase 6: Linux/ARM64.
- [ ] Fase 7: ROCKNIX, hardware y paquete.
- [ ] Fase 8: evolución.

Se completó la fase 1 de diagnóstico SDL2 en Windows. La fase 2 dispone de escáner y diagnóstico integrado. ARM64/ROCKNIX siguen sin validar.

## Registro de decisiones
| Decisión | Estado |
|---|---|
| Rust + SDL2 | Acordada |
| Windows primero, Linux Mint después; no WSL | Acordada |
| D-pad + ABXY + L1/R1/L2/R2 + Start/Select | Acordada |
| Índice asíncrono, persistente, incremental | Acordada |
| /roms como inicio; /roms2 detectada y sistema bajo demanda | Acordada |
| Eliminar archivos/carpetas, selección múltiple y protección | Acordada como alcance |
| Nombre RetroTree | Nombre de trabajo |
| Squarified Treemap | Propuesta técnica base |
| Caché binaria propia con diario y límites | Implementada en fase 3, pendiente de aprobación |
| Fuentes finales y política adicional de caché | Por validar |
| Mapa de botones, estilo, tabs, resolución mínima | Propuestas por aprobar |
| Detección de montajes y links reales; SDK/ABI/backend SDL | Pendiente de inspección |
| Biblioteca combinada, agrupación tipos, mover/copiar/renombrar | Fuera del MVP propuesto |

## Riesgos abiertos
- CMake 4.4.4: bundled SDL2 se compiló en Windows con `CMAKE_POLICY_VERSION_MINIMUM=3.5`; otras plataformas/targets todavía requieren validación.
- Compilación/ejecución Linux ARM64 y ROCKNIX no validadas: kernel, glibc/ABI, sysroot, librerías SDL2, backend gráfico, permisos y mapeo físico del mando todavía requieren inspección en Linux Mint y hardware destino.
- Layout y fuentes legibles en pantalla real; mapeos de mandos heterogéneos.
- Identidad de SD e inconsistencias mientras la aplicación está cerrada; caché no acredita estado actual.
- Garantías de borrado frente a symlinks, mountpoints y cambios concurrentes. Requiere diseño/pruebas específicos por plataforma.
- Rendimiento medido en fixtures Windows hasta 100.000 archivos. Rendimiento en hardware real pendiente.

## Próxima tarea
Revisar fase 3 y realizar las validaciones manuales de Windows con benchmarks/phase2-manual.md y benchmarks/phase3-manual.md cuando haya acceso al equipo. Linux y ROCKNIX siguen pendientes de validación real.

## Fase 1 — validación SDL2 Windows (registro histórico)
Aceptación del usuario: 2026-12-21. La detección de mando físico y la verificación de sus botones quedan aplazadas, no aprobadas.
- Archivos: Cargo.toml/Cargo.lock, `.cargo/config.toml`, `src/main.rs`, `src/lib.rs`, `.gitignore` y PROGRESS.md. No se creó otro repositorio ni se modificaron archivos externos al proyecto.
- Estrategia: crate `sdl2` 0.38.0 fijado exacto, feature `bundled` + `static-link`; `sdl2-sys` 0.38.1 fijado en Cargo.lock. SDL2 se compila desde el código incluido, con CMake/MSVC; interfaz usa fuente bitmap propia, sin crate de fuentes adicional.
- Dependencias directas de la app: solo `sdl2`. Dependencias de build: CMake crate, `cc`, MSVC y CMake instalado; no se instaló software.
- Entorno detectado: rustc/cargo 1.97.1, target `x86_64-pc-windows-msvc`, VS Community 2022 / MSVC 19.44, CMake 4.4.4, Git 2.53.0.windows.3 en la terminal usada (el dato histórico 2.55.0.windows.3 de la tabla anterior no fue reconfirmado en esta fase).
- Hallazgo: primera configuración falló porque SDL2 2.0.3 declara compatibilidad CMake anterior a 3.5, ya no aceptada por CMake 4.4.4. La variable `CMAKE_POLICY_VERSION_MINIMUM=3.5` permitió configurar y compilar; quedó en `.cargo/config.toml`. Sin esa definición el primer build reproduce el fallo.
- `cargo fmt --all -- --check`: aprobado después de ejecutar `cargo fmt --all`.
- `cargo clippy --all-targets -- -D warnings`: aprobado. Los dos helpers del render bitmap tienen `allow(clippy::too_many_arguments)` local y comentado por diseño.
- `cargo test`: aprobado, 3 pruebas (dead zone/eje digital y escala de UI); sin pruebas de integración SDL automatizadas.
- `cargo build`: aprobado. Ejecutable `target/debug/retrotree.exe` (3,080,704 bytes en la comprobación).
- `cargo build --release`: aprobado. Ejecutable `target/release/retrotree.exe` (3,008,000 bytes). `dumpbin /dependents` no mostró `SDL2.dll`; SDL2 está enlazado estáticamente. Siguen apareciendo dependencias de runtime de Windows/VC++.
- Ejecución visual/cierre: el usuario confirmó que ventana SDL abre, probó el escalado vertical y cerró manualmente sin problemas.
- Implementado: ventana redimensionable, F11 alterna pantalla completa, bloques de prueba, bitmap font mínima, detección/apertura de joysticks, eventos de botones SDL game-controller y botones joystick físicos (índice), hats y ejes, umbral digital con dead zone, teclado (flechas/WASD, Enter/Space, X/B/Y, Q/E, Z/C, Tab, M, F11, Escape). No lee el sistema de archivos.
- Matriz de validación del usuario: [x] build debug; [x] build release; [x] fmt; [x] clippy; [x] test; [x] navegación WASD; [x] pantalla completa F11; [x] ajuste vertical sin desbordamiento (escala uniforme, con bandas/espacio vacío); [ ] detección de mando; [ ] verificación de botones físicos; [x] cierre manual limpio.
- Fuera de alcance/no validado: escáner, caché, archivos, treemap real, ARM64, Linux Mint, ROCKNIX, rendimiento en consola y mapeos físicos específicos. La prueba Windows no acredita compatibilidad con ROCKNIX.
- Próxima acción: iniciar fase 2 tras completar el commit de aceptación; detección y verificación de botones físicos quedan aplazadas y no aprobadas.

## Plantilla de actualización de Hermes
### AAAA-MM-DD — fase / tarea
- Objetivo y alcance:
- Cambios (archivos, dependencias y justificación):
- Comandos ejecutados y resultados:
- Validaciones manuales (hardware, condiciones y evidencia):
- Lo no validado / errores / riesgos:
- Decisiones aprobadas o propuestas:
- Estado de aceptación:
- Próxima acción:

## 2026-12-21 — evaluación de reutilización (registro histórico)

- Fase 2 pausada según el traspaso de contexto. Investigación y resultados en RESEARCH.md.
- Duit: 5 pruebas del lector aprobadas en Windows con `--ignore-rust-version`; el escáner no compila en Windows por APIs Unix. Lintree: pruebas del treemap aprobadas.
- Se midieron un lector sintético y una referencia Rust de solo lectura con fixtures propios. Las mediciones no son directamente comparables.
- Sin cambios a las dependencias de la aplicación. ARM64, ROCKNIX, cancelación y actualización incremental siguen pendientes.
- Próximo paso sujeto a aprobación de la estrategia propuesta en RESEARCH.md.

### Evaluación del motor híbrido

- Se verificó compilación independiente de duit-format en Windows con la excepción de versión Rust documentada.
- Se probaron dos casos de streemap 0.1.0 en release en un proyecto aislado. Recomendación y límites en RESEARCH.md.
- Se propone escáner e índice mutable propios, lector Duit opcional, streemap como primera opción para Treemap y adaptadores por plataforma.
- Sin cambios al código de aplicación ni a sus dependencias. Fase 2 pendiente de aprobar la estrategia.

## 2026-12-21 — fase 2, implementación para revisión (registro histórico)

- Arquitectura híbrida aprobada por el usuario. Investigación conservada en RESEARCH.md. Decisiones reflejadas en ARCHITECTURE.md, PROJECT.md y FILESYSTEM.md.
- Motor de solo lectura con worker, cancelación cooperativa, progreso agrupado, límites de profundidad/nodos/errores, resultados completos/parciales/cancelados e índice jerárquico con nombres nativos. No almacena rutas absolutas por nodo.
- StorageAdapter común. Windows comprueba reparse points y contención. Linux usa rustix 1.1.6 para descriptores, openat2 y límites de montaje. No se añadió código unsafe propio.
- Windows carece aún de identidad de archivo y tamaño asignado en el adaptador. No puede deduplicar hardlinks allí. Su lectura por rutas conserva una carrera ante renombrados concurrentes. Linux/ARM64 y ROCKNIX requieren compilación y pruebas reales. openat2 puede fallar si el kernel no lo admite.
- Windows x64, Rust 1.97.1, CMake 4.4.4. `cargo fmt --all -- --check`, `cargo clippy --all-targets -- -D warnings` y `cargo test` aprobados en la verificación registrada. CMake requiere su ruta disponible en PATH en esta terminal.
- Última verificación Windows con 4 pruebas unitarias y 6 de integración. `cargo build` y `cargo build --release` aprobados. El resultado expone si el adaptador puede identificar enlaces duros para que la interfaz pueda advertir sobre el conteo por entrada.
- Benchmarks release con tres iteraciones por tamaño, tamaños variados, nombres largos y 24 niveles. Resumen y metodología en benchmarks/phase2-windows.md. Medianas iniciales de 168,537 ms, 547,902 ms y 9.684,648 ms. Cancelación medida al inicio, sin garantía frente a I/O bloqueado.
- Sin caché persistente, compresión, borrado ni cambios al diagnóstico SDL. No se realizó commit. Fase 2 pendiente de revisión del usuario. No se avanzó a fase 3.

## 2026-12-21 — integración SDL y revisión de fase 2

- El usuario aprobó provisionalmente arquitectura y rendimiento. Se integró el escáner en el diagnóstico SDL con ruta explícita, progreso, tamaños, velocidad, errores y directorios ordenados.
- C o Escape cancelan; R repite al terminar. Sin argumentos se conserva el diagnóstico original sin escaneo.
- `./scripts/sdl-scan-smoke.ps1` aprobado en Windows con 10.000 archivos sintéticos. Se observaron eventos SDL de redimensionado, teclado y cancelación durante el escaneo. La validación visual manual del usuario sigue pendiente.
- Se documentaron requisitos de openat2 y una alternativa propuesta basada en descriptores y mnt_id. La alternativa aún no está implementada. Linux sigue sin compilarse ni probarse en este entorno.
- Cobertura y pendientes en benchmarks/phase2-coverage.md. Instrucciones en benchmarks/phase2-manual.md.
- Verificación final Windows con Rust 1.97.1, CMake 4.4.4. `cargo fmt --all -- --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` (14 pruebas), `cargo build` y `cargo build --release` aprobados. Generador manual probado con cinco archivos sintéticos.
- Sin caché, Treemap definitivo, operaciones destructivas ni commit. Esperar confirmación manual antes del cierre.

## 2026-12-21 — cierre provisional de fase 2

- El usuario autoriza el cierre provisional con base en las pruebas automatizadas. La validación manual de Windows permanece pendiente por falta de acceso físico al equipo.
- Se conservan los resultados de fmt, Clippy, 14 pruebas, builds debug/release y smoke SDL registrados en la entrada anterior.
- Linux/ARM64 y ROCKNIX siguen sin validar. No se ha avanzado a fase 3. La guía manual permanece en benchmarks/phase2-manual.md.

## 2026-12-21 — fase 3 para revisión

- El commit de fase 2 es `e9dc219153f628cef41a1cf711a5580aa8138b08`. El repositorio estaba limpio al iniciar. La validación visual manual de Windows continúa pendiente.
- Se implementaron base binaria versionada, diario de deltas, identidad por volumen y raíz, límites de lectura, bloqueo y recuperación de cola incompleta. El formato y la comparación de alternativas están en CACHE_FORMAT.md.
- El diagnóstico SDL carga y verifica en workers. Smart verifica el listado inmediato al iniciar y navegar. Manual permite verificar bajo demanda. U actualiza recursivamente una rama y F reconstruye todo. Los datos no verificados pueden estar desactualizados.
- Se conservan las limitaciones Windows sobre hardlinks, tamaño físico y carreras de rutas. Linux exige UUID verificable y continúa sin pruebas en este entorno. No se garantiza recuperación frente a cortes eléctricos reales.
- Benchmarks release Windows con tres iteraciones por tamaño en benchmarks/phase3-windows.csv y benchmarks/phase3-windows.md. La caché del sistema operativo no se controló. Una actualización pequeña escribió 297 bytes. La comparación con el escaneo de la misma rama incluye el coste de persistencia e identidad solo en el incremental.
- Pruebas automatizadas con fixtures temporales para carga, deltas, integridad, versión, identidad, cancelación, límites y agregados. La guía manual está en benchmarks/phase3-manual.md.
- Windows x64: `cargo fmt --all -- --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` (31 pruebas), `cargo build` y `cargo build --release` aprobados. Los smoke SDL de fase 2 y fase 3 observaron redimensionado, teclado y cancelación. El de fase 3 también verificó carga y actualización.
- Sin caché comprimida, monitorización permanente, Treemap definitivo, operaciones destructivas ni commit de fase 3. Se espera aprobación del usuario.

### Cobertura y pendientes

- Ejecutadas en Windows pruebas de equivalencia, ausencia, versión, checksum, truncado, cola interrumpida, raíz incorrecta, bloqueo, cambios externos, renombrado, Unicode, tamaños, metadatos, límites, referencias inválidas, cancelación y carga sin recorrido completo.
- Se verificó un fallo de rama mediante renombrado externo y se conservan las pruebas del escáner con errores simulados. Quedan pendientes permisos denegados reales, cortes eléctricos y montajes físicos.
- La identidad de enlaces duros se probó con un adaptador simulado. Windows sigue sin exponer identidad de archivos ni tamaño físico. Linux requiere pruebas de persistencia en un volumen con UUID verificable; el directorio temporal puede carecer de él.
- La validación manual visual de Windows sigue pendiente. La compilación y ejecución Linux/ARM64/ROCKNIX permanecen pendientes.

### Revisión de rendimiento y robustez de fase 3

- El usuario aprobó provisionalmente el formato base y diario, la arquitectura incremental y los modos. Esta entrada registra la revisión previa al cierre.
- Lectura streaming con checksum incremental y validación provisional. Se eliminó la copia global de nombres durante la validación y se redujo la reproducción de deltas pequeños. Se mantienen límites y cancelación.
- La compactación explícita K o L1 escribe una base v2 desde RAM y conserva fechas y completitud. Se lee v1 y se prueba su actualización a v2. No hay compactación automática.
- Windows release, 1.000/10.000/100.000 archivos y tres iteraciones por escenario. En 100.000, el pico de carga pasó de 66,70 a 27,65 MiB y el tiempo de 195,15 a 170,22 ms. Una comparación adicional con el lector anterior reconstruido midió 39,29 MiB residentes frente a 27,73 MiB. Véase benchmarks/phase3-optimization.md y los CSV.
- El diario de 1.000 cambios se reprodujo en 6,91 ms en una ejecución. Compactarlo escribió 62.719 B y tardó 34,65 ms. Los escaneos de ramas grandes siguen consultando cada entrada y el tiempo depende del ancho y del dispositivo.
- `cargo fmt --all -- --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` (34 pruebas), `cargo build` y `cargo build --release` aprobados en Windows. La comparación residente reconstruida incluye un checksum adicional y se usa como referencia de memoria.
- Sin validación física FAT/exFAT, Linux/ARM64/ROCKNIX o corte eléctrico. La validación visual manual de Windows continúa pendiente. Sin commit ni avance a fase 4.

### Cierre provisional de fase 3

- El usuario acepta el formato binario v2 con base y diario, lectura streaming, optimización de memoria, actualización incremental, compactación manual y lectura de v1.
- Se aceptan las 34 pruebas automatizadas y las comprobaciones de formato, Clippy y builds debug/release realizadas en Windows.
- Se verificaron los informes y CSV de referencia y optimización en benchmarks/. Las series streaming contienen tres iteraciones por tamaño y escenario. La comparación de memoria residente usa un lector anterior reconstruido.
- Permanecen pendientes la validación visual manual de Windows, Linux, ARM64, ROCKNIX, FAT/exFAT y recuperación ante cortes eléctricos reales.
- Fase 4 pendiente de autorización. Guía manual en benchmarks/phase3-manual.md.
