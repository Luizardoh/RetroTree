# RetroTree — progreso y registro de decisiones

### Alpha 6.5.5 — implementación local, validación física pendiente

- Se implementó un contexto de confianza por raíz. En Linux combina nonce de proceso, boot ID, namespace de montaje, mount ID y dispositivo. exFAT/FAT se tratan como identidades volátiles entre montajes. El token ayuda a distinguir observaciones y no garantiza detectar todos los remontajes o la reutilización de IDs.
- Los IDs cargados de caché se clasifican como históricos mediante una época solo en memoria. En Smart se conserva un agregado únicamente cuando cambia la identidad de una carpeta, coinciden volumen y mtime, el contexto actual clasifica el filesystem como volátil y la observación anterior es histórica. Se actualiza el ID, se mantiene el agregado/generación/completitud previa y se persiste el cambio de listing. El replay de journal y la reutilización segura de segmentos RTC/1 aplican condiciones equivalentes. No hay cambio RTCACHE4/v2 ni RTC/1.
- Los cambios de tipo, volumen, mtime, listing, identidad observada en la sesión actual, errores y estados incompletos no reciben la excepción. Las ramas incompletas permanecen incompletas. Se conservan todos los patrones de offsets de la auditoría como evidencia y no se usan para mapear identidades.
- Se añadieron niveles independientes `RETROTREE_TRACE_PERFORMANCE=1`, `RETROTREE_TRACE_SMART=1` y `RETROTREE_TRACE_INTEGRITY=1`. Performance informa duración de enumeración, reconciliación, aplicación/agregación, codificación, escritura síncrona, publicación, contadores y bytes. La compactación informa duración y tamaños. No se activa una caminata global para Performance. `RETROTREE_SMART_TRACE=1` conserva su salida detallada histórica y activa Smart más Integrity.
- Se corrigió el total de bytes de escritura Smart para sumar cada actualización efectiva, aunque el valor de la última escritura coincida con el anterior. Se añadió una prueba con escrituras en operaciones Smart consecutivas.
- La identidad histórica no se usa en previews ni como autorización destructiva. No se tocó la lógica del backend de borrado. El backend debe revalidar el estado actual del sistema de archivos como antes.
- Pruebas locales con fixtures cubren el cambio exclusivo aprobado, el rechazo de contexto persistente/desconocido, cambios de volumen/mtime, generaciones, persistencia del rebound en la sesión y estados incompletos. Se mantienen las pruebas de seguridad de borrado y Ports existentes. `cargo test --workspace --all-targets --locked --offline` pasó con 171 aprobadas y una benchmark ignorada.
- Matriz Release Windows/NTFS: 480 muestras con 1k/10k/75k/100k, Deep Ports ON/OFF, unchanged/metadata/incomplete y modos apagado/Performance/Smart/Integrity. El resumen y las limitaciones están en `docs/ALPHA_654_AUDIT.md`. La ruta de identidad sintética tuvo medianas regular/política de 0,87/0,92 ms (1k), 9,37/11,38 ms (10k), 144,47/167,92 ms (75k) y 170,89/213,31 ms (100k). No se midió RSS y estos resultados no son representativos de ARM64/exFAT.
- Validación Windows offline: `cargo fmt --all -- --check`, Clippy `--workspace --all-targets --locked --offline -- -D warnings`, pruebas y `cargo build --workspace --release --locked --offline` pasaron. El benchmark ignored de identidad también se ejecutó en Release. Linux x86_64 no se pudo compilar porque solo está instalado `x86_64-pc-windows-msvc`. Queda el workflow Code Validation, Experimental ROCKNIX ARM64 y XF40H.
- La versión declarada del Analyzer es `0.1.0-alpha.6.5.5`, Manager queda en `0.1.0-alpha.1`. RT-018, RT-019 y RT-020 siguen abiertas hasta capturar evidencia física. La política no demuestra detección de cambios que exFAT no refleje en los metadatos disponibles. No se hizo commit, push, tag ni release. Alpha 7 sigue suspendida.

### Alpha 6.5.5 — ampliación diagnóstica de identidades, Ports y trazas

- Se añadieron fixtures de índice para identidad exclusiva, offsets distintos, transición de agregado a incompleto y cambio real de tamaño con identidad nueva. Son pruebas diagnósticas del comportamiento actual, sin cambios productivos en Smart, agregación ni eliminación.
- El caso reproducible de identidad exclusiva elimina la generación agregada y pone los tamaños en cero. Esto prueba que existe ese mecanismo en código, pero no atribuye el 0 B físico a él: el log Alpha 6.5.4 no contiene `aggregate_invalidated`.
- `aggregate_generation=None` es correcto para ramas detalladas y directorios ordinarios. Se necesita correlacionar el estado con la estructura descendiente y la historia del segmento antes de declarar una instalación agregada inválida.
- Se diseñó una política conservadora de identidad: procedencia persistente fiable solo con capacidad comprobada; identidad temporal vinculada a sesión/índice del montaje actual; datos serializados de sesiones anteriores como históricos; APIs sin garantía como desconocidas. Se descarta por completo la traducción de inodos por offsets. La identidad histórica no autoriza borrado.
- Propuesta Linux: token por raíz combinando nonce de proceso, boot ID, namespace y mount ID (`statx` cuando esté disponible, con fallback conservador a `mountinfo`); comprobarlo por operación, no por archivo, y degradar a desconocido si un remount no puede distinguirse. El fallback no representa una garantía universal de remount detection.
- Conservar tamaños anteriores solo sería admisible como estado `provisional` persistido y visible, propagado a ancestros y siempre incompleto. No podría autorizar borrado ni cálculos presentados como exactos. No se implementó.
- La auditoría ubicó hasta cuatro barridos completos de nodos por update Smart modificado bajo `RETROTREE_SMART_TRACE=1` en `aggregate_trace_states`, más las rutas/salida y recorridos de completitud. En apagado, el helper retorna antes de iterar. Se propone separar `performance`, `smart` e `integrity`; la traza completa permanecería como modo exhaustivo bajo demanda.
- `examples/alpha654_trace_probe.rs` ahora acepta tamaño de fixture, Deep Ports, escenario e iteraciones, y solo crea ROMs sintéticas bajo `target/*/roms`. Un test `ignored` mide la actualización de identidad del índice sin intentar simular exFAT. Se completaron 240 muestras de Smart Release (1k/10k/75k/100k, cinco por caso, Deep Ports ON/OFF, traza actual apagada/activa, unchanged/metadata/incomplete) y 20 muestras de identidad sintética. La tabla con mínimo, mediana y máximo está en `docs/ALPHA_654_AUDIT.md`. P95 se omite porque n=5 no lo hace representativo.
- El sobrecoste relativo mayor de la traza actual aparece en listing con metadata real y en escrituras diagnósticas de una comprobación sin cambios. En 100k/metadata la mediana fue ~30 ms apagada y ~300 ms activa. En 100k/incomplete ambas rondaron 10,7–11,3 s, dominadas por listar y reconciliar la rama. Son medidas Windows/NTFS, no datos XF40H. El probe “ligero” solo agrega reloj/contadores fuera del runtime; no existe aún un nivel ligero dentro del binario y no se afirma que haya sido comparado como tratamiento independiente.
- Validación final local Windows, todas offline y locked: `cargo fmt --all -- --check`, Clippy con `-D warnings`, pruebas de workspace y build Release pasaron. Workspace: 167 pruebas aprobadas, una benchmark ignorada en la suite normal, cero fallidas. El benchmark ignorado de identidad se ejecutó explícitamente en Release para producir sus 20 muestras. No se ejecutaron Linux x86_64, ROCKNIX ARM64 ni XF40H.
- Alpha 7 continúa suspendida. Analyzer sigue en `0.1.0-alpha.6.5.4`, Manager en `0.1.0-alpha.1`. No hubo cambio de comportamiento productivo, commit, push, tag, release ni modificación de originales.

### Auditoría Alpha 6.5.4 y preparación diagnóstica de Alpha 6.5.5

- Se analizaron copias de la evidencia de XF40H bajo `target/`; los originales de Escritorio no se modificaron y los datos privados no se añadieron al repositorio. La primera apertura aceptó RTCACHE4/v2, 76.314 nodos, journal vacío y ámbito coincidente. Alpha 6.5.4 no reconstruyó esa caché en la captura.
- En el log completo hay 862 directorios reconciliados por cambio observable, 36 recuperaciones de incompletos y 24 directorios nuevos. Se ven 6.348 pares de identidades, todos con el mismo `st_dev`; 19 offsets diferentes. 775 de 862 registros completos solo muestran diferencias de identidad. 84 registros truncan la lista después de 32 cambios, por lo que los pares/porcentajes son límites inferiores.
- Smart midió 922 directorios, con 1.925.054 ms acumulados, mediana 2.012 ms, P95 2.537 ms y máximo 19.207 ms. Estos tiempos incluyen `RETROTREE_SMART_TRACE=1` y salida de 10.222.524 bytes. No representan el coste sin instrumentación.
- El código compara `st_dev/st_ino` de Linux en Smart y `refresh_listing` invalida la completitud al cambiar identidad de una carpeta. La explicación de identidad exFAT volátil es probable, no aislada entre reinicio y actualización. El mismo camino puede borrar un agregado generado y poner sus tamaños a cero, pero el registro de Alpha 6.5.4 contiene cero eventos `aggregate_invalidated`, así que no se atribuye el 0 B físico a esa ruta.
- La primera base ya mostraba 134 nodos incompletos antes de Smart, incluidos `gba`, `n64`, `nds`, `gbc` y `bezels`. La agregación propagó estados de descendientes a ancestros. Tras 918 actualizaciones persistidas y cancelación, se reabrieron/reprodujeron 87.804 nodos y la compactación conservó 128 estados `own_complete=false`, 133 incompletos contando ancestros. No se marca como completa una rama no verificada.
- Se verificaron checksum/trailer y relaciones padre-hijo de la copia final de la caché y de los dos segmentos proporcionados. La estructura tiene 3.215 directorios, 84.589 archivos, profundidad máxima 12 y nombres hermanos únicos. La cuenta de nodos coincide con los deltas del log: 76.314 + 11.493 - 3 = 87.804. No hay base anterior para probar identidad semántica de cada alta ni se validaron segmentos no proporcionados.
- Un probe Release sintético Windows con una actualización superficial mostró 1.005 nodos 28/28 ms, 10.005 24/83 ms, 75.005 29/304 ms y 100.005 21/431 ms con trazas apagadas/activas. Es una sola muestra por condición y solo mide una raíz plana. Confirma que `aggregate_trace_states` introduce trabajo O(N) cuando la traza está activa; no explica por sí solo el tiempo físico ni equivale a XF40H. Herramienta exploratoria: `examples/alpha654_trace_probe.rs`.
- Se añadió una prueba sintética que cambia únicamente identidad de directorio con metadata igual y demuestra el comportamiento vigente de `refresh_listing`: limpia generación/tamaños y marca incompleto. Es diagnóstico del código actual, no aprobación de conservar esa conducta para exFAT volátil.
- Informe técnico completo: `docs/ALPHA_654_AUDIT.md`. BUGS.md actualiza RT-016, RT-018, RT-019 y RT-020. No se cambió lógica productiva, versiones, Manager, tags ni planificación de Alpha 7. No hubo commit, push ni release.
- La propuesta de política e instrumentación de esta auditoría fue aprobada y se desarrolló en la sección Alpha 6.5.5 que aparece arriba. Las cifras preliminares de una sola muestra de esta sección quedan superadas por la matriz repetida del informe ampliado.

### Alpha 6.5.4 — diagnóstico de completitud y vistas Ports

