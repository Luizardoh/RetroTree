# Auditoría de Alpha 6.5.4 y criterios para Alpha 6.5.5

Estado: diagnóstico preliminar completado; correcciones productivas pendientes de aprobación.

## Alcance y procedencia

La evidencia física procede del registro de Alpha 6.5.4 en XF40H, ROCKNIX/AURKNIX, RK3326 ARM64, exFAT, modo Smart y Deep Ports activado. El registro y la caché se analizaron desde copias de trabajo ignoradas por Git. Los archivos originales no se modificaron ni se incorporaron al repositorio. No se conserva aquí su contenido, ruta completa, hash ni nombres privados de juegos.

Se distinguen tres niveles de evidencia:

- **Física observada** son eventos y contadores que aparecen en el registro de XF40H.
- **Estructura verificada** es lo que se pudo comprobar en la caché parcial y los dos segmentos proporcionados mediante lectura binaria y comprobación de los frames.
- **Inferencia** describe una explicación compatible con esos datos, pendiente de aislarla en hardware.

La captura comprende dos aperturas de caché en una ejecución registrada. La primera aceptó la base antes de Smart. La segunda ocurrió después de las reconciliaciones y permitió comprobar la reproducción del journal. El registro no separa un ensayo de reinicio de un ensayo de actualización.

## Resumen ejecutivo

1. La caché de inicio fue aceptada como RTCACHE4/v2 con identidad de ámbito coincidente, sin journal ni reconstrucción. En esa apertura ya se registraron **134 nodos incompletos** antes de comenzar el worker Smart. Por lo tanto, la aparición de `!` en esa captura no puede atribuirse en su totalidad a navegar por Ports durante esa ejecución.
2. El log muestra un cambio sistemático de identidades de archivos en el mismo volumen exFAT. Hay 6.348 pares de identidades visibles, todos con `volume=45827`, distribuidos en 19 offsets. El offset dominante solo explica el 70,46 % de los pares. El patrón respalda la hipótesis de identidad por montaje volátil, pero no demuestra que cada ruta siga refiriéndose al mismo objeto ni separa reinicio de actualización.
3. El comparador actual trata cualquier diferencia de identidad de una entrada de directorio como cambio observable. `refresh_listing` marca esa carpeta incompleta y puede poner sus tamaños agregados a cero si tenía una generación. Esto explica por qué una variación de identidad puede desencadenar trabajo recursivo y es una causa de código confirmada para la invalidación condicional. En esta captura no se registró ningún evento `aggregate_invalidated`, por lo que no se confirma que ese camino haya provocado el síntoma físico de 0 B.
4. La operación física fue costosa: 922 comprobaciones Smart medidas sumaron 1.925.054 ms, mediana 2.012 ms, percentil 95 de 2.537 ms y máximo 19.207 ms. La ejecución fue cancelada. La traza confirma 918 actualizaciones persistidas antes de la cancelación.
5. Con las trazas Alpha 6.5.4 activadas, `aggregate_trace_states` recorre todos los nodos y reconstruye rutas para buscar agregados. Se llama varias veces en el camino de una reconciliación. Un probe Release en Windows con un único cambio superficial mostró 100.000 nodos en 21 ms sin traza y 431 ms con traza, en una muestra por condición. Es una medición sintética de la instrumentación y no equivale a rendimiento ARM64. Los tiempos físicos de 1,7–2,6 s no deben atribuirse solamente al escáner ni interpretarse como el coste de Smart sin trazas.
6. La caché final parcial es estructuralmente válida y conserva el progreso completo del journal. Mantiene 128 nodos propios incompletos y 133 nodos incompletos al incluir la propagación a ancestros. Esto concuerda con persistir trabajo parcial, no con compactarlo como completo.

## Análisis del registro físico

El registro completo contiene 39.777 líneas y 10.222.524 bytes.

| Observación | Resultado |
|---|---:|
| Primera caché aceptada | RTCACHE4/v2, 76.314 nodos, base 5.761.636 B, journal 0 B |
| Registros de cambio observable | 862 directorios |
| Registros con diferencias de identidad visibles | 859 |
| Pares de identidad visibles | 6.348 |
| Pares que mantienen el mismo `st_dev` observado | 6.348 de 6.348 |
| Registros definitivamente solo de identidad en el texto no truncado | 775 de 862, 89,91 % |
| Registros con lista truncada después de 32 diferencias | 84 |
| Registros sin diferencia de identidad visible | 3 |
| Cambios visibles de `modified_ns` en esos campos | 2 |
| Cambios visibles de tamaño lógico/asignado | 0 |
| Offsets distintos | 19 |

La lista de campos por directorio se limita a 32 elementos. Los 84 registros truncados son un límite de la evidencia y no se usan para afirmar que todas sus entradas cambiaron exclusivamente de identidad.

| Offset actual menos anterior | Pares visibles |
|---:|---:|
| +17.436 | 4.473 |
| -5.691 | 1.144 |
| -5.686 | 313 |
| -114.115 | 200 |
| +17.438 | 107 |
| +17.516 | 51 |
| +17.334 | 40 |
| -5.687 | 8 |
| Otros 11 offsets | 12 |

Los cuatro offsets más frecuentes suman 6.130 pares, 96,57 % de los pares registrados. Existen offsets distintos dentro de subárboles distintos y cambios irregulares. No hay base para un offset global. Incluso un offset local coincidente no prueba igualdad de objetos ni es autorización suficiente para reasignar identidades.

Las causas de reconciliación registradas fueron 862 cambios observables, 36 recuperaciones de ramas incompletas y 24 directorios nuevos. La secuencia final antes de cancelar llegó a 1.503 directorios y 26.045 entradas comprobadas. El worker comunicó cancelación, no finalización completa.

### Interpretación de identidades

**Confirmado en el código.** `LinuxStorage` obtiene la identidad de entradas de `st_dev` y `st_ino`. El `Scope` persistente usa otra combinación: UUID del volumen, identidad de la raíz y rutas lógica/real. Por eso es posible aceptar una caché del mismo volumen aunque hayan cambiado los `st_ino` de sus entradas. La implementación no consulta el tipo de sistema de archivos para decidir cuánto confiar en esas identidades.

Las responsabilidades actuales están repartidas así:

