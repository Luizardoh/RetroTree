# Compilación experimental para ROCKNIX ARM64

La compilación experimental de solo lectura se probó satisfactoriamente en una XF40H con AURKNIX, derivado de ROCKNIX. El dispositivo indicó Cortex-A35 AArch64, glibc 2.40, Linux 6.12.79, SDL2 2.32.10, Sway y Wayland a 720×720. La navegación con mando funcionó y la interfaz siguió respondiendo durante el escaneo. Los cambios de fase 4.1 aún requieren otra prueba física.

## Compilar y descargar

Cuando el repositorio esté disponible en GitHub, abre Actions y ejecuta manualmente **Experimental ROCKNIX ARM64**. El flujo utiliza Ubuntu 24.04 ARM64, instala los archivos de desarrollo de SDL2, ejecuta las comprobaciones y compila con la CPU AArch64 genérica y Cargo.lock. Sube el artefacto `retrotree-rocknix-arm64-experimental` a Actions. No publica una versión.

El archivo contiene el ejecutable, el lanzador, la licencia GPL, los avisos y textos de licencias de terceros, el código fuente del proyecto y el informe ELF. El ejecutable enlaza dinámicamente con SDL2 del sistema de compilación. SDL2 2.32.10 se compila por separado como referencia de ABI y no se incluye en el paquete. El verificador comprueba ELF64, AArch64, el orden de bytes, el intérprete, la dependencia de SDL2, los símbolos SDL importados directamente y las versiones de símbolos glibc hasta 2.40. Las demás bibliotecas compartidas y la versión de SDL del firmware deben validarse en la consola. Un informe satisfactorio no garantiza la compatibilidad con Wayland o el hardware.

## Instalación manual

1. Extrae el artefacto descargado y después el archivo `.tar.gz`.
2. Copia `retrotree` y `RetroTree.sh` a `/storage/.config/retrotree/`. Concede permisos de ejecución a ambos con `chmod +x`.
3. Copia `090-retrotree` a `/storage/.config/autostart/` y dale permisos de ejecución. En el firmware probado, la sincronización de módulos usa `rsync --delete` y elimina lanzadores personalizados. Los scripts de autostart del usuario se ejecutan después y restauran el lanzador.
4. Reinicia y abre RetroTree desde Tools. El lanzador restaurado queda en `/storage/.config/modules/RetroTree.sh` y utiliza `/roms` con caché en `/storage/.config/retrotree/cache/`.
5. Para desinstalar, revisa y retira los archivos de RetroTree, su script de autostart y su configuración. No se instala nada en `/usr/bin`, `/flash` ni en la partición del sistema.

Este mecanismo se validó tras reiniciar el firmware AURKNIX probado. Otras variantes pueden funcionar de manera distinta.

## Lanzador y almacenamiento

El lanzador carga `/etc/profile`, conserva las variables de entorno de SDL y Wayland y utiliza `set_kill` cuando está disponible, siguiendo el patrón de módulos de ROCKNIX. Solicita pantalla completa mediante SDL con `RETROTREE_FULLSCREEN=1`. El perfil público consultado no establecía una interfaz estable para `sway_fullscreen`, por lo que el lanzador no la invoca. Comprueba la definición en el dispositivo antes de utilizar un asistente específico de Sway.

SDL2 carga automáticamente `SDL_GAMECONTROLLERCONFIG_FILE` al inicializar el subsistema GameController. El enlace simbólico del firmware permanece intacto. Se prefiere la API normalizada de SDL. Los gatillos se activan a 16.000 y se liberan a 12.000, de forma independiente para cada mando. Los mapeos raw solo se usan para dispositivos que SDL no reconoce como mandos normalizados. Los índices raw de XF40H no son universales.

La raíz seleccionada explícitamente se resuelve una vez, lo que permite que `/roms` apunte a `/storage/roms`. No se recorren enlaces internos ni límites de montaje. Linux utiliza `openat2` relativo a descriptores, restringido a la raíz, sin enlaces simbólicos ni cruces de dispositivo. Si la llamada falta o está bloqueada, se rechaza el acceso. La raíz inicial puede ser un montaje. `/roms2` solo aparece si existe y las raíces equivalentes se deduplican. Las carpetas distintas del mismo volumen siguen accesibles. `/storage/games-external` no se añade automáticamente ni se suma como otro volumen.

La identidad de caché en Linux requiere una entrada única coincidente en `/dev/disk/by-uuid` y la identidad de la raíz. Los UUID se tratan como bytes opacos, incluido el formato diferente de exFAT. Si la identidad falta o es ambigua, el índice permanece en memoria sin reutilización persistente. La estabilidad de los inodos exFAT tras reiniciar sigue pendiente. Los nombres `mmcblk0` y `mmcblk1` nunca se fijan en el código. Se rechazan rutas del sistema como raíces de escaneo. El índice nunca autoriza operaciones destructivas, que permanecen deshabilitadas.

## Validación en la consola

Resultados iniciales comunicados para la XF40H

- VmRSS 60.284 KiB, VmHWM 63.596 KiB y VmSwap 0.
- Caché de 4,0 MiB, carga tras reiniciar de 596 ms y actualización incremental de 2.489 ms.
- Apertura desde Tools de unos 2–3 segundos. Escaneo inicial superior a 99 segundos, sin duración final registrada.
- Persistencia de caché tras reiniciar confirmada. La detección exhaustiva de cambios externos sigue pendiente.

- Confirma el inicio, el renderizado Wayland, la pantalla completa, la legibilidad a 720×720 y el funcionamiento físico de cruceta, ABXY, botones superiores, gatillos, Start y Select.
- Comprueba que `/roms` apunta al montaje esperado y que la misma partición exFAT no se cuenta dos veces. Comprueba `/roms2` solo si existe.
- Observa la memoria residente y su pico con las herramientas disponibles. Registra los tiempos de escaneo, carga, cancelación y cierre limpio.
- Reinicia la aplicación y verifica la reutilización de caché y la estabilidad de las identidades de raíz y volumen. Repite después de reiniciar la consola y cambiar la tarjeta SD. Registra cambios de identidad exFAT y cualquier uso de memoria sin caché persistente.
- Verifica las actualizaciones únicamente en una carpeta de prueba desechable. Mantén deshabilitadas todas las acciones de eliminación.

## Referencias

- [Funciones del perfil de ROCKNIX](https://github.com/ROCKNIX/distribution/blob/26aa6ba077cbb165e1d03605128f35fbf6751c48/projects/ROCKNIX/packages/rocknix/profile.d/001-functions)
- [Ejemplo de módulo ROCKNIX](https://github.com/ROCKNIX/distribution/blob/26aa6ba077cbb165e1d03605128f35fbf6751c48/projects/ROCKNIX/packages/misc/modules/sources/commander.sh)
- [Inicialización de mandos en SDL 2.32.10](https://github.com/libsdl-org/SDL/blob/5d249570393f7a37e037abf22cd6012a4cc56a71/src/joystick/SDL_gamecontroller.c)