- Alpha 7 permanece suspendida. No se cambia ni se mueve el tag ya publicado de Alpha 6.5.3. Analyzer incrementado localmente a `0.1.0-alpha.6.5.4`; Manager conserva `0.1.0-alpha.1`.
- `RETROTREE_SMART_TRACE=1` registra transiciones true→false de `Node.complete` con ruta, causa y operación, incluidas invalidaciones directas, cambios de identidad/mtime, recomputación de ancestros, límites/errores de escaneo y ramas reemplazadas.
- Se añaden identidades/revisiones de snapshots publicados, recibidos y aplicados. La composición y descarte del índice de Ports registran identidad del índice base y compuesto, revisión del journal y estado de cada rama hermana antes y después. La escena registra qué ramas incompletas realmente tomó para dibujar.
- Se registran tamaños lógicos/físicos y generaciones de agregados, junto con estados incompletos tras escritura/replay del journal, escritura inicial de la caché y compactación. Los detalles se mantienen optativos y protegidos por la comprobación única de `RETROTREE_SMART_TRACE`.
- Añadidas pruebas controladas para aislar el estado de ramas hermanas entre índice persistente y vista compuesta, incluyendo un caso diagnóstico en que una recomputación del índice compuesto cambia un estado obsoleto solo en esa vista. Esto no establece que sea la causa física.
- La XF40H reportó 148.52 MiB residentes en reposo y un pico de 198.01 MiB. Los ocho hilos observados fueron el hilo principal y siete del controlador Mali; no hay evidencia de workers de escaneo acumulados. No se tocó el backend gráfico ni se atribuyó el consumo a una fuga.
- Validación Windows offline y bloqueada de Alpha 6.5.4: formato, Clippy con `-D warnings`, `cargo test --workspace --all-targets` (163 pruebas) y compilación release pasaron. La prueba diagnóstica con `RETROTREE_SMART_TRACE=1` emitió ruta, operación y causa en el caso controlado de un hermano que pasa a incompleto solo al recomputar una vista compuesta. Una prueba UI con `RETROTREE_SMART_TRACE=1` también registró el índice compuesto, su selección, las escenas Mapa/Lista y su descarte al volver a Ports. La traza física XF40H y los workflows Linux/ARM64 siguen pendientes. Solo se compiló el binario Release Windows, no el paquete ARM64. No se hizo push, tag, release ni commit.

### RT-023 — persistencia del input fantasma en Alpha 6.5.3

- En XF40H, RK3326, ROCKNIX/AURKNIX, el usuario reproduce intermitentemente movimiento sostenido tras A/B. Predomina derecha en Treemap y arriba en Lista y menús; también se observan las direcciones opuestas.
- Otra entrada detiene el movimiento. La causa permanece abierta, incluido el posible drift físico sin descarte instrumental. No se han informado eliminaciones accidentales.
- Alpha 7 continúa suspendida. Esta actualización es documental y no asigna una versión de resolución.

### Auditoría de agregados Ports y compactación automática

- La ruta de carga inicial en `src/filesystem/cache/mod.rs` calcula los agregados de cada instalación mediante `Index::aggregate_directory` antes de descartar los descendientes detallados. Esto ocurre con Deep Ports activado y desactivado. Con Deep Ports activado también se guarda un segmento de detalle. `src/filesystem/cache/codec.rs` serializa y restaura los tamaños lógico/físico de los nodos agregados.
- Al observarse un cambio en una instalación agregada, `Index::refresh_listing` invalida la generación agregada, pone temporalmente sus tamaños en cero y marca la rama incompleta. Smart reconcilia primero el listado inmediato y programa las subcarpetas incompletas. Esta secuencia es compatible con que una instalación muestre temporalmente solo el tamaño de archivos directos antes de completar sus subárboles.
- La evidencia física no permite concluir por qué, en Deep Ports OFF, el total de 28 MiB solo se volvió visible tras navegar por subdirectorios. No se confirma un defecto de persistencia ni una causa común con las recuperaciones masivas anteriores. Es necesario capturar trazas de Smart y tamaños por ruta durante la operación completa en XF40H. No se modificó la lógica de indexación, agregación, completitud ni persistencia de tamaños.
- La prueba nueva `compaction_preserves_ports_aggregate_sizes_and_completion_in_both_modes` usa fixtures temporales con Deep Ports OFF/ON, guarda y reabre la caché, introduce un cambio persistente y compara tamaños, estados de completitud y generación agregada antes/después de compactar. Esta prueba cubre compactación, no reemplaza todavía una matriz completa que compare Smart, Manual y Full en cada etapa de la reproducción física.
- Se añadieron fixtures más cercanos a la secuencia XF40H. Con Deep Ports OFF/ON, Smart descubre una instalación nueva de 12 MiB, se cierra/reabre, se añade un archivo directo de 16 MiB y se ejecuta Smart con journal conservado o compactado. El fixture que cambia visiblemente los sellos de /roms/ y /roms/ports/ observa la publicación intermedia de 16 MiB incompletos, visita ambas subcarpetas y termina en 28 MiB completos; el resultado sobrevive reapertura y carga de detalle. Las pruebas también comparan tamaño asignado cuando el adaptador de la plataforma lo proporciona.
- Un fixture adicional, sin cambios de metadatos en los directorios antecesores, confirma una propiedad distinta de Smart. Tras añadir el archivo directo, verifica solo la raíz, no escribe journal y conserva el agregado cacheado de 12 MiB. Al abrir la instalación, la actualización del listado inmediato de Ports detecta el cambio y la carga detallada devuelve 28 MiB. Esto confirma que Smart no sondea recursivamente instalaciones agregadas si sus antecesores no presentan un cambio observable. La prueba por sí sola no explica el valor 0 B ni una lectura parcial persistente observados físicamente.
- También se cubren la actualización recursiva manual a 28 MiB y una reconstrucción completa en caché separada, para Deep Ports ON/OFF. La actualización manual se prueba con journal y con compactación. El escaneo completo escribe una base consolidada sin journal, por lo que correctamente no solicita compactación.
- En la secuencia donde Smart sí llega a la instalación, la reconciliación se completa en la misma operación del worker. La invalidación intermedia produce el tamaño de archivos directos y deja la instalación incompleta; Smart encola las subcarpetas incompletas, reconcilia sus listados y publica al final 28 MiB con completitud restaurada. No se encontró una ruta de código que deje esa rama permanentemente incompleta después de ese flujo exitoso.
- Diagnóstico actualizado: la omisión de un cambio anidado con antecesores sin cambios es el alcance previsto de Smart superficial y explica por qué entrar a la instalación puede descubrir el archivo. La causa exacta del 0 B físico sigue abierta porque el primer tamaño tras detectar la instalación no fue medido y no hay traza del segundo Smart ni snapshot por directorio. La hipótesis de que un journal o la compactación pierdan el agregado no se reprodujo en fixtures, tanto compactando como dejando el journal para reproducirlo al reabrir.
- Para Alpha 6.5.3, `RETROTREE_SMART_TRACE=1` ahora emite campos y valores de metadata que difieren, estados lógicos/físicos/completitud/generación antes y después, invalidaciones, reconciliaciones encoladas y concluidas, snapshots preparados/publicados, segmentos Ports guardados/cargados, recuperación de la base y journal, y resultados de compactación. El indicador de entorno se consulta una sola vez. La instrumentación no se ejecuta ni formatea datos por defecto.
- RT-018 (agregado de 0 B) y RT-019 (recuperaciones masivas recurrentes) permanecen abiertos. La compactación automática no se declara solución. No se modifica la lógica productiva de agregación ni se implementa la conservación de tamaños provisionales.
- Se prepara el Analyzer `0.1.0-alpha.6.5.3` para validación física. Manager conserva `0.1.0-alpha.1`. Se mantiene Alpha 7 suspendida.
- La política automática ya no espera 512 registros ni un journal de 4 MiB. Cualquier journal persistente pendiente tras una actualización válida habilita compactación secuencial en el worker. Una salida normal espera el worker activo y compacta si queda journal; una sesión sin trabajo persistente cierra de inmediato. Los fallos de compactación no provocan un bucle de reintento en la salida.
- Añadidos tests temporales de que la salida compacta un journal pendiente y de que una salida limpia no inicia trabajo. La instrumentación registra el motivo, duración, tamaños, registros y resultado. La navegación permanece habilitada durante la compactación en segundo plano.
- Validación local Windows de Alpha 6.5.3: `cargo fmt --all -- --check`, `cargo clippy --offline --locked --workspace --all-targets -- -D warnings`, `cargo test --offline --locked --workspace --all-targets` y `cargo build --offline --locked --workspace --release` pasaron. El conjunto ejecutó 65 pruebas de biblioteca (las 64 previas más una de campos de traza), 26 de interfaz, 12 de caché de integración, 1 de actualización localizada, 7 de escáner, 40 de biblioteca Manager, 7 de UI Manager y 3 de archivo, 161 en total. Una fixture se ejecutó además con `RETROTREE_SMART_TRACE=1` y mostró metadata, invalidación, journal, navegación y recuperación. Pendientes Code Validation Linux, Experimental ROCKNIX ARM64 y XF40H. No hubo publicación.

### Corrección de validación de distribuciones offline y online

- Auditoría de `3965060`: `scripts/package-manager.py` sí incorpora el recibo `.managed.json` al ZIP offline. El Manager alpha.1 lo usa como prueba de propiedad del paquete precargado. El recibo también puede ser creado al ingerir una descarga, pero en el ZIP offline se genera durante el empaquetado.
- La causa exacta era una ruta interna incompleta en el validador. Los miembros se guardan como `retrotree-manager/packages/<archivo>`, mientras el validador buscaba `packages/<archivo>` desde la raíz del ZIP. El workflow anterior solo buscaba subcadenas en `unzip -l`, por lo que ocultaba este desajuste.
- El validador ahora exige las rutas con prefijo real en el ZIP offline, contrasta el TAR embebido, su checksum y el recibo, y verifica el ZIP online con la omisión intencional de `retrotree-manager/packages/`. También valida los miembros, manifiesto y hashes del TAR del Analizador y comprueba `SHA256SUMS` para ambas distribuciones.
- Añadida una prueba de integración que ejecuta `scripts/package-manager.py` con fixtures ELF temporales y valida sus salidas offline/online. La prueba se ejecutará en Code Validation después de `cargo test`; el workflow instala `rust-docs`, que el empaquetador copia a la distribución.
- Validación local del script Python: 7 pruebas pasaron y la integración con empaquetador real se omitió porque la caché offline Windows no contiene `xattr` para `aarch64-unknown-linux-gnu`. La prueba con ZIP temporales confirma el prefijo real y ambos contratos. No se descargaron dependencias.
- No cambiaron las versiones del Analizador `0.1.0-alpha.6.5.2` ni del Manager `0.1.0-alpha.1`. No se publicaron artefactos.

### Validación de versiones para publicación y distribución

- Eliminadas las expectativas fijas de versión del Analizador y del Manager en el workflow Experimental ROCKNIX ARM64. La validación compartida deriva el Analizador de una referencia tag SemVer al publicar y usa `Cargo.toml` para builds experimentales sin tag. La versión del Manager procede de `manager/Cargo.toml` en ambos casos.
- Añadida la comprobación cruzada entre Cargo, `--version` de ambos ejecutables, el nombre y manifiesto del paquete del Analizador, y el nombre del ZIP offline y digest del paquete incluido en su manifiesto de administración.
- Conservadas las comprobaciones existentes de ELF, SDL2, glibc, dependencias dinámicas, archivos de distribución y SHA-256. No se cambió ninguna versión.
- Añadidas pruebas Python sin dependencias externas para tags concordantes, builds experimentales y rechazo de tags que no coinciden con Cargo. Eliminada la prueba del Manager que acoplaba su versión a una cadena literal del workflow.
- Auditoría de los workflows y scripts de empaquetado: no quedan expectativas de versión de producto codificadas en validaciones. Los ejemplos y fixtures restantes son ilustrativos o datos de prueba.
- Validación local Windows x64: `python scripts/test_verify_distribution_versions.py` (5 pruebas), `python -m py_compile`, `cargo fmt --all -- --check`, `cargo check --offline --locked --workspace --all-targets`, `cargo clippy --offline --locked --workspace --all-targets -- -D warnings`, `cargo test --offline --locked --workspace --all-targets` (154 pruebas) y `cargo build --offline --locked --workspace` pasaron.
- Se ejecutó el verificador con ambos binarios Windows y artefactos temporales que modelan los manifiestos y el ZIP offline. Cargo, ambas salidas `--version`, el manifiesto del Analizador, la versión Manager y el digest del paquete coincidieron. No se generó un paquete ARM64 real. La ejecución de los workflows Linux x86_64/ARM64 queda pendiente.
- Versiones conservadas: Analizador `0.1.0-alpha.6.5.2`; Manager `0.1.0-alpha.1`. Sin push, cambios de tags ni publicación.

### Alpha 6.5.2 — diagnóstico y corrección de referencias locales de Ports

