# Caché persistente de RetroTree

Formato v2 aceptado provisionalmente en fase 3. La lectura de v1 sigue disponible. Las pruebas físicas de FAT/exFAT y recuperación ante cortes eléctricos permanecen pendientes.

## Elección

Se eligió un formato binario propio con base y diario. Permite controlar límites, nombres nativos y escrituras por cambio sin dependencias de serialización adicionales. El coste es mantener el lector, sus pruebas y las migraciones.

| Alternativa | Evaluación |
| --- | --- |
| bincode | Serialización binaria sencilla y rápida. El esquema, las transacciones y los cambios parciales seguirían siendo responsabilidad de RetroTree. |
| postcard | Formato compacto orientado a entornos restringidos, basado en Serde. Tampoco proporciona un índice mutable ni recuperación transaccional. |
| SQLite | Transacciones y actualizaciones por páginas maduras. Implica integrar y configurar SQLite, medir páginas, diario y checkpoints en microSD. Sigue siendo una alternativa si el diario propio resulta insuficiente. |
| Binario propio | Control del formato, del tamaño de registros y de la escritura de deltas. Requiere validación estricta y pruebas de corrupción. |

Referencias consultadas: [bincode](https://docs.rs/bincode/2.0.1/bincode/), [postcard](https://docs.rs/postcard/latest/postcard/), [transacciones SQLite](https://www.sqlite.org/atomiccommit.html), [WAL de SQLite](https://www.sqlite.org/wal.html). No se midieron estas alternativas en condiciones equivalentes.

## Formato v2

Todos los enteros son little-endian. La cabecera contiene `RTCACHE3` y una versión u32. Cada registro contiene longitud u64, contenido, checksum FNV-1a de 64 bits y marcador `CMIT`. El checksum detecta daños accidentales y carece de autenticación criptográfica.

La base (tipo 0) contiene plataforma, identidad del volumen y del directorio raíz, raíz lógica y real, fecha del último escaneo completo y de la última verificación, muestras de errores y árbol. Los nodos se escriben en orden de padres anteriores a hijos, con índice de padre u32, nombre nativo, tipo, tamaños opcionales, modificación en nanosegundos, identidad opcional de enlace duro, completitud propia y fecha de verificación. Cada campo opcional lleva una etiqueta de presencia. Los nombres son UTF-16LE sin pérdida en Windows y bytes nativos en Linux. Las rutas relativas se codifican por componentes. Los tamaños de directorios se reconstruyen a partir de sus hijos. La versión 1 sigue siendo legible; carece de fecha global de última verificación en la base. Compactar la convierte a v2.

El diario contiene secuencia, fecha y ruta relativa. El tipo 3 guarda nombres eliminados y entradas añadidas o modificadas de un directorio. El tipo 2 guarda una rama completa solicitada explícitamente. El lector admite también el tipo 1 de listado completo. No hay compresión. Límites actuales de 2 millones de nodos, profundidad 256 en la lectura, 256 MiB por registro, 1 GiB por archivo y 10.000 registros de diario.

## Recuperación y escritura

La base se escribe en un temporal exclusivo del mismo directorio, se sincroniza y se renombra sobre el destino. En Unix se sincroniza también el directorio. Una actualización agrega un registro y sincroniza el archivo. Una cola incompleta se ignora y se recorta antes de la siguiente escritura; un registro completo inválido, versión desconocida o identidad incorrecta exige reconstrucción explícita. Un bloqueo de archivo impide dos escritores simultáneos. Una reconstrucción parcial no reemplaza una caché existente. Un escaneo cancelado tampoco la reemplaza.

La persistencia depende de las garantías del sistema de archivos y del dispositivo. No se ha probado un corte eléctrico real, ni FAT/exFAT en la consola. Una escritura fallida invalida la sesión en memoria para el consumidor; el diagnóstico la descarta y vuelve a abrir la caché.

Los cambios verificados sin diferencias no se escriben. Por ello la fecha de una verificación sin cambios puede perderse al reiniciar, salvo que se compacte. Al alcanzar el límite del diario se requiere compactación o reconstrucción explícita. Una actualización recursiva con cambios guarda la rama completa. Se recomienda una ubicación privada de caché fuera de las raíces escaneadas.

## Identidad y frescura

Windows utiliza el GUID del volumen y el identificador del directorio raíz. Linux requiere un UUID inequívoco en `/dev/disk/by-uuid` y el inodo raíz. Una ruta lógica distinta obtiene una caché independiente aunque apunte al mismo directorio. Si falta identidad verificable, se informa de la limitación y se realiza un escaneo en memoria sin reutilizar ni guardar caché. UUID clonados, identificadores reciclados y cambios de montaje durante una operación siguen requiriendo cautela.

En modo inteligente se verifica el listado inmediato al entrar en un directorio. La acción de actualizar una rama hace un escaneo recursivo explícito. En modo manual navegar no consulta el sistema de archivos. La reconstrucción completa es explícita. Se consultan metadatos de cada entrada verificada, porque el mtime del directorio no revela cambios de contenido de sus archivos. Las ramas no visitadas pueden estar desactualizadas. Las marcas de directorio antes y después ayudan a detectar cambios concurrentes sin ofrecer una instantánea transaccional del sistema de archivos.

Un fallo de verificación conserva la última versión persistida y marca la rama como incompleta durante la sesión del diagnóstico. La advertencia de frescura permanece al reiniciar.

Los agregados se recalculan en los antecesores. Si hay identidades de enlaces duros, se recalcula el reparto global para evitar doble conteo. La caché nunca autoriza borrados. No existe monitorización permanente.

## Lectura y compactación

La lectura usa un `BufReader` de 64 KiB. El checksum se calcula mientras se decodifica cada registro. El índice permanece provisional hasta validar el marcador y el checksum de todos los registros. Se comprueban límites antes de leer nombres y se amplían los vectores según los nodos realmente decodificados. Para detectar nombres hermanos duplicados se ordenan identificadores que referencian los nombres del índice. No se conserva una copia de cada nombre. Los deltas pequeños se reproducen sobre los hijos afectados, evitando copiar todo el listado.

La acción explícita K genera una base nueva desde el índice en RAM sin recorrer la raíz. Conserva las fechas, las marcas de completitud y los errores. Usa el mismo reemplazo mediante temporal que una reconstrucción. La escritura requiere espacio para la base nueva y memoria temporal para serializarla. La cancelación antes del reemplazo conserva el archivo anterior.

No hay compactación automática. Conviene considerarla cuando el diario represente una fracción importante de la base o acumule miles de registros y su reproducción afecte al arranque. Comparar los bytes del diario con el tamaño de la base y medir el tiempo de carga ayuda a decidir. Cerca de 10.000 registros o 1 GiB se debe compactar o reconstruir antes de añadir más cambios. Compactar escribe toda la base y consume ciclos de escritura de la tarjeta.

En FAT/exFAT deben comprobarse en hardware el reemplazo, bloqueo, sincronización y recuperación ante pérdida de energía. Sus marcas de tiempo y su resolución pueden limitar la detección de cambios del mismo tamaño. Una identidad de volumen no verificable activa el escaneo en memoria sin persistencia. No se ha validado un corte eléctrico real ni la semántica de estos sistemas en ROCKNIX.
