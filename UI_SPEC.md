# RetroTree — interfaz y controles (v0.1)

## Principios acordados
Diseñar para pantalla pequeña horizontal y control digital, no copiar UI de escritorio. Vista principal: Treemap de /roms/; lista como alternativa accesible cuando los bloques son pequeños. No exigir ratón, táctil, analógicos ni teclado. Toda acción esencial debe ser alcanzable con los controles definidos.

## Mapeado aprobado para fase 4
| Entrada | Acción en vista principal |
|---|---|
| D-pad o stick izquierdo digitalizado | Foco espacial (lista: arriba/abajo; menús: navegar), umbral 50 %, liberación 30 %, repetición 350/120 ms |
| A | Abrir carpeta; archivo: mostrar detalle; confirmar |
| B | Cerrar modal o regresar al directorio padre; en raíz, menú/salida confirmada |
| X | Seleccionar/deseleccionar elemento |
| Y | Abrir menú contextual |
| L1 / R1 | Pestaña anterior / siguiente |
| L2 / R2 | Reducir / aumentar profundidad del Treemap |
| Start | Menú general/configuración/salida |
| Select | Limpiar selección global |

START + SELECT, pulsados con solapamiento y en cualquier orden, solicita el cierre normal. Mientras se completa la combinación no se despacha la acción individual de START ni SELECT. Si la combinación no se completa, la acción individual se aplica al soltar el botón. Durante una operación activa, el cierre solicita cancelación y espera la salida segura del trabajador.

La selección múltiple está activa siempre. X alterna la selección del elemento enfocado sin exigir un modo previo. SELECT limpia la selección completa sin cambiar foco o ubicación. El usuario aprobó el mapa inicial para la fase 4; esta actualización de fase 5.1 reemplaza las funciones de selección de X y Select. Las teclas extra no sustituyen acciones esenciales. El stick izquierdo es una fuente opcional de direcciones digitales, sin cursor analógico. No asumir orden físico A/B/X/Y aun cuando SDL normalice controles: mostrar instrucciones según perfil real. En Windows ofrecer asignaciones de teclado documentadas y GameController/Joystick para pruebas; compatibilidad con dispositivos que SDL exponga como teclado o ejes digitales mediante mapeado adaptable.

