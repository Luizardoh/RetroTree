# RetroTree Manager

## Registro anterior — versiones independientes y paquete alpha.6

RetroTree analizador se incrementa a `0.1.0-alpha.6`; RetroTree Manager permanece en `0.1.0-alpha.1`. `scripts/package-manager.py` lee ambos manifiestos con Cargo Metadata. El nombre, manifiesto y checksum del tarball usan la versión del analizador. Los ZIP del Manager usan la versión propia del Manager. El ZIP offline contiene el tarball del analizador generado en la misma ejecución, y Manager compara versiones con SemVer estándar. La actualización no requiere desinstalación previa. La caché y preferencias siguen fuera de las rutas de reemplazo del analizador.

El workflow Experimental ROCKNIX ARM64 comprobará estas dos versiones, verificará el checksum de `retrotree-v0.1.0-alpha.6-rocknix-arm64.tar.gz` y confirmará que el ZIP offline del Manager contiene el tarball y el checksum. La compilación y generación ARM64 deben completarse en el runner nativo antes de considerar disponibles esos artefactos.

## Validación física offline alpha.1 → alpha.2

El usuario confirmó que RetroTree Manager `0.1.0-alpha.1` actualizó la instalación existente del analizador de alpha.1 a alpha.2 mediante un paquete local offline. La actualización terminó sin incidencias y no requirió desinstalación previa. Esto valida esa transición física concreta, no la futura alpha.2 → alpha.6 ni las actualizaciones online de M2.

Para alpha.6 se mantiene la comparación SemVer normal y la prueba automatizada verifica que una instalación alpha.2 identifique alpha.6 como versión más reciente. Las notas independientes están en [RetroTree CHANGELOG](../CHANGELOG.md) y [Manager CHANGELOG](../manager/CHANGELOG.md). Los ZIP experimentales llevan copias externas de ambos changelogs, fuera del TAR instalable del analizador, cuyo manifiesto de archivos permanece sin cambios para compatibilidad con Manager alpha.1.

Mostrar las notas entre la versión instalada y la disponible queda como mejora futura. Debe cubrir las actualizaciones online de GitHub Releases y los paquetes locales, sin cambiar ahora el protocolo ni añadir dependencias de red.

## Estado al 23 de diciembre de 2026

M1 y M2 permanecen abiertos. El código incluye el gestor SDL2, validación de paquetes TAR.GZ, planificación, diario persistente para Linux, preferencias JSON y el adaptador HTTPS de GitHub Releases. El empaquetador genera ZIP offline y online a partir de ejecutables ARM64 verificados. No se ha generado un ZIP instalable real ni se ha compilado el adaptador Linux en esta sesión.

El usuario también confirmó que, en hardware, tres pruebas físicas de eliminación del analizador pasaron: cancelar, eliminar un archivo individual y eliminar un directorio recursivamente. La selección/eliminación múltiple todavía requiere validación física. Estos resultados corresponden a RetroTree y no cambian el estado de publicación del Manager.

## Primera validación física en XF40H

El usuario informó que la primera distribución experimental ARM64 arrancó desde Ports y renderizó correctamente a 720 × 720. El Manager identificó `aarch64` y la versión `0.1.0-alpha.1`. No se intentó instalar desde el Manager. La instalación manual anterior y su caché permanecieron intactas.

El `/etc/os-release` observado contiene `OS_NAME="ROCKNIX"` y `OS_BUILD="rocknix"`, además de `OS_VERSION="20260809"`. No contiene el campo estándar `ID` ni existe `/etc/rocknix-release`. El detector previo solo comparaba líneas `ID=rocknix` o `ID=aurknix` completas. Por eso rechazó ese firmware antes de abrir `/storage/.config` o inspeccionar componentes. El mensaje «RetroTree sin instalar» fue el valor inicial de la UI después de fallar la inspección. La falta de recibo por sí sola no explica ese mensaje porque la detección de archivos manuales no llegó a ejecutarse.

