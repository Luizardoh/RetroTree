# RetroTree — interfaz y controles (v0.1)

## Principios acordados
Diseñar para pantalla pequeña horizontal y control digital, no copiar UI de escritorio. Vista principal: Treemap de /roms/; lista como alternativa accesible cuando los bloques son pequeños. No exigir ratón, táctil, analógicos ni teclado. Toda acción esencial debe ser alcanzable con los controles definidos.

## Mapeado aprobado para fase 4
| Entrada | Acción en vista principal |
|---|---|
| D-pad o stick izquierdo digitalizado | Foco espacial (lista: arriba/abajo; menús: navegar), umbral 50 %, liberación 30 %, repetición 350/120 ms |
| A | Abrir carpeta; archivo: mostrar detalle; confirmar |
| B | Cerrar modal o regresar al directorio padre; en raíz, menú/salida confirmada |
| X | Marcar/desmarcar elemento |
| Y | Abrir menú contextual |
| L1 / R1 | Pestaña anterior / siguiente |
| L2 / R2 | Reducir / aumentar profundidad del Treemap |
| Start | Menú general/configuración/salida |
| Select | Alternar selección individual/múltiple |

El usuario aprobó este mapa para la fase 4. Las teclas extra no sustituyen acciones esenciales. El stick izquierdo es una fuente opcional de direcciones digitales, sin cursor analógico. No asumir orden físico A/B/X/Y aun cuando SDL normalice controles: mostrar instrucciones según perfil real. En Windows ofrecer asignaciones de teclado documentadas y GameController/Joystick para pruebas; compatibilidad con dispositivos que SDL exponga como teclado o ejes digitales mediante mapeado adaptable.

## Pantallas
- Inicio / mapa: ruta lógica, raíz activa, espacio de volumen libre/total, tamaño de carpeta indexada, estado de caché, Treemap, detalle del foco, leyenda de acciones. Separar capacidad global de datos del alcance indexado.
- Lista: mismos elementos, tamaño, tipo, marcas y orden por tamaño, scroll/virtualización; alternativa para navegar el 100% de entradas.
- Unidades: /roms y /roms2 si son distintos, montajes aprobados, espacio disponible, estado, acceso bajo demanda. Mostrar alias sin duplicar tamaños. Otras raíces de solo lectura salvo autorización explícita.
- Tipos: propuesta para versión posterior; si no se implementa aún, L1/R1 recorren solo pantallas disponibles.
- Información/contexto desde Y: detalles, marcar, «Actualizar superficialmente» (hijos inmediatos), «Reescanear directorio» (recursivo) y «Eliminar…» cuando la plataforma ofrece las protecciones requeridas. El escaneo completo permanece en el menú general. Renombrar/mover quedan fuera del MVP.
- Ajustes: perfil de control, selector de raíces, modo de indexación, reescaneo, limpiar caché propio, información de versión y salida.
- Escaneo: progreso (conteo, ruta actual resumida, tamaño observado, estado; porcentaje solo si se conoce total), cancelar, visualizar snapshot sin movimientos de foco inesperados.
- Eliminación: previsualización de rutas, cantidad, tamaños lógico y físico estimados y permanencia. Confirmación explícita con cancelación predeterminada. Progreso real, errores por elemento y resultados parciales. La cancelación detiene trabajo pendiente y advierte que lo ya eliminado es irrecuperable. Tras la operación se actualizan índice, capacidad, mapa, lista, marcas y foco. No confundir estimación con espacio liberado medido.