## Pantallas
- Inicio / mapa: ruta lógica, raíz activa, espacio de volumen libre/total, tamaño de carpeta indexada, estado de caché, Treemap, detalle del foco, leyenda de acciones. Separar capacidad global de datos del alcance indexado.
- Lista: mismos elementos, tamaño, tipo y selección global, contador de seleccionados y orden por tamaño, scroll/virtualización; alternativa para navegar el 100% de entradas.
- Unidades: /roms y /roms2 si son distintos, montajes aprobados, espacio disponible, estado, acceso bajo demanda. Mostrar alias sin duplicar tamaños. Otras raíces de solo lectura salvo autorización explícita.
- Tipos: propuesta para versión posterior; si no se implementa aún, L1/R1 recorren solo pantallas disponibles.
- Acciones desde Y: las acciones individuales operan sobre el elemento enfocado; actualizar superficialmente y reescanear recursivamente solo aparecen para carpetas. Eliminar este elemento y eliminar los elementos seleccionados son acciones distintas, con previsualizaciones de alcance explícito. Limpiar selección global aparece solo cuando hay elementos seleccionados. El escaneo completo permanece en el menú principal. Renombrar/mover quedan fuera del MVP.
- Ajustes: perfil de control, selector de raíces, modo de indexación, reescaneo, limpiar caché propio, información de versión y salida.
- Modos de escaneo: el menú principal muestra «Modo de escaneo: <activo>» con color neutro. A abre el submenú Inteligente, Manual y Completo con descripciones breves. B cierra sin cambios. La preferencia se conserva entre ejecuciones. Completo recorre la raíz, Inteligente verifica cambios y Manual espera una acción explícita.
- Escaneo: progreso (conteo, ruta actual resumida, tamaño observado, estado; porcentaje solo si se conoce total), cancelar, visualizar snapshot sin movimientos de foco inesperados.
- Smart durante el arranque: la caché válida queda navegable de inmediato. Mostrar ruta actual, motivo de comprobación, directorios y entradas acumulados, además de mantener visibles ubicación, vista y foco. B regresa por la navegación normal. Cancelar Smart es una acción explícita en el menú principal. Mientras Smart está activo, explicar por qué las operaciones destructivas están temporalmente deshabilitadas.
- Eliminación: previsualización de rutas, cantidad, tamaños lógico y físico estimados y permanencia. Confirmación explícita con cancelación predeterminada. Progreso real, errores por elemento y resultados parciales. La cancelación detiene trabajo pendiente y advierte que lo ya eliminado es irrecuperable. Tras la operación se actualizan índice, capacidad, mapa, lista, selección y foco. No confundir estimación con espacio liberado medido.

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
│ PSP · carpeta · 38 GiB  Seleccionados: (2)│
│ A Abrir B Atrás X Seleccionar Y Acciones │
└──────────────────────────────────────────┘
```
Wireframe ilustrativo, no áreas a escala ni tamaños definitivos. Buscar legibilidad a 320×240 como objetivo preliminar y adaptar al viewport real; no prometer esa resolución hasta medir. Usar unidades coherentes (GiB/MiB para base 1024; distinguir GB decimal si se ofrece). Truncar textos y mostrar nombres completos en detalle.

## Treemap y foco
- Algoritmo Squarified Treemap: ordenar tamaños positivos de forma estable, dividir área proporcional y minimizar relaciones extremas. Probar sumas, bounds y ausencia de solapamientos; redondeo de píxeles sin huecos indebidos. Los elementos completos cuyo tamaño es cero según la métrica activa aparecen agrupados solo con hijos directos del mismo directorio. A entra al grupo manteniendo la pestaña actual; el mapa muestra teselas de acceso iguales, explícitamente no proporcionales, sin alterar estadísticas. L1/R1 cambia de vista y B regresa al contexto anterior. Elementos desconocidos o incompletos quedan fuera.
- Mostrar nivel actual y subdivisiones según profundidad. Mantener separación/grosor de bordes legible. Agrupar elementos demasiado pequeños como «Otros» virtual, nunca como un objeto físicamente borrable. A expande esos elementos en el mapa y B vuelve a la vista anterior. Mostrar también entradas tamaño cero en lista; no inventar espacio.
- Foco por D-pad: considerar semiplano direccional, solapamiento perpendicular y distancia, con desempate determinista. Sin vecino válido se conserva el foco. No hay salto circular.
- Durante repetición sostenida en Lista, mover el foco, actualizar la ventana visible y solicitar dibujo en la misma iteración. Limitar trabajo de eventos por frame para que una ráfaga SDL no postergue el render. La lista completa se ordena al cambiar/reconstruir la escena, no al mover el foco.
- Mantener foco al cambiar mapa/lista o refrescar, preferir mismo NodeId; si desaparece, seleccionar vecino o padre válido. Distinguir claramente foco, selección y estado inaccesible mediante borde/forma además de color.
- Profundidad aumenta subdivisiones sin escanear automáticamente todos los descendientes; indicar ramas incompletas y ofrecer refresco explícito.
- «Actualizar directorio» recorre recursivamente solo la carpeta elegida y muestra progreso y cancelación. No inicia una reconstrucción total del volumen.
- Selección global y foco son independientes. X siempre alterna la selección del foco. La selección persiste entre directorios y vistas dentro de la sesión. Select, Start y Y pueden limpiar sin modificar foco, ubicación, índice ni caché. Evitar contabilizar hijo y su ancestro dos veces al estimar tamaño o construir acciones colectivas.
- Ninguna pulsación directa borra datos. Propuesta: elegir Eliminar en Y, ver previsualización, enfocar Confirmar, soltar A previo y mantener A 2 s, B cancela; no aceptar auto-repetición como confirmación. Accesibilidad y tiempo pueden ajustarse después.

## Perfil y remapeo previstos
Mapear entradas a acciones (NAV_*, CONFIRM, BACK, MARK, CONTEXT, PREV_TAB, NEXT_TAB, DEPTH_DEC, DEPTH_INC, MENU, SELECT_MODE). Asistente de remapeo para mandos desconocidos, sin dejar usuario sin BACK/CONFIRM; valores por defecto y restauración. Persistir perfiles bajo ID estable de dispositivo cuando sea posible. Implementar repetición controlada solo para navegación, no para acciones destructivas. Presentación de botones según perfil, no suposición de hardware.

## Diseño y validación
Paleta, tipografía, contraste, tamaño mínimo, estilo de bloques y densidad visual. Proponer mockups originales al usuario antes de comprometer diseño final. No duplicar interfaz de herramientas Windows. Comprobar fuentes/licencias y escalado en la consola.

## Implementación de fase 4

Mapa inicia con profundidad 2 y admite niveles 1–6. El directorio actual define el conjunto navegable. Solo sus hijos directos y los grupos virtuales equivalentes pueden recibir foco. Los descendientes dibujados son vistas informativas. A entra en una carpeta o expande Otros. B vuelve al contexto anterior y restaura el foco si sigue disponible. L2/R2 solo cambian la profundidad visual y conservan el foco disponible. No hay salto espacial circular ni entrada automática en contenedores. El contorno blanco y turquesa indica foco. El contorno ámbar y la etiqueta amarilla indican selección. Los iconos distinguen tipos y estados.

Lista virtualiza filas, incluye archivos de cero bytes y se ordena por tamaño o nombre desde Y. Mapa y Lista comparten ubicación, grupos y selección. Un contenedor visual enfocado se puede abrir para acceder a su contenido. Un grupo virtual no se puede seleccionar. La selección múltiple es permanente por defecto y X alterna cada elemento individual. Los agregados evitan sumar descendientes de una carpeta seleccionada.

Start muestra estado, modos, carga, reconstrucción, compactación, cancelación, limpieza de selección, la preferencia «Escaneo profundo de Ports» (desactivada por defecto) y salida. Y muestra las acciones pertinentes al foco y, cuando hay selección, las operaciones colectivas y «Limpiar selección (N)». Actualizar superficialmente y reescanear directorio solo aparecen ante una carpeta enfocada. «Eliminar este elemento» siempre recibe únicamente la ruta enfocada; «Eliminar N elementos seleccionados» recibe el conjunto global normalizado, aunque el foco esté fuera de él. Los diálogos conservan título, instrucciones de cierre y dimensiones al desplazar su contenido. Arriba/abajo solo desplazan información que desborda el área visible, hasta sus límites. Cada diálogo nuevo empieza arriba y consume las acciones mientras esté abierto. Las ramas no verificadas se indican como posiblemente desactualizadas. La barra de volumen refleja capacidad consultada cuando existe. El tamaño indexado del panel se calcula sobre la ubicación visible.

La primera línea del detalle mantiene tipo, métrica, tamaño y porcentaje a la izquierda. Si existen selecciones, «Seleccionados: (N)» aparece a la derecha en amarillo; con cero se oculta. En Mapa y Lista las etiquetas seleccionadas son amarillas; las no seleccionadas del primer nivel visible son blancas y los subniveles gris claro. El contorno de foco permanece independiente del color de selección.

La ruta inferior es continua y empieza a la izquierda. El directorio y separadores son neutros; el nombre final enfocado es verde o amarillo si está seleccionado. Se ajustan directorio y nombre con métricas de fontdue, reservando el ancho del nombre final cuando la ruta sea extensa. Start indica «Menú principal», Y «Acciones», X «Seleccionar»/«Deseleccionar» según el foco y Select «Limpiar selección».

Teclado de prueba: flechas, Enter/Espacio, Escape/Retroceso, X/Y, Q/E, corchetes, F1 y Tab. Los mandos con perfil SDL usan botones normalizados y gatillos digitales. Para un mando sin perfil, la cruceta tipo hat funciona y `RETROTREE_JOY_BUTTONS` permite asociar índices de botón desde cero, separados por comas, usando `a,b,x,y,l1,r1,l2,r2,start,select` o una entrada vacía para omitir. La asignación física sigue pendiente de prueba.

`RETROTREE_FPS` limita la frecuencia durante actividad entre 10 y 120, con 60 por defecto. En reposo se esperan eventos. Las cuatro resoluciones probadas y capturas reales se documentan en benchmarks/phase4-windows.md. La validación visual física permanece pendiente.

## Fase 4.1 — legibilidad y almacenamiento

- Material Symbols Rounded rellenos se integran desde un atlas alfa versionado. DejaVu Sans y fontdue siguen dibujando texto. El atlas se tiñe en SDL2 y se crea una sola vez. La regeneración está documentada en docs/ICON_ATLAS.md.
- El menú Start permite elegir tamaño lógico, físico o diferencia absoluta. El tamaño físico se elige inicialmente cuando el índice está completo y dispone de asignación para todos sus elementos contados. Si falta esa información se usa el lógico y las métricas físicas se rechazan.
- Mapa, porcentajes y orden por tamaño de Lista usan la misma métrica. La diferencia de una carpeta suma las diferencias absolutas por archivo, evitando que valores positivos y negativos se cancelen. El panel muestra también la diferencia con signo entre los totales físico y lógico. Una diferencia no indica necesariamente desperdicio ni identifica su causa.
- Los enlaces duros deduplicados conservan la política del índice. No se estiman tamaños físicos desconocidos ni se mezclan métricas. Cambiar la métrica no inicia un escaneo.
- Los iconos sustituyen los prefijos de tipo cuando hay espacio. El texto se recorta con elipsis y las rutas largas conservan su extremo. Los botones principales se dibujan con geometría SDL2 y las teclas superiores se muestran en recuadros.
- El modo activo de actualización se indica en celeste y los modos disponibles en verde. El foco mantiene su fondo y contorno propios. El treemap usa etiquetas blancas para el primer nivel visible y gris claro para descendientes, relativo al directorio abierto.
- En Smart, la caché aparece antes de iniciar una verificación asíncrona de la raíz. Solo se inspeccionan más abajo directorios con diferencias detectables y las carpetas nuevas se indexan recursivamente. Las ramas conocidas como incompletas también se reconcilian aun cuando el listado inmediato coincide con la caché. Cambios profundos sin metadatos observables siguen pudiendo pasar inadvertidos si la rama está marcada completa. El renderer distingue elementos seleccionados con amarillo y la ruta continua colorea el nombre enfocado en verde o, si está seleccionado, amarillo.
- El estado de caché indica verificación parcial. Start → Estado de índice y caché muestra fechas y antigüedad del escaneo completo y de la última verificación. Los contadores +, − y ~ indican nodos añadidos, eliminados y modificados en la última actualización.
- Las capturas SDL de Windows y la guía de medición están en benchmarks/screenshots/phase41/ y benchmarks/phase41-windows.md. La validación visual física de estos cambios en XF40H sigue pendiente.