| Uso | Referencia de código | Efecto actual |
|---|---|---|
| Identidad de una entrada Linux | `src/storage/linux.rs`, `Entry.identity` | `st_dev` + `st_ino`; se serializa en RTCACHE4 y RTC/1. Windows no informa identidad de entradas en `src/storage/windows.rs`. |
| Identidad persistente del ámbito | `src/filesystem/cache/identity.rs`, `Scope` | Linux usa UUID de bloque + ID de raíz; Windows usa GUID de volumen + File ID de raíz. No equivale a la identidad temporal de cada archivo. |
| Detección de cambios en Smart | `src/filesystem/cache/mod.rs`, `smart_refresh_with_snapshot` | Una diferencia de identidad o mtime en un directorio inmediato encola esa rama. |
| Actualización de listing/journal | `src/filesystem/index/updates.rs`, `apply_small_delta`, `refresh_listing`, `compare_branch` | Identidad participa en `modified`; para un directorio una diferencia invalida completitud y generación. Para archivo, tamaño, allocated y link identity también participan. |
| Deduplicación de hardlinks | `Index.link_identity`, `Index.has_links` | Solo se establece para archivo con `links > 1` y FileIdentity disponible. Si hay hardlinks, `recompute_ancestors` realiza recomputación completa para ajustar el conteo global. La caché analizada no contiene nodos con link identity. |
| Validez de segmento Ports | `src/filesystem/cache/ports.rs`, `IdentityStamp` | Scope, ruta, identidad, mtime y generación deben coincidir. Un ID de otra sesión puede causar descarte/reescaneo del segmento aunque su contenido siga igual. |
| Restauración de foco y grupos virtuales | `src/browser.rs`, `SavedNode::resolve_node` | El checkpoint guarda ruta, tipo, identidad y metadata. Si existe identidad previa, una diferencia la rechaza como otra observación, en vez de reusar el ID numérico. Puede limpiar foco/restauración después de un remount; no autoriza borrado. |
| Preview y ejecución destructiva | `src/gui/mod.rs`, `DeleteTarget`; `src/storage/linux.rs`, `delete_entry` | La ruta/tipo/identidad/mtime del índice se cotejan con `statat` actual; el backend vuelve a comprobar volumen, tipo, enlaces, límites y cambios durante la operación. Esta autoridad no debe relajarse por una política de lectura volátil. |

En Linux, Smart compara identidad y fecha de modificación de directorios inmediatos. Una diferencia de cualquiera de esos campos en el listing programa la rama correspondiente. Después `refresh_listing` trata la diferencia de identidad como cambio semántico y marca incompleto el nodo de directorio. Con una generación agregada, la misma ruta puede invalidar la generación y poner el tamaño conocido en cero. En Windows, el adaptador actual no entrega identidad de entradas ordinarias, así que no se aplica la misma comparación de `st_ino`.

**Hipótesis física principal.** El volumen conserva su identidad UUID y `st_dev`, mientras muchos `st_ino` observados cambian de forma correlacionada en distintos directorios. La relación es compatible con identidades exFAT reconstruidas o reasignadas entre sesiones de montaje. No se confirma la semántica exacta de exFAT ni la causa concreta del cambio hasta comparar un cierre/reapertura sin reinicio y un reinicio sin actualizar.

### Carga y compatibilidad de caché

La primera apertura registra `cache_open_requested rebuild_requested=false`, acepta RTCACHE4/v2 con `scope_identity=matched`, `records=0` y `recovered_tail=false`. Esto demuestra que esta ejecución no reconstruyó por incompatibilidad de versión ni por rechazo de la caché. La evidencia física disponible no permite generalizar a todos los arranques ni explicar la pantalla de 0 B reportada en otros momentos.

La segunda apertura aceptó la misma base con 918 registros de journal, 1.797.603 B de journal y 87.804 nodos. No reportó cola recuperada. La compactación posterior produjo una base de 6.533.592 B, journal vacío y cero registros. La semántica observada es que las actualizaciones persistidas antes de cancelar se reprodujeron al reabrir. No hay evidencia de una cola exacta de trabajo pendiente persistida. Las ramas aún incompletas se vuelven a detectar a partir del estado del índice.

La base parcial entregada pasó comprobación del frame, checksum FNV-1a y trailer `CMIT`. El parser verificó orden padre-antes-de-hijo, nombres únicos entre hermanos y profundidad máxima observada de 12. Contiene 3.215 directorios y 84.589 archivos. Hay 128 nodos con `own_complete=false`; al propagar completitud se obtienen 133 incompletos. La diferencia de 5 corresponde a ancestros derivados en esa representación. El conteo final de nodos concuerda con el registro: 76.314 + 11.493 añadidos - 3 retirados = 87.804.

Los dos segmentos entregados también pasaron checksum/trailer y validación estructural. Eso verifica solo esos dos artefactos, no los demás segmentos de la consola ni su correspondencia con una copia previa de la base. No se proporcionó la caché anterior a la ejecución, así que no se puede probar equivalencia completa antes/después ni clasificar los 11.490 nodos netos como archivos nuevos reales frente a ramas que antes no estaban detalladas.

## Completitud e invalidación de ramas

El primer cambio a incompleto al abrir la caché ocurre durante `Index::aggregate`. Los nodos de las rutas de la muestra conservaban `own_complete=true`; sus descendientes incluían directorios con `own_complete=false`. La propagación a padres y raíz es el comportamiento esperado del algoritmo de agregación y el motivo genérico `incomplete_descendant_or_size_overflow` combina dos causas que la traza no distingue por separado.

El escáner puede dejar `own_complete=false` al fallar `open_directory`/`next_entry`, hallar un nombre inválido, llegar a límites de nodos o profundidad, ver tipos `Unknown`/`Boundary`, detectar que un directorio cambió durante su recorrido, cancelarse o dejar trabajo pendiente. Además, `Index::invalidate` y una diferencia de identidad/mtime en una carpeta marcada por Smart también invalidan una rama. En la caché no se persiste un motivo individual por nodo. El encabezado conserva una lista acotada de issues de escaneo, y los estados `own_complete`/`complete` sobreviven al journal/base, pero no identifican qué condición originó cada `false` histórico.

Por eso, los 134 nodos incompletos previos al worker no se pueden asignar retrospectivamente a errores, límites, cancelación o metadata con la copia disponible. Se sabe que estaban en la base/replay antes de esta actividad Smart y que se propagaron a ancestros; no se conoce su motivo de creación. Smart vuelve a visitar `complete=false`; una ruta puede seguir así si contiene entradas estables no recorribles, si el escaneo vuelve a fallar/cancelarse o si quedan descendientes incompletos. La ejecución vio 36 recuperaciones, pero dejó 128 nodos propios incompletos después de cerrar y compactar. Sin motivos por nodo y captura previa a la ejecución no se sabe cuáles fueron recuperados, cuáles se añadieron durante la sesión o cuáles permanecieron por una condición persistente.

El resumen anterior a Smart ya tenía 134 incompletos. También aparecen en esa instantánea ramas fuera de Ports, incluidos nombres de raíz que el usuario había visto marcados. La navegación hacia Ports no es necesaria para explicar que ya fueran incompletos en esta captura. Esto no descarta que otra ejecución pueda añadir incompletitud por una transición posterior.

Al final se persistieron 133 nodos incompletos después de compactar. La política de cancelación no debe cambiarse para forzar `complete=true`. Hace falta conservar el motivo de origen por nodo o una evidencia correlacionada que permita distinguir error de lectura, cancelación, límite, invalidación por metadata y recomputación de ancestros. El campo `own_complete` persistido solo conserva el resultado, no el motivo histórico.

En este registro hubo cero eventos `aggregate_invalidated`. Por tanto, la ruta de código capaz de poner un agregado a 0 B no se observó en esta ejecución. RT-018 sigue abierta. Los cambios de identidad por sí solos tampoco demuestran que el Treemap haya mostrado datos incorrectos.

## Rendimiento y coste de instrumentación

Los 922 eventos `directory_checked` totalizan 32,08 minutos de duración acumulada, mediana de 2.012 ms, P95 de 2.537 ms y máximo de 19.207 ms. La suma no es tiempo de reloj de pared y no separa acceso a exFAT, comparaciones, COW, journal, snapshots o escritura de las trazas.