- En XF40H se confirmó dos veces el panic `Index::relative_path` → `App::draw`, una con caché anterior y otra con caché nueva. Los IDs observados excedían el índice consultado (`25288/25287` y `18785/18769`), así que la regeneración no era una solución.
- Causa raíz confirmada en `App::draw`: el foco pertenecía a la vista compuesta de Ports, mientras dos comprobaciones de selección reconstruían su ruta contra el índice principal agregado. `NodeId` es un slot local a cada `Index`; la mezcla podía fallar por índice fuera de rango o, en un caso dentro de rango, atribuir la selección al elemento equivocado.
- Se encontraron checkpoints que guardaban IDs numéricos para foco, historial y agrupaciones virtuales. Se cambiaron a rutas verificadas y se resuelven contra el snapshot nuevo. Los cambios de vista de Ports y de snapshot conservan un índice activo coherente antes de dibujar o aceptar operaciones.
- `Index::relative_path` ahora devuelve `Option` y rechaza IDs inválidos, ciclos y cadenas de padre defectuosas. El decoder valida la estructura padre-hijo. La vista previa destructiva exige un índice estructuralmente válido y que el ID resuelva exactamente la misma ruta del objetivo. Las verificaciones de identidad del backend no cambiaron.
- Pruebas añadidas para IDs fuera de rango/cíclicos, enlaces padre-hijo rotos, reordenamiento y reciclaje de IDs entre snapshots, foco de detalle con ID mayor que el índice principal, y ciclo integral con dos instalaciones — escaneo profundo, caché, cierre, reapertura, Smart, detalles, retorno y tamaños lógico/físico.
- Los fixtures mantienen tamaño y estructura coherentes a lo largo del ciclo. La causa del crash queda cubierta. La diferencia de tamaño reportada físicamente no se atribuye a esta causa ni se cierra sin una comparación por ruta y trazas en XF40H.
- Versión candidata del Analizador: `0.1.0-alpha.6.5.2`. Manager sigue en `0.1.0-alpha.1`; el commit de sincronización de su expectativa de versión ya está integrado en `main`, y el Manager no se modifica en esta corrección.
- Validación Windows x64 con dependencias offline/bloqueadas: `cargo fmt --all -- --check`, `cargo check --offline --locked --workspace --all-targets`, `cargo clippy --offline --locked --workspace --all-targets -- -D warnings`, `cargo test --offline --locked --workspace --all-targets` (154 pruebas), `cargo build --offline --locked --workspace` y `cargo build --offline --locked --workspace --release` pasaron.
- La validación Linux x86_64/ARM64 y XF40H sigue pendiente. Alpha 7 permanece suspendida. No se hará push, tag ni publicación.

### Alpha 6.5.1 — diagnóstico y correcciones iniciales

- El usuario informó regresiones de Alpha 6.5 (`4df4fe9`) en XF40H, RK3326 ARM64, ROCKNIX/AURKNIX 20260809. No hay una copia local de la caché física; la evidencia original se conserva en el dispositivo.
- Causa confirmada de RT-021: `App::index_snapshot()` elegía la sesión principal agregada y no el índice compuesto detallado, por lo que Mapa y Lista no veían descendientes. Corregido al priorizar la vista activa. Una prueba de UI usa una fixture temporal con segmento profundo persistido y verifica Mapa, Lista y retorno B.
- Causa confirmada de RT-022 para cancelación: la carga de detalles no guardaba checkpoint, y `poll()` borraba el historial al reconciliar el índice principal. Corregido y cubierto por una prueba UI que cancela una carga desde Ports y confirma que el siguiente B vuelve al padre.
- Un frame secundario corrupto/truncado de Ports antes podía abortar la carga de detalles. Ahora se rechaza solo ese segmento y se vuelve a escanear la instalación solicitada. Un fixture temporal modifica bytes de su frame, reabre la base y comprueba que el contenido se reconstruye sin invalidar el agregado principal.
- Hallazgo de RT-019: las entradas `Boundary`/`Unknown` marcan una rama incompleta. Una recuperación Smart con lista estable intentaba aplicar esos tipos como delta corriente, operación que el índice rechaza. Alpha 6.5.1 retiene la marca incompleta y evita repetir ese intento inválido, explorando subdirectorios recuperables. La reproducción de límites de volumen real sigue pendiente en Linux/XF40H.
- Fixtures de agregados con dos instalaciones y una rama ajena a Ports verifican tamaños lógicos antes/después de abrir detalles y tras reabrir, con escaneo profundo activo e inactivo. RT-018 no se cierra porque la discrepancia física aún no tiene rutas y tamaños comparables.
- Se añadieron trazas opt-in `RETROTREE_SMART_TRACE`, `RETROTREE_PORTS_TRACE` y `RETROTREE_INPUT_TRACE` para causas y rutas Smart, segmentos secundarios y entradas/repeticiones de control. RT-020 aún requiere captura del estado/log que mostró 0 B. La pérdida física de caché no está confirmada. RT-023 queda abierta hasta obtener traza física.
- RTCACHE4/v2 y Ports RTC/1 no cambian. Alpha 6.5.1 mantiene compatibilidad con la caché Alpha 6.5 y no modifica preferencias ni archivos ROM/Ports.
- Se subió la versión del analizador a `0.1.0-alpha.6.5.1`. Manager mantuvo su versión independiente `0.1.0-alpha.1`. La prueba SemVer exacta se sincronizó posteriormente en `main` mediante un commit separado de pruebas del Manager.
- Validación local Windows offline/locked: `cargo fmt --all -- --check`, `cargo check --offline --locked --workspace --all-targets`, `cargo clippy --offline --locked --workspace --all-targets -- -D warnings`, `cargo test --offline --locked -p retrotree --all-targets` (98 pruebas), `cargo test --offline --locked -p retrotree-manager --test archive` (3 pruebas), `cargo build --offline --locked --workspace` y `cargo build --offline --locked --workspace --release` pasaron.
- En aquella ejecución, la suite completa tuvo una expectativa antigua de la prueba del Manager. Ese test se corrigió más adelante en `main`; la validación de Alpha 6.5.2 repetirá toda la suite.
- Solo está instalado `x86_64-pc-windows-msvc`; no se compilaron targets Linux ni ROCKNIX ARM64. La validación física en XF40H permanece pendiente. El avance a Alpha 7 sigue suspendido hasta validarlas. No se hizo push, tag ni publicación.

### 27 de diciembre de 2026 — Alpha 6.5, consolidación A y avance B

- Se analizó una copia temporal de `rt-2a2c1f51f5806129.rtc` usando el parser existente. El archivo original quedó fuera del repositorio y su checksum no cambió. La base ocupa 4.237.926 bytes y el journal 19.234.392 bytes, con 8.675 registros. El journal equivale al 81,9 % del archivo y a 4,54 veces la base.
- En la ejecución Windows de referencia, `cache::open` tardó 3.972 ms. La compactación tardó 659 ms y produjo una caché de 7.087.773 bytes. La reapertura de la copia compactada tardó 551 ms. Los nodos activos alcanzaron 76.143 de 77.408 slots. El digest semántico coincidió antes y después. Otras ejecuciones diagnósticas atribuyeron aproximadamente 3,47–3,91 s al replay del journal y 350–710 ms a la base.
- El ensayo reveló una inconsistencia reproducible de completitud al invalidar una carpeta modificada. `apply_small_delta` y `refresh_listing` ahora invalidan el estado agregado además de `own_complete`. Pruebas temporales cubren ambas rutas y preservación de una rama incompleta al compactar y reabrir.
- El usuario informó en XF40H una compactación con `VmHWM` de 65.220 a 70.512 KiB, `VmRSS` de 65.220 a 65.336 KiB, `VmSwap` cero y dos threads. La duración percibida fue ≤aprox. 100 ms, sin medición instrumentada. Incremento máximo informado 5,17 MiB y residual aproximado 0,11 MiB. No se presenta como resultado de Alpha 6.5.
- Fase A: la política automática requiere persistencia válida, 512 registros, journal ≥4 MiB y journal ≥ base. No exige un replay mínimo. El chequeo ocurre después del primer mapa y vuelve a evaluarse tras cambios persistidos. El worker único serializa mantenimiento y mutaciones. Las operaciones de lectura quedan disponibles mediante el snapshot. No hay compactación obligatoria al cerrar.
- Se corrigió la métrica de registros consolidados en diagnóstico, para registrar los registros previos a compactar. Los logs opcionales incluyen motivo, tamaños, duración, nodos y resultado.
- Fase B implementa agregados por instalación de Ports en el índice principal, segmentos secundarios opt-in, carga de detalles en worker y una vista compuesta temporal. Una apertura Smart recorre la instalación concreta para verificar cambios profundos que no aparecen en el sello de su directorio superior. Los agregados persisten tamaños/generación en RTCACHE4. La caché RTCACHE3 se regenera en la primera apertura de Alpha 6.5. La limpieza de segmentos viejos sigue al guardado exitoso de la base.
- Se añadieron fixtures de apertura con y sin profundidad, round-trip del segmento y tamaños agregados, detección Smart de un archivo cambiado dentro de una rama anidada y una sesión temporal con 128 actualizaciones persistidas antes de compactar y reabrir.
- Validación Windows offline/locked final: `cargo fmt --all -- --check`, `cargo check --offline --locked --workspace --all-targets`, `cargo clippy --offline --locked --workspace --all-targets -- -D warnings`, `cargo test --offline --locked --workspace --all-targets` (134 pruebas), `cargo build --offline --locked --workspace` y `cargo build --offline --locked --workspace --release` pasaron.
- El fixture prolongado ejecuta 128 actualizaciones persistentes, confirma 128 registros, compacta, reabre y compara la cantidad de nodos. La regresión de caché antigua comprueba la regeneración RTCACHE3 a RTCACHE4 y que los bytes del fixture ROM permanecen iguales.
- La validación Linux ARM64 y la prueba física Alpha 6.5 siguen pendientes. No hay una compilación ARM64 local disponible en Windows y no se ha enviado código para obtener un artefacto del workflow.
- Candidata del analizador `0.1.0-alpha.6.5`; Manager continúa `0.1.0-alpha.1`. Se actualizaron el contrato de versión del Manager, el workflow y las referencias vigentes. Los registros históricos mantienen las versiones realmente probadas. Sin commit, push, tag ni release. Se preservan los cambios anteriores de `BUGS.md` y benchmarks.

Fecha de inicialización documental: 20-12-2026.
### Cierre funcional de Alpha 5 en XF40H

- El usuario confirma que las pruebas funcionales de RetroTree `0.1.0-alpha.5` en XF40H finalizaron satisfactoriamente. Esto cierra la ronda funcional informada, sin convertir cada incidencia observada en una incidencia resuelta.
- Permanecen registradas para estabilización RT-001–RT-005, RT-006–RT-014, con estados individuales conservados en BUGS.md. Entre los casos observados están discrepancias de metadatos al borrar, límites de navegación, contexto de submenús y mejoras geométricas de treemap/etiquetas.
- La petición de eliminar 250 archivos fue rechazada antes de iniciar el borrado por el límite actual de 128 objetivos normalizados. No se presenta como una eliminación iniciada ni como evidencia de que falte progreso durante una operación real.
- La validación funcional de Alpha 5 no acredita por sí sola todas las combinaciones excepcionales ni cierra las comprobaciones pendientes de recuperación ante interrupciones o carreras. Los detalles de cada prueba y la prioridad de Beta 1 se mantienen separados de la auditoría técnica.

### Alpha 6 — auditoría y reconciliación posterior a eliminación

