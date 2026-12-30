# RetroTree — almacenamiento, indexación y seguridad (v0.1)

## Implementación aprobada para fase 2

El escáner propio trabaja en un hilo dedicado y publica progreso agrupado como máximo una vez cada 50 ms. La cancelación se comprueba entre lecturas. Una llamada de I/O bloqueada puede retrasarla. El resultado distingue completo, parcial y cancelado.

El índice conserva nombres nativos y referencias entre nodos. Los tamaños lógicos se agregan sin contar dos veces enlaces duros cuando existe identidad. Los tamaños asignados desconocidos se representan como tales. Se limitan profundidad, nodos y muestras de errores. Los enlaces no se recorren.

Linux usa rustix para abrir directorios relativos a descriptores sin seguir enlaces, comprobar dispositivo y consultar mountinfo. Las aperturas de subdirectorios usan openat2 con NO_XDEV y NO_SYMLINKS para impedir cruces de montajes, incluidos bind mounts posteriores a la captura. Si el kernel no lo admite, la rama queda incompleta. Su funcionamiento en ROCKNIX requiere validación. Windows comprueba puntos de reanálisis y contención antes de abrir cada directorio. La API basada en rutas conserva una carrera ante renombrados concurrentes. La identidad y asignación física no están disponibles en el adaptador Windows actual. Ambos adaptadores son de solo lectura.

### Requisito Linux y alternativa propuesta

openat2 requiere Linux 5.6 o posterior y permiso para la llamada. El kernel o un filtro seccomp pueden rechazarla. La versión real de ROCKNIX está pendiente de comprobar. La implementación actual falla de forma segura y comunica el error.

Una alternativa para kernels anteriores sería abrir cada componente individual con openat, O_DIRECTORY, O_NOFOLLOW y O_CLOEXEC desde el descriptor padre. Antes de enumerar cada descriptor abierto, comparar su mnt_id de /proc/self/fdinfo con el de la raíz autorizada. El campo existe desde Linux 3.15. Comprobar también st_dev. El descriptor fija el objeto inspeccionado y el identificador distingue bind mounts del mismo dispositivo. Si falta procfs, mnt_id o cualquier comprobación falla, cerrar el descriptor y marcar la rama incompleta. Requiere pruebas de montajes y carreras antes de habilitarse. Esta alternativa todavía no está implementada.

