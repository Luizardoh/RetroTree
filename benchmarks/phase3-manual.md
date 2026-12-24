# Validación manual de fase 3 en Windows

Estado pendiente de validación del usuario. Usar únicamente una carpeta de prueba propia y una caché separada.

1. Desde la raíz del repositorio ejecutar `./scripts/create-scan-demo.ps1` y anotar la ruta de prueba que imprime. Crear una carpeta de caché fuera de esa raíz, por ejemplo `$cache = Join-Path $env:TEMP 'RetroTree-manual-cache'`.
2. Ejecutar `cargo run -- --scan-root "RUTA_ABSOLUTA_DE_PRUEBA" --cache-dir "$cache"`. Comprobar origen Scan, tamaños, progreso y estado. Redimensionar la ventana durante el trabajo y pulsar C para cancelar si sigue activo.
3. Cerrar y repetir. Comprobar origen Cache y el aviso de ramas potencialmente antiguas. Entrar en una carpeta con flechas y Enter. En modo Smart se verifica su listado inmediato.
4. Desde otra terminal crear, modificar, renombrar y eliminar archivos ficticios dentro de la carpeta de prueba. Pulsar V en la carpeta afectada y comprobar los contadores y tamaños. U reescanea el directorio seleccionado y sus subdirectorios. M alterna Smart, Manual y Full. En Full, F solicita la reconstrucción.
5. F solicita reconstrucción completa. C o Escape cancelan un trabajo activo. L vuelve a cargar. R reconstruye si la caché está dañada. No usar datos reales para simular corrupción.
6. Verificar entrada de teclado, redimensionado y capacidad de cancelar mientras se carga o actualiza. Registrar resultados y cualquier error. Cerrar la aplicación antes de retirar las carpetas de prueba.

Controles de mando SDL reconocidos: cruceta para navegar, A entra, B vuelve, X verifica, Y reescanea el directorio actual, Start reconstruye y Select cambia el modo. El mapeo físico en ROCKNIX queda pendiente.

K o L1 compactan el diario desde el índice en memoria. La validación visual manual continúa pendiente.
