# RetroTree — arquitectura técnica (v0.1)

## Stack
| Componente | Elección |
|---|---|
| Lenguaje/build | Rust estable, Cargo, Cargo.lock |
| Gráficos / entrada | SDL2 mediante crate sdl2 |
| Fuentes | SDL2_ttf o fontdue; evaluar primero empaquetado y calidad; no exigir ambos |
| Sistema de archivos | std::fs, walkdir (si simplifica políticas de recorrido) |
| Concurrencia | std::thread + canales (std::sync::mpsc o crossbeam-channel) |
| Serialización | serde + JSON para configuración; formato binario versionado (bincode candidato) para caché |
| Notificaciones | notify, opcional y acotado a carpetas activas |
| Linux nativo | libc o envoltorios seguros para statvfs, montaje y operaciones relativas a directorios |
| Compresión | LZ4 opcional (lz4_flex candidato) tras medición |
| Errores y logs | Result, error tipado (thiserror opcional), log estructurado sin rutas sensibles en informes compartidos |

Las crates específicas son propuestas; seleccionar versiones compatibles, justificar y fijar el lockfile. No runtime async pesado ni motor gráfico completo. La opción bundled de SDL2 puede requerir compilador C/C++ y CMake y no incluye por sí misma SDL2_ttf. No fijar una ruta de instalación en código.

## Responsabilidades
```text
SDL2 event loop / UI (hilo principal)
    ↕ acciones abstractas y eventos de progreso
App state / controlador
    ├── Treemap layout + navegación (cálculo puro)
    ├── Input mapper + perfiles
    ├── Index store (snapshot estable, agregados, frescura)
    └── Workers de I/O (escáner, persistencia, operaciones)
             ↕
       Storage adapter (Windows / Linux)
             ↕
       Sistema de archivos real
```
SDL se mantiene en su hilo principal. Los workers realizan I/O bloqueante fuera de él; no implica Tokio. Un trabajador de escaneo inicial es suficiente; añadir paralelismo solo con benchmark. Canal acotado o eventos agrupados para no saturar UI; cancelación cooperativa, reportar progreso sin almacenar todos los eventos. Evitar escaneo y borrado simultáneos de la misma raíz; cancelar/serializar y descartar resultados tardíos mediante generación de índice. Las mutaciones del índice se centralizan; snapshots consistentes para el render.

## Estructura sugerida
```text
retrotree/
  Cargo.toml
  Cargo.lock
  AGENTS.md + documentos de especificación
  src/
    main.rs           # inicialización y argumentos
    app.rs            # estado y transiciones
    config.rs
    storage/
      mod.rs          # interfaz común
      linux.rs        # montajes, symlinks, capacidad
      windows.rs      # rutas y volúmenes de prueba
      volumes.rs
      rom_roots.rs
    filesystem/
      mod.rs
      scanner.rs
      index.rs
      cache.rs
      safety.rs
      operations.rs
    treemap/
      mod.rs
      squarify.rs
      navigation.rs
    input/
      mod.rs
      actions.rs
      mapper.rs
      profiles.rs
    ui/
      mod.rs
      renderer.rs
      widgets.rs
      dialogs.rs
      screens/
  assets/             # fuentes autorizadas y avisos de licencia
  tests/              # fixtures temporales, nunca datos personales
  packaging/rocknix/
```
No es necesario crear todos los archivos vacíos de antemano. Separar platform-specific con cfg y exponer interfaces.
 
## Modelo de datos
- VolumeId: identidad de volumen cuando exista, con fallback verificable; MountId/raíz real y alcance lógico forman parte de la clave de caché.
- NodeId: identificador interno estable durante una generación, no una ruta ni autorización. Node: padre, nombre nativo (OsString/PathBuf o representación reversible), tipo, tamaño lógico u64, bloques asignados cuando disponibles, mtime, estado, identidad de archivo cuando disponible. Directorios guardan agregados y flag de completitud.
- No repetir rutas absolutas de cada entrada. No perder nombres Linux no UTF-8 ni aceptar texto sanitizado como ruta real.
- ScanEvent: progreso, lote de hallazgos, escaneo completado/parcial, error, cancelación. No publicar un índice parcial como completo.
- OperationPlan: volumen esperado, raíces autorizadas, lista de targets reales, identidades observadas, estimación y advertencias; regenerar/reconfirmar si cambian.
- CacheHeader: versión de esquema, ID de volumen, alcance, timestamp del último escaneo completo, indicador de completitud, checksum o validación estructural y límites.
- Representaciones de mapa y lista derivadas de los mismos datos; geometría cacheada por generación, directorio, profundidad, filtro y viewport.

## Plataforma y build
Windows: rustc/cargo 1.97.1, MSVC VS Community 2022, Git 2.55.0.windows.3, CMake 4.4.4; Hello World funciona. Herramientas fmt, clippy, rust-analyzer instaladas. SDL2 aún no validado. CMake 4.x puede no ser compatible con código SDL/CMake antiguo; diagnosticar sin cambiar toolchain por intuición.
Linux Mint: preparación aplazada. Futuro entorno nativo con Rustup, toolchain ARM64, C/C++, pkg-config y bibliotecas/SDK del destino. No imponer WSL ni Docker. El target Rust aarch64-unknown-linux-gnu solo es candidato: examinar ABI/glibc y sysroot de ROCKNIX antes de enlazar. No asumir que libsdl2-dev de la laptop es ARM64 ni compatible con consola.
ROCKNIX: validar SDL versión/backend (p.ej. KMSDRM u otro disponible), permisos, framebuffer/resolución, control input, librerías nativas y carga dinámica. Generar paquete .sh + binario/assets solo tras confirmar rutas y entorno de lanzamiento.
