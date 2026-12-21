# Cobertura de fase 2

## Windows x64

| Área | Evidencia | Pendiente |
|---|---|---|
| Escaneo y agregados | Prueba con fixture real y árbol anidado; pruebas de tamaños lógicos y asignados sintéticos | Tamaños físicos reales en Linux |
| Límites y errores | Pruebas de profundidad, nodos, errores parciales y límite de muestras | Permisos y fallos de I/O reales en distintos sistemas de archivos |
| Cancelación | Prueba determinista con barrera y smoke SDL durante un escaneo real | Latencia con I/O bloqueado y cancelación tardía sobre índices grandes |
| Enlaces y montajes | Prueba con adaptador simulado para hardlinks y límites; parser de mountinfo probado en Windows | Junctions reales, carreras y bind mounts en Linux |
| Nombres | Fixtures normales y benchmark con nombres largos | Nombres no UTF-8 y symlinks reales en Linux. La prueba Unix queda excluida en Windows |
| Progreso e interfaz | Smoke SDL real con eventos de tamaño, teclado y cancelación; prueba de formato de texto | Validación visual manual del usuario y mando físico |
| Rendimiento | Tres iteraciones de 1k, 10k y 100k archivos en release | Linux ARM64, ROCKNIX, SD real y medición de energía |

La prueba SDL utiliza eventos de teclado inyectados mediante SDL. La entrada física requiere comprobación manual. En Windows no se identifican hardlinks, el tamaño físico queda sin disponible y el recorrido por rutas conserva una carrera ante renombrados concurrentes.

## Linux

El adaptador y sus pruebas específicas siguen pendientes de compilación y ejecución en Linux. openat2 requiere kernel 5.6 o posterior y autorización de la llamada. La alternativa con mnt_id descrita en FILESYSTEM.md es una propuesta sin implementar. No se ha instalado WSL ni un toolchain adicional.