- Revisión íntegra de RT-001–RT-014 en BUGS.md y contraste con PROJECT.md, ARCHITECTURE.md, FILESYSTEM.md, UI_SPEC.md, ROADMAP.md, CHANGELOG.md y la documentación del Manager en `docs/MANAGER.md`. Se conservaron identificadores existentes. RT-001–RT-005 tienen código corregido según sus registros, con validación física particular pendiente. RT-006–RT-014 siguen abiertos según sus estados individuales.
- RT-009: causa confirmada en el flujo del worker. Tras borrar dentro de un directorio, se reconcilia su listado, pero la observación de metadatos de ese directorio almacenada por su propio padre puede quedar obsoleta. Un borrado posterior puede entonces rechazar correctamente el objetivo por cambio desde la observación. No se debilitará esa comprobación. Alpha 6 corregirá la reconciliación localizada de los bordes padre-hijo y probará operaciones consecutivas con fixtures temporales.
- RT-013: no hay suficiente evidencia para declararlo defecto independiente. B cancela un trabajo activo y cierra un diálogo de información, mientras que al estar inactivo usa la navegación del navegador. La prueba nueva de un directorio reconciliado y vacío en Manual, sin worker activo, vuelve al padre con una sola pulsación. Smart, Completo y la secuencia física tras un borrado siguen pendientes.
- RT-012: el caso físico de 250 archivos se rechazó antes del borrado por el máximo de 128 objetivos normalizados. La interfaz ya presenta conteos y tiempo durante operaciones iniciadas. No se cambió el límite ni se tomó el rechazo como evidencia de progreso ausente. Revaluar tras una prueba permitida.
- RT-010: el algoritmo de vecino permite candidato diagonal cuando no hay uno que se solape con el eje de avance. La causa es compatible con el síntoma, pero requiere fixtures que reproduzcan configuraciones de borde. RT-011 es una decisión de navegación circular, no una falla de integridad. RT-014 pierde el modal de origen al cambiar a `ModeMenu`; el Manager tiene otra máquina de diálogos y no comparte esta ruta.
- RT-006/RT-007 comparten el tratamiento geométrico de elementos de 0 B. RT-008 usa etiquetas de una línea y se condiciona como bloqueo de Beta 1 a que los nombres esenciales no sean legibles. Las propuestas visuales permanecen no bloqueantes por defecto.
- Plan de versiones: Alpha 6 RT-009 y aislamiento de RT-013; Alpha 7 RT-010/RT-011/RT-014 y posible reevaluación de RT-012; Alpha 8 RT-006/RT-007; Alpha 9 RT-008 si la prueba de legibilidad lo justifica. No se inicia la siguiente Alpha sin cerrar y validar la anterior. RT-009 es el gate de Beta 1.
- Corrección Alpha 6: después del borrado se refrescan los directorios padre afectados en orden superficial antes de actualizar recursivamente los directorios objetivo que aún existen. Esto recoge la marca de modificación del directorio como hijo de su padre sin escanear el volumen completo. Se preservan los rechazos seguros del backend y la lógica de objetivos.
- Se añadieron pruebas con fixtures temporales para orden, deduplicación y reconciliación de metadatos, además de navegación B desde una carpeta vacía en Manual. La suite completa del workspace pasó en Windows con 134 pruebas; también pasaron fmt, Clippy con `-D warnings` y la compilación release offline bloqueada. Windows no compila ni ejecuta el backend Linux de eliminación, así que la autoridad sigue siendo el workflow Linux/ARM64 y la prueba física.
- El analizador se incrementó a `0.1.0-alpha.6`, y Manager continúa en `0.1.0-alpha.1`. Se sincronizaron Cargo.lock, la prueba SemVer del Manager, el workflow ARM64, PROJECT.md y docs/MANAGER.md. RT-013 permanece abierta para validar después de esta corrección; no se encontró evidencia suficiente para añadir otro cambio de comportamiento.

### Preparación de la publicación experimental Alpha 6

- El commit funcional de Alpha 6 es `0f6b506bf594aac90b61746c461bc913f2ed2280`, con versión del analizador `0.1.0-alpha.6`. El commit `d610789` incorpora el workflow de publicación explícita. La rama `main` y el tag `v0.1.0-alpha.6` se subieron al remoto. La release aún no se había publicado al actualizar este registro.
- El workflow `Publish RetroTree release` valida que tag y Cargo version coincidan, ejecuta el workflow ROCKNIX ARM64 y publica solo después de que el build termine correctamente. Acepta título y notas explícitas, exige el título experimental correspondiente al tag y crea una pre-release publicada, no draft y no Latest. El paso de publicación adjunta exclusivamente el TAR versionado del Analizador y su checksum. El manifiesto está dentro del TAR. Los ZIP del Manager no se adjuntan porque Manager M2 solo necesita los assets del paquete del Analizador para comprobar actualizaciones online.
- El contrato revisado sin cambiar de rama corresponde a `manager/m2-online` en `6a350cc248f86a88722a994b58e2914d24e10f21`. Manager M2 detecta tags SemVer, requiere `retrotree-v<versión>-rocknix-arm64.tar.gz` y su checksum, verifica SHA-256 y exige manifest format 1 con plataforma `rocknix`, arquitectura `aarch64`, integración `rocknix-autostart-v1`, tres componentes de tamaño/hash verificados y lanzadores reconocidos. El empaquetador produce ese nombre y estructura estricta. El TAR contiene el manifiesto y solo los tres componentes que acepta el verificador. Las licencias y changelogs pertenecen a las distribuciones del Manager, no al asset consumido por la actualización online.
- La release pública se creó desde el tag `v0.1.0-alpha.6` y el workflow ARM64 terminó correctamente. La primera publicación adjuntó por error los ZIP de Manager alpha.1 y `SHA256SUMS` porque el paso usaba un glob sobre todo el directorio. Se actualizaron los assets de GitHub y se verificó que solo queden `retrotree-v0.1.0-alpha.6-rocknix-arm64.tar.gz`, su `.sha256` y los dos enlaces automáticos de código fuente que GitHub genera para el tag. No se modificó ni movió el tag.

### Diagnóstico del workflow ARM64 de Alpha 5

- La salida compartida termina con el informe y dependencias del analizador. La validación del Manager ocurría después y su salida se redirigía a un archivo sin imprimirse al fallar, por lo que el log no identificaba si se detenía en la ABI del Manager o en una comprobación posterior.
- Se encontró además una regresión determinista de Alpha 5: el workflow seguía exigiendo `0.1.0-alpha.4` tanto para la versión de Cargo como para el manifiesto del paquete. `test` devolvía 1 sin indicar el valor esperado. El workflow ahora exige alpha.5 y reporta explícitamente versiones reales/esperadas.
- El paso distingue ELF/SDL/glibc y dependencias dinámicas del analizador y Manager. También identifica fallos de empaquetado, checksum, archivos requeridos, contenido ZIP y versión del manifiesto. Las verificaciones ABI permanecen activas con los mismos límites.
- La validación local en Windows está limitada a revisión estática y sintaxis Python. No se puede ejecutar aquí `readelf`, `ldd` ni la compilación/empaquetado nativos ARM64, así que el workflow debe volver a ejecutarse para confirmar el resultado real.
- RetroTree sigue en `0.1.0-alpha.5` y Manager en `0.1.0-alpha.1`. No se creó commit, no se hizo push ni se publicó un release.

### Regresión RT-003 y RT-005 — agrupaciones vacías y lista