El detector ahora lee asignaciones de texto sin interpretarlas como shell y reconoce tokens `rocknix` y `aurknix` en `ID`, `NAME`, `OS_NAME` y `OS_BUILD`, sin atarse a una organización, versión o dispositivo. La comprobación ARM64 y las capacidades de los directorios requeridos siguen siendo requisitos independientes para operar. La ausencia de recibo se clasifica como instalación manual de versión desconocida solo cuando coinciden el ejecutable ELF, las plantillas de lanzador y autostart, y el módulo Tools existente. Archivos parciales o ajenos quedan como instalación incompleta. No se infiere la versión del ejecutable manual.

La migración manual sigue requiriendo vista previa y confirmación explícita. La transacción respalda los destinos administrados antes de sustituirlos y conserva caché y preferencias porque no son destinos de escritura. Un componente ajeno o modificado bloquea la operación. El autostart `090-retrotree` permanece en el conjunto transaccional para restaurar el lanzador Tools con el mecanismo probado. La migración no se ha ensayado en la XF40H.

La pantalla de red ya indica «Red deshabilitada» cuando esa preferencia está apagada. Al habilitarla informa «Conectividad no comprobada» hasta que el usuario consulta versiones. Esa acción muestra consulta, conexión disponible o error. No se realizan sondeos automáticos.

La resolución de Cargo se completó desde PowerShell local. `cargo fetch --locked` y `cargo fetch --offline --locked` terminaron correctamente. La caché privada está en `G:\Git\RetroTree\.cargo-home` y está excluida de Git mediante `/.cargo-home/`. El error anterior de conexión a index.crates.io:443 correspondía al entorno restringido y ya no bloquea las comprobaciones offline.

## Verificación de dependencias

Se compararon las entradas de Cargo.lock con HEAD. No se eliminaron versiones previas de crates del registro. La entrada del proyecto cambió de 0.1.0 a 0.1.0-alpha.1 y se añadieron las dependencias necesarias del gestor. El inventario de licencias declaradas para los crates añadidos, incluidas las dependencias transitivas de otras plataformas, está en [MANAGER-LICENSES.md](MANAGER-LICENSES.md). Los empaquetadores copian los textos de licencia del grafo de distribución ARM64 y los avisos de Rust y SDL.

| Crate | Versión fijada | Licencia | Uso |
|---|---|---|---|
| semver | 1.0.28 | MIT OR Apache-2.0 | Versiones y canales |
| sha2 | 0.10.9 | MIT OR Apache-2.0 | SHA-256 |
| flate2 | 1.1.10 | MIT OR Apache-2.0 | Gzip acotado |
| serde | 1.0.228 | MIT OR Apache-2.0 | Tipos JSON |
| serde_json | 1.0.151 | MIT OR Apache-2.0 | Manifiestos, recibos y preferencias |
| tar | 0.4.46 | MIT OR Apache-2.0 | Lectura de entradas TAR |
| reqwest | 0.12.28 | MIT OR Apache-2.0 | HTTPS con rustls |
| rustix | 1.1.6 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | Operaciones Linux relativas a descriptores |

Cargo.lock es la fuente de versiones transitivas. No se modificaron algoritmos criptográficos ni se implementaron parsers, descompresores o clientes HTTPS propios.

## Contratos y seguridad

- `Packages`, `Releases` e `Installer` separan proveedores de paquetes, red e instalación. El modo `--demo` utiliza memoria y no accede a la red ni modifica la instalación.
- El TAR.GZ requiere manifiesto JSON de versión 1, SemVer, SHA-256, rutas permitidas únicas, tamaños acotados y lanzadores idénticos a las plantillas del gestor. No se extraen rutas del archivo directamente al sistema.
- La plataforma Linux requiere ARM64 y un identificador ROCKNIX/AURKNIX reconocido. Usa descriptores relativos y openat2 sin enlaces ni cruces de montaje bajo la raíz de configuración, bloqueo y comprobación de archivos administrados. Revalida la vista previa, revisiones y procesos antes de escribir.
- La transacción guarda respaldos y un diario sincronizado antes de cambiar archivos. La recuperación comprueba hashes y se detiene ante cambios externos. Se conservan caché y configuración del analizador. La migración manual requiere confirmación explícita.
- SHA-256 detecta corrupción. Un checksum descargado del mismo origen que el paquete no ofrece autenticidad independiente. La confianza depende del repositorio y de HTTPS.
- El cliente GitHub consulta Releases públicas sin credenciales y descarga solo al habilitar la red y solicitar una operación. Aplica límites de tiempo, tamaño y redirecciones. La cancelación se comprueba entre lecturas y no interrumpe una transacción crítica.

