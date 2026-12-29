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

Alpha 5 incorpora la corrección de la regresión RT-003 y la actualización visible durante repetición de navegación RT-005. La versión del analizador fue `0.1.0-alpha.5`; Manager conserva `0.1.0-alpha.1`. El usuario confirmó la finalización satisfactoria de las pruebas funcionales de Alpha 5 en XF40H. La estabilización continúa con las incidencias abiertas en BUGS.md, que conservan su estado y validación particulares. La validación Linux/ARM64 y las pruebas físicas específicas pendientes siguen diferenciadas de ese cierre funcional.

### Alpha 6 — reconciliación segura tras eliminación

Alpha 6 corrige RT-009: el worker refresca en orden los directorios padre afectados antes de volver a reconciliar directorios objetivo que aún existen. Una prueba automatizada usa un fixture temporal y comprueba que la observación del directorio hijo coincide con el sistema de archivos después de una eliminación. La versión del analizador es `0.1.0-alpha.6`; Manager permanece en `0.1.0-alpha.1`. La validación física de RT-009 en XF40H se completó el 27 de diciembre de 2026 en modo Manual. La validación cubre los escenarios evaluados y no constituye una certificación exhaustiva de seguridad. RT-013 se mantiene abierta porque todavía no se ha reproducido un fallo independiente de navegación una vez terminada la reconciliación.

### Alpha 6.5 — candidato de estabilización de caché

La candidata `0.1.0-alpha.6.5` consolida la compactación adaptativa de la Fase A y continúa la Fase B con agregados de Ports y segmentos secundarios opcionales. La regeneración completa RTCACHE3 → RTCACHE4 es intencional. La primera apertura puede requerir un escaneo prolongado, preserva preferencias y no toca archivos ROM. La apertura de detalles Ports en Smart verifica la instalación solicitada. Windows x64 valida fixtures, persistencia y builds. La validación Linux/ARM64, la prueba física de caché y el perfil de RAM quedan pendientes. Esta candidatura no cierra RT-016 mediante una afirmación de causa raíz y no cambia las incidencias UI asignadas a Alpha 7–9.

### Alpha 6.5.1 — estabilización correctiva candidata

La validación física de Alpha 6.5 en XF40H reveló RT-018–RT-023. El candidato `0.1.0-alpha.6.5.1` corrige dos causas confirmadas de RT-021/RT-022: la interfaz consultaba el índice agregado en lugar de la vista compuesta de Ports y la cancelación de la carga perdía el historial de navegación. Los segmentos secundarios corruptos o truncados ahora se reconstruyen desde la instalación elegida sin descartar la caché principal. Smart conserva sin cambios completos las ramas con entradas `Boundary` o `Unknown` estables y evita reintentar una actualización superficial que no puede aplicar esos tipos. RT-018, el `0 B` observado en RT-020 y la repetición derecha de RT-023 siguen pendientes de evidencia concluyente.

Las fixtures automatizadas comprueban contenido en Mapa y Lista, retorno después de carga/cancelación, recuperación desde un segmento corrupto y estabilidad de tamaños agregados antes y después de explorar y reabrir. El formato RTCACHE4/v2 y los segmentos RTC/1 no cambian, por lo que Alpha 6.5.1 conserva compatibilidad con la caché de Alpha 6.5. La validación Linux ARM64 y la física en XF40H quedan pendientes.

El avance hacia Alpha 7 queda temporalmente suspendido hasta validar físicamente la corrección en XF40H. Se conservan las asignaciones y el alcance existentes de Alpha 7, Alpha 8 y Alpha 9. No se trasladan automáticamente sus incidencias a Alpha 6.5.1.

### Alpha 6.5.2 — referencias de Ports y estabilidad de índice

Dos crashes de Alpha 6.5.1, reproducidos con caché anterior y regenerada, identificaron una mezcla entre IDs del índice compuesto de Ports y el índice principal en `App::draw`. Alpha 6.5.2 candidato resuelve marcas y foco mediante el snapshot activo, persiste checkpoints como rutas, vuelve a resolverlos al sustituir snapshots y rechaza contextos inválidos antes de renderizar acciones o previsualizar una eliminación. El decoder valida la estructura del árbol. Las fixtures cubren IDs reordenados o reciclados, rutas y ciclo completo de caché/Smart/Ports con tamaños coherentes.

La discrepancia de tamaños vista físicamente aún no se considera corregida ni causalmente ligada al crash. Los fixtures no la reproducen. Se requiere comparar tamaños por instalación antes y después de Smart en XF40H y registrar completitud, versión de índice activo y datos del segmento. Se conserva RTCACHE4/v2 y Ports RTC/1. La validación Linux x86_64, ARM64 y física sigue pendiente, por lo que Alpha 7 continúa suspendida.

### Estabilización previa a Beta 1

RT-023 continúa abierta tras la reproducción intermitente de input fantasma en Alpha 6.5.3. Alpha 7 permanece suspendida hasta recuperar la estabilidad y completar la validación física en XF40H. Se mantienen las asignaciones existentes de Alpha 7–9.

La ronda de pruebas funcionales de Alpha 5 quedó cerrada por confirmación del usuario. El cierre no cambia el estado individual de las incidencias de BUGS.md. La auditoría de RT-001–RT-014 recomienda distribuir la estabilización entre versiones acotadas. No hay una versión reservada para internacionalización.