- En el escenario físico informado (5.000 archivos de 0 B en veinte directorios), la relación padre-hijo del índice sigue siendo la fuente de rutas reales. El defecto estaba en la representación: `collect_empty` descendía recursivamente y aplanaba nodos de distintos padres en un solo grupo, dejando la ruta virtual anclada en `roms/`. `confirm_delete` solo crea un target individual desde `Target::Node`; un `Target::Empty` no genera previsualización de borrado. La selección colectiva continúa operando sobre rutas reales seleccionadas.
- RT-003 ahora agrupa exclusivamente hijos directos completos del mismo padre. A entra sin cambiar pestaña. En el contexto virtual, el mapa usa teselas iguales de acceso, declaradas no proporcionales, y conserva los tamaños reales en 0. L1/R1 cambia a Lista; B restaura la ubicación y el foco anterior. Los subgrupos de acceso conservan el mismo padre. Nombres iguales en carpetas distintas mantienen rutas diferentes.
- Para RT-005 se comprobó que la repetición de `NavigationEdges` avanzaba `row` pero no marcaba redibujo ni regeneraba `scene.rows`; la liberación del botón sí causaba el siguiente dibujo. Ahora cada repetición refresca el viewport visible y activa render. El ordenamiento completo no se repite al mover el foco. El bucle procesa hasta 128 eventos SDL por iteración para que una ráfaga no monopolice el hilo de dibujo.
- Medición local en Windows x64, 640×480, build de pruebas, 1.000 refrescos de ventana por tamaño. En la última ejecución: 100 elementos, 27,417 μs/refresco; 1.000, 44,035 μs; 5.000, 39,425 μs; 10.000, 23,011 μs; 11 filas visibles en todos los tamaños. La variación entre mediciones y tamaños refleja ruido del host. El refresco de filas trabaja sobre la ventana visible y no vuelve a ordenar el conjunto. Antes de la corrección las repeticiones no causaban ningún refresco/dibujo, así que la posición visible quedaba congelada hasta el siguiente evento de entrada. No existe una medición temporal previa del render por frame.
- PROJECT.md define ahora como plataforma mínima objetivo RK3326 con 1 GB de RAM. No se establece compatibilidad de 512 MiB.
- Validación Windows completa posterior a los últimos cambios: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --all-targets --locked` (131 pruebas) y `cargo build --workspace --release --locked` pasaron. También pasó el benchmark dirigido de refresco. El smoke SDL release con fixture temporal pasó en 640×480 y 720×720, con 57,9 y 58,3 FPS limitados respectivamente. No se ejecutó validación Linux/ARM64 ni una prueba visual física en XF40H.
- RetroTree queda preparado en `0.1.0-alpha.5`, Manager permanece en `0.1.0-alpha.1`. Las correcciones RT-003 y RT-005 se asignan a Alpha 5. Tras el cambio de versión, `cargo fmt --all -- --check`, Clippy con `-D warnings`, las 131 pruebas del workspace y la compilación release pasaron offline con `--locked`. La prueba SemVer confirma que una instalación alpha.2 identifica alpha.5 como actualización. La validación Linux/ARM64 y la prueba física de estos cambios en XF40H siguen pendientes. No se inició internacionalización, no se hizo push ni se publicó un release.

### Correcciones RT-001, RT-002 y RT-003 — Alpha 4

- RT-001 implementa START + SELECT en ambos órdenes. Las pulsaciones individuales de START/SELECT se difieren hasta soltar el botón y se descartan al completar el atajo. Si hay trabajo activo se solicita cancelación y se espera el cierre seguro. Pruebas cubren los dos órdenes y el mapeo SDL de Start/Back.
- RT-002 reemplaza las filas independientes por una entrada neutral «Modo de escaneo: <activo>». A abre un submenú con explicaciones breves y B cancela. La elección se persiste bajo el directorio de caché configurado. Inteligente, Manual y Completo conservan sus rutas de operación.
- RT-003 añade el grupo virtual «Elementos vacíos (N)» para entradas completas de tamaño cero según la métrica activa. No altera el tamaño real ni el porcentaje. El grupo abre una lista de solo lectura y no ofrece selección ni eliminación directa. Las ramas desconocidas o incompletas no se clasifican como vacías.
- Pruebas nuevas cubren atajo y orden de pulsación, menú y persistencia del modo, composición del grupo virtual en métrica lógica y física, acceso por lista y ausencia de acciones destructivas sobre el grupo. En Windows pasaron `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --all-targets --locked` (127 pruebas) y `cargo build --workspace --release --locked`.
- Se mantiene RetroTree en `0.1.0-alpha.4` y Manager en `0.1.0-alpha.1`. No se ha hecho push ni publicado un release. La validación con mando físico y la legibilidad del menú/treemap en XF40H quedan pendientes.

### Fase 5.2 — navegación concurrente con Smart y Alpha 4

- Se corrigió RT-004 manteniendo una snapshot `Arc<Index>` de solo lectura en la UI mientras el único worker conserva la sesión escribible. El copy-on-write crea una copia estimada solo cuando se publica una mutación mientras la vista anterior sigue referenciada. Las snapshots tienen cola acotada de una y se publican por lotes. No se mantiene un lock durante I/O.
- Al cargar una caché válida, Smart sigue comprobando la raíz, diferencias observables, ramas nuevas e incompletas. La navegación por mapa/lista, entrada, regreso, selección y propiedades permanecen utilizables. La reconciliación conserva rutas y selección por ruta. B no cancela Smart. El menú Start ofrece cancelación explícita. La eliminación se deshabilita temporalmente y explica el motivo. El escaneo inicial sin caché continúa ocupando la interfaz hasta que haya un índice navegable.
- El estado Smart muestra ruta actual, motivo y contadores acumulados de directorios y entradas, sin porcentaje inventado. `RETROTREE_SMART_TRACE=1` habilita diagnóstico local por ruta, motivo y duración. No se guarda un registro persistente por defecto.
- Pruebas nuevas: snapshot inmutable durante COW, publicaciones reconciliadas y prueba GUI de apertura, cambio de vista, selección, regreso y reconciliación durante el worker. Una prueba de caché confirma que las reconciliaciones ya persistidas sobreviven a la cancelación. Pruebas automatizadas ejecutadas en Windows.
- Medición con el benchmark existente de fase 4 y tres ejecuciones por tamaño. Estimación de COW a partir de memoria de nodos y nombres: 412.802 B (1.000), 3.495.581 B (10.000) y 29.965.216 B (100.000). Medianas de RSS base → pico con UI: 7,61 → 7,88 MiB (1.000), 9,80 → 13,84 MiB (10.000), 32,54 → 63,93 MiB (100.000), con incrementos respectivos de 0,27, 4,04 y 31,39 MiB. El pico incluye render/UI y no se atribuye solo al índice. Tabla reproducible en `benchmarks/phase52-memory-windows.csv` y script `scripts/phase52-memory-bench.ps1`.
- `cargo fmt --all -- --check`, Clippy con `-D warnings`, `cargo test --workspace --all-targets --locked` y compilación release con dependencias bloqueadas se completaron correctamente para el cierre. Windows no compila ni valida el backend Linux/ARM64. La navegación con Smart en XF40H, el uso de memoria del dispositivo y la comprobación del workflow Experimental ROCKNIX ARM64 siguen pendientes.
- RetroTree sube de `0.1.0-alpha.3` a `0.1.0-alpha.4`. Manager conserva `0.1.0-alpha.1`. No se hizo push ni se publicó un release.

Estado: fase 4 validada inicialmente en XF40H con AURKNIX. Fase 4.1 pendiente de validación física. Fases 2 y 3 cerradas provisionalmente. La validación visual manual de Windows sigue pendiente.

### Validación física inicial de fase 4

- El usuario probó satisfactoriamente la compilación experimental en XF40H con AURKNIX, derivado de ROCKNIX. ARM64, Cortex-A35, glibc 2.40, SDL2 2.32.10 y pantalla 720×720. El mando navegó correctamente y la interfaz respondió durante el escaneo.
- VmRSS 60.284 KiB, VmHWM 63.596 KiB, VmSwap 0 y caché 4,0 MiB. Carga tras reinicio 596 ms, actualización incremental 2.489 ms y apertura desde Tools de unos 2–3 s. El escaneo inicial superó 99 s sin duración final registrada.
- Se confirmó persistencia tras reiniciar. La detección exhaustiva de cambios externos sigue pendiente. El autostart probado restaura el lanzador después de la sincronización de módulos en ese firmware.
- La fase 4.1 requerirá nueva validación física.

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
- [x] Fase 4: Treemap/UI funcional en Windows, cierre provisional autorizado. Validación física y optimización en ROCKNIX pendientes.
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
| Squarified Treemap, profundidad inicial 2 y Otros virtual | Acordada para fase 4 |
| Caché binaria propia con diario y límites | Aceptada provisionalmente en fase 3 |
| Fuente DejaVu Sans con fontdue | Implementación de fase 4 pendiente de revisión |
| Mapa de botones, pestañas y profundidad | Acordados; validación visual pendiente |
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
Revisar la fase 4 y ejecutar benchmarks/phase4-manual.md cuando haya acceso al equipo. Mantener pendientes las validaciones manuales anteriores.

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

### Fase 4 — entrega para revisión

- El usuario autorizó el inicio. La fase permanece abierta hasta su aprobación. El mapa Squarified usa píxeles enteros, referencias reales y agrupaciones virtuales. Profundidad inicial 2 y límite 6.
- Interfaz SDL2 con Mapa, Lista y Unidades, navegación digital, marcas, menús y estado de la caché. Los trabajos de disco se ejecutan en el trabajador. Los nombres nativos conservan su identidad.
- Se evaluaron streemap y SDL_ttf. Se eligieron geometría propia y fontdue con DejaVu Sans. Decisiones y límites en ARCHITECTURE.md, UI_SPEC.md y THIRD_PARTY_NOTICES.md.
- Windows x64, Rust/Cargo 1.97.1. `cargo fmt --all -- --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` (47 pruebas), `cargo build` y `cargo build --release` aprobados.
- Smoke SDL2 con raíz temporal, acciones de navegación, selección, cancelación y cuatro resoluciones. Capturas reales en benchmarks/screenshots/. Series release de tres iteraciones por tamaño y resolución en benchmarks/phase4-windows.md y sus CSV.
- Para 100.000 archivos, el mapa jerárquico inicial registró aproximadamente 0,32 ms de mediana. El caso plano requirió aproximadamente 4,2 ms. El proceso SDL superó el objetivo preliminar de RAM. Revisar el coste de SDL/fuentes y medir ARM64 antes de fijar presupuestos.
- La validación visual manual, el mando físico, Linux, ARM64, ROCKNIX, FAT/exFAT y cortes eléctricos reales siguen pendientes. Las capturas automáticas no constituyen aprobación manual.
- Guía en benchmarks/phase4-manual.md. El registro anterior al cierre se conserva como referencia. No se implementaron borrado, monitorización permanente ni compresión.

### Cierre provisional de fase 4

- El usuario confirma pantalla 720×720, Wayland/Sway y mando retrogame_joypad con mapeos SDL2 en XF40H. Los índices raw documentados son específicos del dispositivo y no se usan como mapa universal.
- Se usan los eventos normalizados GameController. Los gatillos se activan a 16.000 y se liberan a 12.000, por dispositivo, evitando repeticiones por fluctuación. Los eventos raw se aceptan solo para mandos sin mapeo SDL.
- Pruebas Windows repetidas de formato, Clippy, 48 tests y builds debug/release. Se posponen el refinamiento visual y la optimización adicional de RAM hasta disponer de mediciones en la consola.
- La ejecución de la aplicación, el mando físico, el rendimiento y la validación de almacenamiento en ROCKNIX siguen pendientes. La validación visual manual de Windows sigue pendiente.

### Adelanto experimental de fase 6

- Commit de cierre de fase 4: `27b49f94e82f4c0a9f22b7810beb8c2c1075ab25`. El commit anterior `d4eee33` contiene la licencia GPL. No se hizo push ni se publicó el repositorio.
- Se separó el enlace SDL2 estático de Windows del enlace dinámico Linux mediante pkg-config. El flujo manual ARM64 verifica ELF, intérprete, dependencias, glibc y símbolos SDL frente a 2.32.10. Prepara un artefacto con fuentes y avisos.
- El lanzador carga el perfil de ROCKNIX, conserva el entorno SDL/Wayland y solicita pantalla completa mediante SDL. Se verificó el comportamiento de set_kill y de la carga de la base SDL en código público. No se encontró una firma estable para sway_fullscreen.
- La raíz explícita admite el enlace inicial de /roms. Se deduplican raíces equivalentes, se conservan las raíces distintas y se protege el acceso a rutas del sistema. La identidad persistente Linux requiere UUID verificable y se conserva como dato opaco.
- Windows x64 pasó fmt, Clippy, 49 pruebas y builds debug/release con Cargo.lock. Se probó el empaquetador localmente con un ejecutable Windows de prueba. La configuración de features se comprobó con cargo tree para Windows y AArch64 Linux.
- La revisión de patrones del historial y los archivos de trabajo no encontró claves ni rutas personales. El historial contiene una identidad de correo GitHub noreply. Las capturas no contienen metadatos PNG adicionales. La revisión automática tiene límites y no sustituye una revisión humana antes de publicar.
- El ejecutable ARM64 y su informe ELF todavía no se han generado. El flujo requiere que el usuario autorice la publicación y lo ejecute en GitHub. No se ha validado la compilación Linux, el mando físico, Wayland, exFAT ni el rendimiento en la XF40H. La estabilidad de identidad exFAT entre reinicios sigue pendiente.
- Instrucciones y lista de validación en docs/ROCKNIX.md. No se implementó fase 5 ni ninguna operación destructiva.

### Corrección de CI ARM64

- El benchmark devuelve las tres métricas de memoria desde el `match`. Se conservan el orden de las lecturas y los escenarios.
- Clippy puede incorporar nuevos avisos o ampliar su detección entre versiones. El fallo reportado corresponde a `needless_late_init`. Se fija Rust 1.97.1, la versión local comprobada, para desarrollo y CI. Las actualizaciones se validarán explícitamente.
- Checkout v6.0.3 y upload-artifact v6.0.0 utilizan Node 24. Ambos quedan fijados por SHA.
- En Windows se ejecutaron fmt, Clippy con advertencias como errores, 49 pruebas y build release. La ejecución ARM64 posterior al cambio sigue pendiente.

### Fase 4.1 — entrega para revisión

- El usuario comunicó una ejecución satisfactoria de la versión anterior en XF40H con AURKNIX. Se confirmó la persistencia de caché entre reinicios. El escaneo inicial superó 99 s sin duración final registrada y la detección exhaustiva de cambios externos sigue pendiente. Las mediciones de memoria y tiempos se conservan en docs/ROCKNIX.md y docs/rocknix_esp.md.
- Se documentó la restauración del lanzador mediante 090-retrotree tras la sincronización de módulos, validada en ese firmware. El paquete incluye el script y las guías en ambos idiomas.
- Se incorporó el atlas de Material Symbols Rounded con fuentes SVG y licencia fijadas. Tras evaluar 12, 16, 20, 24 y 32 px, el recurso integrado conserva 12 y 16 px para las dimensiones actuales. La regeneración se documenta en docs/ICON_ATLAS.md.
- La interfaz muestra iconos y botones gráficos, recorta texto, ofrece métricas lógica, física y diferencia absoluta y mantiene los estados de caché. No se modificó el formato de caché ni el escáner.
- Windows x64 pasó fmt, Clippy con advertencias como errores, 52 pruebas y build release con Cargo.lock. Las mediciones y capturas SDL se encuentran en benchmarks/phase41-windows.md.
- La fase 4.1 queda pendiente de validación física en XF40H. El rendimiento y la memoria de las versiones nuevas no se han medido en la consola. No se inició fase 5.

### Fase 4.1 — correcciones BUG-01 y BUG-02

- El usuario detectó ambos problemas durante pruebas físicas en XF40H. El diálogo calculaba su altura a partir de las líneas restantes tras aplicar el desplazamiento. Ahora el área se calcula con el contenido completo, el desplazamiento se limita a las filas disponibles y el título y las instrucciones permanecen visibles.
- La navegación incluía bloques descendientes, retorno al padre mediante cruceta y saltos circulares. Ahora solo participan los bloques raíz de la ubicación y los grupos virtuales equivalentes, sin duplicados ni saltos circulares. A y B controlan entrada y retorno, y L2/R2 conservan la profundidad exclusivamente visual.
- Se resuelve la escena antes de cada acción pendiente cuando cambia la ubicación o profundidad. Cambiar de Mapa a Lista ya no expande automáticamente Otros.
- Las pruebas cubren diálogos con y sin desbordamiento, límites y redimensionado, consumo exclusivo de acciones, rectángulos anidados, candidatos duplicados, foco, retorno y grupos virtuales. Se simularon pulsaciones repetidas mediante el mapeo de botones SDL.
- Windows pasó fmt, Clippy con advertencias como errores, 56 pruebas, builds debug/release y smoke SDL en cuatro resoluciones. La repetición física de estos dos casos en XF40H queda pendiente. No se implementaron operaciones destructivas.

### 2026-12-23 — RetroTree Manager, avance parcial

- Se añadieron el target independiente, gráficos compartidos, interfaz SDL2, proveedores simulados, contratos de paquetes/red/instalación, planificación y coordinación transaccional abstracta.
- Se integraron semver 1.0.28, sha2 0.10.9 y flate2 1.1.10 desde la caché local. El diagnóstico de resolución y las dependencias pendientes están en docs/MANAGER.md.
- Windows x64, Rust 1.97.1. Aprobados cargo fmt --all -- --check, cargo clippy --offline --locked --workspace --all-targets -- -D warnings, cargo test --offline --locked --workspace (72 pruebas) y cargo build --offline --locked --workspace --release.
- Smoke SDL con driver dummy en 320×240, 640×480, 720×720 y 1280×720, todos con salida 0. Ambos --version funcionan sin SDL.
- Ejecutables release Windows de 4.590.592 B (analizador) y 4.085.248 B (gestor). Una muestra del gestor demo con SDL dummy registró 85.278.720 B de working set y 118.947.840 B de pico. No representa consumo en ROCKNIX.
- Cargo fetch falló al conectar con index.crates.io:443. Las pruebas individuales y sus errores se documentan en docs/MANAGER.md. Se preparó un workflow manual de resolución que aún no se ha ejecutado.
- M1 y M2 siguen incompletas. Faltan adaptadores de TAR/JSON e instalación persistente, recuperación, integración de red y empaquetado. No hay ZIP offline instalable ni validación ARM64/ROCKNIX. No se hizo push ni se inició fase 5.

### 2026-12-23 — Manager M1/M2, implementación pendiente de validación ARM64

- Se confirmó la resolución local y el uso de la caché privada excluida de Git. El análisis de Cargo.lock no encontró versiones anteriores de crates del registro eliminadas. Se documentaron las licencias transitivas en docs/MANAGER-LICENSES.md.
- Se implementaron lectura TAR.GZ acotada, validación JSON/SemVer/SHA-256, planificación, diario y recuperación, adaptador Linux relativo a descriptores, preferencias y proveedor HTTPS de GitHub Releases. El gestor mantiene la separación entre proveedores y conserva caché y configuración del analizador.
- Windows x64 con Rust 1.97.1 pasó cargo check offline/locked, fmt, Clippy con advertencias como errores y 79 pruebas de workspace. Build release y smoke SDL dummy en 320x240, 640x480, 720x720 y 1280x720 aprobados antes del último ajuste de validación de TAR y controles digitales.
- Se probaron ambos empaquetadores con datos ELF sintéticos temporales. El ZIP sintético no es instalable. El flujo ARM64 prepara ZIP offline/online, TAR.GZ, checksums e informe ABI.
- El adaptador Linux todavía no se ha compilado ni probado. Faltan validación de red real, permisos, recuperación e instalación en XF40H. No se generó un ZIP ARM64 instalable. M1 y M2 siguen abiertos. Sin push, publicación ni fase 5. Véase docs/MANAGER.md.

### 2026-12-23 — Gestión de paquetes locales

- Se auditó el inventario existente y se añadió gestión gráfica de paquetes, registro explícito de copias externas, eliminación confirmada y selección de versiones anteriores.
- Las descargas reutilizan copias verificadas y usan temporales registrados. La limpieza manual solo considera temporales de más de 24 horas. Un bloqueo protege las operaciones activas y la recuperación pendiente impide eliminar paquetes.
- Se añadieron las cuatro políticas de conservación. El valor predeterminado conserva las dos versiones válidas más recientes. La limpieza automática sigue a una transacción exitosa.
- Windows x64 pasó fmt, check, Clippy, 86 pruebas offline y build release. El smoke SDL dummy pasó en 320x240, 640x480, 720x720 y 1280x720. La eliminación en Windows se mantiene deshabilitada fuera de fixtures.
- Se comprobó el empaquetador con ELF sintéticos, incluidos ZIP offline/online, TAR.GZ independiente, registro y SHA256SUMS. El workflow adjunta también el TAR.GZ independiente con su checksum.
- Linux ARM64 y XF40H siguen pendientes de compilación y validación real. No se ejecutó GitHub Actions, no se publicó ni se inició fase 5 o PortMaster. Véase docs/MANAGER.md.

- La escritura del índice Git fue denegada por el entorno y la solicitud de permisos ampliados fue rechazada por su política. No se creó el commit. Se preparó target/prepare-manager-commit.ps1 para crear el commit desde PowerShell local, preservando los cambios previos del analizador.

### 2026-12-23 — Auditoría de commits aislados

- Se reconstruyeron copias temporales desde HEAD sin modificar el índice Git. La selección de prepare-manager-commit.ps1 pasó check, test y Clippy offline en Windows. Excluye las correcciones de navegación de fase 4.1.
- La fase 4.1 aislada con src/browser.rs, src/gui/mod.rs, src/gui/render.rs, src/lib.rs y UI_SPEC.md pasó fmt, check, Clippy y 56 pruebas. La combinación completa también pasó check, Clippy y pruebas.
- La comprobación cruzada ARM64 falló con E0463 por ausencia de core para aarch64-unknown-linux-gnu. Solo está instalado el target Windows MSVC. No se descargaron herramientas ni se ejecutó GitHub Actions.
- Se recomienda registrar primero fase 4.1 junto con la integración del renderizador compartido y después el Manager con sus manifiestos, empaquetado y workflows. El script anterior mezcla fases y debe sustituirse antes de usar -Commit. No se hizo commit, push ni publicación.

### 2026-12-23 — Preparación de dos commits locales

- Se sustituyó target/prepare-manager-commit.ps1 por un script con vista previa, selección explícita, comprobación del índice y confirmación individual. PROGRESS.md se incluye en el segundo commit.
- La vista previa pasó en el repositorio de trabajo. Se verificó la creación de ambos commits en un repositorio temporal de prueba con la misma configuración core.autocrlf. El índice y el historial del repositorio de trabajo permanecieron intactos.
- No se hizo push, se crearon etiquetas ni se publicaron releases. ARM64 queda para el workflow nativo de GitHub Actions.

### 2026-12-23 — Corrección de Clippy en plataforma Linux

- `manager/src/platform.rs` limita la importación de contratos a plataformas no Linux. En Linux, `platform::linux` mantiene sus propias importaciones, usadas por el adaptador basado en descriptores.
- Se revisaron los imports y `cfg` de los módulos Linux del Manager. No se encontró otro import global de plataforma Linux sin uso en Windows.
- Windows con `CARGO_HOME=.cargo-home`: `cargo fmt --all -- --check`, `cargo clippy --offline --locked --workspace --all-targets -- -D warnings` y `cargo test --offline --locked --workspace` pasaron. Se ejecutaron 86 pruebas.
- La compilación Clippy nativa ARM64 debe repetirse en el workflow Experimental ROCKNIX ARM64. No se ha iniciado fase 5.

### 2026-12-23 — Primera validación física del Manager

- El usuario informó que el ZIP experimental ARM64 inicia desde Ports a 720 × 720 y reconoce aarch64 y Manager 0.1.0-alpha.1. No se probó la instalación mediante el Manager y la instalación manual existente permaneció intacta.
- El firmware reporta `OS_NAME="ROCKNIX"` y `OS_BUILD="rocknix"`, sin `ID` ni `/etc/rocknix-release`. El detector anterior solo aceptaba líneas exactas `ID=rocknix` o `ID=aurknix`, así que `Disk::open` rechazaba el firmware antes de inspeccionar los archivos instalados. El mensaje de ausencia procedía del estado inicial tras fallar `inspect`, no de la falta de recibo.
- Se amplió la detección a `ID`, `NAME`, `OS_NAME` y `OS_BUILD`, con valores entre comillas, comparación sin distinguir mayúsculas y sin evaluar código. La validación de arquitectura y capacidades de escritura continúa separada.
- Se añadieron estados diferenciados para ausencia, instalación manual de versión desconocida, instalación administrada, instalación incompleta, estado indeterminado y recuperación pendiente. La versión manual no se deduce del paquete disponible. La migración conserva caché/preferencias, muestra los destinos transaccionales y bloquea archivos ajenos o modificados.
- La pantalla informa red deshabilitada o conectividad aún no comprobada. Solo una consulta de versiones iniciada por el usuario activa los estados de consulta, conexión disponible o error. No hay sondeo en segundo plano.
- Fixture de `/etc/os-release` real y pruebas de identificadores estándar/alternativos, derivado, firmware desconocido, entradas que parecen código, clasificación de instalación manual/administrada/incompleta, objetivos de migración y estados de conectividad añadidos.
- Windows con `CARGO_HOME=.cargo-home`: `cargo fmt --all -- --check`, `cargo check --offline --locked --workspace`, `cargo clippy --offline --locked --workspace --all-targets -- -D warnings`, `cargo test --offline --locked --workspace` (91 pruebas) y `cargo build --offline --locked --workspace --release` pasaron.
- Solo está instalado `x86_64-pc-windows-msvc`; no se descargó el target ARM64. El workflow Experimental ROCKNIX ARM64 debe repetir Clippy y las pruebas condicionales de Linux.
- Validar de nuevo en ARM64 el reconocimiento del firmware, la detección manual y la vista previa de migración antes de probar cualquier instalación. M1/M2 siguen abiertas. Sin push, releases ni fase 5.

### Regresión de navegación y paquetes locales en XF40H — 2026-12-23

- La primera prueba física del Manager confirmó el D-Pad y la detección del paquete Alpha, pero el stick izquierdo no generaba navegación. Se añadió entrada digital desde los ejes normalizados LeftX/LeftY de SDL GameController. Se aplican activación 16.000 y liberación 12.000, sin índices específicos del dispositivo ni acciones para stick derecho.
- El estado combinado de D-Pad y stick evita repetir una dirección cuando ambas fuentes coinciden. Sin stick, las consolas siguen usando únicamente eventos de botones.
- La opción de limpieza se denomina «Limpiar descargas incompletas». El inventario ya verifica cada paquete antes de habilitar su uso y muestra el resultado; la documentación ahora diferencia detección de validación completa.
- La limpieza revisada opera solo sobre temporales de descarga con marcador propio válido y antigüedad mínima de 24 horas. No incluye paquetes completos ni archivos del analizador.
- Windows, Cargo 1.97.1: Clippy offline/locked pasó con `-D warnings`; cargo test offline/locked pasó con 90 pruebas. `cargo fmt --all -- --check` detectó formato pendiente en cambios existentes de `manager/src/platform/firmware.rs` y `manager/src/platform/linux.rs`, además del archivo de entrada modificado. Se formateó únicamente `manager/src/main.rs` para preservar los cambios locales de plataforma.
- Pendiente: repetir prueba física de navegación en XF40H y validar allí la limpieza de temporales con datos de prueba.

### Corrección de migración manual tras segunda prueba XF40H — 2026-12-23

- La alerta genérica al reinstalar se debía a que el detector exigía coincidencia byte a byte solo con el autostart de 210 bytes. Los bytes reales suministrados para la instalación manual miden 211: tienen exactamente un LF extra tras `#!/bin/sh`; no es un LF al final. El resto coincide con la plantilla actual. Se añadió esa variante exacta como fixture histórica y como único segundo patrón reconocido.
- Los bytes del lanzador `retrotree/RetroTree.sh` de 683 bytes compartidos desde la XF40H coinciden con la plantilla actual. El lanzador de módulos se reconoce solo si falta o si es idéntico a ese lanzador. No se usa coincidencia por tamaño.
- El estado manual ahora ofrece explícitamente «Migrar instalación manual». La planificación solo permite los destinos fijos reconocidos y rechaza conflictos ajenos/modificados con rutas y motivo; no se relajan las protecciones de recibo, hashes, enlaces, raíz ni montaje.
- La vista previa enumera operación, estado, versiones, rutas sustituidas/retiradas, conflictos, respaldos, conservación de caché/preferencias y consecuencia. El texto se envuelve y desplaza con D-Pad, manteniendo los controles visibles.
- Windows, `CARGO_HOME=.cargo-home`: `cargo fmt --all -- --check`, `cargo clippy --offline --locked --workspace --all-targets -- -D warnings`, `cargo test --offline --locked --workspace` (94 pruebas) y `cargo build --offline --locked --workspace --release` pasaron. La validación de este cambio en Linux ARM64/XF40H sigue pendiente. No se hizo push ni se publicó una release.