## Paquetes locales

El directorio es `packages` junto al ejecutable del gestor. En el ZIP offline corresponde a `retrotree-manager/packages/` desde la raíz extraída. Por ejemplo, si se extrae en `/roms/ports/`, la ruta será `/roms/ports/retrotree-manager/packages/`. El lanzador usa la ubicación del ejecutable, sin depender del directorio de trabajo. Las descargas terminadas se almacenan allí mismo.

Para usar un TAR.GZ existente, copie a ese directorio el archivo `retrotree-v<Versión>-rocknix-arm64.tar.gz` y su archivo homónimo terminado en `.sha256`. El checksum contiene el hash hexadecimal y el nombre completo del TAR.GZ. En **Paquetes locales** se puede verificar y usar una copia externa. La opción **Registrar para gestión** autoriza su futura eliminación y requiere confirmación. El ZIP offline ya incluye el registro del paquete incluido.

La sección muestra los paquetes encontrados y valida cada archivo TAR.GZ, manifiesto, arquitectura, versión y SHA-256 antes de habilitar su uso. El estado visible distingue paquetes verificados de paquetes inválidos o no verificables. También muestra propiedad y coincidencia con la versión instalada. Permite instalar, actualizar, reinstalar o elegir una versión anterior con vista previa y confirmación. El total incluye los archivos de paquetes, sus auxiliares y los temporales administrados reconocidos. Los archivos ajenos y los paquetes sin registro nunca se eliminan automáticamente.

Cada paquete administrado tiene un registro `.managed.json` ligado al SHA-256 del archivo. La eliminación comprueba el registro, el paquete y el checksum antes de retirar los tres archivos. No toca `/storage/.config/retrotree/`, la caché ni las preferencias. Un registro inválido o un archivo modificado impide la eliminación. El bloqueo de `packages/.retrotree-packages.lock` protege las operaciones activas, incluso entre procesos del gestor. Si hay recuperación pendiente, se bloquea la eliminación de paquetes.

Las descargas se escriben en temporales `.retrotree-download-*.part` con un marcador `.owner.json`. Una copia existente se verifica antes de solicitar la descarga y nunca se sobrescribe si falla la validación. **Limpiar descargas incompletas** solo retira temporales de descarga reconocidos con marcador válido y antigüedad mínima de 24 horas. No elimina paquetes completos, archivos ajenos, instalación, caché ni preferencias.

En **Configuración → Conservación** se puede conservar todo, las dos versiones válidas más recientes (valor predeterminado), solo la instalada o eliminar el paquete instalado tras la instalación. La limpieza automática se ejecuta únicamente después de una instalación, actualización, reinstalación, reparación o cambio de versión exitosos. Los paquetes ajenos, inválidos y en uso se conservan.

La eliminación real de paquetes está deshabilitada en Windows hasta validar su backend. Las pruebas Windows usan exclusivamente directorios temporales. En Linux se emplean descriptores relativos sin seguir enlaces ni cruzar montajes dentro de `packages`. Sigue pendiente validar ese backend en ARM64 y en la XF40H.

## Comprobaciones realizadas

Windows x64, Rust/Cargo 1.97.1, caché privada. Pasaron `cargo check --offline --locked --workspace`, `cargo fmt --all -- --check`, `cargo clippy --offline --locked --workspace --all-targets -- -D warnings` y `cargo test --offline --locked --workspace` con 86 pruebas. También pasaron el build release y el smoke SDL dummy en cuatro resoluciones. Las pruebas de paquetes usan fixtures temporales. El empaquetador se probó con cabeceras ELF sintéticas y se comprobaron ambos ZIP, TAR.GZ, registro, manifiesto y hashes. Esa prueba no produce un instalable real.

