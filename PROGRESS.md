# RetroTree — progreso y registro de decisiones

Fecha de inicialización documental: 20-12-2026.
Estado: preimplementación. El repositorio Git será preparado por Hermes; este paquete solo contiene documentación.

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
- [ ] Fase 1: Git/Cargo inicial y prueba SDL2.
- [ ] Fase 2: escáner de solo lectura.
- [ ] Fase 3: caché e incremental.
- [ ] Fase 4: Treemap/UI.
- [ ] Fase 5: borrado seguro en fixtures.
- [ ] Fase 6: Linux/ARM64.
- [ ] Fase 7: ROCKNIX, hardware y paquete.
- [ ] Fase 8: evolución.

No se ha verificado compilación SDL2 ni ninguna parte de la aplicación. No se ha compilado para ARM64 ni inspeccionado ROCKNIX. No hay benchmarks ni código entregado en este paquete.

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
- Compilación ARM64: versión kernel, glibc, librerías y backend desconocidos.
- Layout y fuentes legibles en pantalla real; mapeos de mandos heterogéneos.
- Identidad de SD e inconsistencias mientras la aplicación está cerrada; caché no acredita estado actual.
- Garantías de borrado frente a symlinks, mountpoints y cambios concurrentes. Requiere diseño/pruebas específicos por plataforma.
- RAM y velocidad con bibliotecas grandes todavía sin medición.

## Próxima tarea
Fase 1, exclusivamente: proyecto Cargo/Git y smoke test SDL2 en Windows. Confirmar que Hermes conoce estas guías y no activa borrado real ni escanea datos personales.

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