En cada actualización, `Session::update_inner` captura estados agregados antes y después. `smart_refresh_with_snapshot` también captura estados antes y después alrededor de `update`. Con `RETROTREE_SMART_TRACE` activo, cada captura de `aggregate_trace_states` itera todos los nodos y llama a `relative_path` para cada ID antes de filtrar por Ports. El coste crece con el índice y la profundidad de las rutas, no solo con el directorio modificado. El camino de una reconciliación modificada puede hacer cuatro recorridos completos de diagnóstico. Este trabajo está protegido por el interruptor y no ocurre con la traza apagada.

Probe sintético Release en Windows, una muestra por condición, raíz plana y un cambio de tamaño en un archivo inmediato:

| Nodos | Traza apagada | Traza activa | Diferencia observada |
|---:|---:|---:|---:|
| 1.005 | 28 ms | 28 ms | 0 ms |
| 10.005 | 24 ms | 83 ms | +59 ms |
| 75.005 | 29 ms | 304 ms | +275 ms |
| 100.005 | 21 ms | 431 ms | +410 ms |

Es una señal de sobrecoste O(N) de la instrumentación, no un benchmark estadístico ni una medición de ROCKNIX. Los tiempos físicos del log incluyen las trazas y la salida de 10 MiB, además del trabajo normal. Hace falta repetir en la XF40H con Alpha 6.5.4 y una compilación de diagnóstico que permita medir etapas, y comparar contra la misma build con la variable ausente. No se debe usar la medición con trazas como referencia de Smart sin trazas.

El código mantiene una ruta de recomputación O(N) cuando `Index::has_links` es true. La caché analizada no contiene identidades de hardlink, por lo que esa ruta no explica esta ejecución concreta. La clonación COW puede copiar el índice cuando un snapshot sigue compartido, pero el registro no mide bytes o duración de cada clon. No se atribuye el restante del coste a SDL2, Mali, la tarjeta SD ni al worker sin perfilado separado.

Se añadió una prueba sintética de diagnóstico que cambia solo `FileIdentity` de un directorio, dejando tipo y `modified_ns` iguales, y comprueba la semántica actual: se invalida la completitud, se retira la generación y los tamaños agregados pasan a cero. La prueba documenta el camino de código observado, no lo presenta como el comportamiento final deseado para identidades exFAT volátiles.

## Política de identidades propuesta

No cambiar todavía la semántica productiva. La propuesta mínima para evaluación es:

1. Detectar una sola vez por raíz el tipo de sistema de archivos en Linux mediante `statfs/fstatfs` del descriptor del volumen y en Windows mediante la información del volumen disponible en las APIs ya usadas. No consultar el tipo por entrada. Mantener como desconocidos los tipos que el adaptador no pueda clasificar.
2. Separar identidad de ámbito persistente (UUID/volumen y raíz), identidad de entrada observada en esta sesión, identidad lógica por ruta dentro del índice, y evidencia vigente usada para borrar. No usar `st_dev` solo como identidad persistente de volumen.
3. Al cargar una caché, marcar las identidades de entradas como observadas en una sesión anterior. En un sistema clasificado como volátil, una diferencia exclusiva de identidad puede actualizar la identidad observada tras comparar nombre, tipo, tamaño lógico/asignado, metadata disponible y listing real, sin marcar automáticamente la rama como incompleta. Diferencias de listado, tipo o metadata semántica continúan disparando reconciliación.
4. No trasladar el trato de lectura a eliminación. Las identidades antiguas nunca autorizan un borrado. Antes de una operación destructiva, revalidar ruta, tipo, volumen, identidad vigente y límites mediante el backend. Si la identidad no se observó en el montaje actual, la operación debe exigir refresco/revalidación o rechazarse.
5. Conservar offsets como diagnóstico. Una coincidencia puede priorizar análisis de un grupo local, pero nunca reasignar IDs, marcar el subárbol como igual ni saltarse observación de rutas que no fueron listadas. No usar hashes de contenido de toda la biblioteca.
6. Documentar el límite inevitable: dos objetos distintos que ocupen la misma ruta y conserven exactamente el mismo tipo y metadata observable no se distinguen sin leer contenido o contar con un identificador fiable.

El código actual no distingue ext4, exFAT, FAT32/vfat ni NTFS cuando Linux utiliza su adaptador: todos producen los campos `st_dev/st_ino`. La versión Windows no entrega identidad de entrada. La investigación todavía no establece una garantía de estabilidad por sistema de archivos; la política requiere ensayos por adaptador y por montaje. Ninguna categoría de estabilidad observacional se reutiliza para debilitar el backend destructivo.

## Pruebas y plan de diagnóstico

### Pruebas automatizadas necesarias

- Casos de pares de identidad iguales, cambios de identidad con metadata idéntica, offsets uniformes por un subdirectorio, offsets distintos entre directorios y cambios irregulares.
- Diferencias reales de tamaño/tipo junto con identidad, entradas añadidas/retiradas, rutas reemplazadas, cambio de ámbito/volumen y nodos recuperados de una sesión anterior.
- Ramas completas independientes fuera de Ports, Deep Ports ON/OFF, caché con y sin segmentos, reproducción de journal, compactación y reapertura.
- El ciclo de 4, 8 y 16 MiB, comparando lógico/asignado, completitud, generaciones y presencia en Mapa/Lista antes/después de navegación.
- Cancelar después de varios registros, reabrir, comprobar que los cambios comprometidos se conservan y que lo no recorrido sigue incompleto.
- Borrado de fixture tras caché antigua, rechazo de identidad previa al montaje, sustitución concurrente, enlaces y límites de montaje. La misma política de identidad de lectura nunca será la autoridad de borrado.
- Benchmark de 1k/10k/75k/100k en Release, con registros de tiempo por etapa, memoria máxima, bytes del journal y snapshots. Incluir update sin cambios, solo identidad, cambios reales, adición/remoción, rama incompleta/nueva, varias carpetas pequeñas y trazas off/on. Registrar por separado cada resultado Windows y ARM64.

El probe exploratorio temporal está en `examples/alpha654_trace_probe.rs`. Crea fixtures exclusivamente bajo `target/*/roms` y el caller debe usar un directorio nuevo por cohorte. No toca evidencia física ni archivos de ROM reales. Sus números anteriores son de una muestra, así que no sustituyen la matriz de benchmark indicada.

### Protocolo físico para XF40H

Usar una copia de seguridad de la caché antes de cada cohorte, sin borrar la original. Antes de instalar el Analyzer, guardar el hash de la caché; volver a calcularlo después de instalar y antes del primer arranque. En comandos BusyBox evitar `stat -c %i` si la versión no lo soporta; comprobar primero `stat --help`. Un bloque habitual en ROCKNIX es:

```sh
label=A-close-reopen-before
diag=/storage/.config/retrotree/diagnostics
cache=/storage/.config/retrotree/cache
mkdir -p "$diag"
{
  date
  uptime
  grep -E ' /roms | /storage/roms ' /proc/self/mountinfo
  df -k /roms /storage
  free
  ps
  find "$cache" -type f -name '*.rtc' -exec sha256sum {} \;
  stat -c '%n|%i|%s|%Y|%f' /roms/ports/RetroTree_TEST_PORT_ON
  find /roms/ports/RetroTree_TEST_PORT_ON -maxdepth 2 -type f -exec stat -c '%n|%i|%s|%Y|%f' {} \;
} > "$diag/$label.txt" 2>&1
```

