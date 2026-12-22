# RetroTree — arquitectura técnica (v0.1)

## Stack y estado actual

### Decisiones aprobadas para el motor híbrido

- Rust + SDL2. Escáner e índice propios, con estructuras compactas de nombres y referencias entre nodos inspiradas en ncdu.
- StorageAdapter comparte el protocolo de lectura; los adaptadores Windows y Linux aíslan metadatos y límites de volumen mediante `cfg`.
- `duit-format` queda como candidato opcional para importación/exportación futura. No se incorpora al arranque ni se usa `--ignore-rust-version` en producción. No se ejecutará ncdu como proceso externo.
- Caché propia v2 con base binaria y diario de cambios, lectura streaming, compatibilidad de lectura con v1 y compactación manual. Arquitectura aceptada en el cierre provisional de fase 3. Véase CACHE_FORMAT.md. La compresión queda aplazada hasta disponer de mediciones.
- `streemap` será la primera opción a evaluar en fase 4. Lintree queda como alternativa de portado con sus avisos de licencia.
- La investigación y sus límites se conservan en RESEARCH.md.
| Componente | Elección |
|---|---|
| Lenguaje/build | Rust estable, Cargo, Cargo.lock |
| Gráficos / entrada | SDL2 mediante crate sdl2 |
| Fuentes | SDL2_ttf o fontdue; evaluar primero empaquetado y calidad; no exigir ambos |
| Sistema de archivos | std::fs en Windows; rustix 1.1.6 en Linux para descriptores y apertura restringida |
| Concurrencia | std::thread, cancelación atómica, progreso compartido y canal de resultado |
| Serialización | Formato binario propio para caché. JSON para configuración sigue pendiente |
| Notificaciones | Evaluación futura de notify, acotada a carpetas activas |
| Linux nativo | libc o envoltorios seguros para statvfs, montaje y operaciones relativas a directorios |
| Compresión | Aplazada. Evaluar solo tras medir en una fase posterior |
| Errores y logs | Result, error tipado (thiserror opcional), log estructurado sin rutas sensibles en informes compartidos |

SDL2 0.38.0 usa bundled y static-link. El diagnóstico utiliza una fuente bitmap propia. Las fuentes finales, notificaciones y compresión siguen pendientes de evaluación. La opción bundled requiere compilador C/C++ y CMake. No fijar una ruta de instalación en código.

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
      cache/            # identidad, códec binario y diario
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
- VolumeId: GUID Windows o UUID Linux verificable. La identidad del directorio raíz, la raíz real y el alcance lógico forman parte de la clave. Sin identidad suficiente se informa y se escanea en memoria sin persistencia.
- NodeId: identificador interno estable durante una generación, no una ruta ni autorización. El índice actual guarda padre, hijos, nombre nativo, tipo, tamaño lógico, tamaño asignado opcional, mtime y completitud. El adaptador Linux utiliza identidad para deduplicar enlaces duros durante el escaneo.
- No repetir rutas absolutas de cada entrada. No perder nombres Linux no UTF-8 ni aceptar texto sanitizado como ruta real.
- ScanHandle ofrece progreso agrupado y un resultado completo, parcial, cancelado o error. SDL consulta sin esperar al worker. El índice se entrega al terminar.
- OperationPlan: volumen esperado, raíces autorizadas, lista de targets reales, identidades observadas, estimación y advertencias; regenerar/reconfirmar si cambian.
- CacheHeader: versión de esquema, ID de volumen, alcance, timestamp del último escaneo completo, indicador de completitud, checksum o validación estructural y límites.
- La carga y la persistencia se ejecutan en workers. El modo inteligente verifica listados inmediatos al navegar y al iniciar en la raíz. El modo manual espera una acción. El modo completo permite solicitar una reconstrucción explícita. Los datos no verificados se muestran como potencialmente antiguos.
- El diario agrupa cambios por directorio. Una actualización recursiva explícita registra la rama. Los agregados se actualizan hacia la raíz, con recálculo global si hay enlaces duros identificables.
- Representaciones de mapa y lista derivadas de los mismos datos; geometría cacheada por generación, directorio, profundidad, filtro y viewport.

## Plataforma y build
Windows: rustc/cargo 1.97.1, MSVC VS Community 2022, CMake 4.4.4. SDL2 validado en fase 1 y diagnóstico de escaneo integrado en fase 2. CMake requiere CMAKE_POLICY_VERSION_MINIMUM=3.5 para la copia bundled usada. Véase PROGRESS.md para el historial.
Linux Mint: preparación aplazada. Futuro entorno nativo con Rustup, toolchain ARM64, C/C++, pkg-config y bibliotecas/SDK del destino. No imponer WSL ni Docker. El target Rust aarch64-unknown-linux-gnu solo es candidato: examinar ABI/glibc y sysroot de ROCKNIX antes de enlazar. No asumir que libsdl2-dev de la laptop es ARM64 ni compatible con consola.
ROCKNIX: validar SDL versión/backend (p.ej. KMSDRM u otro disponible), permisos, framebuffer/resolución, control input, librerías nativas y carga dinámica. Generar paquete .sh + binario/assets solo tras confirmar rutas y entorno de lanzamiento.

### Apertura Linux y compatibilidad

El adaptador actual usa openat2 con BENEATH, NO_SYMLINKS y NO_XDEV para subdirectorios. La llamada apareció en Linux 5.6 y puede estar bloqueada por seccomp. No se ha validado el kernel de ROCKNIX. Ante un fallo se marca la rama como incompleta. La alternativa propuesta y sus condiciones se documentan en FILESYSTEM.md. El adaptador Linux sigue pendiente de compilación y pruebas en Linux.

Fuentes técnicas de referencia

- [openat2(2), historial y flags](https://man7.org/linux/man-pages/man2/openat2.2.html)
- [proc_pid_fdinfo(5), identificador de montaje](https://man7.org/linux/man-pages/man5/proc_pid_fdinfo.5.html)