Referencias [openat2(2)](https://man7.org/linux/man-pages/man2/openat2.2.html) y [proc_pid_fdinfo(5)](https://man7.org/linux/man-pages/man5/proc_pid_fdinfo.5.html).

## 1. Raíces y montajes
- En ROCKNIX, la vista de inicio es siempre /roms/; si no existe o no está montada como se espera, mostrar estado y selector de raíces, sin caer automáticamente en /.
- Detectar /roms2/ si está disponible y ofrecerla como raíz adicional. No asumir que es otro dispositivo: puede ser alias, bind mount, ruta distinta del mismo volumen o enlace. No mostrarla duplicada si representa exactamente lo mismo.
- Conservar ruta lógica para UI y ruta real/identidad del volumen para operaciones. La identidad de una caché incluye volumen + raíz + alcance, no solo nombre del dispositivo o punto de montaje. No identificar tarjetas distintas únicamente por capacidad.
- En Linux, investigar /proc/self/mountinfo (interpretar escapes, bind mounts y montajes anidados), sysfs/UUID cuando accesibles, canonicalize, metadata sin seguir enlaces y dispositivo/inodo. Consultar statvfs para capacidad. Confirmar convenciones ROCKNIX en equipo real; no hardcodear supuestos de ejemplos.
- Resolver explícitamente el enlace de la raíz autorizada (por ejemplo /roms -> destino real), validar el destino y no seguir enlaces internos por defecto. Detectar ciclos, links rotos, cambios de montaje y rutas alias. Dar opción de navegar a un volumen autorizado aparte sin cruzar silenciosamente límites.
- En Windows, usar raíz de prueba configurable, sin recorrer discos completos. Tratar symlinks, junctions y otros reparse points con cautela; si no puede garantizarse un recorrido seguro, deshabilitar la operación.
- Otros montajes o directorios se consultan bajo demanda y en modo de lectura por defecto. Excluir /proc, /sys, /dev y otros sistemas virtuales/no convencionales; evitar cualquier medio desmontado. No escanear el OS automáticamente.
- Identificar y excluir caché y archivos propios de la aplicación o reflejarlos como protegidos sin permitir eliminación directa del gestor, incluso si se instala en /roms/ports.

## 2. Estrategia de escaneo
1. Primer inicio de la raíz sin caché válida: solicitar/iniciar escaneo asíncrono sólo de esa raíz. No bloquear el event loop de SDL; ofrecer progreso y cancelación.
2. Siguientes inicios: resolver identidad de raíz/volumen y cargar caché válida, mostrarla con fecha del escaneo completo y estado de frescura. Verificar entradas inmediatas de la raíz en modo inteligente. La consulta de espacio libre queda pendiente.
3. Al visitar una carpeta: verificar entradas inmediatas según modo; comparar nombre, tipo, identidad y metadatos. Actualizar los agregados conocidos. No leer contenido de ROMs ni recorrer automáticamente todos los descendientes.
4. Cambios profundos detectados de forma incompleta: marcar subárboles afectados como pendientes/parciales; un archivo que cambió de tamaño no necesariamente cambia mtime de su directorio padre. Ofrecer refresco recursivo explícito. No afirmar que un directorio está exacto si solo se verificó un nivel.
5. Cambios realizados por RetroTree: actualizar índice sólo tras resultado del sistema de archivos; invalidar/revisar rama tras éxito parcial o fallo. Reconciliar agregados, foco y tamaño real de volumen.
6. Opcional mientras abierto: notify / inotify (o API equivalente Windows) limitado a carpetas activas, eventos agrupados. Si pierde eventos o desborda cola, invalidar el alcance y ofrecer reescaneo. No mantener daemon residente ni asumir que registra cambios ocurrido con la app cerrada.

Modo manual: cargar la caché sin verificar ramas automáticamente. Modo inteligente (predeterminado): lo descrito. Reconstrucción completa disponible mediante solicitud explícita. La configuración para desactivar la persistencia queda pendiente. Véase CACHE_FORMAT.md para formato y recuperación.

## 3. Medición del espacio
- Guardar tamaño lógico de archivos, y asignado cuando pueda calcularse con semántica del FS (en Linux, st_blocks generalmente se expresa en unidades de 512 bytes; verificar en plataforma). Diferenciar archivos comprimidos/dispersos, enlaces duros y directorios.
- Propuesta: mapa por tamaño asignado cuando soportado de forma fiable, modo lógico alternativo; si no se conoce asignado, usar lógico y etiquetar. No mezclar silenciosamente ambas métricas.
- Directorios: sumar hijos según métrica y reglas de deduplicación, no confundir tamaño de entrada de directorio con suma de archivos. Guardar estado de incompletitud. Diferenciar contabilización de enlaces duros (identidad del mismo volumen) y tamaño que liberaría quitar sólo un enlace; no deduplicar por nombre.
- El espacio libre real del volumen y la suma bajo /roms no son la misma medida; hay metadatos, reservas, archivos externos a la raíz y diferencias de asignación. Un cambio en espacio libre indica posible cambio, pero espacio igual no prueba que el índice esté fresco.
- Mostrar estimación de recuperación y, después de operación, consultar capacidad antes/después; aclarar que procesos externos y asignación del FS pueden afectar la diferencia. No prometer una cifra exacta.
- Archivos cero, objetos especiales, errores de permisos, nombres no UTF-8 y profundidad extrema deben representarse o informar por separado; no confundir desconocido con cero.
- Límite de recursos, cancelación y resultados parciales explícitos; no seguir dispositivos, sockets, FIFOs ni pseudoarchivos como archivos normales.

## 4. Persistencia
Formato binario compacto versionado (candidato: serde + bincode con límites de deserialización); configuración y perfiles JSON. Índices por volumen/raíz/alcance. Ejemplo lógico:
```text
data/
  config.json
  input-profiles/
  cache/
    <volume-root-key>.idx
```
La ubicación física se determinará por plataforma y permisos. No escribir firmware ni almacenar archivos cacheados dentro de árboles que se contabilizan; si inevitable, excluir la ruta y protegerla. La caché no es autoridad para borrado.

- Validar cabecera, versión, tamaño, IDs, integridad y relaciones padre/hijo; no confiar en datos manipulados. Caché ausente/corrupta/incompatible: informar, invalidar y reconstruir bajo demanda; no borrar archivos del usuario.
- Guardar únicamente si hubo cambios relevantes, agrupando escrituras y al cierre limpio; autoguardado diferido configurable si la sesión es larga. No persistir cada evento.
- Escribir a temporal en el mismo directorio, validar, flush/sync según soporte y reemplazar de forma segura específica de plataforma, conservar versión anterior si falla. FAT/exFAT y Windows pueden tener características distintas; no garantizar atomicidad ante corte de energía sin pruebas.
- Al retirar o reemplazar volumen, invalidar referencias activas, no reutilizar caché de otra tarjeta. Si identidad persistente no se puede establecer, tratar caché como no confiable y solicitar verificación.
- Estimación: 100.000 registros de 96 bytes representan unos 9,16 MiB de datos base; nombres, índices auxiliares y overhead en RAM pueden incrementar la cifra. Medir, no prometer compresión específica.
- Priorizar lecturas de metadatos, evitar hashes/lectura completa para indexación ordinaria. El objetivo de reducir escaneos es principalmente latencia, energía y trabajo redundante; la lectura habitual de NAND es mucho menos problemática que ciclos de escritura/borrado. Evitar escrituras frecuentes de caché.

## 5. Borrado seguro (requisito crítico)
Tres etapas: plan no destructivo -> confirmación explícita -> ejecución validada. El MVP no necesita renombrar/mover ni papelera. Mover a papelera en la misma tarjeta no libera espacio; explicar que el borrado es permanente.

### Plan y previsualización
- Selección de archivo o carpeta existente dentro de una raíz de escritura aprobada. La raíz misma y sus ancestros no se pueden borrar.
- Validar rutas mediante componentes y operación relativa al directorio, no prefijos de strings (ej. /roms_evil no pertenece a /roms).
- Identificar volumen/raíz real, tipo, inodo/identidad cuando exista y recuento/tamaño estimado. Normalizar marcas duplicadas; si un directorio está marcado, no contar sus hijos otra vez.
- No permitir borrar grupos virtuales, mountpoints, dispositivos, raíces, directorios protegidos, app ni su caché. No ejecutar sobre /, /storage, /boot, /etc, /usr, rutas de sistema o equivalentes. Proteger también sus aliases reales.
- Carpetas sensibles de juegos (BIOS, saves, configuraciones de emuladores, ports): por defecto protegidas de borrado general cuando se identifican; definir política exacta y excepciones con el usuario después de inspeccionar ROCKNIX. No habilitar sobrescritura de protección del sistema en MVP.
- Mostrar lista, ruta/volumen, número de elementos, tamaños, permanencia y alertas. Si hay errores o contenido desconocido impedir borrado recursivo hasta resolver.
- La interfaz ofrece eliminación de la selección marcada o del elemento enfocado desde el menú contextual Y. Deduplica descendientes de directorios seleccionados y excluye agrupaciones virtuales. La estimación lógica y asignada se presenta como aproximación, nunca como espacio liberado garantizado.
- Confirmar mediante modal con cancelación predeterminada y gesto deliberado (UI_SPEC). Si el contenido/alcance cambia tras previsualizar, cancelar y generar plan nuevo.

### Ejecución
- Revalidar cada target justo antes de operar: identidad real cuando existe, volumen/montaje, pertenencia a raíz autorizada, permisos, tipo y plan. Si cambia o desaparece, no asumir que objeto nuevo es el autorizado.
- Linux usa descriptores y `openat2` con `BENEATH`, `NO_SYMLINKS` y `NO_XDEV`, compara dispositivo, inodo, tipo y tiempo observado, y usa `unlinkat` relativo al directorio. Los enlaces y archivos especiales encontrados en un borrado recursivo detienen esa operación. La comprobación reduce riesgos de cambios concurrentes, aunque no constituye una operación atómica frente a un proceso externo que sustituya un nombre entre la última comprobación y `unlinkat`; esa limitación requiere validación adicional antes de declarar garantías absolutas de carrera. Windows mantiene el borrado deshabilitado. Fallar cerrado si faltan protecciones requeridas.
- Borrar enlace simbólico explícitamente seleccionado solo como enlace, nunca seguir su destino; mostrar esta distinción y bloquear enlaces protegidos/raíz. No seguir enlaces durante recorrido recursivo. No cruzar mountpoints, incluyendo bind mounts dentro del mismo dispositivo.
- No usar rm -rf ni comandos shell construidos de rutas. No elevar permisos automáticamente. No intentar sobreescribir protecciones.
- Serializar mutaciones de una raíz y escaneos solapados. Mantener UI disponible y mostrar progreso. Cancelación detiene tareas posteriores, pero no restaura eliminaciones completadas; evitar prometer rollback.
- Registrar resultados reales por elemento; errores parciales, cambios externos y desmontaje invalidan rama y bloquean siguientes acciones de riesgo. Nunca actualizar todo como borrado si falló una parte.
- Tras éxito parcial o cancelación, reconciliar los padres afectados con un listado real independientemente de Smart/Manual. Persistir cambios, recalcular agregados ascendientes, consultar capacidad y actualizar mapa/lista/marcas/foco. Si falla la reconciliación, marcar la rama como desactualizada. «Actualizar directorio» realiza una actualización recursiva explícita de la carpeta indicada o abierta, sin escaneo completo del volumen.

## 6. Pruebas y verificación
En tempdir exclusivo, con archivos ficticios, no usar directorios del usuario ni discos reales. Probar primera carga, caché reabierta sin escaneo completo, modificaciones profundas no detectables superficialmente, sustitución de volumen/identidad simulada, caché truncada/malformada, cancelación, acceso denegado, symlink externo/circular/roto, junctions Windows cuando disponibles, hardlinks y doble marcado padre-hijo, montaje anidado simulado (prueba real solo en entorno aislado autorizado), rutas engañosas y operaciones parciales. Incluir simulación de sustitución de target entre plan y ejecución. No marcar como validadas garantías de carrera o montajes si solo se usaron mocks. En la consola probar únicamente una raíz temporal autorizada y backup si se realiza alguna escritura.

## Identidades volátiles y operaciones Smart en Alpha 6.5.5

Las identidades guardadas en el índice pueden provenir de otra sesión de montaje. La confianza no se infiere de un patrón u offset de inodo. Linux consulta el tipo de sistema de archivos y un contexto de montaje por raíz, sin consultas adicionales por entrada. En exFAT/FAT, una diferencia exclusiva de identidad se puede tratar como reasignación histórica solo cuando el volumen coincide, el mtime observado coincide, la entrada sigue siendo un directorio y el contexto actual es conocido. Se actualiza el ID del índice y se conserva el agregado y estado de completitud anteriores. No se marca completa una rama incompleta. Cualquier cambio adicional sigue el camino ordinario de invalidación o reconciliación.

La época es transitoria y no se serializa. Los cambios del journal se reproducen con la misma comprobación acotada, y un segmento RTC/1 histórico solo se reutiliza si además coinciden ruta, ámbito, generación y mtime. La raíz del segmento adopta la identidad actual observada antes de componer la vista. Esto conserva RTCACHE4/v2 y RTC/1. Si el contexto es desconocido, el volumen difiere, el sello difiere o la evidencia no es suficiente, se mantiene el comportamiento conservador.

Esta regla no demuestra que todos los descendientes sigan sin cambios cuando exFAT presenta el mismo mtime de directorio. Smart sigue limitado por los metadatos disponibles y no detecta modificaciones que no alteran las señales observables. Las identidades históricas nunca autorizan el borrado. La eliminación conserva su propia revalidación actual de identidad, tipo, volumen, enlaces y límites de montaje.

Para una captura física ligera en ROCKNIX se pueden activar las variables por separado antes de lanzar una sola instancia:

```sh
RETROTREE_TRACE_PERFORMANCE=1 /storage/.config/retrotree/retrotree --scan-root /roms --cache-dir /storage/.config/retrotree/cache
RETROTREE_TRACE_SMART=1 /storage/.config/retrotree/retrotree --scan-root /roms --cache-dir /storage/.config/retrotree/cache
RETROTREE_TRACE_INTEGRITY=1 /storage/.config/retrotree/retrotree --scan-root /roms --cache-dir /storage/.config/retrotree/cache
```

`RETROTREE_SMART_TRACE=1` conserva el modo histórico detallado que combina Smart e Integrity. Performance informa enumeración, actualización, aplicación/agregación, codificación, escritura síncrona, publicación, cantidades y bytes. No sustituye una medición de memoria ni una validación ARM64. Estas opciones están apagadas por defecto.