Comprobar que no quede otra instancia de RetroTree antes de abrirlo. Tras cerrar, guardar el estado posterior usando `label=A-close-reopen-after`. La captura se ejecuta con el binario instalado actual, conservando el perfil de ROCKNIX:

```sh
. /etc/profile
RETROTREE_SMART_TRACE=1 RUST_BACKTRACE=full /storage/.config/retrotree/retrotree \
  --scan-root /roms --cache-dir /storage/.config/retrotree/cache \
  > /storage/.config/retrotree/diagnostics/A-close-reopen-smart.log 2>&1
```

No iniciar esa instancia si RetroTree ya está abierto en la consola. Los nombres de etiqueta deben ser distintos en cada etapa. Repetir el bloque de captura con `B-reboot-before`, `B-reboot-after`, `C-update-before-install`, `C-update-after-install-before-open` y `D-cancel-after-close`. En la cohorte de actualización, calcular SHA-256 inmediatamente antes y después de instalar, sin abrir el Analyzer entre ambas mediciones. La traza se captura en otra ejecución porque activarla cambia el coste observado.

Para comparar duración sin trazas, ejecutar la misma invocación omitiendo `RETROTREE_SMART_TRACE` y escribir a un nombre separado:

```sh
. /etc/profile
RUST_BACKTRACE=full /storage/.config/retrotree/retrotree \
  --scan-root /roms --cache-dir /storage/.config/retrotree/cache \
  > /storage/.config/retrotree/diagnostics/A-close-reopen-no-trace.log 2>&1
```

Para recuperar los archivos desde Windows OpenSSH, sustituir el host por la dirección real de XF40H:

```powershell
scp -r root@XF40H:/storage/.config/retrotree/diagnostics G:\RetroTree-XF40H-diagnostics
```

Tomar muestras después de cerrar completamente RetroTree. Para cada cohorte guardar timestamp y versión instalada, uptime, mountinfo, `df`, `free`, lista de procesos, SHA-256 de todos los RTC, stats de rutas de prueba, duración de Smart, checks/entries/bytes, tamaño del journal y salida de traza. Separar mediciones con traza y sin traza.

1. **Cierre/reapertura:** sin reiniciar ni actualizar, capturar identidad y metadata, abrir/cerrar, capturar de nuevo. Esto mide si una identidad cambia solo por proceso.
2. **Reinicio:** sin actualizar, capturar antes del apagado y después del siguiente arranque antes de abrir RetroTree. Esto aísla remontaje.
3. **Actualización:** sin reiniciar, guardar hashes de caché antes y después de instalar el Analyzer y antes de abrirlo. Luego abrir y registrar el resultado. Así se comprueba si la actualización por sí sola toca la caché.
4. **Cancelación:** dejar terminar algunas reconciliaciones, cancelar, cerrar normalmente, capturar base/journal; reabrir y verificar las mismas rutas. No repetir un escaneo completo.

La comprobación de remount dentro del mismo boot no debe desmontar `/roms` ni `/storage` activos. Si se valida en XF40H, usar una imagen de prueba descartable montada en una ruta temporal y con los mismos límites de namespace; registrar `mountinfo` antes/después. Si el firmware no permite montar una fixture aislada con seguridad, dejar ese caso como pendiente y validar el token en Linux x86_64 con un mount namespace temporal. No experimentar sobre el volumen real de ROMs.

Usar solo una instalación ficticia con un fixture pequeño y aislado para tamaños. No modificar ROMs ni instalaciones existentes. La aplicación no debe ejecutarse en dos instancias simultáneas.

## Criterios propuestos para Alpha 6.5.5

Alpha 6.5.5 no se considera candidata hasta que, tras aprobar el diseño:

- una actualización compatible no provoque por sí sola regeneración de caché;
- una política de identidad volátil preserve tamaños y completitud ante cambios exclusivos de identidad y no omita cambios de listing o metadata reales;
- los nodos de una sesión anterior no puedan autorizar borrado antes de revalidación actual;
- el progreso de cancelación sobreviva journal, compactación y reapertura, manteniendo pendientes las ramas no verificadas;
- la navegación de Ports deje intactas ramas independientes completas tanto en el índice principal como en la caché reabierta;
- los agregados lógicos y asignados coincidan con fixtures antes/después de actualización, navegación, journal y compactación;
- las mediciones por etapa permitan separar I/O, comparación, actualización, COW, persistencia, snapshot e instrumentación;
- fmt, Clippy, pruebas bloqueadas, Release, CI Linux x86_64 y workflow ARM64 pasen; después, XF40H valide Smart y borrado seguro por separado.

## Ampliación de fixtures e identidad

Esta etapa añadió pruebas que fijan la semántica actual, sin cambiarla:

- Un cambio solo de identidad en un directorio agregado, manteniendo tipo y `modified_ns`, marca su listing incompleto, retira `aggregate_generation` y reinicia los tamaños persistidos a cero. Es un defecto reproducible del comportamiento actual y explica un mecanismo posible para el síntoma de 0 B. No prueba que ese mecanismo causara los 0 B observados en XF40H, porque el registro físico no contiene `aggregate_invalidated`.
- Cambios de identidad con offsets diferentes se tratan por igual. No existe una regla de traducción aritmética ni debe incorporarse una.
- Un cambio real del tamaño de un archivo se aplica a la hoja y al agregado de su directorio durante la reconciliación, conservando la completitud de ese listing. La fixture confirma el caso normal, sin simular una instalación Ports ya agregada.
- Un cambio conjunto de identidad y tipo reemplaza la subrama anterior, elimina sus descendientes y usa el tamaño real del nuevo archivo. No permite que la diferencia de identidad oculte un cambio estructural.
- Los fixtures existentes de `cache::tests` cubren Deep Ports ON/OFF, detección Smart, persistencia/reapertura, navegación, compactación, segmentos, modos Manual/Completo y agregados. Ninguno emula todavía un cambio de `st_ino` causado por un remount exFAT. En Windows el adaptador no ofrece identidad por entrada.

La prueba del caso combinado también expone una frontera importante: si un tamaño real cambia en una rama cuya identidad de directorio cambió, el delta de directorio invalida el agregado antes de que la rama descendiente vuelva a reconciliarse. Hasta que esa reconciliación termina, cero es el valor actual que representa la invalidez, no el último tamaño conocido. La prueba no autoriza mostrarlo como exacto. La opción de conservar el último valor requiere un estado explícito provisional y una representación visible de obsolescencia.

### Categorías y confianza

La propuesta separa cuatro conceptos que el campo actual `FileIdentity` no expresa:

