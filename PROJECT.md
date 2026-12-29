# RetroTree — definición del proyecto

Versión de especificación: 0.1 · 20-12-2026
Nombre de trabajo: RetroTree (no se ha decidido marca pública).

## Problema
En retroconsolas con microSD cuesta identificar qué juegos, carpetas y archivos consumen espacio. Queremos un analizador visual de almacenamiento inspirado en el concepto de treemap de WizTree/WinDirStat, con interfaz original y diseñada para pantallas pequeñas y mandos.

## Objetivo
Visualizar el espacio ocupado mediante rectángulos proporcionales y jerárquicos; navegar por carpetas, identificar elementos grandes y liberar espacio con eliminación individual o múltiple segura. Funcionar offline y sin escritorio Linux convencional.

## Requisitos acordados

- Versión candidata del analizador: 0.1.0-alpha.6.5.4. RetroTree Manager conserva su ciclo independiente 0.1.0-alpha.1. El empaquetado toma cada versión de su propio manifiesto Cargo. Alpha 6.5.4 es una compilación experimental de diagnóstico, pendiente de validación Linux ARM64 y física, sin publicación autorizada. Alpha 7 permanece suspendida.

- Arquitectura híbrida aprobada el 21-12-2026. Escáner e índice propios, componentes reutilizables evaluados por separado y caché incremental propia en fase 3. Véase ARCHITECTURE.md y RESEARCH.md.
- Destino inicial: retroconsola XF40H, SoC Rockchip RK3326, arquitectura ARM64, ROCKNIX. Confirmar versión, nombre de dispositivo, resolución, ABI y backend gráfico reales.
- Plataforma mínima objetivo: Rockchip RK3326 con 1 GB de RAM. No se establece compatibilidad con dispositivos de 512 MiB como requisito.
- Rust + SDL2, compilación nativa. Desarrollo inicial Windows x64 y validación/compilación Linux ARM64 posterior desde laptop Linux Mint. No WSL/Ubuntu.
- Mandos digitales: D-pad (4 direcciones), ABXY, L1/R1, L2/R2, Start y Select (10 botones físicos aparte de la cruceta). El stick izquierdo es una fuente opcional de direcciones digitales, sin cursor analógico.
- Treemap jerárquico; navegación espacial, información de selección, vista de lista y selección múltiple.
- Abrir siempre en /roms/ en el dispositivo. Detectar /roms2/ y resolver montajes y enlaces; otros directorios bajo demanda.
- Escaneo asíncrono, índice en RAM, caché persistente, actualizaciones selectivas, sin escaneo completo automático en cada inicio. La candidata Alpha 6.5 cambia RTCACHE3 por RTCACHE4 y regenera la caché antigua una vez, sin tocar ROMs y conservando preferencias externas.
- Fase 5: eliminación permanente con vista previa, protecciones del sistema de archivos, ejecución asíncrona y reconciliación localizada. La eliminación real está habilitada solo en Linux; Windows conserva el modo no destructivo hasta disponer de protecciones equivalentes.
- Eliminar archivos y carpetas con confirmación explícita; mostrar tamaños y advertencias, proteger áreas críticas.
- Soporte de mandos configurable para otros modelos; lógica no ligada a IDs físicos.

## Alcance MVP (propuesto como definición de primera entrega)
1. Detectar raíces de juegos y volúmenes, con vista de estado/espacio libre.
2. Crear índice al primer uso o al solicitarlo; cargar caché al volver a abrir; refrescar por carpeta.
3. Representar tamaños mediante treemap y lista ordenada; entrar/salir, mostrar ruta, tamaño, tipo y estado de frescura.
4. Seleccionar uno o varios elementos con X, previsualizar eliminación y ejecutar una operación verificada; reconciliar índice y espacio libre.
5. Configurar controles y modo de indexación; mostrar progreso, cancelación y errores recuperables.
6. Distribución ejecutable para Windows de prueba y paquete para ROCKNIX tras comprobar el hardware.
7. Acceso de solo lectura a otras raíces aprobadas, bajo demanda; excluir sistemas de archivos virtuales.

## Fuera del MVP / candidatos
- Biblioteca combinada virtual de /roms y /roms2 (disponibilidad separada de ambas rutas sí es MVP).
- Agrupación por extensiones, detección de duplicados mediante hash, ROMs huérfanas, búsquedas avanzadas.
- Renombrar, mover/copiar entre volúmenes, papelera, historial y temas avanzados.
- PortMaster oficial, compatibilidad validada con otros firmwares, ARM32 y Linux x64 distribuible.
- No replicar interfaces, nombres, arte o recursos propietarios ajenos.

## Criterios de éxito
- Arranque con caché visible sin recorrer todos los archivos; estado de datos y fecha de último escaneo claros.
- El área de cada bloque corresponde al tamaño representado, con tratamiento explícito de archivos diminutos y errores de escaneo.
- Navegación completa y confirmación/cancelación usando solo controles digitales.
- Ningún borrado de links/destinos o montajes no autorizados; no operar sobre raíces críticas; no confundir tarjetas.
- Mantener fluidez durante escaneo y tareas largas, sin congelar la interfaz.
- Tras una eliminación, reconciliar los directorios padre en el sistema de archivos, persistir el índice actualizado y restaurar un foco válido sin escanear el volumen completo.
- Offline y sin dependencias de escritorio en la consola; despliegue probado en hardware.

## Objetivos de rendimiento (orientativos; medir y ajustar)
- 30 FPS interactivos como objetivo inicial, 60 FPS deseables si el hardware lo permite; reposo con render bajo demanda o espera de eventos.
- RAM objetivo preliminar 15–50 MiB para bibliotecas moderadas, no garantía; registrar mediciones con 10k/50k/100k entradas.
- Escaneo limitado por metadatos de la SD, no por lectura del contenido de cada ROM.
- Priorizar robustez y consumo sobre añadir funciones.

## Decisiones aún pendientes
Fase 4 utiliza profundidad inicial 2, métrica lógica, pestañas Mapa/Lista/Unidades y controles digitales aprobados. Se probaron cuatro resoluciones en Windows. Resolución y mandos físicos, empaquetado ROCKNIX, monitorización y política de carpetas sensibles siguen pendientes.
