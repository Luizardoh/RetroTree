# RetroTree — arquitectura técnica (v0.1)

## Stack y estado actual

### Decisiones aprobadas para el motor híbrido

- Rust + SDL2. Escáner e índice propios, con estructuras compactas de nombres y referencias entre nodos inspiradas en ncdu.
- StorageAdapter comparte el protocolo de lectura. Windows y Linux aíslan metadatos y límites de volumen mediante `cfg`. El método destructivo es opt-in y solo Linux lo implementa actualmente.
- `duit-format` queda como candidato opcional para importación/exportación futura. No se incorpora al arranque ni se usa `--ignore-rust-version` en producción. No se ejecutará ncdu como proceso externo.
- Caché binaria RTCACHE4/v2 con base, diario y agregados generacionales de Ports. Alpha 6.5 regenera RTCACHE3 sin migración compleja. Alpha 6.5.1 conserva RTCACHE4/v2 y los segmentos RTC/1, y puede reconstruir un segmento secundario inválido sin descartar la base principal. La compactación automática se coordina con el worker único cuando queda cualquier journal persistente después de una operación de índice y durante una salida normal; no usa umbrales por cantidad o tamaño. Los segmentos detallados de Ports son independientes y opt-in. Véase CACHE_FORMAT.md y docs/CACHE_STARTUP_DIAGNOSTIC.md.
- En fase 4 se evaluó streemap. Se implementó Squarified con límites y redondeo de píxeles propios. Lintree se conserva como referencia en RESEARCH.md.
- La investigación y sus límites se conservan en RESEARCH.md.
| Componente | Elección |
|---|---|
| Lenguaje/build | Rust estable, Cargo, Cargo.lock |
| Gráficos / entrada | SDL2 mediante crate sdl2 |
| Fuentes | fontdue 0.9.3 y DejaVu Sans redistribuible, con caché de 512 texturas |
| Sistema de archivos | std::fs en Windows; rustix 1.1.6 en Linux para descriptores y apertura restringida |
| Concurrencia | std::thread, cancelación atómica, progreso compartido, snapshots Arc<Index> y canal acotado |
| Serialización | Formato binario propio para caché. JSON para configuración sigue pendiente |
| Notificaciones | Evaluación futura de notify, acotada a carpetas activas |
| Linux nativo | libc o envoltorios seguros para statvfs, montaje y operaciones relativas a directorios |
| Compresión | Aplazada. Evaluar solo tras medir en una fase posterior |
| Errores y logs | Result, error tipado (thiserror opcional), log estructurado sin rutas sensibles en informes compartidos |

El crate sdl2 0.38.0 usa bundled y static-link en Windows. En Linux se enlaza dinámicamente con SDL2 del sistema mediante pkg-config. La separación por target evita distribuir SDL2 con el paquete ROCKNIX. El flujo experimental verifica símbolos frente a SDL 2.32.10 y limita glibc a 2.40. La ejecución en el firmware sigue pendiente. Véase docs/ROCKNIX.md.

## Validación continua

`.github/workflows/code-validation.yml` ejecuta en Ubuntu Linux x86_64, usando el canal fijado en `rust-toolchain.toml` y SDL2 del sistema mediante `libsdl2-dev` y pkg-config. Cachea dependencias y artefactos Cargo por lockfile y versión de Rust. Ejecuta fmt, Clippy con todos los targets y pruebas bloqueadas. No repite `cargo check`, porque Clippy ya compila esos targets. Windows se valida localmente cuando corresponda. Este flujo no construye ni publica paquetes. El workflow ARM64 mantiene sus compilaciones nativas, validación ABI y empaquetado.

La interfaz de fase 4 usa fontdue y DejaVu Sans. Las notificaciones y compresión siguen pendientes. La opción bundled requiere compilador C/C++ y CMake. No fijar una ruta de instalación en código.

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
SDL se mantiene en su hilo principal. Los workers realizan I/O bloqueante fuera de él; no implica Tokio. La eliminación secuencial entrega progreso incremental y errores por elemento, acepta cancelación cooperativa y reconcilia los directorios padre aun con resultados parciales. La reconciliación usa la actualización incremental y persiste el diario existente, sin recorrer el volumen completo. El menú «Actualizar directorio» reutiliza el escáner recursivo con cancelación. Las mutaciones del índice se centralizan; snapshots consistentes para el render.