| Categoría | Significado | Comparación de Smart | Uso destructivo |
|---|---|---|---|
| Persistente fiable | El adaptador y la semántica documentada del sistema garantizan estabilidad para ese ámbito, y el ámbito sigue siendo el mismo. | Puede servir como pista fuerte dentro del ámbito. Una discrepancia todavía requiere reconciliar la ruta y metadata observables. | Nunca basta por sí sola. Exigir evidencia de la sesión vigente más revalidación del backend. |
| Temporal de la sesión actual | Identidad observada bajo el token del montaje vigente. | Útil para comparar observaciones de la misma sesión. Si el token cambia, degradar a histórica. | Solo como condición auxiliar. El backend vuelve a consultar ruta, tipo, volumen, identidad y límites inmediatamente antes y durante el borrado. |
| Recuperada de sesión anterior | Identidad serializada en una caché y leída después de iniciar otra sesión. | No se trata como prueba de igualdad entre sesiones. Una diferencia aislada puede actualizar la observación tras reconciliar el listing y metadata, sin usar offsets. | No autoriza borrado. Se requiere refrescar la ruta y validar con el backend. |
| Fiabilidad desconocida o ausente | El adaptador no expone ID, la API no garantiza estabilidad o no se pudo determinar el montaje. | No usar para equivalencia. Resolver mediante listing, metadata y las comprobaciones ya disponibles, manteniendo los límites de Smart. | Rechazar cuando falte la revalidación requerida. Mantener deshabilitado donde el backend no pueda ofrecer sus garantías. |

La etiqueta “persistente fiable” no debe asignarse solo por el nombre del filesystem. Debe venir de una capacidad explícita del adaptador, con pruebas. La observación física de exFAT respalda clasificar sus IDs como volátiles para este caso hasta que se demuestre lo contrario. `st_dev` constante no convierte `st_ino` en estable.

### Token de sesión de montaje

Una propuesta de bajo coste para Linux es un token por raíz, consultado al abrir el adaptador y al comenzar cada operación de reconciliación, no por archivo:

1. Mantener un nonce de sesión del proceso y el identificador de boot de Linux. El nonce hace que cualquier ID recuperado desde caché quede inequívocamente marcado como de una sesión anterior, incluso si el dispositivo se desmonta y vuelve a montar con números reutilizados.
2. Identificar el montaje actual de la raíz usando `statx` del descriptor de raíz con `STATX_MNT_ID` cuando el kernel lo proporcione. Combinarlo con el namespace de montajes y la identidad del volumen. El mount ID distingue remounts durante el mismo arranque mientras la instancia del montaje está viva.
3. Si `statx` no está disponible, consultar una vez el registro correspondiente en `/proc/self/mountinfo` y conservar la ruta, mount ID, major:minor, source y filesystem. Si una comparación no puede distinguir con certeza un remount de la misma fuente, degradar la confianza a desconocida. No reconstruir una identidad con un offset.
4. Comprobar el token al principio y al final de una reconciliación. Si cambia durante el recorrido, descartar la conclusión de estabilidad, no publicar el resultado como completo y volver a abrir/revalidar el root dentro del flujo existente.

Esta propuesta evita consultas adicionales por cada entrada. El mount ID no es un identificador global eterno y puede ser reutilizado después de desmontar. Por eso se combina con boot ID y nonce de proceso. El nonce por sí solo detecta cambio de proceso, pero no un remount en el proceso actual. La ruta de fallback puede no detectar un remount que recree todos los campos visibles. Ese caso queda como confianza desconocida, no como identidad persistente.

Windows requiere una capacidad equivalente basada en el volumen y API de File ID, pero el adaptador actual no entrega IDs de entrada. No se propone habilitar la eliminación de Windows. La tabla de aplicación inicial queda conservadora:

| Entorno | Estado inicial propuesto | Evidencia necesaria para elevar confianza |
|---|---|---|
| ROCKNIX/AURKNIX con exFAT | Temporal por montaje, y anterior-sesión al abrir una caché. | Pruebas de cierre/reapertura, remount en el mismo boot y reinicio, además de contrato de la implementación del kernel. |
| Linux con ext4 | Desconocido hasta que el adaptador capture y pruebe el token del montaje y la semántica del FS. No asumir que un inode jamás se reutiliza. | Pruebas y documentación de la API del FS, volumen y reemplazo concurrente. |
| Linux con FAT/VFAT o NTFS/FUSE | Desconocido o volátil según el adaptador. | Pruebas específicas de montaje y API. |
| Windows actual | Identidad de entrada ausente. | Implementación de identidad y revalidación que cumpla el contrato de borrado, seguida de pruebas. |
| Cualquier tipo de FS desconocido | Fiabilidad desconocida. | Ninguna elevación automática por heurística. |

### Mantener un tamaño conocido como provisional

Es posible conservar el valor anterior sin afirmar que sigue siendo exacto, pero requiere un cambio explícito de modelo, no un atajo en `refresh_listing`:

- Separar `Exact` de `StaleKnown { prior_value, prior_generation, invalidation_reason }` para logical y allocated. La raíz y ancestros deben propagar la condición provisional.
- Conservar `complete=false` mientras la reconciliación esté pendiente. No marcar el agregado como exacto, no autorizar borrado, no calcular “espacio que se liberará” como certeza y no usarlo para decidir que el volumen quedó libre.
- Mostrar el último valor con etiqueta de desactualizado y evitar que el treemap lo presente como una medición confirmada. Si la UI no puede expresar el estado con claridad, seguir mostrando cero/indeterminado.
- Serializar la condición provisional en journal y compactación con una versión compatible. Una interrupción debe recuperar el estado provisional y la necesidad de reconciliar, no convertirlo en completo.
- Cuando se complete la lectura real, sustituir provisional por exacto y propagar el nuevo agregado. Si falla o cancela, el valor sigue provisional.

Esto ayuda a lectura y continuidad visual, pero no corrige el disparador de reescaneo ni demuestra que el valor previo siga vigente. Debe decidirse junto con RT-018, no como su reemplazo.

## Diseño de instrumentación para XF40H

El mecanismo actual `RETROTREE_SMART_TRACE=1` mezcla datos de rendimiento y de integridad. Con esa variable habilitada, `aggregate_trace_states` itera todo `Index::nodes()` y reconstruye `relative_path` para cada NodeId antes de filtrar instalaciones Ports. En una reconciliación que actualiza un listing, los puntos visibles de llamada son dos capturas alrededor de `Session::update_inner` más dos alrededor de Smart, hasta cuatro barridos completos. Cada `trace_completion_scope` adicional recorre el subárbol afectado y sus ancestros. Los mensajes por cambio también generan formato, asignaciones y salida a stderr. La captura de 10,2 MB confirma que el volumen de salida importa.

Se propone separar niveles opt-in e independientes, manteniendo el valor por defecto sin diagnósticos:

| Nivel propuesto | Datos | Coste esperado | Uso |
|---|---|---|---|
| `performance` | Duración por etapa, contadores de directorios/entradas, bytes de journal, snapshots y memoria RSS muestreada por operación. Un resumen al final de cada operación. | Constante por operación más lecturas ocasionales de contadores; sin rutas por nodo ni reconstrucción de caminos. | Medir Smart en hardware. |
| `smart` | Decisión por directorio, razón, cantidad de entradas y resultado. Evitar listar IDs/metadata de cada entrada; deduplicar o resumir rutas repetidas. | O(número de directorios revisados) y salida acotada. | Diagnosticar por qué se reconcilia una rama. |
| `integrity` | Transiciones de completitud, cambios de agregados, snapshots y estado de segmentos/journal. | Coste proporcional a nodos afectados y a lo que se solicite. | Captura exhaustiva bajo demanda. |