| ID | Prioridad recomendada | Bloque | Dependencias | Orden / objetivo | Justificación y esfuerzo | Beta 1 |
|---|---|---|---|---|---|---|
| RT-001 | Baja | Entrada y navegación | Ninguna | Validación física durante estabilización | La combinación está implementada. Confirmar mapeo y secuencia en XF40H; bajo esfuerzo. | No por sí sola |
| RT-002 | Media | Estado de interfaz | Ninguna | Validación física durante estabilización | Menú implementado y persistente. Verificar comprensión y retorno; bajo esfuerzo. | No por sí sola |
| RT-003 | Media | Geometría / acceso a ceros | RT-006, RT-007 solo si se cambia el mapa | Validar Alpha 5, sin reabrir código por defecto | La regresión tiene corrección en código. Confirmar el caso real; bajo esfuerzo. | No por sí sola |
| RT-004 | Alta | Smart y navegación | Ninguna | Validación física durante estabilización | La caché queda navegable en paralelo con Smart. Verificar latencia y foco en XF40H; riesgo medio. | Requerida antes de Beta, salvo evidencia de operación estable |
| RT-005 | Media | Lista y renderizado | Ninguna | Validación física durante estabilización | Redibujo de filas visibles implementado. Confirmar D-Pad y stick sostenidos en hardware; riesgo bajo. | No por sí sola |
| RT-006 | Baja | Geometría de ceros | RT-007 | Alpha 8 | El espacio del grupo 0 B no es proporcional a almacenamiento. Proponer teselas de acceso sin alterar estadísticas; esfuerzo medio. | No |
| RT-007 | Baja | Geometría de ceros | RT-006 | Alpha 8 | Causa probable en squarify y redondeo de píxeles, todavía no confirmada. Medir fixtures en 640×480 y 720×720; riesgo medio. | No |
| RT-008 | Media | Etiquetas y legibilidad | RT-006/007 si se ajusta geometría | Alpha 9 | Renderizado actual de una línea. Multilínea y preferencia de directorios requieren diseño y pruebas de texto largo; esfuerzo medio/alto. | Condicional a que nombres esenciales resulten ilegibles |
| RT-009 | Alta | Borrado seguro / coherencia de índice | Ninguna | **Validada físicamente en Alpha 6** | Cinco escenarios superados en XF40H en modo Manual, incluida la protección ante cambios externos. | **Resuelto para los escenarios evaluados** |
| RT-010 | Media | Navegación espacial | Ninguna | Alpha 7 | El vecino diagonal puede ganar cuando no hay candidato en la misma fila. Confirmar con fixtures de bordes y distintas geometrías; esfuerzo bajo/medio. | No |
| RT-011 | Baja | Navegación de lista | Ninguna | Alpha 7 | El foco se limita al primer/último elemento. El ciclo es una mejora de usabilidad; riesgo bajo. | No |
| RT-012 | Media, provisional | Progreso de borrado | RT-009; prueba física permitida | Reevaluar en Alpha 7 | El intento de 250 elementos se rechazó por el límite de 128 antes de borrar. La UI ya muestra conteos y tiempo, pero no fases ni ruta. No ampliar el límite; primero observar una operación permitida; esfuerzo medio. | No, salvo que una operación iniciada quede sin estado comprensible |
| RT-013 | Media, por confirmar | Navegación / ciclo de trabajador | RT-009 | Diagnóstico junto a RT-009; corregir en Alpha 6 solo si se reproduce aislada | B puede cancelar un worker o cerrar un modal antes de navegar. La observación no identifica en qué estado ocurrió. Añadir pruebas por estado y repetir tras la reconciliación; riesgo medio. | Solo si bloquea navegación normal |
| RT-014 | Baja | Estado de menús | Ninguna | Alpha 7 | La transición `ModeMenu` descarta el modal padre antes de abrir el submenú. El Manager usa un flujo distinto y no comparte esa ruta. Añadir pila/contexto de retorno y prueba; esfuerzo bajo/medio. | No |

**Orden de implementación.** Alpha 6 se limita a RT-009 y a la prueba de aislamiento de RT-013. Alpha 7 aborda navegación y contexto (RT-010, RT-011 y RT-014), y reconsidera RT-012 solo después de observar progreso durante una eliminación permitida. Alpha 8 agrupa RT-006/RT-007 porque comparten geometría de elementos de 0 B. Alpha 9 toma RT-008 si la validación de legibilidad lo justifica. RT-001–RT-005 conservan su estado «corregida en código, validación física pendiente» en BUGS.md.

**Auditoría de impacto.** RT-009 es el único defecto actual con efecto directo confirmado sobre una acción destructiva posterior a una operación de RetroTree. El comportamiento observado falla de forma segura y no autoriza una eliminación con metadatos dudosos. La solución debe actualizar metadatos del borde padre-hijo afectado, mantener las comprobaciones de identidad, tipo, ruta y volumen, y cubrir resultados parciales. La limitación TOCTOU documentada no cambia. RT-010/011/014 afectan usabilidad; RT-006/007/008 son visuales y no alteran tamaños reales; RT-012 es evidencia insuficiente de falta de progreso. La complejidad y riesgo se revisarán contra pruebas automatizadas por bloque. No se atribuye RT-009 al modo Manual sin prueba causal.

**Manager.** La inspección de `manager/src/main.rs` encontró diálogos con transiciones explícitas y retorno propio para `LocalActions`. No usa el `ModeMenu` del analizador ni comparte el estado/modal que pierde contexto en RT-014. No se planifica cambio del Manager.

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