## Wireframe conceptual (no arte definitivo)
```text
┌──────────────────────────────────────────┐
│ RetroTree    Mapa · Lista · Unidades     │
│ /roms/           18 GiB libres / 119 GiB │
│ ┌─────────────────┬────────────┬────────┐│
│ │ PSP             │ Dreamcast  │ PSX    ││
│ │ 38 GiB          │ 24 GiB     │18 GiB  ││
│ ├─────────┬───────┴────┬───────┴────────┤│
│ │ Ports   │ GBA        │ Otros          ││
│ └─────────┴────────────┴────────────────┘│
│ PSP · carpeta · 38 GiB   [Datos en caché]│
│ A Abrir   B Atrás   X Marcar   Y Opciones│
└──────────────────────────────────────────┘
```
Wireframe ilustrativo, no áreas a escala ni tamaños definitivos. Buscar legibilidad a 320×240 como objetivo preliminar y adaptar al viewport real; no prometer esa resolución hasta medir. Usar unidades coherentes (GiB/MiB para base 1024; distinguir GB decimal si se ofrece). Truncar textos y mostrar nombres completos en detalle.

## Treemap y foco
- Algoritmo Squarified Treemap: ordenar tamaños positivos de forma estable, dividir área proporcional y minimizar relaciones extremas. Probar sumas, bounds y ausencia de solapamientos; redondeo de píxeles sin huecos indebidos.
- Mostrar nivel actual y subdivisiones según profundidad. Mantener separación/grosor de bordes legible. Agrupar elementos demasiado pequeños como «Otros» virtual, nunca como un objeto físicamente borrable. A expande esos elementos en el mapa y B vuelve a la vista anterior. Mostrar también entradas tamaño cero en lista; no inventar espacio.
- Foco por D-pad: considerar semiplano direccional, solapamiento perpendicular y distancia, con desempate determinista. Sin vecino válido se conserva el foco. No hay salto circular.
- Mantener foco al cambiar mapa/lista o refrescar, preferir mismo NodeId; si desaparece, seleccionar vecino o padre válido. Distinguir claramente foco, marca y estado inaccesible mediante borde/forma además de color.
- Profundidad aumenta subdivisiones sin escanear automáticamente todos los descendientes; indicar ramas incompletas y ofrecer refresco explícito.
- «Actualizar directorio» recorre recursivamente solo la carpeta elegida y muestra progreso y cancelación. No inicia una reconstrucción total del volumen.
- Selección múltiple y foco son independientes. Definir marcas dentro de una raíz/volumen (MVP); limpiar o pedir confirmación al cambiar volumen. Evitar contabilizar hijo y su ancestro dos veces.
- Ninguna pulsación directa borra datos. Propuesta: elegir Eliminar en Y, ver previsualización, enfocar Confirmar, soltar A previo y mantener A 2 s, B cancela; no aceptar auto-repetición como confirmación. Accesibilidad y tiempo pueden ajustarse después.

## Perfil y remapeo previstos
Mapear entradas a acciones (NAV_*, CONFIRM, BACK, MARK, CONTEXT, PREV_TAB, NEXT_TAB, DEPTH_DEC, DEPTH_INC, MENU, SELECT_MODE). Asistente de remapeo para mandos desconocidos, sin dejar usuario sin BACK/CONFIRM; valores por defecto y restauración. Persistir perfiles bajo ID estable de dispositivo cuando sea posible. Implementar repetición controlada solo para navegación, no para acciones destructivas. Presentación de botones según perfil, no suposición de hardware.

## Diseño y validación
Paleta, tipografía, contraste, tamaño mínimo, estilo de bloques y densidad visual. Proponer mockups originales al usuario antes de comprometer diseño final. No duplicar interfaz de herramientas Windows. Comprobar fuentes/licencias y escalado en la consola.

## Implementación de fase 4

Mapa inicia con profundidad 2 y admite niveles 1–6. El directorio actual define el conjunto navegable. Solo sus hijos directos y los grupos virtuales equivalentes pueden recibir foco. Los descendientes dibujados son vistas informativas. A entra en una carpeta o expande Otros. B vuelve al contexto anterior y restaura el foco si sigue disponible. L2/R2 solo cambian la profundidad visual y conservan el foco disponible. No hay salto espacial circular ni entrada automática en contenedores. El contorno blanco y turquesa indica foco. El contorno ámbar indica marca. Los iconos distinguen tipos y estados.