Para evitar pasar por todos los nodos, las transiciones se pueden observar en las operaciones que ya modifican la ruta, capturando el nodo y la cadena de ancestros antes/después. Las instalaciones Ports candidatas pueden obtenerse desde las rutas del trabajo afectado o mediante un índice auxiliar construido al cargar, si el coste de memoria se justifica. La traza exhaustiva puede conservarse como modo independiente de auditoría y ejecutarse en una cohorte distinta. Los nombres definitivos deben quedar estables solo tras revisar el API de configuración.

Medición preliminar: el probe previo con 100.000 nodos mostró 21 ms sin traza y 431 ms con la traza actual en una muestra. La matriz ampliada abajo usa cinco iteraciones Release por combinación. “Instrumentación ligera” en esta fase designa el probe externo de una línea con `Instant` y contadores de Smart, sin `RETROTREE_SMART_TRACE`. No es todavía un modo del ejecutable. “Sin traza” y “probe ligero” miden la misma ejecución base, así que no se presentan como dos tratamientos independientes.

## Alcance aún abierto de Ports

Las fixtures y el análisis distinguen causas que el estado actual confunde:

- Un agregado se representa por `aggregate_generation=Some(generation)` con sus descendientes omitidos a propósito. `None` es el estado normal de una rama detallada o una carpeta ordinaria. No es por sí mismo señal de corrupción ni de incompletitud.
- Cuando `refresh_listing` o `apply_small_delta` detectan que cambió la identidad o `modified_ns` de una entrada de directorio, se marca esa rama incompleta. Si esa rama tenía agregado, se elimina la generación y se reinician logical/allocated a cero antes de reconciliarla. La prueba diagnóstica reproduce este caso.
- Los tamaños de archivos cambiados se toman del listing actual y se recomputan hacia ancestros. Una identidad nueva junto a un tamaño real distinto debe seguir aplicando el tamaño nuevo. Las fixtures agregadas lo comprueban a nivel de índice.
- El registro Alpha 6.5.4 no contiene `aggregate_invalidated`; por eso no demuestra que la identidad por sí sola causara el 0 B físico. Tampoco se ha aislado un caso donde `generation=None` sea incorrecto. Se necesitan trazas antes/después de la transición y la caché exacta previa al arranque.
- La caché parcial entregada fue compactada al momento de copiarse. El journal de esa copia era vacío. El journal de 1.797.603 B visto al reabrir es el estado de la segunda apertura del propio registro después de 918 updates y se reprodujo antes de compactar. No era el journal de la caché entregada. Por tanto, se verificó replay durante esa ejecución instrumentada, pero no se puede atribuir ese replay a los bytes del artefacto poscierre.
- Persistencia de nodos completados parcialmente, recuperar una rama por `complete=false`, guardar la cola exacta pendiente y evitar repetir trabajo ya finalizado son cuatro propiedades distintas. Solo las dos primeras tienen evidencia directa aquí.

### Plan de medición

`examples/alpha654_trace_probe.rs` crea ROMs sintéticas solo bajo `target/*/roms`, crea un paquete Ports de 4 MiB + 8 MiB y mide `Session::smart_refresh`. Argumentos: ruta fresca de fixture, número de archivos, Deep Ports, escenario (`unchanged`, `metadata`, `incomplete`) e iteraciones. El benchmark de identidad está en una prueba ignored del módulo updates y actualiza listados sintéticos sin simular el kernel.

La matriz mide 1k, 10k, 75k y 100k nodos, cinco iteraciones por escenario, Deep Ports ON/OFF, trazas actuales ON/OFF. Para cada condición deben reportarse mediana, mínimo, máximo y percentil 95. La prueba sintética de identidad mide `refresh_listing` directamente en el índice, por lo que no se mezcla con enumeración de filesystem ni con Smart. El hardware físico sigue siendo necesario para establecer el coste ARM64/exFAT.

Resultados Windows Release, red local/fixtures en NTFS, caché caliente. Tiempos de Smart en ms. `Off` es Smart con la traza de aplicación desactivada y el probe midiendo alrededor de la operación; `Actual` usa `RETROTREE_SMART_TRACE=1`. Cada celda es mediana `[mínimo–máximo]` de cinco iteraciones. Con cinco muestras, P95 no es representativo y se omite. No se midió memoria RSS.

| Nodos | Deep Ports | Caso | Off | Actual |
|---:|:---:|---|---:|---:|
| 1k | OFF | Sin cambios | 1,03 [0,73–1,91] | 1,82 [1,68–1,98] |
| 1k | OFF | Metadata real | 37,79 [18,16–41,62] | 33,50 [25,30–39,70] |
| 1k | OFF | Rama incompleta | 181,37 [138,22–435,08] | 133,45 [131,55–149,53] |
| 1k | ON | Sin cambios | 0,75 [0,69–1,34] | 2,14 [1,75–2,91] |
| 1k | ON | Metadata real | 25,85 [24,88–35,05] | 33,26 [29,98–38,79] |
| 1k | ON | Rama incompleta | 160,89 [146,13–338,86] | 128,48 [116,79–148,83] |
| 10k | OFF | Sin cambios | 1,38 [1,16–1,92] | 7,84 [6,15–8,37] |
| 10k | OFF | Metadata real | 41,04 [22,40–241,34] | 60,09 [49,78–66,24] |
| 10k | OFF | Rama incompleta | 1.199,12 [1.004,60–1.302,43] | 1.101,04 [1.039,84–1.536,20] |
| 10k | ON | Sin cambios | 1,87 [1,27–2,38] | 8,06 [7,16–9,90] |
| 10k | ON | Metadata real | 30,18 [29,85–40,88] | 61,68 [51,94–66,66] |
| 10k | ON | Rama incompleta | 1.505,24 [1.406,69–1.692,27] | 1.109,11 [1.071,03–1.172,36] |
| 75k | OFF | Sin cambios | 2,09 [0,97–2,49] | 45,27 [39,78–47,83] |
| 75k | OFF | Metadata real | 32,74 [29,79–41,19] | 217,22 [214,55–249,93] |
| 75k | OFF | Rama incompleta | 8.033,37 [7.830,08–9.443,10] | 8.092,16 [7.679,04–8.293,55] |
| 75k | ON | Sin cambios | 1,17 [0,81–5,33] | 38,88 [38,45–47,02] |
| 75k | ON | Metadata real | 30,85 [20,26–41,07] | 218,16 [206,46–225,62] |
| 75k | ON | Rama incompleta | 7.889,12 [7.636,11–8.624,33] | 8.140,95 [7.527,02–8.377,14] |
| 100k | OFF | Sin cambios | 0,92 [0,82–1,35] | 68,74 [61,32–81,22] |
| 100k | OFF | Metadata real | 30,41 [25,51–32,63] | 300,35 [291,34–411,70] |
| 100k | OFF | Rama incompleta | 11.326,55 [10.786,36–13.179,56] | 10.725,05 [10.687,85–11.360,43] |
| 100k | ON | Sin cambios | 1,82 [1,22–3,59] | 55,05 [50,61–63,43] |
| 100k | ON | Metadata real | 28,07 [21,11–45,68] | 304,08 [279,40–315,98] |
| 100k | ON | Rama incompleta | 10.915,20 [10.525,34–13.746,11] | 10.761,33 [10.475,76–11.093,48] |

