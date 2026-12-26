# RetroTree — roadmap incremental (v0.1)

Trabajar en fases pequeñas y revisables. Cada gate requiere pruebas ejecutadas y resultados anotados; no declarar compatibilidad con ROCKNIX desde Windows.

| Fase | Entregable | Criterio de aceptación |
|---|---|---|
| 0 | Entorno Windows | Rust/Cargo/MSVC compilan Hello World; CMake, Git y herramientas están presentes. Hecho por usuario. |
| 1 | Proyecto Cargo/Git y smoke test SDL2 | Ventana, dibujo, texto, eventos teclado y mando cuando disponible; registro de versión y estrategia link. Sin leer discos reales. |
| 2 | Backend de solo lectura | Fixtures, escaneo asíncrono, modelo/jerarquía y tamaños, progreso y cancelación; abstracción StorageAdapter. |
| 3 | Persistencia e incremental | Índice versionado e identidad de alcance, arranque con caché sin reescaneo recursivo, cambios parciales y caché inválida con pruebas. |
| 4 | Interfaz Treemap + lista | Implementada funcionalmente en Windows. Cierre provisional autorizado. Validación física y optimización en ROCKNIX pendientes. |
| 5 | Operaciones destructivas controladas | Implementación y validación funcional básica completadas. En XF40H con ROCKNIX/AURKNIX se superaron cancelación, borrado individual y recursivo, selección múltiple, carpetas vacías y persistencia de los cambios del índice en caché. Durante las pruebas se observó la reducción progresiva del tamaño de las carpetas. Esto no certifica cortes de energía, modificaciones concurrentes ni otros escenarios excepcionales. La limitación TOCTOU permanece documentada y no se afirman garantías absolutas. |
| 6 | Linux / compilación ARM64 | Adelanto experimental autorizado mediante GitHub Actions ARM64, SDL2 del sistema y verificación ELF/ABI. Ejecución y mediciones en XF40H pendientes. |
| 7 | Lanzamiento en XF40H | Arranque desde entorno ROCKNIX, /roms y /roms2 reales, mandos, rendimiento, protección y pruebas en carpeta temporal. Paquete reproducible y guía instalación. |
| 8 | Iteración / otros modelos | Medir y optimizar; decidir biblioteca combinada, tipos, renombrar/mover u otros firmwares según demanda. |

### Fase 5.1 — refinamiento funcional y Alpha 3

Incluye selección múltiple global inmediata con X, alcance separado de acciones Y individuales/colectivas, limpieza desde Select/Start/Y, colores, contador y ruta continua. Smart también reconcilia ramas ya conocidas como incompletas sin escanear ramas completas sin diferencias. El analizador se incrementa a `0.1.0-alpha.3`; Manager permanece en `0.1.0-alpha.1`. Alpha 3 es un paquete experimental para probar en hardware, no una publicación oficial. La eliminación múltiple y la validación ARM64 siguen pendientes de prueba física.

La visualización de notas de cambio al actualizar queda como mejora futura de Manager para Releases online y paquetes locales. No forma parte de este incremento.

Incidencias de fase 5.1 corregidas en código, con validación física pendiente:

- RT-001 — atajo START + SELECT para salir.
- RT-002 — organización del menú de modos de escaneo.
- RT-003 — regresión de agrupaciones vacías corregida en código; falta validar en XF40H.
- RT-004 — corregida en fase 5.2. La validación física de navegación durante Smart permanece pendiente.
- RT-005 — repetición de navegación actualiza las filas visibles; falta validar fluidez en XF40H.

### Fase 5.2 — Smart en segundo plano y navegación concurrente

La UI conserva una vista `Arc<Index>` mientras el worker único reconcilia y persiste con copy-on-write. Las snapshots se publican por lote a través de un canal acotado. Se mantienen navegación, foco y selección durante Smart, se muestra ruta/motivo/contadores acumulados y se ofrece cancelación explícita. El registro por ruta, motivo y duración es opt-in con `RETROTREE_SMART_TRACE=1`. La medición Windows está en `benchmarks/phase52-memory-windows.csv`. RetroTree se incrementa a `0.1.0-alpha.4`; Manager permanece en `0.1.0-alpha.1`. Validación física y ARM64 pendientes.

### Alpha 5 — agrupaciones vacías y fluidez de lista

Alpha 5 incorpora la corrección de la regresión RT-003 y la actualización visible durante repetición de navegación RT-005. La versión del analizador pasa a `0.1.0-alpha.5`; Manager conserva `0.1.0-alpha.1`. El usuario confirmó la finalización satisfactoria de las pruebas funcionales de Alpha 5 en XF40H. La estabilización continúa con las incidencias abiertas en BUGS.md, que conservan su estado y validación particulares. La validación Linux/ARM64 y las pruebas físicas específicas pendientes siguen diferenciadas de ese cierre funcional.