### Desinstalación con conservación opcional de datos — XF40H/AURKNIX

- Resultados físicos comunicados por el usuario: migración manual, caché conservada, persistencia en Tools tras reinicio, versión detectada, stick izquierdo, reinstalación de la misma versión, reparación de lanzador faltante, limpieza con cero residuos y desinstalación conservando una caché de 4 MiB.
- La prueba reveló que la UI no permitía elegir el destino de los datos. Se añadió **Desinstalar…**: la opción predeterminada conserva caché/preferencias; la segunda elimina los componentes administrados y los archivos de caché reconocidos, con vista previa de rutas/tamaños y confirmación final adicional.
- El borrado de caché está acotado a nombres exactos `rt-<16 hex>.rtc` y `.lock` dentro de `retrotree/cache`; enlaces, nombres o tipos inesperados bloquean la operación. Se conserva el directorio padre, preferencias del Manager y paquetes locales. No existe un archivo de preferencias independiente del analizador en esta versión.
- Los destinos se registran individualmente en el diario y los respaldos transaccionales se limpian después de confirmar o recuperar. Se añadieron pruebas para ambos modos, cancelación, protección de archivos ajenos, rollback por fallo y limpieza de respaldos.
- Windows offline con `CARGO_HOME=.cargo-home`: `cargo fmt --all -- --check`, `cargo clippy --offline --locked --workspace --all-targets -- -D warnings`, `cargo test --offline --locked --workspace` (100 pruebas) y `cargo build --offline --locked --workspace --release` pasaron. El target ARM64 Linux no está instalado en Windows; este adaptador Linux y la verificación física de las dos modalidades siguen pendientes. No push, releases ni fase 5.

### M1.1 — glifos de mando de RetroTree