El benchmark sintético aislado `refresh_listing` para cambios solo de identidad reportó, con cinco repeticiones: 1k, mediana 0,751 ms (0,638–0,774); 10k, 8,897 ms (7,124–9,172); 75k, 119,048 ms (111,207–147,591); 100k, 156,768 ms (145,672–166,655). Este microbenchmark no enumera el filesystem y no activa Smart.

Interpretación cautelosa: en un listing de metadata real, la traza actual cuesta aproximadamente 0,22–0,27 s adicionales a 75k/100k en estas muestras, coherente con los hasta cuatro recorridos completos por actualización más el formato/salida. En “sin cambios” el trabajo de Smart permanece cercano a 1–2 ms, pero las escrituras de diagnóstico elevan el total observado a unos 39–81 ms en 75k/100k; eso apunta a coste de salida síncrona, no a un recorrido global, ya que esa ruta no captura agregados. En ramas incompletas de 75k/100k, enumerar y reconciliar domina el total (~8–13 s), por lo que el coste adicional de la traza queda dentro de la variación de cinco muestras. Las variaciones y un valor atípico en metadata muestran que esta matriz local no sustituye perfilado en XF40H.

No existe todavía un nivel de rendimiento en el binario. El probe externo emite una línea por muestra después de la operación y proporciona la referencia ligera; la ejecución “Off” y el probe ligero representan el mismo tratamiento cronometrado, no una diferencia experimental separada. Para aislar el coste del propio probe en XF40H se debe medir una build normal sin probe frente a una build de diagnóstico con solo reloj/contadores y salida única al final. Los resultados completos crudos están en `target/alpha655-bench-20261223/bench-lines.txt` y las trazas en `target/alpha655-bench-20261223/trace-output.log`; son archivos locales ignorados por Git.

## Cambios productivos propuestos, módulos y aceptación

Cambios concretos para una fase posterior, pendientes de aprobación:

1. `src/storage/mod.rs`, `src/storage/linux.rs` y adaptador futuro de Windows: exponer capacidades de identidad/sesión y el token actual por raíz, con fallback explícito a confianza desconocida.
2. `src/filesystem/cache/identity.rs` y `src/filesystem/cache/codec.rs`: persistir procedencia/epoch de identidad y migrar datos existentes como identidad histórica, sin invalidar la caché completa por versión del ejecutable.
3. `src/filesystem/cache/mod.rs`: reconciliar listado real, separar “cambio de ID entre sesiones” de cambio observable de contenido; no usar la aritmética de offsets. Detectar remount durante un recorrido y no publicar como completo un resultado mezclado.
4. `src/filesystem/index.rs` y `src/filesystem/index/updates.rs`: mantener tamaño anterior solo mediante estado provisional versionado; conservar exactitud de tamaño tras cambios reales y propagación por ancestors.
5. `src/filesystem/cache/ports.rs`: vincular la validez de segmentos a identidad/sesión con procedencia explícita. Una identidad histórica no se puede promover a confiable solo porque coincide.
6. `src/gui/mod.rs`, `src/browser.rs` y `src/gui/worker.rs`: presentar tamaño provisional con señal clara, mantener foco/contexto y bloquear únicamente operaciones destructivas que carezcan de evidencia vigente.
7. Backend Linux de borrado: seguir validando actual `statat`, descriptor, tipo, volumen, mtime/identidad, enlaces y carreras; cualquier duda de sesión debe rechazar o revalidar. Nunca aceptar un ID viejo como autorización.

Criterios de aceptación añadidos:

- Identidad solo distinta con listing/metadata igual en un filesystem clasificado volátil no pone por sí sola a cero un agregado ni inicia recursión profunda; el ID se registra como observado en la sesión actual solo después de la reconciliación.
- Cambios de nombre, tipo, logical/allocated, metadata semántica, entradas añadidas/retiradas y límites de montaje mantienen su comportamiento de invalidación y actualización.
- Un remount en el mismo boot invalida el token de la sesión, incluso si `st_dev` vuelve a coincidir. El fallback desconocido nunca conserva una equivalencia afirmada.
- Casos con identidad igual pero objeto/ruta sustituida y metadata idéntica se documentan como límite observacional; no se inventa equivalencia ni se eluden verificaciones destructivas.
- Un agregado provisional nunca se muestra ni persiste como exacto, y jamás autoriza eliminación ni estimación exacta de espacio recuperable.
- Deep Ports ON/OFF, Smart, Manual y Completo conservan agregados correctos a través de listing, journal, reopen, segmentos, compactación y navegación.
- La traza `performance` no reconstruye rutas para cada nodo y su diferencia de coste frente a modo apagado se mide en XF40H. La traza `integrity` conserva la captura exhaustiva bajo demanda.

No se cambió la versión, no se modificó código de producción, no se alteró la planificación de Alpha 7 y no se creó commit, tag, push ni release durante esta auditoría.

## Implementación Alpha 6.5.5

La propuesta anterior queda sustituida por la implementación aprobada de Alpha 6.5.5. El formato de caché no se amplió. Cada `Node` conserva una época transitoria en RAM que no se escribe en RTCACHE4/v2. Los árboles decodificados comienzan en época histórica. Una observación o escaneo correcto de la sesión actual los marca actuales.

La excepción de identidad volátil requiere simultáneamente un contexto Linux conocido, un filesystem clasificado como exFAT/FAT volátil, un ID anterior histórico, el mismo volumen, el mismo `modified_ns` y la misma entrada de directorio. El ID se actualiza y la identidad solamente no invalida tamaños, generación o completitud. La diferencia se cuenta como modificación para persistir el listing. La misma política se aplica al replay de records de tipo 1 y 3. Los segmentos RTC/1 se pueden reutilizar solo con coincidencia de ámbito, ruta, generación, `modified_ns` y volumen, y solo antes de observar la instalación en la sesión actual. El ID histórico no se usa como autorización destructiva.

No se usa ninguna relación aritmética entre inodos. La auditoría conserva los 19 offsets como evidencia, y las pruebas rechazan cambios de volumen, contexto no volátil, metadata distinta y una identidad observada en la sesión actual. Una rama incompleta no se convierte en completa. Los errores, límites y otras causas de incompletitud siguen el camino existente.

### Niveles de trazas

- `RETROTREE_TRACE_PERFORMANCE=1` informa mediciones por operación y una línea final de Smart. No activa `aggregate_trace_states` ni recorre todo el índice por diagnóstico. Las líneas de actualización separan enumeración, aplicación/agregación, codificación y escritura sincronizada. La línea Smart incluye duración total, publicación, contadores y bytes. Compactación informa duración y tamaños.
- `RETROTREE_TRACE_SMART=1` conserva decisiones de verificación, diferencias de metadata, política de identidad y trabajo encolado sin activar recorridos exhaustivos de integridad.
- `RETROTREE_TRACE_INTEGRITY=1` activa estados/relaciones detallados para investigaciones puntuales y puede recorrer scopes amplios.
- `RETROTREE_SMART_TRACE=1` mantiene la salida histórica detallada y activa Smart más Integrity. Ninguna opción se activa por defecto.