### Estabilización previa a Beta 1

La etapa comienza con la auditoría completa de RT-001–RT-014. El orden, los bloques técnicos, los riesgos y las versiones objetivo se determinan después de revisar causas y dependencias. Las propuestas visuales no se consideran automáticamente bloqueantes para Beta 1. Internacionalización queda pospuesta; su versión se decidirá después de cerrar la estabilización necesaria.

### Notas de versión previas a la instalación — mejora futura de Manager

Permitir consultar los cambios entre la versión instalada y la disponible antes de confirmar una actualización, tanto desde GitHub Releases como desde paquetes locales. Este trabajo es posterior y no se implementa en fase 5.1. No añade dependencias de red ni modifica el protocolo actual.

### Gates de aprobación
- G1: SDL2 en Windows. Si falla bundled por dependencia CMake, investigar alternativas (biblioteca compilada o toolchain compatible) y explicar antes de instalar o cambiar versiones.
- G2: backend integra datos de prueba; tests de tamaño lógico/asignado y frescura definidos, resultados correctos.
- G3: estilo y UX acordados; todas funciones esenciales operables por el conjunto digital acordado.
- G4: seguridad revisada con pruebas negativas; escritura fuera de sandbox sigue deshabilitada hasta comprobar adaptadores reales.
- G5: diagnóstico Linux/ROCKNIX y ejecución en hardware; validar temprano cuando el usuario tenga acceso, aunque desarrollo Windows continúe. No comprometer el diseño a backend gráfico no probado.
- G6: prueba de extremo a extremo con fixture en consola y aprobación del usuario antes de habilitar/desplegar borrado sobre su biblioteca.

### Pruebas y rendimiento
Métricas por tamaño de fixture (10k, 50k, 100k entradas, con distribución variada): tiempo de escaneo, tiempo de inicio con/sin caché, RAM pico/reposo, tiempo de relayout, estabilidad del foco, FPS y latencia de entrada, energías/actividad en reposo si se puede medir. Registrar dispositivo, FS y build release. No comparar a WizTree NTFS como si usaran mismo método. Pruebas unitarias (layout, navegación, agregados, formato caché) y de integración (escáner, fixtures, operaciones). Pruebas manuales en hardware para resolución, visibilidad, mapeo físico y suspensión/salida.

### Primer sprint para Hermes
- Inspeccionar Git; inicializar Cargo sólo si no hay proyecto. Registrar baseline y .gitignore (target/, logs, cache, temporales, datos reales).
- Añadir SDL2 y comprobar build/debug y release. Resolver fuentes con mínima dependencia; demostrar texto legible.
- Mostrar una ventana de diagnóstico con bloques estáticos y eventos de mando/teclado, sin acceder a archivos reales.
- Ejecutar fmt, clippy, test y smoke test; registrar resultados exactos, versiones y próximos pasos en PROGRESS.md.
- Detenerse tras completar fase 1, presentar evidencia y esperar revisión para fase 2. Si no hay mando físico, documentar prueba pendiente, no inventar éxito.

### Fase 4.1 — revisión de interfaz

### M1.1 — renderer de controles de RetroTree

- Corregir el centrado de A/B/X/Y con métricas reales de fontdue y rasterización uniforme de los cuatro círculos en el renderer usado por la herramienta RetroTree.
- Centrar L1/R1, L2/R2, Start, Select y sus descripciones; ajustar el espacio según el texto medido para evitar recortes y preparar longitudes traducidas sin implementar internacionalización.
- Validar capturas de RetroTree en 320×240, 640×480, 720×720 y 1280×720, con foco en 720×720. Este incremento afecta la herramienta RetroTree, no el layout del Manager.

La validación inicial de fase 4 fue comunicada por el usuario en XF40H con AURKNIX. La fase 4.1 incorpora iconos, métricas de almacenamiento y mejoras de legibilidad. Sus cambios requieren una nueva validación física en la consola. La fase 5 cuenta con implementación y pruebas Windows offline, pero no se considera cerrada hasta validar el backend Linux y la operación sobre una carpeta de prueba en XF40H.

### Distribución mediante RetroTree Manager

- M1, gestor gráfico offline, implementado parcialmente. La compilación Linux y la validación del instalador y del ZIP en XF40H siguen pendientes.
- M2, adaptador GitHub Releases y empaquetado implementados. Faltan pruebas de red reales y validación ARM64. Ambos hitos permanecen abiertos. Véase docs/MANAGER.md.