Lista virtualiza filas, incluye archivos de cero bytes y se ordena por tamaño o nombre desde Y. Mapa y Lista comparten ubicación y grupos. Un contenedor visual seleccionado se puede abrir para acceder a su contenido. Un grupo virtual no se puede marcar. En modo individual se conserva una sola marca al abandonar el modo múltiple. Los agregados evitan sumar descendientes de una carpeta marcada.

Start muestra estado, modos, carga, reconstrucción, compactación, cancelación y salida. Y ofrece información, abrir, ordenar, marcar, verificar y reescanear el directorio actual y sus subdirectorios. Los diálogos conservan título, instrucciones de cierre y dimensiones al desplazar su contenido. Arriba/abajo solo desplazan información que desborda el área visible, hasta sus límites. Cada diálogo nuevo empieza arriba y consume las acciones mientras esté abierto. Las ramas no verificadas se indican como posiblemente desactualizadas. La barra de volumen refleja capacidad consultada cuando existe. El tamaño indexado del panel se calcula sobre la ubicación visible.

Teclado de prueba: flechas, Enter/Espacio, Escape/Retroceso, X/Y, Q/E, corchetes, F1 y Tab. Los mandos con perfil SDL usan botones normalizados y gatillos digitales. Para un mando sin perfil, la cruceta tipo hat funciona y `RETROTREE_JOY_BUTTONS` permite asociar índices de botón desde cero, separados por comas, usando `a,b,x,y,l1,r1,l2,r2,start,select` o una entrada vacía para omitir. La asignación física sigue pendiente de prueba.

`RETROTREE_FPS` limita la frecuencia durante actividad entre 10 y 120, con 60 por defecto. En reposo se esperan eventos. Las cuatro resoluciones probadas y capturas reales se documentan en benchmarks/phase4-windows.md. La validación visual física permanece pendiente.

## Fase 4.1 — legibilidad y almacenamiento

- Material Symbols Rounded rellenos se integran desde un atlas alfa versionado. DejaVu Sans y fontdue siguen dibujando texto. El atlas se tiñe en SDL2 y se crea una sola vez. La regeneración está documentada en docs/ICON_ATLAS.md.
- El menú Start permite elegir tamaño lógico, físico o diferencia absoluta. El tamaño físico se elige inicialmente cuando el índice está completo y dispone de asignación para todos sus elementos contados. Si falta esa información se usa el lógico y las métricas físicas se rechazan.
- Mapa, porcentajes y orden por tamaño de Lista usan la misma métrica. La diferencia de una carpeta suma las diferencias absolutas por archivo, evitando que valores positivos y negativos se cancelen. El panel muestra también la diferencia con signo entre los totales físico y lógico. Una diferencia no indica necesariamente desperdicio ni identifica su causa.
- Los enlaces duros deduplicados conservan la política del índice. No se estiman tamaños físicos desconocidos ni se mezclan métricas. Cambiar la métrica no inicia un escaneo.
- Los iconos sustituyen los prefijos de tipo cuando hay espacio. El texto se recorta con elipsis y las rutas largas conservan su extremo. Los botones principales se dibujan con geometría SDL2 y las teclas superiores se muestran en recuadros.
- El modo activo de actualización se indica en celeste y los modos disponibles en verde. El foco mantiene su fondo y contorno propios. El treemap usa etiquetas blancas para el primer nivel visible y gris claro para descendientes, relativo al directorio abierto.
- En Smart, la caché aparece antes de iniciar una verificación asíncrona de la raíz. Solo se inspeccionan más abajo directorios con diferencias detectables y las carpetas nuevas se indexan recursivamente. La ruta del foco distingue el nombre final en verde o, si está marcado, amarillo.
- El estado de caché indica verificación parcial. Start → Estado de índice y caché muestra fechas y antigüedad del escaneo completo y de la última verificación. Los contadores +, − y ~ indican nodos añadidos, eliminados y modificados en la última actualización.
- Las capturas SDL de Windows y la guía de medición están en benchmarks/screenshots/phase41/ y benchmarks/phase41-windows.md. La validación visual física de estos cambios en XF40H sigue pendiente.