La verificación Smart de inicio carga y presenta primero el snapshot persistido. En segundo plano enumera la raíz autorizada y compara los listados inmediatos normalizados con el índice. Solo actualiza directorios con diferencias observadas, reconcilia además las ramas cacheadas conocidas como incompletas aunque el listado inmediato coincida, y recorre recursivamente ramas nuevas. Un directorio existente con metadatos de entrada alterados se reconcilia superficialmente. Esta estrategia no detecta cambios profundos que no alteren metadatos observados en el nivel padre cuando la rama cacheada figura completa; no equivale a una auditoría completa. Las operaciones superficiales y recursivas explícitas comparten el worker y la persistencia incremental.

La UI conserva un `Arc<Index>` de solo lectura mientras el worker único mantiene la sesión escribible. El índice es inmutable mientras ambas partes comparten el `Arc`; la primera mutación concurrente usa copy-on-write, después el worker vuelve a tener una referencia exclusiva y acumula cambios hasta publicar otra snapshot. Las publicaciones se limitan a una cola de capacidad uno y se agrupan con un intervalo mínimo de 100 ms. No se mantienen locks durante I/O. La memoria estimada de una copia COW es 0,39 MiB para 1.000 entradas, 3,33 MiB para 10.000 y 28,58 MiB para 100.000, basada en las capacidades de nodos y nombres. Véase `benchmarks/phase52-memory-windows.csv`. La medición Windows completa el pico de proceso de los escenarios de UI, por lo que no atribuye ese pico únicamente a COW.

La navegación de solo lectura, cambio de vista, selección, apertura y retroceso se mantienen habilitados durante Smart. Las acciones que mutan o eliminan el índice quedan serializadas y la eliminación se deshabilita con un motivo visible. B vuelve atrás sin cancelar Smart. El menú principal ofrece cancelar la verificación. Cada directorio reconciliado se aplica de forma incremental y conserva ubicación/selección por rutas. Al cancelar, el worker conserva las reconciliaciones ya persistidas. `RETROTREE_SMART_TRACE=1` habilita registros locales por ruta, motivo y duración; no se escribe un log persistente por defecto.

Las instalaciones inmediatas de `ports/` se guardan como nodos agregados en el índice principal, con tamaño real, completitud y generación. El contenido detallado se solicita al entrar y se construye en el worker. El escaneo profundo persistente está desactivado por defecto. En Smart, al abrir una instalación se verifica su subárbol real porque un cambio anidado puede dejar intacto el sello de la carpeta de instalación. Los segmentos secundarios solo se reutilizan con scope, ruta, identidad y generación coincidentes, y nunca autorizan operaciones destructivas. La vista detallada es un snapshot compuesto temporal. Al salir se vuelve al índice principal.

La compactación automática de la caché principal se ejecuta en el worker único cuando una operación deja modificaciones persistentes en el journal. No compacta una sesión no persistente, inválida o sin journal. Después de escaneos y reconciliaciones, la interfaz presenta primero el mapa y mantiene disponible la navegación mientras se compacta. Una salida normal espera el trabajo activo, compacta si aún queda journal y luego cierra; si no hay cambios, cierra sin demora adicional. La compactación conserva el guardado temporal, sincronización y reemplazo atómico ya existentes. No vuelve a escanear ni recalcula los agregados. Los segmentos secundarios de Ports mantienen su persistencia independiente. `RETROTREE_STARTUP_TRACE=1` registra motivo, duración, tamaños antes y después, registros consolidados, resultado y omisiones.

La digitalización del D-Pad y del stick izquierdo se centraliza en `controller::NavigationEdges`, compartida por RetroTree y Manager. Usa activación de 50 %, liberación de 30 %, eje dominante, deduplicación de fuentes por dirección y repetición inicial de 350 ms seguida de 120 ms. El stick derecho no participa.

Las agrupaciones vacías del treemap contienen solo hijos directos de un directorio. Al entrar, la ubicación sigue siendo virtual y conserva la lista exacta de esos hijos; el mapa usa teselas de acceso iguales, no proporcionales, y las estadísticas siguen consultando los tamaños reales del índice. La Lista reutiliza esa misma lista, mientras B restaura el padre y el foco virtual. Las previsualizaciones destructivas solo se forman desde un `Target::Node` real o rutas nativas seleccionadas, nunca desde el grupo.