- El usuario confirma completadas las doce comprobaciones funcionales de M1 en XF40H/AURKNIX. Resultados físicos informados: migración manual, caché conservada, persistencia en Tools tras reinicio, versión detectada, stick izquierdo, reinstalación de la misma versión, reparación de lanzador ausente, limpieza con cero residuos y desinstalación conservando caché de 4 MiB. Se registran 12/12 como comprobaciones funcionales completadas; no se inventan nombres para los otros casos no desglosados aquí.
- Siguen pendientes la recuperación ante interrupciones y la eliminación efectiva de descargas incompletas.
- En la herramienta RetroTree, `Text::button` rasterizaba el círculo con radio entero e intervalo inclusivo asimétrico y dibujaba la letra en una caja desplazada. Se corrigió el centrado del contorno rasterizado con métricas reales de fontdue, el diámetro cuadrado uniforme y cobertura suavizada del borde. El pie centra las etiquetas dentro de sus glifos y coloca las descripciones inmediatamente después, con el ancho de tecla basado en sus métricas. Tras ver demasiado espacio al centrar también las descripciones, se devolvieron estas a alineación izquierda dentro del espacio restante; el texto largo sigue ajustándose al ancho. Se modificó el renderer de RetroTree sin duplicar código ni cambiar el layout del Manager.
- Smoke SDL Windows con renderizador software: capturas antes en `target/m11-before` y después en `target/m11-after`; resoluciones 320×240, 640×480, 720×720 y 1280×720. La captura 720×720 es la comparación principal. Son capturas sintéticas de la herramienta, no hardware XF40H. D3D11 falló al capturar 720×720 (`OMGetRenderTargets failed`), por lo que se usó SDL software. En la última ejecución, el promedio de frame fue 4,45 / 5,98 / 5,99 / 6,82 ms en esas resoluciones, respectivamente; el smoke mantuvo ~58 FPS.
- Verificación Windows offline con `CARGO_HOME=.cargo-home`: `cargo fmt --all -- --check`, `cargo clippy --offline --locked --workspace --all-targets -- -D warnings`, `cargo test --offline --locked --workspace` (104 pruebas, todas pasaron) y `cargo build --offline --locked --workspace --release` pasaron. Se añadió `controller_button_bounds_are_square_and_centered`.
- No se implementó internacionalización. La validación física del aspecto corregido en XF40H sigue pendiente.

### Claridad de la acción de verificación — 2026-12-23

- La acción del menú Start y la especificación ahora dicen «Reescanear directorio». El texto explica que incluye los subdirectorios para distinguirla de la verificación del listado inmediato y del escaneo completo.
- Se actualizaron las instrucciones del fixture manual de fase 3. No se modificó la operación subyacente.

### Fase 5 — implementación lista para cierre provisional

- Se añadió eliminación individual o múltiple desde el menú contextual Y. La selección se normaliza para no repetir descendientes de un directorio marcado; «Otros» y la raíz no son borrables. La confirmación muestra rutas, recuento, estimaciones lógicas/asignadas y carácter permanente.
- En Linux, la operación usa descriptores, `openat2` restringido a la raíz/volumen y `unlinkat`; compara tipo, identidad y tiempo observado. No sigue enlaces ni cruza montajes. La operación se detiene ante enlaces, archivos especiales, discrepancias, permisos o cancelación. En Windows permanece deshabilitada.
- Las eliminaciones se ejecutan fuera del hilo SDL con progreso y errores por elemento. Después de éxito parcial o cancelación, se reconcilian los directorios padre mediante el sistema incremental, se persiste la caché y se actualizan capacidad y foco. Si falla, la rama se marca desactualizada. La opción Y «Actualizar directorio» reutiliza el escáner recursivo sin reindexar todo el volumen.
- Añadidas pruebas para normalización padre/hijo, caché e identidad persistida, ramas desactualizadas y actualización localizada. El backend Linux incluye fixtures para borrado de árbol, identidad modificada, enlace simbólico, límites simulados, cancelación y resultados parciales. Esas pruebas Linux no se pueden compilar/ejecutar en este Windows porque solo está instalado `x86_64-pc-windows-msvc`.
- Medición en Windows con un fixture temporal de seis directorios y 1.200 archivos: actualización recursiva localizada observó 203 entradas y tuvo mediana 46.684 µs; apertura completa observó 1.209 entradas y tuvo mediana 118.257 µs en tres ejecuciones. Resultado de esta máquina, no promesa de rendimiento de microSD. Detalles en `benchmarks/phase5-local-windows.md`.
- Limitación conocida: la comprobación del nombre e identidad inmediatamente antes de `unlinkat` reduce el riesgo de sustitución concurrente, pero no elimina la ventana atómica entre comprobación y borrado. No se afirma protección absoluta frente a un proceso externo adversarial. Requiere revisión adicional antes de declarar garantías completas de carrera.
- Windows con `CARGO_HOME=.cargo-home`: `cargo fmt --all -- --check`, `cargo clippy --offline --locked --workspace --all-targets -- -D warnings`, `cargo test --offline --locked --workspace -- --nocapture` (111 pruebas) y `cargo build --offline --locked --workspace --release` pasaron.
- Se ejecutó un smoke offline de `scripts/package-manager.py` con fixtures ELF AArch64 temporales. El ZIP offline contiene el TAR de la versión Cargo actual (`0.1.0-alpha.1`) y el payload exacto del analizador entregado al empaquetador. El workflow proporciona en ese argumento el binario release ARM64 generado desde este código.
- Estado: implementación registrada para cierre provisional; pendiente validación Linux/ARM64 y en hardware real. Quedan por revisar allí la ventana de carrera entre revalidación y `unlinkat` y la ejecución solo dentro de una carpeta temporal de la XF40H. Sin push ni publicación.

### Validación Linux del backend de fase 5

- Las pruebas Linux pasaron los callbacks de `Vec::push` como métodos y el compilador de ARM64 reportó E0615. Se sustituyeron por clausuras explícitas que satisfacen `FnMut(DeleteProgress)`.
- Añadido al workflow Experimental ROCKNIX ARM64 un job Linux x86_64 independiente que ejecuta fmt, `cargo check`, Clippy con `-D warnings` y las pruebas del workspace. El job ARM64 de compilación, ABI y empaquetado permanece intacto.
- Revisión estática contra rustix 1.1.6 de Cargo.lock: `st_mtime_nsec` es `c_ulong`, de 64 bits en ARM64 y de 32 bits en ARM32. La conversión emplea `widen_unsigned`, sin reducción de rango, y conserva la aritmética temporal comprobada.
- En Windows, formato, Clippy, 111 pruebas y release offline/locked pasaron. No se pudo compilar ni ejecutar la cfg Linux localmente porque solo está instalado `x86_64-pc-windows-msvc`; la comprobación efectiva queda delegada al nuevo job Linux y al workflow ARM64.

### CI multiplataforma de código

- Añadido `.github/workflows/code-validation.yml`, activado por push, pull request y despacho manual. Se ejecuta solo en Ubuntu Linux x86_64, cachea Cargo según lockfile/toolchain y usa SDL2 del sistema. Windows se valida localmente cuando corresponda.
- El job ejecuta fmt, Clippy bloqueado sobre todos los targets y todas las pruebas. No incluye un `cargo check` duplicado, porque Clippy compila ya esos mismos targets. El workflow no empaqueta ni publica.
- `rocknix-arm64.yml` permanece sin cambios. Conserva la compilación ARM64, las pruebas nativas, comprobación ABI y generación de distribuciones.

### Orden de pruebas del backend de almacenamiento Linux

- El workflow ARM64 detectó `clippy::items_after_test_module` porque `LinuxDirectory` y su implementación estaban después de `mod tests`. Se trasladó el bloque de pruebas íntegro al final de `src/storage/linux.rs`, sin cambiar pruebas, imports, atributos ni lógica de producción.
- Se revisaron los módulos de pruebas en los archivos modificados durante fase 5. No se encontró otro bloque de pruebas seguido por elementos de producción; `browser.rs` solo tiene módulos de prueba consecutivos.
- Windows pasó fmt, Clippy con `-D warnings` y `cargo test --workspace --all-targets --locked` (111 pruebas), todo offline. El target instalado sigue siendo solo `x86_64-pc-windows-msvc`, por lo que las pruebas bajo `cfg(target_os = "linux")` requieren el workflow Linux/ARM64.

### Compilación de desinstalación del Manager en Linux

- `backups` ahora tiene el tipo explícito `Vec<String>` y las rutas de componentes se convierten a `String` al crearlas; los consumidores solo las leen para la vista previa. Se eliminó el punto y coma que hacía divergir el tipo de la rama de instalación del cálculo saturado de espacio.
- La auditoría revisó la selección y validación de archivos de caché, conservación de preferencias/paquetes, rutas de respaldo, revisión de espacio y recuperación journalizada. No se identificó otro cambio funcional necesario. El módulo Linux de prueba de nombres exactos quedó al final del archivo.
- Windows pasó fmt, Clippy con `-D warnings`, 111 pruebas y release, con dependencias offline/locked. Este host no puede compilar `manager/src/platform/linux.rs`; solo tiene `x86_64-pc-windows-msvc`. La compilación específica Linux/ARM64 queda pendiente del workflow.

### Clippy de vista previa Linux del Manager

- Se combinaron las condiciones de la línea que emitía «ninguno» mediante `removed.is_empty() && cache.is_empty() && !cache_directory`, conservando el mismo caso de salida.
- Se revisaron las demás condiciones anidadas del backend. Las que tienen trabajo adicional dentro de la rama, retornos distintos o una operación que requiere la condición exterior no se pueden combinar sin reestructurar su flujo; no se detectó otro caso equivalente.
- Validaciones locales Windows: fmt, Clippy, 111 pruebas y release, offline/locked. El código `cfg(target_os = "linux")` sigue pendiente de compilación Linux en CI.

### Fase 5.1 — Smart incremental, navegación, presentación y versión alpha.2

- Se añadió una verificación de inicio al modo Smart que entrega primero el snapshot de caché a la interfaz y luego consulta la raíz en un worker. Las ramas sin diferencias observables no se recorren ni escriben la caché. Los directorios existentes con metadatos diferentes se verifican superficialmente y los nuevos se indexan recursivamente. Se mantienen los límites de raíz, enlaces y montajes del StorageAdapter. Manual no inicia la tarea automática.
- El menú contextual ahora distingue «Actualizar superficialmente» de «Reescanear directorio». El escaneo completo continúa disponible por separado. El menú de modo indica el modo activo en celeste y los otros en verde, conservando un estilo separado para foco.
- Se comparte `controller::NavigationEdges` entre RetroTree y Manager. RetroTree ahora consume LeftX/LeftY. La activación usa 50 %, liberación 30 %, selección de eje dominante, deduplicación entre D-Pad y stick izquierdo y repetición 350/120 ms. No se usan eventos del stick derecho.
- El treemap diferencia texto principal blanco y descendientes #C9CFD4 relativo al directorio visible. La última línea de detalle colorea el nombre enfocado verde o amarillo si además está marcado. No se modificó el color de foco ni el estilo de agrupaciones virtuales.
- RetroTree cambia de `0.1.0-alpha.1` a `0.1.0-alpha.2`; Manager continúa en `0.1.0-alpha.1`. Cargo.lock quedó actualizado. El script de distribución obtiene versiones desde cada manifiesto. El test cubre el orden SemVer de actualización alpha.1 → alpha.2 y el workflow ARM64 comprobará archivo, manifest, checksum e inclusión en ZIP offline.
- Agregadas pruebas de Smart sin cambios (sin escritura), rama vacía que recibe contenido, indexación recursiva de una carpeta nueva, propagación de tamaño, operación Manager alpha.1 → alpha.2 y navegación compartida. El worker informa directorios, entradas, tiempo y bytes escritos para medir la verificación real.
- Windows local: fmt, `cargo check --offline --locked --workspace`, Clippy con `--all-targets -- -D warnings`, `cargo test --offline --locked --workspace --all-targets` (116 pruebas) y `cargo build --offline --locked --workspace --release` pasaron. `--version` imprimió `retrotree 0.1.0-alpha.2` y `retrotree-manager 0.1.0-alpha.1`. CMake se resolvió mediante su ruta local; no se descargaron dependencias.
- El smoke UI release en fixtures temporales pasó a 320×240, 640×480, 720×720 y 1280×720 con renderizador software. Las capturas se guardaron solo bajo `target/` ignorado. Media de render medida localmente: 1,32 / 2,26 / 2,43 / 2,78 ms por frame y cerca de 59 FPS limitado, VmRSS/VmHWM reportados en 64.180.224 bytes. Son datos de este Windows, no una medición ARM64. Se inspeccionaron capturas de 320×240, 720×720 y 1280×720, incluida la versión completa y la ruta coloreada.
- No se generó el tarball ARM64 ni los ZIP finales en este Windows, porque solo está instalado el target `x86_64-pc-windows-msvc`. El workflow nativo ahora valida y genera `retrotree-v0.1.0-alpha.2-rocknix-arm64.tar.gz`, su checksum y los ZIP de Manager, incluido el paquete alpha.2 offline. No se afirma que esos artefactos existan hasta ejecutar el workflow.
- Pendiente: ejecución del workflow ARM64 para generar y verificar el tarball y los ZIP offline, y prueba física de actualización desde Manager alpha.1. La verificación Smart acepta que cambios profundos sin metadatos detectables en su padre pasen inadvertidos. Sin push, releases ni tags.

### Regresión del menú contextual Y — icono de eliminación