La regresión de detección incluye el texto real proporcionado para `/etc/os-release`, identificadores estándar y alternativos, derivados, firmware desconocido, entradas que parecen código shell, clasificación de instalación manual sin recibo, administrada e incompleta, planificación de migración y etiquetas de conectividad. En Windows pasaron fmt, check, Clippy con advertencias como errores, 91 pruebas y build release, todo offline con `.cargo-home`. Solo está instalado `x86_64-pc-windows-msvc`. El adaptador Linux y la migración aún requieren repetición en ARM64. La detección manual en la consola debe confirmarse con las plantillas observadas allí.

## Distribución experimental

El workflow [rocknix-arm64.yml](../.github/workflows/rocknix-arm64.yml) compila en ARM64, ejecuta pruebas y verificaciones ELF/ABI, y adjunta artefactos de distribución. Requiere que el código esté disponible en GitHub. [manager-release.yml](../.github/workflows/manager-release.yml) publica únicamente mediante ejecución manual con etiqueta existente y confirmación PUBLICAR. No se ejecutó ni se hizo push o publicación.

En un entorno ARM64 Linux con binarios compilados, herramientas y verificación ABI disponibles, el empaquetado utiliza:

```sh
python3 scripts/package-manager.py --analyzer target/aarch64-unknown-linux-gnu/release/retrotree --manager target/aarch64-unknown-linux-gnu/release/retrotree-manager --abi-report target/rocknix/ABI-report.txt --output target/manager-distribution
```

El ZIP offline contiene el lanzador Ports, el gestor, el TAR.GZ del analizador, su SHA-256 y el registro de gestión. El ZIP online omite el paquete local. El directorio de salida también incluye el TAR.GZ independiente, su checksum y SHA256SUMS. El workflow adjunta el directorio completo y un artefacto separado con el TAR.GZ y su checksum.

## Validación pendiente

El adaptador Linux no se compiló ni se probó en este entorno Windows. Faltan pruebas con el compilador Linux, los permisos y el sistema de archivos reales, interrupciones de instalación y recuperación, así como el acceso real a GitHub Releases y sus límites de API. En la primera ejecución física informada en XF40H, el D-Pad funcionó, ambos sticks quedaron sin acciones y se detectaron el paquete Alpha y la limpieza de temporales. No se ejecutaron instalaciones ni limpiezas. Esta regresión motivó el soporte del stick izquierdo mediante ejes normalizados SDL GameController, con los umbrales e histéresis 16.000/12.000 y deduplicación por dirección junto al D-Pad. Queda pendiente repetir la navegación en XF40H. No se asignan acciones al stick derecho. M1 y M2 siguen abiertos hasta superar sus criterios de aceptación. La fase 5 no se ha iniciado.

## Migración desde la instalación manual de XF40H

La instalación manual comprobada contiene el ejecutable en `retrotree/retrotree`, el lanzador `retrotree/RetroTree.sh`, el autostart `autostart/090-retrotree` y, opcionalmente, `modules/RetroTree.sh`. El lanzador de 683 bytes compartido desde la XF40H coincide byte a byte con la plantilla actual `packaging/rocknix/RetroTree.sh` (ASCII y LF).

El autostart manual real mide 211 bytes. La plantilla actual mide 210 bytes. La diferencia exacta es un LF adicional inmediatamente después de `#!/bin/sh`; el resto de bytes coincide, incluido el único LF final. La variante histórica se conserva como fixture y solo esa variante exacta se reconoce junto con la plantilla actual. No se aceptan variantes aproximadas. Los binarios ajenos, los lanzadores distintos y los archivos modificados siguen bloqueando la operación con la ruta y el motivo, antes de escribir.

Cuando la instalación coincide con esas plantillas, el menú ofrece **Migrar instalación manual**. La confirmación enumera la operación, estado y versión actual (desconocida para la instalación manual), versión del paquete, rutas sustituidas/retiradas, conflictos, respaldos, conservación de caché y preferencias y consecuencias. El diálogo envuelve texto y permite desplazarse con el D-Pad; los controles permanecen visibles. La transacción usa destinos fijos, diario y respaldos existentes del instalador, y conserva caché y preferencias.