La lista conserva un vector ordenado por escena. El foco cambia por repetición sin volver a ordenar el vector, y cada repetición refresca solamente la ventana visible antes de renderizar. El bucle SDL limita el lote de eventos a 128 por iteración para evitar que una ráfaga retrase el dibujo. En reposo sigue esperando eventos.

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
- NodeId: slot interno local a un `Index`, estable solo mientras se conserva ese snapshot y nunca una ruta ni autorización. Los índices principal y compuesto de Ports tienen espacios de IDs independientes. El foco, historial y grupos virtuales de UI se guardan como rutas e identidades de contexto al sustituir snapshots, y se resuelven de nuevo antes de usarse. Las acciones destructivas derivan rutas y observaciones del snapshot activo, verifican su estructura y mantienen la revalidación del backend. El índice actual guarda padre, hijos, nombre nativo, tipo, tamaño lógico, tamaño asignado opcional, mtime y completitud. El adaptador Linux utiliza identidad para deduplicar enlaces duros durante el escaneo. Alpha 6.5.5 añade una época de observación de identidad solo en RAM. Las identidades leídas de RTCACHE4/v2 comienzan como históricas y se marcan actuales al observar la entrada durante la sesión. No cambia el formato persistente y no convierte una identidad en autorización destructiva.
- No repetir rutas absolutas de cada entrada. No perder nombres Linux no UTF-8 ni aceptar texto sanitizado como ruta real.
- ScanHandle ofrece progreso agrupado y un resultado completo, parcial, cancelado o error. SDL consulta sin esperar al worker. El índice se entrega al terminar.
- OperationPlan: volumen esperado, raíces autorizadas, lista de targets reales, identidades observadas, estimación y advertencias; regenerar/reconfirmar si cambian.
- CacheHeader: versión de esquema, ID de volumen, alcance, timestamp del último escaneo completo, indicador de completitud, checksum o validación estructural y límites.
- La carga y la persistencia se ejecutan en workers. El modo inteligente verifica listados inmediatos al navegar. El arranque con caché conserva la frescura como desconocida hasta verificar. El modo manual espera una acción. El modo completo permite solicitar una reconstrucción explícita. Los datos no verificados se muestran como potencialmente antiguos.
- El diario agrupa cambios por directorio. Una actualización recursiva explícita registra la rama. Los agregados se actualizan hacia la raíz, con recálculo global si hay enlaces duros identificables.
- Representaciones de mapa y lista derivadas de los mismos datos; geometría cacheada por generación, directorio, profundidad, filtro y viewport.

## Confianza de identidades y diagnóstico Alpha 6.5.5

`StorageAdapter::identity_context` describe la confianza aplicable a las identidades de entradas observadas por una operación. Linux incluye un contexto de montaje obtenido una vez por raíz mediante `statx` y `/proc/self/mountinfo`, enlazado con boot ID, namespace de montaje, dispositivo y un nonce del proceso. El nonce distingue observaciones de procesos, no demuestra la identidad de un montaje. Los mount IDs pueden reutilizarse y el fallback de mountinfo es una observación del punto de montaje actual, por lo que no detecta todos los remontajes. exFAT y FAT se clasifican como volátiles entre montajes. Sistemas desconocidos permanecen conservadores.

Si una carpeta cargada desde una sesión anterior conserva volumen y mtime pero presenta otro ID en un sistema clasificado como volátil, Smart actualiza el ID sin invalidar por sí solo el agregado conocido. Un cambio adicional de mtime, volumen, tipo o listado conserva la reconciliación ordinaria. El estado `own_complete=false` se conserva. La misma regla acotada se aplica durante replay del journal y al comprobar segmentos Ports antiguos. El cambio es de lectura y persistencia de índice. El backend destructivo no consulta ni acepta la época histórica.

Las variables independientes son `RETROTREE_TRACE_PERFORMANCE=1`, `RETROTREE_TRACE_SMART=1` y `RETROTREE_TRACE_INTEGRITY=1`. Performance emite mediciones por operación sin hacer un recorrido global para diagnosticar. Smart registra decisiones y cambios relevantes. Integrity puede recorrer estados y está pensado para capturas puntuales. `RETROTREE_SMART_TRACE=1` conserva la salida detallada histórica de Smart más Integrity. Todas están desactivadas por defecto. Las trazas no inventan causas de estados incompletos ya almacenados.

## Plataforma y build
Windows: rustc/cargo 1.97.1, MSVC VS Community 2022, CMake 4.4.4. SDL2 validado en fase 1 y diagnóstico de escaneo integrado en fase 2. CMake requiere CMAKE_POLICY_VERSION_MINIMUM=3.5 para la copia bundled usada. Véase PROGRESS.md para el historial.
Linux Mint: preparación aplazada. Futuro entorno nativo con Rustup, toolchain ARM64, C/C++, pkg-config y bibliotecas/SDK del destino. No imponer WSL ni Docker. El target Rust aarch64-unknown-linux-gnu solo es candidato: examinar ABI/glibc y sysroot de ROCKNIX antes de enlazar. No asumir que libsdl2-dev de la laptop es ARM64 ni compatible con consola.
ROCKNIX: validar SDL versión/backend (p.ej. KMSDRM u otro disponible), permisos, framebuffer/resolución, control input, librerías nativas y carga dinámica. Generar paquete .sh + binario/assets solo tras confirmar rutas y entorno de lanzamiento.

