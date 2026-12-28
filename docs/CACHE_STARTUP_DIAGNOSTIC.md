# Diagnóstico de inicio y mantenimiento de caché

Estado: Alpha 6.5.1 incorpora correcciones de navegación y recuperación derivada para Ports, con fixtures Windows aprobadas. El formato RTCACHE4/v2 y el formato de segmentos RTC/1 se mantienen. Linux ARM64 y la validación física en XF40H siguen pendientes. No hay push, tag ni publicación.

## Diagnóstico del RTC de XF40H

El archivo `rt-2a2c1f51f5806129.rtc` se leyó desde su ubicación original y se copió a un fixture temporal para abrirlo y compactarlo con el parser y el mecanismo existentes. El original permaneció intacto. La equivalencia se comprobó sobre nodos activos alcanzables, por ruta y por sus propiedades observables, antes y después de compactar.

| Medida | Resultado |
| --- | ---: |
| Archivo original | 23.472.330 bytes |
| Base persistida, incluido el frame | 4.237.926 bytes |
| Journal | 19.234.392 bytes |
| Registros | 8.675 |
| Slots de nodo | 77.408 |
| Nodos activos | 76.143 |
| Lectura y replay en Windows, una ejecución diagnóstica | 3.972 ms |
| Compactación de la copia en Windows | 659 ms |
| Caché compactada | 7.087.773 bytes |
| Reapertura de la copia compactada en Windows | 551 ms |

En varias ejecuciones diagnósticas de Windows, la decodificación de la base ocupó aproximadamente 350–710 ms y el replay del journal aproximadamente 3,47–3,91 s. La medición de una ejecución de 3.972 ms corresponde al `open` completo. El journal representaba 81,9 % del archivo y medía unas 4,54 veces la base original. La compactación redujo el archivo aproximadamente 69,8 % y conservó el digest semántico del índice. El checksum del archivo original coincidió antes y después.

Estos resultados respaldan que el journal es un coste dominante de `cache::open` en este caso. No explican por sí solos todo el intervalo físico de unos 5,5 s hasta el mapa ni sustituyen mediciones ARM64. Las mediciones Windows y las observaciones físicas históricas tampoco constituyen una comparación controlada.

En la XF40H, el usuario informó una compactación con `VmHWM` de 65.220 a 70.512 KiB, `VmRSS` de 65.220 a 65.336 KiB, `VmSwap` en 0 y dos threads antes/después. El incremento máximo fue 5,17 MiB y el residual aproximado 0,11 MiB. La duración percibida fue de unos 100 ms o menos, sin cronómetro instrumentado. Se registra como evidencia física comunicada, no como medición repetible de Alpha 6.5 ni como prueba de recuperación ante interrupciones.

### Defecto de completitud corregido

La comparación semántica encontró que el replay de un cambio en una carpeta podía poner `own_complete` en falso sin invalidar su agregado `complete`. Al compactar, la reconstrucción agregada corregía ese estado, por lo que la compactación cambiaba la completitud observable. `apply_small_delta` y `refresh_listing` ahora invalidan ambos estados cuando cambian los metadatos observados de una carpeta. Una prueba de regresión cubre las dos rutas. La prueba de compactación conserva y vuelve a abrir una rama incompleta.

## Fase A — compactación adaptativa

La compactación automática requiere todas estas condiciones:

- Sesión persistente válida.
- Al menos 512 registros.
- Journal de al menos 4 MiB.
- Journal igual o mayor que la base.

El umbral combina volumen absoluto, proporción frente a la base y una cantidad mínima de cambios. Así evita compactaciones frecuentes de journals pequeños y no depende del tiempo de replay de un arranque concreto. El RTC físico de 19,2 MB y 8.675 registros tardó varios segundos en replay en Windows, mientras una referencia de 109 KiB y 1.000 registros tardó 6,91 ms. La evidencia apoya evitar replay prolongado, pero no determina un umbral óptimo. Los 4 MiB, 512 registros y la comparación con la base son una política conservadora inicial, pendiente de más mediciones en distintas tarjetas y hardware.

La tarea empieza después de que se presenta el primer mapa. En modo Smart espera además a que concluya su reconciliación. El worker conserva el bloqueo escritor único y mantiene la sesión como único índice editable. La interfaz conserva una referencia `Arc` al mismo índice para permitir navegación de solo lectura. Mientras corre el mantenimiento, se bloquean las operaciones que modificarían archivos o el índice. Cerrar la aplicación cancela el trabajo. No se duplica el índice completo, aunque la serialización construye un buffer de la base durante el guardado.