## Desinstalación y datos del analizador

**Desinstalar…** ofrece dos modalidades. La opción predeterminada conserva los datos: retira únicamente los componentes administrados del analizador, sus lanzadores, autostart y recibo; conserva `retrotree/cache`, las preferencias del Manager y los paquetes locales. La aplicación del analizador no tiene actualmente un archivo propio de preferencias persistentes.

**Eliminar todos los datos de RetroTree** retira esos mismos componentes y la caché bajo `retrotree/cache`. La vista previa enumera archivos/directorios retirados y conservados y suma los tamaños lógicos comprobados para estimar el espacio. Informa que una futura instalación reconstruirá el índice y exige una segunda confirmación. El directorio `retrotree` se conserva; no se hacen borrados recursivos.

Solo se consideran archivos de caché con nombres exactos `rt-<16 dígitos hex>.rtc` y `rt-<16 dígitos hex>.lock`. Un nombre desconocido, enlace, tipo inesperado o límite de cantidad/tamaño bloquea la operación antes de modificar archivos. Los cambios se integran en el diario transaccional; ante un fallo se restauran los componentes y la caché. Tras completar o recuperar, se eliminan los respaldos temporales del diario. El Manager, `preferences.json` junto a su ejecutable y `packages/` quedan fuera de los destinos.

## Validación física M1 y renderer de RetroTree

El usuario confirmó como completadas las doce comprobaciones funcionales de M1 en XF40H con AURKNIX. Entre los resultados comunicados se incluyen migración manual con caché conservada, persistencia en Tools tras reiniciar, reconocimiento de versión, navegación con stick izquierdo, reinstalación de la misma versión, reparación de un lanzador ausente, limpieza con cero residuos y desinstalación conservando una caché de 4 MiB. Las pruebas de recuperación ante interrupciones y la eliminación efectiva de descargas incompletas siguen pendientes.

La corrección visual M1.1 pertenece a RetroTree (la herramienta): corrige su componente de texto y glifos en `src/gui/render.rs`. Centra A/B/X/Y con métricas de fontdue y bordes rasterizados uniformemente; centra las etiquetas de las teclas y coloca sus descripciones justo después, ajustadas al espacio disponible. No implementa internacionalización ni cambia el layout del Manager. Las capturas de smoke SDL en Windows son evidencia de layout, no una prueba física adicional. Pasaron fmt, Clippy con `-D warnings`, 104 pruebas y el build release offline en Windows.

El usuario confirma que en XF40H funcionan la cancelación de borrado, la eliminación individual de archivos y la eliminación recursiva de carpetas. La eliminación múltiple continúa pendiente de prueba física. La sesión de hardware no valida las garantías de interrupción y recuperación ni el borrado en más casos de borde.

Está prevista una mejora futura para mostrar las notas entre la versión instalada y la disponible antes de confirmar una actualización. Debe contemplar Releases online y paquetes locales. No forma parte de esta fase ni modifica el protocolo existente.


## M2 — instalación y actualización en línea (alpha.2 experimental)

La versión fuente independiente del Manager pasa a 0.1.0-alpha.2 por la incorporación del flujo en línea. No se ha publicado una release ni se ha cambiado la versión del Analizador. La aceptación física de M2 continúa pendiente.

### Auditoría y alcance

| Componente | Estado inicial | Resultado en esta rama |
|---|---|---|
| TLS y HTTP | Cliente reqwest con rustls existente | HTTPS obligatorio, redirecciones limitadas a dominios de GitHub, límites de tiempo y respuesta, errores HTTP y de cuota explícitos |
| Releases y canales | Consulta inicial sin paginación completa | Paginación acotada, filtrado de drafts y activos requeridos, selección SemVer Alpha/Beta/Stable |
| Descarga | Almacenamiento local y verificación existentes | Confirmación previa, progreso real cuando hay longitud, velocidad media, estimación condicionada y cancelación durante esperas de red |
| Integridad e instalación | Validación TAR, manifiesto y transacciones M1 | Se reutilizan sin cambiar destinos ni reglas de recuperación; se comprueba espacio del almacén en Linux |
| Gestión local | Reutilización, retención y limpieza existentes | Se conserva el flujo offline y se verifica antes de reutilizar; un paquete local corrupto bloquea la operación y no se sobrescribe |
| Plataforma | Backend Linux pendiente de validación adicional | Pruebas simuladas en Windows; compilación ARM64, ABI y validación física pendientes |