### Apertura Linux y compatibilidad

El adaptador actual usa openat2 con BENEATH, NO_SYMLINKS y NO_XDEV para subdirectorios. La llamada apareció en Linux 5.6 y puede estar bloqueada por seccomp. No se ha validado el kernel de ROCKNIX. Ante un fallo se marca la rama como incompleta. La alternativa propuesta y sus condiciones se documentan en FILESYSTEM.md. El adaptador Linux sigue pendiente de compilación y pruebas en Linux.

Fuentes técnicas de referencia

- [openat2(2), historial y flags](https://man7.org/linux/man-pages/man2/openat2.2.html)
- [proc_pid_fdinfo(5), identificador de montaje](https://man7.org/linux/man-pages/man5/proc_pid_fdinfo.5.html)

## Fase 4 — geometría e interfaz

- `src/treemap.rs` calcula bloques Squarified sobre los tamaños lógicos del índice. Ordena por tamaño e ID y reparte franjas en coordenadas enteras con límites compartidos. Las áreas se aproximan al píxel disponible. Los bordes y cabeceras reservan espacio dentro de cada carpeta.
- La evaluación de [streemap 0.1.0](https://docs.rs/streemap/0.1.0/streemap/) confirmó una API genérica útil y pruebas preliminares positivas en RESEARCH.md. Su escala utiliza división del tipo numérico y entrega rectángulos continuos al usar flotantes. Para garantizar bordes enteros compartidos, agrupación, jerarquía y foco se implementó la variante local del algoritmo publicado. [Lintree](https://github.com/PatchMon/lintree) sigue como referencia MIT para terminal. No se incorporó código de ambos proyectos.
- Los bloques guardan referencias a nodos reales y al contenedor visual. Otros agrupa por área proyectada y presupuesto de bloques. Al expandir se divide el grupo en subconjuntos más pequeños. Los ceros se consultan en Lista. No se altera el índice.
- `src/browser.rs` conserva ubicación, historial, selección global y profundidad. La selección usa rutas nativas relativas y X alterna únicamente el elemento enfocado; Select limpia el conjunto. Antes de mover el índice al trabajador se guardan rutas de foco e historial y se resuelven contra la nueva generación. Los grupos virtuales se conservan si la actualización no puede reemplazar sus nodos. En caso contrario se vuelve a su ubicación real.
- `src/gui/` contiene SDL2, fuentes y un trabajador. El trabajador carga, verifica, compacta y consulta capacidad. El hilo SDL conserva una escena visual acotada mientras trabaja. El mapa se reutiliza por generación, ubicación/grupo, profundidad y dimensiones. La métrica actual es lógica y no hay filtros.
- [fontdue](https://docs.rs/fontdue/0.9.3/fontdue/) permite rasterizar en Rust y distribuir una fuente con la aplicación. [SDL_ttf](https://github.com/libsdl-org/SDL_ttf) ofrece integración con SDL y FreeType, con costes adicionales de compilación y distribución nativa. Se eligió fontdue, escala 16, sin sustituciones tipográficas y con hasta 512 texturas. DejaVu Sans cubre muchos alfabetos, pero no todos los caracteres Unicode. Los glifos ausentes se representan con un sustituto visual. Las rutas nativas se conservan intactas. Véase THIRD_PARTY_NOTICES.md.
- Se mantienen Smart, Manual y Full. Smart verifica el listado inmediato de una carpeta al abrirla. Full solicita una reconstrucción explícita. Un archivo abierto en la interfaz muestra sus metadatos. No se ejecutan archivos ni se invocan aplicaciones externas.
- Capacidad y raíces se consultan en el trabajador. En Windows los tamaños físicos e identidades de enlaces duros pueden faltar. Las unidades y perfiles físicos requieren validación en destino. Los datos de caché nunca autorizan borrado.

### RetroTree Manager

El workspace incorpora un ejecutable SDL2 independiente que reutiliza el renderizador del analizador. Los contratos de paquetes, red e instalación están separados. El almacén local administra únicamente paquetes registrados y protege las operaciones activas mediante un bloqueo. El adaptador Linux y su instalación en hardware siguen pendientes de validación. Véase docs/MANAGER.md.
