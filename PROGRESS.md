# RetroTree — progreso y registro de decisiones

Fecha de inicialización documental: 20-12-2026.
Estado: fase 1 aceptada por el usuario en Windows; compilaciones debug/release y validaciones Cargo aprobadas. WASD, F11, ajuste visual vertical y cierre manual confirmados. Detección y verificación de botones de mando físico aplazadas, siguen pendientes. No se ha realizado commit.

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
- [ ] Fase 2: escáner de solo lectura.
- [ ] Fase 3: caché e incremental.
- [ ] Fase 4: Treemap/UI.
- [ ] Fase 5: borrado seguro en fixtures.
- [ ] Fase 6: Linux/ARM64.
- [ ] Fase 7: ROCKNIX, hardware y paquete.
- [ ] Fase 8: evolución.

Se completó la fase 1 de diagnóstico SDL2 en Windows; los resultados y límites de la validación están registrados abajo. No se ha implementado escáner ni se ha probado ARM64/ROCKNIX.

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
| Crates, formato binario versionado, fuentes, política exacta de caché | Por validar |
| Mapa de botones, estilo, tabs, resolución mínima | Propuestas por aprobar |
| Detección de montajes y links reales; SDK/ABI/backend SDL | Pendiente de inspección |
| Biblioteca combinada, agrupación tipos, mover/copiar/renombrar | Fuera del MVP propuesto |

## Riesgos abiertos
- Compatibilidad SDL2 con CMake 4.x, y dependencias nativas para release Windows.
- Compilación/ejecución Linux ARM64 y ROCKNIX no validadas: kernel, glibc/ABI, sysroot, librerías SDL2, backend gráfico, permisos y mapeo físico del mando todavía requieren inspección en Linux Mint y hardware destino.
- Layout y fuentes legibles en pantalla real; mapeos de mandos heterogéneos.
- Identidad de SD e inconsistencias mientras la aplicación está cerrada; caché no acredita estado actual.
- Garantías de borrado frente a symlinks, mountpoints y cambios concurrentes. Requiere diseño/pruebas específicos por plataforma.
- RAM y velocidad con bibliotecas grandes todavía sin medición.

## Próxima tarea
Próxima: iniciar fase 2 de escaneo de solo lectura tras confirmar el commit de fase 1; conservar pruebas de mando pendientes y no avanzar a fase 3.

## Fase 1 — validación SDL2 Windows
Aceptación del usuario: 2026-12-21. La detección de mando físico y la verificación de sus botones quedan aplazadas, no aprobadas.
- Archivos: Cargo.toml/Cargo.lock, `.cargo/config.toml`, `src/main.rs`, `src/lib.rs`, `.gitignore`. Se conservó el repositorio y documentación existentes; no se creó otro repositorio ni se realizó commit.
- Estrategia: crate `sdl2` 0.38.0 fijado exacto, feature `bundled` + `static-link`; `sdl2-sys` 0.38.1 fijado en Cargo.lock. SDL2 se compila desde el código incluido, con CMake/MSVC; interfaz usa fuente bitmap propia, sin crate de fuentes adicional.
- Dependencias directas de la app: solo `sdl2`. Dependencias de build: CMake crate, `cc`, MSVC y CMake instalado; no se instaló software.
- Entorno detectado: rustc/cargo 1.97.1, target `x86_64-pc-windows-msvc`, VS Community 2022 / MSVC 19.44, CMake 4.4.4, Git 2.53.0.windows.3 en la terminal usada (el dato histórico 2.55.0.windows.3 de la tabla anterior no fue reconfirmado en esta fase).
- Hallazgo: primera configuración falló porque SDL2 2.0.3 declara compatibilidad CMake anterior a 3.5, ya no aceptada por CMake 4.4.4. La variable `CMAKE_POLICY_VERSION_MINIMUM=3.5` permitió configurar y compilar; quedó en `.cargo/config.toml`. Sin esa definición el primer build reproduce el fallo.
- `cargo fmt --all -- --check`: aprobado después de ejecutar `cargo fmt --all`.
- `cargo clippy --all-targets -- -D warnings`: aprobado. Los dos helpers del render bitmap tienen `allow(clippy::too_many_arguments)` local y comentado por diseño.
- `cargo test`: aprobado, 3 pruebas (dead zone/eje digital y escala de UI); sin pruebas de integración SDL automatizadas.
- `cargo build`: aprobado. Ejecutable `target/debug/retrotree.exe` (3,080,704 bytes en la comprobación).
- `cargo build --release`: aprobado. Ejecutable `target/release/retrotree.exe` (3,008,000 bytes). `dumpbin /dependents` no mostró `SDL2.dll`; SDL2 está enlazado estáticamente. Siguen apareciendo dependencias de runtime de Windows/VC++.
- Ejecución visual: se lanzó el binario debug y se confirmó que abre una ventana SDL2 800×488 con título, texto bitmap, bloques de colores ficticios y estado de mandos. En la comprobación final el proceso ya había terminado con exit code 0; no se verificó qué acción lo cerró.
- Implementado: ventana redimensionable, F11 alterna pantalla completa, bloques de prueba, bitmap font mínima, detección/apertura de joysticks, eventos de botones SDL game-controller y botones joystick físicos (índice), hats y ejes, umbral digital con dead zone, teclado (flechas/WASD, Enter/Space, X/B/Y, Q/E, Z/C, Tab, M, F11, Escape). No lee el sistema de archivos.
- Matriz de validación del usuario: [x] build debug; [x] build release; [x] fmt; [x] clippy; [x] test; [x] navegación WASD; [x] pantalla completa F11; [x] ajuste vertical sin desbordamiento (escala uniforme, con bandas/espacio vacío); [ ] detección de mando; [ ] verificación de botones físicos; [x] cierre manual limpio.
- Fuera de alcance/no validado: escáner, caché, archivos, treemap real, ARM64, Linux Mint, ROCKNIX, rendimiento en consola y mapeos físicos específicos. La prueba Windows no acredita compatibilidad con ROCKNIX.
- Próxima acción: revisión/prueba manual de fase 1 por el usuario. Esperar aprobación antes de pasar a fase 2.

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