Antes de guardar se comprueba el espacio libre requerido para el archivo temporal. La caché se escribe a un archivo nuevo, se sincroniza y se reemplaza mediante rename. Si la escritura o el reemplazo fallan, el temporal se limpia y se vuelve a abrir la caché válida disponible para sincronizar el estado de la sesión con el archivo. Un cambio externo en el espacio libre entre la comprobación y la escritura aún puede provocar un error, que conserva la copia anterior hasta el reemplazo.

La instrumentación opcional `RETROTREE_STARTUP_TRACE=1` registra el motivo de política, tamaños de base y journal, número de registros antes de compactar, nodos, duración real, tamaño final y resultado. El chequeo se activa después del primer Treemap y vuelve a evaluarse cuando cambia el tamaño persistido tras una operación. El worker único coordina con Smart, eliminación, actualización y escritura. No se exige compactar al cerrar. La navegación de lectura sigue disponible mediante el snapshot `Arc`; el worker conserva el escritor único. La instrumentación no añade un proceso ni un thread permanente.

## Fase B — implementación local de Alpha 6.5

### Componentes

1. **Índice principal:** conserva directorios de `ports` inmediatos y un agregado por instalación. El agregado guarda tamaño lógico y asignado cuando es fiable, identidad, marca de modificación, completitud y generación.
2. **Índice detallado secundario:** guarda un segmento independiente por instalación, con scope, ruta, identidad, marca de modificación, generación y checksum. Se carga o construye desde el worker al entrar. Está desactivado por defecto.
3. **Vista compuesta temporal:** al pedir detalles se integra el segmento o resultado escaneado en una copia del índice para navegación. La caché secundaria no autoriza operaciones destructivas. Al salir se recupera el snapshot primario.

### Persistencia y coherencia

RTCACHE4 persiste la generación y los tamaños de cada agregado. RTCACHE3 se regenera completamente al abrir Alpha 6.5, sin migrador. Cada segmento secundario se valida con scope, ruta, identidad observada y generación. Un Smart que abre detalles recorre la instalación real, porque un cambio profundo puede dejar iguales los metadatos de la raíz inmediata. La verificación manual puede reutilizar el segmento persistente. Los archivos secundarios usan checksum, escritura temporal, sincronización y reemplazo atómico. La caché principal conserva su lock escritor. La limpieza de segmentos válidos obsoletos ocurre después de guardar correctamente la base principal.

El índice principal seguiría siendo la fuente inmediata del mapa y no dependería de la carga secundaria. La eliminación continuaría revalidando filesystem real, tipo, identidad, raíz y volumen. La caché secundaria nunca autorizaría borrado. La reconciliación de una eliminación actualizaría el agregado principal e invalidaría el segmento detallado afectado.

### Modos de escaneo y navegación

- **Smart:** el inicio conserva la enumeración superficial. Las instalaciones se representan con sus tamaños calculados por el escaneo inicial. Al entrar en una instalación se recorre esa rama para verificar datos actuales, sin escanear las demás instalaciones.
- **Complete:** hace el recorrido inicial y reemplaza cada instalación inmediata por un agregado con tamaño real. Con profundidad desactivada no persiste descendientes en el índice principal.
- **Manual:** abre la caché existente. Al entrar puede cargar el segmento secundario persistido; si no existe, escanea esa instalación una vez para la vista actual.
- **Preferencia profunda:** apagada de fábrica, persiste fuera del índice. Al activarse prepara segmentos de instalaciones ya agregadas en el worker. La interfaz muestra progreso y admite cancelar.
- **Coherencia:** cambios observados que invalidan un agregado obligan a recalcular la rama y nueva generación. Los detalles Smart siempre refrescan su subárbol. Las reconciliaciones destructivas usan el flujo incremental existente y no un escaneo completo del volumen.

### Costes, riesgos y mitigaciones

- **RAM:** la agregación reduce nodos persistidos en el índice principal. Una vista compuesta temporal clona el índice principal y añade una instalación detallada, lo que puede elevar el pico. Falta medirlo en el RK3326 y con la mayor instalación real.
- **Consistencia:** el riesgo principal es que agregado y segmento queden en generaciones distintas tras una interrupción. El vínculo por identidad/generación permite rechazar el secundario y reconstruir solo esa instalación.
- **Almacenamiento:** varios archivos pueden aumentar overhead, fragmentación y escrituras pequeñas. Segmentar por instalación mejora aislamiento y actualización localizada, pero debe medirse frente a un único secundario con índice de segmentos.
- **Rendimiento:** el mapa principal no esperaría por Ports detallado. Los recorridos para agregados pueden seguir siendo costosos en instalación inicial o cuando cambia una instalación completa. No se fija una penalización en segundos antes de medir.
- **Semántica:** mantener distintos los estados de agregado calculado, detalle no solicitado, detalle cargando, detalle disponible e incompleto real. Los grupos virtuales y tamaños reales no deben confundirse.
- **Seguridad:** normalizar y validar rutas en el límite del adaptador, conservar límites de raíz/volumen y revalidar filesystem antes de borrar. Pruebas de interrupción deben usar solo fixtures temporales.