La conexión se habilita en Configuración. El canal Alpha admite alpha, beta, rc y estables. Beta admite beta, rc y estables. Stable admite estables. La acción Actualizar solo elige versiones estrictamente posteriores; una versión anterior elegida en la lista requiere confirmación explícita. Una consulta fallida se comunica como error y nunca como ausencia de actualizaciones.

Los metadatos se consultan en las releases públicas de Luizardoh/RetroTree. Los activos requeridos son retrotree-v<VERSION>-rocknix-arm64.tar.gz y el mismo nombre con .sha256. El identificador de versión procede de un tag v<VERSION> válido. La compatibilidad efectiva del manifiesto y del ejecutable se comprueba antes de instalar. SHA-256 detecta alteraciones respecto al checksum recibido y no constituye una firma digital del publicador. Un compromiso de la cuenta o de los activos publicados queda fuera de esta garantía.

Las operaciones de red y almacenamiento se ejecutan fuera del hilo SDL. La cancelación interrumpe la espera del consumidor y limpia los temporales propios cuando es posible. Un pedido HTTP subyacente puede seguir vivo hasta su timeout de 45 s; no escribe archivos tras abandonar el consumidor. Las transacciones de instalación no se cancelan a mitad de una escritura crítica. En Windows la instalación real sigue deshabilitada. En plataformas distintas de Linux no se comprueba espacio libre antes de descargar; los errores de escritura se propagan.

### Validación física en XF40H

1. Generar y verificar el paquete ARM64 mediante Experimental ROCKNIX ARM64. Instalar el Manager experimental desde Ports y comprobar su versión, pantalla y controles.
2. Con una copia de seguridad de los datos y una release Alpha compatible publicada por autorización del propietario, habilitar conexión y canal Alpha. Comprobar la lista de versiones y cancelar una descarga antes de confirmar la instalación.
3. En una instalación limpia autorizada, confirmar la descarga e instalación inicial. Comprobar el arranque del Analizador y la conservación de caché y preferencias cuando existan.
4. Con una versión anterior instalada, actualizar a una Alpha posterior. Comprobar versión, lanzador y datos conservados. Repetir la operación sin una versión más reciente.
5. Desconectar la red y verificar el error de consulta; deshabilitar conexión y comprobar instalación desde un paquete local. Probar también reutilización sin transferencia, canales y cancelación con el mando.
6. Comprobar recuperación tras una interrupción controlada en un dispositivo de prueba y revisar que la versión previa se conserva. Las pruebas de fallo de energía real requieren un procedimiento separado y copia de seguridad.

La primera release utilizable debe publicar el tag v<VERSION> del Analizador, el TAR.GZ y su SHA-256 con el nombre exacto, manifiesto rocknix/aarch64 compatible y ABI verificada. Debe ser una release publicada, no draft ni artefacto temporal de Actions. Una pre-release Alpha válida es visible en el canal Alpha. No se ha creado ni publicado ninguna release desde esta rama.

### Integración y distribución

Los ZIP offline y online siguen generándose mediante scripts/package-manager.py y el workflow ARM64 existente. El ZIP offline incluye el paquete local; el online lo omite. El cambio compartido del workflow ajusta únicamente la comprobación de versión del Manager. Cargo.lock registra su versión independiente y no añade dependencias. Al integrar, revisar los cambios de Cargo.lock y del workflow junto a los de la rama principal, y conservar la versión del Analizador decidida allí. Aplicar los commits de esta rama en orden mediante cherry-pick en una rama de integración cuando se autorice, resolver conflictos y repetir Code Validation y la compilación ARM64 nativa. No se ha realizado esa integración.