- La XF40H reprodujo el cierre al abrir Y con `Icono desconocido: delete`. La auditoría confirmó que `Command::Delete` referenciaba un identificador ausente de `atlas.rs`; el resto de identificadores declarados por la interfaz también se contrastaron con el atlas.
- Se incorporó el Material Symbol Rounded `delete.svg` y se regeneraron `atlas.alpha` y `atlas.rs` mediante el pipeline existente (resvg 0.45.1 y Pillow 12.3.0). Se mantienen los tamaños 12/16 px y el aviso Apache-2.0 descrito en `docs/ICON_ATLAS.md`.
- Los identificadores usados por RetroTree ahora son un conjunto tipado y una prueba comprueba que cada uno esté en el atlas. La prueba de apertura del menú Y valida que todas sus acciones tengan icono disponible para dibujar. Para una entrada decorativa inesperada, el renderer dibuja un contorno de respaldo y registra el identificador una sola vez; los fallos SDL reales siguen propagándose. Manager no usa este atlas compartido ni declara referencias a sus iconos.
- Windows offline: `cargo fmt --all -- --check`, `cargo clippy --offline --locked --workspace --all-targets -- -D warnings` y `cargo test --offline --locked --workspace --all-targets` pasaron (118 pruebas). Se regeneró el atlas por segunda vez y el diff quedó limpio. La prueba en pantalla XF40H y la compilación ARM64 siguen pendientes. Esta corrección está integrada en el trabajo de fase 5.1 y RetroTree 0.1.0-alpha.2; Manager conserva 0.1.0-alpha.1. Sin push ni publicación de release.

### Incidencia urgente de selección múltiple — investigación y corrección inicial

- Auditoría del flujo: en SDL2 0.38.0, `Button::Back` representa `SDL_CONTROLLER_BUTTON_BACK` y se traduce a `Action::Select`; `Button::X` se traduce a `Action::X`. La ruta de eventos `ControllerButtonDown` entrega ambas acciones a `App::action`. Para mandos SDL GameController, la aplicación consume los nombres lógicos que SDL deriva de su mapping. El mapping físico concreto de la XF40H no está disponible en este host Windows y requiere confirmación física.
- Causa reproducida por el informe físico: la selección múltiple iniciaba desactivada y SELECT era un interruptor de modo; X solo acumulaba elementos después de activar ese modo. Al desactivarlo, el código descartaba todas las selecciones salvo una. Esto hacía que la acción normal X no se comportara como selección múltiple de manera inmediata.
- Corrección inicial: la selección múltiple ahora es el comportamiento permanente de X; SELECT limpia toda la selección sin cambiar foco ni directorio. Se retiró el estado de modo individual que podía descartar selecciones. La prueba automatizada envía eventos `ControllerButtonDown` SDL2 de X y Back/Select, selecciona elementos en directorios distintos mediante navegación, valida el alcance del borrado enfocado frente al colectivo en Linux y comprueba que SELECT conserva el foco al limpiar.
- En ese registro inicial se habían confirmado cancelación, borrado individual y borrado recursivo. La validación física posterior de eliminación múltiple y caché se registra en el cierre de fase 5 al final de este documento. No se ha cambiado ninguna protección del backend de borrado.
- Próximos incrementos ya auditados para Alpha 3: reemplazar terminología de marcas en la UI; color amarillo y contador global; ruta inferior continua; acciones Y individuales/colectivas con alcance fijo; limpiar selección desde Start/Y; corregir Smart para visitar solo ramas cacheadas incompletas aunque el listado inmediato no difiera; diferenciar estado incompleto global/local; actualizar versión a alpha.3, paquetes y changelogs independientes. El reescaneo recursivo, la deduplicación y el comportamiento Manual deben conservarse.

### Fase 5.1 — refinamiento Alpha 3 y causa del índice incompleto

- La selección de X es global e inmediata. Select limpia toda la selección, mientras Start y Y incluyen una acción explícita para limpiarla. Las acciones Y individuales y colectivas tienen alcances separados y las marcas persisten al navegar y cambiar entre mapa/lista. El contador global y los nombres de foco/selección se actualizan en pantalla. El contador y las etiquetas seleccionadas comparten los colores de selección existentes.
- El trayecto inferior ahora coloca directorio y nombre enfocado consecutivamente a la izquierda y calcula el ancho con las métricas de `fontdue`, dejando prioridad al nombre enfocado y truncando texto cuando sea necesario.
- El smoke visual final se limita a 640×480 y 720×720, las dos resoluciones prioritarias de consola indicadas por el usuario.
- En 640×480 se distribuyen los controles secundarios en dos columnas y se reserva una fila más alta para que «Menú principal» y «Limpiar selección» permanezcan legibles. El smoke visual con selección visible pasó en ambas resoluciones primarias.
- Causa raíz de Smart: `smart_refresh` omitía una rama cuando la enumeración inmediata coincidía con la caché, aunque la rama estuviera marcada incompleta. En la prueba física, los dos archivos inmediatos sumaban 6 MiB; sus descendientes no se recorrían y los 24 MiB anidados quedaban fuera. Una carpeta recién descubierta ya tenía recorrido recursivo, pero la rama incompleta existente podía quedar sin reconciliar cuando los metadatos/listado padre no cambiaban.
- Corrección: si la lista inmediata no cambia, una rama previamente incompleta se reconcilia superficialmente y se visitan solo sus hijos inmediatos que siguen incompletos. Se conserva el recorrido recursivo de directorios nuevos. La prueba temporal reproduce 2+4+8+16 MiB = 30 MiB, fuerza sellos parentales iguales y confirma que se visitan 6 de 8 directorios, sin recorrer las ramas completas e intactas. Esto no promete detectar cambios profundos no observables dentro de ramas completas; esa limitación ya está aceptada.
- La cabecera distingue «Índice global incompleto» del estado de completitud del directorio actual. El test de integración de selección recorre eventos SDL2 de X y Select y navega entre carpetas. En Windows pasaron `cargo fmt --all -- --check`, `cargo clippy --offline --workspace --all-targets --locked -- -D warnings`, `cargo test --offline --workspace --all-targets --locked` (120 pruebas) y `cargo build --offline --workspace --release --locked`.
- Versión fuente objetivo: RetroTree `0.1.0-alpha.3`; Manager conserva `0.1.0-alpha.1`. El empaquetador genera nombres y manifiestos desde Cargo y el test confirma que alpha.2 reconoce alpha.3 con comparación SemVer estándar. Los changelogs se incluyen en los ZIP de Manager fuera del TAR del analizador, para preservar el conjunto estricto de archivos que acepta Manager alpha.1.
- Una ejecución del empaquetador contra el Cargo Metadata ARM64 real quedó bloqueada porque `xattr 1.7.0` no está en la caché local y el flujo es offline. Sin descargar dependencias, un fixture controlado verificó la inclusión de ambos changelogs y del nombre del paquete alpha.3 en el ZIP offline. El artefacto real y su checksum solo se pueden confirmar en el workflow ARM64 nativo.
- El estado de la validación funcional física, incluida la eliminación múltiple, se actualiza en la sección siguiente. Esa confirmación no representa una certificación exhaustiva de seguridad ni acredita por sí sola comprobaciones de workflow/ABI. No hubo push ni publicación de releases.

### Cierre de validación funcional física de eliminación — Alpha 2 y Alpha 3

- El usuario confirmó pruebas en la XF40H con ROCKNIX/AURKNIX usando RetroTree `0.1.0-alpha.2` y `0.1.0-alpha.3`.
- Pasaron cancelación de eliminación, eliminación individual de archivos, eliminación recursiva de directorios, eliminación múltiple, eliminación de carpetas vacías y persistencia de los cambios del índice en la caché. Durante la eliminación se observó cómo bajaba progresivamente el tamaño mostrado para los directorios conforme se retiraba su contenido.
- La selección múltiple quedó corregida funcionalmente en Alpha 3: X selecciona o deselecciona de inmediato, sin activar antes un modo; la selección persiste entre directorios. SELECT limpia la selección global.
- Se considera completada la validación funcional básica de fase 5 para estos escenarios. No equivale a una certificación exhaustiva frente a cortes de energía, cambios concurrentes u otras condiciones excepcionales. No se afirma haber hecho una prueba aislada de persistencia de caché en modo Manual.
- Siguen separadas como pendientes de fase 5.1: RT-001, atajo START + SELECT; RT-002, organización del menú de modos de escaneo; RT-003, representación de elementos vacíos en el treemap; RT-004, bloqueo de navegación durante verificaciones automáticas de Smart. Véase `BUGS.md`.

### 27 de diciembre de 2026 — Validación física de RT-009

- XF40H, RK3326 ARM64, ROCKNIX/AURKNIX, analizador 0.1.0-alpha.6. Todas las pruebas se realizaron en modo Manual.
- Pasaron la eliminación individual consecutiva y múltiple con posterior eliminación del directorio sin reescaneo, la persistencia tras reiniciar el Analizador y la reconciliación de varios niveles seguida de eliminación del padre.
- Ante externo.bin creado por SSH después de indexar original.bin, el backend rechazó la eliminación por discrepancia de metadatos. Ambos archivos permanecieron intactos. La reconciliación mostró los dos sin reescaneo manual; el segundo intento eliminó el directorio y SSH confirmó su ausencia.
- El worker registra los objetivos intentados antes de llamar al backend y reconcilia los padres afectados incluso tras un rechazo. Esta actualización posterior a una operación funciona en Manual y es independiente de las verificaciones automáticas ordinarias de Smart.
- RT-009 queda validada físicamente en los escenarios evaluados. La prueba no certifica exhaustivamente la seguridad ni cierra otras incidencias.
### Manager — pruebas de versiones del Analizador

- La prueba de actualización compara una instalación anterior con retrotree::VERSION mediante la selección SemVer y el planificador real. La consistencia de versión del Manager con el workflow se comprueba por separado.
- Se añaden regresiones para alpha.6, alpha.6.5, alpha.6.5.1, identificadores numéricos posteriores y alpha.7. No cambian el código funcional ni las versiones.
- Validación Windows con dependencias bloqueadas y offline. La prueba física en XF40H y el workflow ARM64 siguen pendientes. Se incorporó a main desde `manager/m2-online` mediante el commit de pruebas `6bebcec`, sin traer las funciones M2 de esa rama.

### Auditoría de aceptación de caché — Alpha 6.5 a 6.5.3

- Comparados los refs `v0.1.0-alpha.6.5`, `.6.5.1`, `.6.5.2` y `.6.5.3`. Los cuatro declaran `RTCACHE4` con versión de formato 2. No hay una invalidación ligada a la versión del ejecutable. El nombre de caché deriva de la identidad serializada de la raíz/volumen, no de Cargo.
- La apertura acepta formatos `RTCACHE4` versión 1 y 2. Un cambio de versión del producto dentro de esta serie no exige reindexación. El formato antiguo `RTCACHE3` se detecta explícitamente y provoca regeneración. Modo Completo solicita un escaneo por su propia configuración; con Smart/Manual, la caché ausente también deriva a escaneo inicial.
- Una caché RTCACHE4 con cabecera, identidad, base o journal inválidos actualmente devuelve error. No se convierte en un escaneo total silencioso. Un journal con cola incompleta puede recuperar los registros completos anteriores y marcar `recovered_tail`; esto no es por sí mismo reconstrucción completa.
- Smart sobre una caché aceptada distingue carpetas nuevas, ramas marcadas incompletas y comprobaciones superficiales. Una diferencia observable de metadata dispara reconciliación, con el campo cambiado ya disponible en la traza. Por ello, un recorrido profundo puede venir de recuperación de rama o nueva rama, y no implica rechazo de caché.
- Se amplió `RETROTREE_SMART_TRACE=1` para informar solicitud de apertura, caché ausente, reconstrucción por modo completo o migración RTCACHE3, aceptación/rechazo de cabecera/base, error de replay de journal, cola recuperada y resultado del escaneo inicial. La lógica de aceptación y los errores retornados se conservaron.
- Validación Windows offline y bloqueada: `cargo fmt --all`, `cargo check --workspace --all-targets --locked --offline`, `cargo clippy --workspace --all-targets --locked --offline -- -D warnings` y `cargo test --workspace --all-targets --locked --offline` pasaron. Resultado de pruebas: 161 aprobadas, ninguna fallida. No se ejecutó validación ARM64 ni prueba física.
- Pendiente: la instrumentación recién agregada está en el worktree y no forma parte del tag ya publicado `v0.1.0-alpha.6.5.3` (que apunta a `e3e4a2b`). Para obtener estas trazas en XF40H se requiere compilar este cambio. No se movió el tag ni se creó commit.