### Riesgos y trabajo pendiente

- La caché agregada rompe deliberadamente la compatibilidad con RTCACHE3. La primera apertura recorre el volumen y puede tardar varios minutos. La preferencia de profundidad se guarda aparte. No se modifican ROMs.
- La vista compuesta clona el índice primario, así que la reducción de tamaño en disco no garantiza un pico de RAM menor al entrar en Ports.
- La eliminación sigue verificando rutas y filesystem real. Las fixtures cubren que el agregado no se use como única fuente de autorización, pero la prueba de eliminación física en Alpha 6.5 queda pendiente.
- Interrupción de escritura de segmento, recuperación tras fallo de persistencia, presión de espacio y comportamiento de desconexión física requieren pruebas adicionales. El guardado atómico conserva el segmento previo hasta reemplazo, y un segmento con scope/generación incorrectos se rechaza.
- Pendiente validación en Linux ARM64 y hardware XF40H de tiempos de arranque, primera regeneración, compactación adaptativa, uso de RAM, entrada/salida de Ports, cancelación y actualización/desinstalación de ramas.

## Diagnóstico de regresiones de Alpha 6.5.1

El índice principal agrega cada instalación de Ports y conserva su tamaño real. El worker también produce una vista compuesta temporal con los descendientes detallados. La interfaz antes prefería el índice de la sesión principal aunque ya existiera esa vista, así que el usuario entraba en una instalación sin que Mapa o Lista encontraran descendientes. La interfaz ahora prioriza el snapshot activo. Una prueba de UI abre una instalación con segmento profundo persistido y verifica contenido en ambas vistas y retorno mediante B.

La cancelación de `LoadPortsDetails` antes no guardaba un checkpoint del navegador. Al terminar el worker, la reconciliación contra el índice principal eliminaba el historial, y la siguiente B abría el menú. Alpha 6.5.1 conserva el checkpoint al iniciar la carga. Una prueba de UI cancela desde Ports y confirma que B vuelve primero a la raíz global, conservando el orden esperado.

Los segmentos Ports son datos derivados. Si el archivo secundario está truncado o su frame/checksum/datos son inválidos, Alpha 6.5.1 lo trata como ausente y vuelve a escanear solo la instalación solicitada. Errores de acceso al directorio, enlaces simbólicos, rutas fuera de caché y cancelación siguen propagándose. Una fixture temporal corrompe el segmento secundario, reabre RTCACHE4, reconstruye el detalle y verifica que el agregado principal y su completitud permanezcan correctos.

El escáner marca `Boundary` y `Unknown` incompletos porque no puede asegurar el contenido ni los tamaños que contienen. Smart antes intentaba re-aplicar una lista inmediata estable con esas entradas como si fuera una actualización corriente, lo cual falla en validación y podía repetir la recuperación. Ahora deja esa rama incompleta, registra el motivo y sigue con directorios recuperables. No cambia el criterio de completitud ni atraviesa puntos de montaje. Las fixtures Windows verifican la clasificación de esas entradas, pero no simulan un límite de volumen Linux real.

Los tamaños agregados se verificaron con dos instalaciones, una carpeta convencional fuera de Ports y los modos de profundidad activado/desactivado, antes y después de cargar el detalle y tras reabrir la caché. En esas fixtures no hubo cambios de tamaño ni doble contabilización. La discrepancia física RT-018 aún carece de un conjunto de rutas y tamaños esperados/observados, por lo que permanece abierta.

`Session.disk_bytes` es el tamaño del archivo RTCACHE4 principal, no la suma de los segmentos Ports. La inspección SSH confirmó 2,6 MiB + 4,0 MiB de segmentos y no confirmó pérdida física. Aún hace falta capturar la pantalla/log de un arranque que muestre 0 B para explicar la observación RT-020.

### Trazas de diagnóstico opcionales

- `RETROTREE_SMART_TRACE=1` informa comprobaciones, razones, duración y hasta 32 incidencias de escaneo por recorrido.
- `RETROTREE_PORTS_TRACE=1` informa si falta un segmento, si su identidad/generación no coincide, si es inválido o si se cargó.
- `RETROTREE_INPUT_TRACE=1` informa transiciones D-Pad/stick y los disparos del temporizador de repetición. No altera umbrales ni controles.
- `RETROTREE_STARTUP_TRACE=1` conserva las etapas de inicio, carga de caché, primer mapa y resultado del worker.