Las mediciones anteriores son de Alpha 6.5.4. Aún se debe completar la matriz comparable con los nuevos niveles. No hay RSS por escenario ni mediciones en ARM64. El compilador Windows disponible en esta sesión no tiene instalado target Linux, así que `src/storage/linux.rs` todavía requiere validación nativa Linux y el workflow ROCKNIX.

### Protocolo XF40H

Ejecutar solo una instancia y mantener la caché existente para A–D. Usar el binario candidato en la ruta actual, redirigir stderr/stdout a una carpeta temporal propia, y recuperar el archivo por SSH después de cerrar cada ejecución. El comando base es `RETROTREE_TRACE_SMART=1 /storage/.config/retrotree/retrotree --scan-root /roms --cache-dir /storage/.config/retrotree/cache`; cambiar únicamente la variable de traza por caso. No borrar ni apartar la caché.

| Caso | Preparación | Ejecución | Evidencia a comparar |
|---|---|---|---|
| A. Reapertura sin reiniciar | Cerrar normalmente y volver a abrir la misma instalación. | Performance en una instancia nueva. | cache open/replay, contexto, tiempo hasta mapa, Smart total y ramas visitadas. |
| B. Reinicio sin actualizar | Apagar/reiniciar la consola y luego abrir Alpha 6.5.5. | Smart e Integrity, una instancia. | token anterior/nuevo, IDs históricos, solo-identidad, tamaños, generación y completitud. |
| C. Actualización sin reiniciar | Cerrar Alpha 6.5.4, instalar Alpha 6.5.5 sin reiniciar y abrir. | Smart e Integrity. | Si cambia el contexto, listing, invalidaciones y estados de ramas antes/después. |
| D. Recuperación después de cancelar | Usar únicamente el fixture ficticio `RetroTree_TEST_PORT`, cancelar el trabajo de manera normal y reabrir. | Smart y luego Integrity, nunca dos procesos a la vez. | cambios persistidos, cancelación, replay, compactación, ramas incompletas y reintentos. |
| E. Agregado Deep Ports OFF/ON | En la carpeta ficticia, crear 4 MiB y 8 MiB en subdirectorios, luego un archivo directo de 16 MiB. No tocar juegos existentes. | Performance primero. Smart/Integrity en ejecución separada. Repetir OFF y ON. | 12 MiB inicial, 28 MiB final, exactitud por fase, generaciones, journal y segmentos. |
| F. Coste de trazas | Repetir una verificación sin cambios con Performance y sin traza. | Comparar la línea de resumen con cronómetro del sistema, misma caché y sin Integrity. | duración, dirs/entries, snapshots y bytes. No inferir rendimiento ARM64 desde Windows. |

La captura debe incluir cierre normal al terminar cada caso y no debe sobrescribir un log anterior. Los estados históricos incompletos se registran como origen desconocido. Alpha 6.5.5 sigue siendo candidata hasta que A–F se reproduzcan y revisen físicamente.

### Matriz Release Alpha 6.5.5 en Windows/NTFS

Se reconstruyó explícitamente `examples/alpha654_trace_probe` con la versión Alpha 6.5.5 antes de ejecutar la matriz. Se midieron 480 muestras, cinco por condición, con 1k/10k/75k/100k nodos, Deep Ports OFF/ON, escenarios unchanged/metadata/incomplete y modos off/Performance/Smart/Integrity. Los valores son medianas en milisegundos en pares OFF/ON. Los mínimos y máximos de cada condición y las salidas crudas están en el directorio ignorado `target/alpha655-bench-20261229-223248/`.

| Nodos | Escenario | Sin traza OFF/ON | Performance OFF/ON | Smart OFF/ON | Integrity OFF/ON |
|---:|---|---:|---:|---:|---:|
| 1k | Sin cambios | 1,04 / 0,66 | 0,88 / 1,09 | 1,46 / 1,74 | 1,54 / 1,93 |
| 1k | Metadata | 26,92 / 34,97 | 40,10 / 32,28 | 26,19 / 22,88 | 30,36 / 30,40 |
| 1k | Incompleto | 152,06 / 156,95 | 141,03 / 152,42 | 160,88 / 141,90 | 147,21 / 150,50 |
| 10k | Sin cambios | 0,68 / 0,91 | 0,78 / 1,04 | 1,08 / 1,60 | 7,43 / 7,18 |
| 10k | Metadata | 29,71 / 30,84 | 21,78 / 31,36 | 33,13 / 30,45 | 59,02 / 63,41 |
| 10k | Incompleto | 1.166,11 / 1.146,03 | 1.075,58 / 1.115,43 | 1.080,94 / 1.084,17 | 1.131,60 / 1.096,22 |
| 75k | Sin cambios | 0,97 / 0,90 | 1,55 / 1,48 | 2,61 / 1,48 | 41,07 / 46,48 |
| 75k | Metadata | 24,91 / 26,36 | 28,14 / 23,24 | 42,16 / 22,61 | 229,52 / 237,44 |
| 75k | Incompleto | 8.090,89 / 8.367,44 | 9.149,67 / 8.270,71 | 9.415,82 / 8.969,94 | 8.493,32 / 8.624,66 |
| 100k | Sin cambios | 0,80 / 0,92 | 1,29 / 1,62 | 1,08 / 1,60 | 50,67 / 62,09 |
| 100k | Metadata | 32,95 / 26,61 | 22,23 / 26,39 | 27,32 / 26,41 | 311,42 / 297,92 |
| 100k | Incompleto | 11.833,03 / 11.671,48 | 11.651,87 / 11.491,37 | 11.372,02 / 11.171,89 | 11.790,77 / 11.531,37 |

Interpretación: Performance se mantiene cerca de la operación sin trazas en los casos de metadata e incompletos dentro de la variación observada. Integrity añade el recorrido deliberado de estados, visible en 75k/100k sin cambios y metadata. El tiempo de incompleto está dominado por reenumerar y reconciliar la lista grande. La matriz no demuestra comportamiento en ARM64/exFAT. No se midió RSS. Las líneas Performance cuentan snapshots y bytes por operación, aunque no son una medición de memoria.

El microbenchmark aislado de identidad exclusiva corrió en Release con cinco iteraciones. La mediana regular frente a la ruta con política fue 0,87/0,92 ms para 1k, 9,37/11,38 ms para 10k, 144,47/167,92 ms para 75k y 170,89/213,31 ms para 100k. Esta es una comparación de actualización de índice sintética, no Smart ni exFAT. La política añade aproximadamente 16–25 % en estos listados planos, a cambio de conservar explícitamente el agregado y estado de cada entrada aprobada. No se usa en cada frame.

Respecto a la base Alpha 6.5.4, el modo Integrity separado conserva un coste parecido al modo histórico detallado en 100k/metadata, mientras que Performance evita su caminata diagnóstica global. Las ejecuciones no fueron un A/B emparejado del mismo binario y la variación de NTFS/cache impide atribuir diferencias pequeñas a la instrumentación.