La repetición derecha observada físicamente sigue abierta. Sin la traza no se puede distinguir repetición esperada de una dirección sostenida, un stick por encima del umbral, eventos de D-Pad o foco movido por otro flujo.

## Validaciones y límites

La validación de Alpha 6.5.1 se registra en PROGRESS.md al completar la ejecución local. Los fixtures destructivos y de persistencia usan directorios temporales. Windows no acredita compilación Linux x86_64, ABI ARM64 ni comportamiento en la XF40H.

### Procedimiento físico pendiente para XF40H

Se necesita un binario ARM64 de Alpha 6.5.1 obtenido mediante compilación local en Linux o un artefacto autorizado de Experimental ROCKNIX ARM64. Alpha 6 no incluye las nuevas trazas, así que la medición exige Alpha 6.5.1. No reemplazar manualmente archivos de instalación desde una sesión de diagnóstico. Antes de cada ejecución, cerrar RetroTree y comprobar que no queda una instancia activa. Las trazas se mantienen en la tarjeta y no requieren telemetría.

```sh
mkdir -p /storage/.config/retrotree/diagnostics
pgrep -x retrotree >/dev/null && echo "RetroTree ya está ejecutándose" && exit 1
RETROTREE_STARTUP_TRACE=1 RETROTREE_SMART_TRACE=1 \
RETROTREE_PORTS_TRACE=1 RETROTREE_INPUT_TRACE=1 RUST_BACKTRACE=full \
  /storage/.config/modules/RetroTree.sh \
  > /storage/.config/retrotree/diagnostics/alpha651-ports.log 2>&1 &
echo $!
```

No lanzar otra instancia mientras este PID siga activo. Desde otra sesión SSH se puede comprobar con `pgrep -af retrotree`. Cerrar normalmente con los controles de RetroTree, confirmar que `pgrep -af retrotree` ya no muestra una aplicación activa y entonces guardar el archivo. Para copiarlo a la PC, usar `scp root@<IP-XF40H>:/storage/.config/retrotree/diagnostics/alpha651-ports.log .`.

La traza de Smart muestra rutas, razones, duración y hasta 32 errores por exploración. `RETROTREE_PORTS_TRACE` muestra carga, ausencia, corrupción o discrepancia de generación de segmentos. `RETROTREE_INPUT_TRACE` registra los cambios de dirección analógicos con valores X/Y, las transiciones de D-Pad/stick y cada repetición programada. Un `source=repeat` es el repetidor interno de 350 ms iniciales y 120 ms por paso. Las trazas por sí solas no demuestran un defecto hasta correlacionarlas con la secuencia física del mando y el foco visible.

Alpha 6.5.1 mantiene el formato de Alpha 6.5. Si la instalación de prueba ya usa Alpha 6.5, comprobar que el log contiene `cache_base_decode_complete` y `cache_journal_replay_complete`, y que el origen recibido por la UI es `Cache`. Una instalación que aún tenga RTCACHE3 de Alpha 6 hará la regeneración de formato que ya era necesaria desde Alpha 6.5. Esperar a que termine y cerrar normalmente. En todos los casos medir `first_treemap_presented` frente al fin del worker.

Repetir el lanzamiento en Smart sin cambiar archivos y guardar la salida como `alpha65-smart-second-open.log`. Comparar tiempo hasta `first_treemap_presented` con el tiempo de finalización del worker. La política de compactación registra `automatic_cache_compaction_policy_checked`; una caché pequeña debe indicar aplazamiento por umbrales y no compactar.

Para comprobar detección profunda localizada, crear un fixture de prueba exclusivo en `/roms/ports/RetroTree_Alpha651_Test/` antes del primer escaneo, con un subdirectorio `data` y un archivo de texto. Tras cerrar el Analizador, crear otro archivo dentro de `data` por SSH. Abrir Smart, entrar solo en `RetroTree_Alpha651_Test` y comprobar que la vista detallada incluye el archivo nuevo y que el log muestra un trabajo `load_ports_details`. No usar los datos reales de un juego como fixture. Retirar únicamente los archivos del fixture y sus directorios vacíos después de cerrar el Analizador.

Para recuperar cada log desde la PC, ejecutar `scp root@<IP-XF40H>:/storage/.config/retrotree/diagnostics/alpha65-smart-second-open.log .` y repetir con el nombre del primer log. Para capturar memoria durante compactación, localizar el PID de `retrotree` mientras se ejecuta y consultar `grep -E 'VmRSS|VmHWM|VmSwap|Threads' /proc/<PID>/status` antes y después del evento `automatic_cache_compaction_finished`. Adjuntar el log y las cuatro líneas de estado, además de indicar tarjeta, firmware, modo y tamaño de caché. No inferir una compactación física si los umbrales no se alcanzaron.
