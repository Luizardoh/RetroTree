# RetroTree — Registro de incidencias pendientes

Este documento registra defectos, problemas de usabilidad y pequeñas mejoras detectadas durante las pruebas. Complementa CHANGELOG.md, PROGRESS.md y ROADMAP.md.

## Estados

- Pendiente — registrada, sin corrección implementada.
- En investigación — se está comprobando la causa o el comportamiento.
- Corregida — corrección implementada con evidencia técnica. Si requiere prueba física, permanece en este estado hasta validarla.
- Validada — criterios de aceptación comprobados, incluida la validación física cuando corresponda.

Conservar las incidencias corregidas y validadas en el historial. Registrar la versión de resolución y la evidencia de validación al avanzar de estado.

## Incidencias registradas

### RT-001 — Ausencia del atajo START + SELECT para salir

- **Componente** Analizador
- **Tipo** Defecto funcional de compatibilidad
- **Prioridad** Baja
- **Estado** Corregida en código; validación física pendiente
- **Detectado en** 0.1.0-alpha.2
- **Versión de resolución** 0.1.0-alpha.4

#### Comportamiento observado

La combinación START + SELECT no permite cerrar RetroTree. Esta combinación es habitual en PortMaster y otras herramientas para retroconsolas.

#### Comportamiento esperado

Permitir cerrar RetroTree mediante START + SELECT y conservar la opción Salir del menú principal.

#### Criterios de aceptación

- Reconocer la combinación independientemente del orden de pulsación.
- Evitar que la combinación active simultáneamente el menú principal o el cambio de modo de selección.
- Ejecutar el procedimiento normal de cierre de la aplicación.
- No interrumpir abruptamente escrituras de caché ni operaciones destructivas.
- Gestionar de forma segura las operaciones en curso.
- Evitar activaciones repetidas mientras se mantienen pulsados ambos botones.
- Validar físicamente el comportamiento en ROCKNIX.

Evaluar posteriormente la conveniencia de compartir este comportamiento con RetroTree Manager.

### RT-002 — Organización poco intuitiva de los modos de escaneo

- **Componente** Analizador
- **Tipo** Usabilidad
- **Prioridad** Baja
- **Estado** Corregida en código; validación física pendiente
- **Detectado en** 0.1.0-alpha.2
- **Versión de resolución** 0.1.0-alpha.4

#### Comportamiento observado

Los modos Inteligente, Manual y Completo aparecen como opciones independientes del menú principal. Su denominación no explica suficientemente que controlan el comportamiento de escaneo. La utilización simultánea de colores verdes y celestes genera ruido visual.

Queda pendiente auditar el comportamiento actual de creación y actualización del índice frente a las definiciones siguientes. Registrar aquí cualquier discrepancia funcional que se confirme, con su evidencia.

#### Comportamiento esperado

Sustituir las tres opciones independientes por una única entrada que muestre el modo activo, por ejemplo, «Modo de escaneo: Inteligente».

Al pulsar A sobre la entrada, abrir el submenú «Modo de escaneo» con las opciones Inteligente, Manual y Completo.

#### Creación inicial del índice

Cuando no exista una caché válida para la raíz autorizada, realizar un escaneo profundo inicial para construir el índice base, independientemente del modo configurado. Este escaneo no cambia automáticamente la preferencia del usuario al modo Completo.

El modo predeterminado será Inteligente cuando no exista una preferencia guardada. Las siguientes ejecuciones deben aprovechar la caché disponible y respetar cualquier otro modo elegido explícitamente por el usuario.

#### Modos de actualización posteriores

**Inteligente**

- Cargar la caché existente.
- Verificar cambios de forma asíncrona al iniciar y navegar.
- Profundizar selectivamente en directorios con cambios detectables.
- Indexar recursivamente las carpetas nuevas detectadas.
- Evitar escaneos completos innecesarios.

**Manual**

- Cargar la caché existente.
- No realizar verificaciones automáticas.
- Actualizar cuando el usuario solicite una operación de escaneo.

**Completo**

- Realizar un escaneo profundo de la raíz autorizada al iniciar.
- Advertir que la operación puede tardar varios minutos.
- Mantener la interfaz receptiva durante el escaneo.

#### Criterios de aceptación

- Mostrar únicamente el modo activo en el menú principal con su color neutro habitual.
- No colorear el valor activo en verde ni celeste dentro del menú principal.
- Diferenciar el foco de navegación del modo activo dentro del submenú.
- Confirmar el cambio mediante A y cancelar mediante B sin modificar el modo activo.
- Persistir el modo seleccionado.
- Mostrar, si el espacio lo permite, una breve descripción del modo enfocado.
- Mantener la lógica de escaneo conforme a las definiciones anteriores.
- Permitir actualizaciones explícitas de directorios en todos los modos.
- Mantener la reconciliación obligatoria después de una eliminación.
- Evitar operaciones de escaneo al enfocar opciones del submenú.
- Diferenciar el modo configurado de la operación de escaneo en ejecución.
- Distinguir una caché incompleta de una caché inexistente.
- Evitar monitorización continua y escrituras innecesarias en la tarjeta SD.
- Validar la legibilidad en las resoluciones soportadas.

### RT-003 — Elementos de tamaño cero inaccesibles desde el treemap

- **Componente** Analizador
- **Tipo** Usabilidad / representación gráfica
- **Prioridad** Baja
- **Estado** Regresión corregida en código; validación física pendiente
- **Detectado en** 0.1.0-alpha.3
- **Versión de resolución** 0.1.0-alpha.5

#### Comportamiento observado

La agrupación inicial funcionaba, pero su construcción recursiva mezclaba nodos de distintos padres. Con 5.000 archivos vacíos en veinte subdirectorios, la agrupación mostraba 5.119 descendientes bajo la ruta de la raíz. Al abrirla, la interfaz cambiaba de forma implícita a Lista y al volver a Mapa no había bloques visibles.

#### Causa identificada

Es un defecto de representación. El índice conservaba las relaciones padre-hijo y las rutas reales. El recolector de bloques vacíos recorría recursivamente y reunía todos los descendientes en un `Target::Empty`, por lo que la ubicación virtual retenía la ruta de la raíz y una lista aplanada. Las rutas destructivas se derivan de nodos reales y la vista previa individual exige `Target::Node`; la agrupación virtual no puede convertirse en un target de borrado. Los miembros individuales siguen sujetos a la autorización, identidad y previsualización existentes.

#### Corrección

Agrupar solo hijos directos del mismo directorio. Dentro del grupo, mostrar bloques iguales de acceso, indicados como no proporcionales, sin alterar tamaños ni estadísticas. A conserva Mapa; L1/R1 cambian de vista y B vuelve al contexto previo.

#### Criterios de aceptación

- No asignar tamaños ficticios a los elementos.
- No alterar las estadísticas ni los porcentajes reales de almacenamiento.
- Mantener accesibles los elementos de tamaño cero desde la lista.
- Permitir navegar hacia carpetas vacías desde el mapa.
- Contemplar directorios que contienen exclusivamente elementos de tamaño cero.
- Respetar la métrica lógica o física activa.
- No confundir tamaño cero con tamaño desconocido o índice incompleto.
- No permitir eliminar directamente el grupo virtual.
- Mantener las protecciones de selección y eliminación de elementos reales.
- No requerir escaneos adicionales para generar el grupo.
- Validar la navegación mediante D-Pad y joystick.
- Probar nombres repetidos en directorios distintos y confirmar que ningún grupo contiene descendientes de varios padres.
- Validar la navegación física en XF40H.

### RT-005 — La lista no se redibuja durante repetición sostenida

- **Componente** Analizador
- **Tipo** Usabilidad / rendimiento percibido
- **Prioridad** Alta
- **Estado** Corregido en código; validación física pendiente
- **Detectado en** 0.1.0-alpha.4
- **Versión de resolución** 0.1.0-alpha.5

#### Comportamiento observado

Al mantener D-Pad o stick izquierdo en Lista, el foco avanzaba mientras las filas visibles permanecían congeladas. Al soltar, la vista saltaba a la posición alcanzada.

#### Causa identificada

La repetición temporizada de `NavigationEdges` llamaba a `App::action`, pero no marcaba `redraw` ni reconstruía la ventana de filas visibles. El siguiente evento de liberación actualizaba las filas y revelaba el salto. El ordenamiento de la lista no se repetía en cada movimiento de foco.

#### Corrección

Cada repetición actualiza las filas visibles y solicita render. El bucle procesa un máximo de 128 eventos SDL por iteración para dar oportunidad de dibujar entre ráfagas. El orden completo permanece en la reconstrucción de escena, no en cada movimiento.

### RT-004 — Navegación bloqueada durante la verificación automática Smart

- **Componente** Analizador
- **Tipo** Usabilidad / concurrencia de interfaz
- **Prioridad** Alta
- **Estado** Corregido en código; validación física pendiente
- **Detectado en** 0.1.0-alpha.3
- **Versión de resolución** 0.1.0-alpha.4

#### Comportamiento observado

Al iniciar con una caché válida en modo Smart, la aplicación lanza comprobaciones automáticas. Mientras el trabajador está activo, el usuario no puede navegar normalmente por el índice cargado.

#### Causa identificada

La interfaz transfiere la sesión del índice al trabajador y sus acciones de navegación requieren una sesión presente en la interfaz. La comprobación puede seguir mostrando la escena construida desde la caché, pero la interfaz no aplica sus resultados progresivamente.

#### Comportamiento esperado

Permitir navegar de inmediato con el índice de caché mientras Smart comprueba cambios en segundo plano. Mantener la separación entre navegación de solo lectura y operaciones destructivas que requieran serialización o validación adicional.

#### Criterios de aceptación

- La caché válida queda disponible para navegación al terminar de cargar, aunque Smart continúe.
- La navegación y apertura de directorios no cancelan ni esperan la comprobación automática.
- Los resultados se reconcilian con el foco y la ubicación vigentes cuando sea seguro.
- La interfaz informa del progreso sin hacer pasar contadores por un total acumulado si se reinician por directorio.
- Se puede identificar en diagnóstico la ruta, motivo y duración de las verificaciones.
- Las restricciones de operaciones destructivas se mantienen independientes del acceso de solo lectura.
- Se valida el comportamiento en XF40H.


### RT-006 — Espacio vacío en el treemap de directorios con contenido de tamaño cero

- **Componente** Analizador / Treemap
- **Tipo** Usabilidad / representación gráfica
- **Prioridad** Baja
- **Estado** Pendiente
- **Detectado en** 0.1.0-alpha.5
- **Versión de resolución** Pendiente
- **Beta 1** No bloqueante

#### Comportamiento observado

Cuando todos los elementos de un directorio tienen tamaño cero, el área principal del treemap queda vacía y la agrupación aparece únicamente en la parte inferior.

#### Propuesta de resolución

Evaluar el uso del área disponible para presentar la agrupación de elementos vacíos, sin asignar tamaños ficticios ni alterar las estadísticas de almacenamiento.

#### Criterios de aceptación

- Mostrar la agrupación en el área disponible cuando todos los elementos tengan tamaño cero.
- Conservar los tamaños y porcentajes reales.
- Mantener la navegación y selección segura de los elementos reales.

### RT-007 — Distribución geométrica irregular de elementos de tamaño cero

- **Componente** Analizador / Treemap
- **Tipo** Defecto visual / distribución geométrica
- **Prioridad** Baja
- **Estado** Pendiente
- **Detectado en** 0.1.0-alpha.5
- **Versión de resolución** Pendiente
- **Beta 1** No bloqueante

#### Comportamiento observado

Al expandir una agrupación virtual con numerosos elementos de tamaño cero, los rectángulos presentan irregularidades en dimensiones y alineación. Aunque todos tienen tamaño lógico y físico de 0 B en el caso observado, aparecen discontinuidades entre filas y columnas.

#### Posible causa

La reutilización de Squarified Treemap podría generar inconsistencias por pesos visuales equivalentes, redondeo a píxeles enteros o distribución del espacio residual. Auditar la implementación antes de confirmar la causa.

#### Propuesta de resolución

Evaluar una cuadrícula uniforme para elementos de tamaño cero dentro de agrupaciones virtuales. Calcular sus dimensiones según la cantidad de elementos y la relación de aspecto del área disponible, distribuyendo los píxeles residuales de forma determinista.

#### Criterios de aceptación

- Mantener alineación consistente entre filas y columnas.
- Minimizar diferencias dimensionales por redondeo a píxeles enteros.
- Evitar solapamientos, discontinuidades y espacio residual innecesario.
- Mantener una navegación espacial predecible mediante D-Pad y joystick.
- Preservar identidad, jerarquía y selección de los elementos reales.
- No introducir tamaños ficticios en el índice ni modificar estadísticas.
- No alterar Squarified Treemap para elementos de tamaño positivo.
- Mantener un coste de cálculo y memoria adecuado para RK3326 con 1 GB de RAM.

#### Caso de reproducción

Expandir la agrupación de elementos vacíos de /roms/RetroTree_TEST_52/dir_10, con 240 archivos de 0 B y pantalla de 720 × 720 píxeles. El defecto se aprecia especialmente en las regiones inferiores y derechas.

#### Impacto

Afectación estética y posible reducción de la predictibilidad de la navegación espacial. No hay evidencia de corrupción del índice, pérdida de datos ni alteración de estadísticas.


### RT-008 — Aprovechamiento insuficiente del espacio para etiquetas del treemap

- **Componente** Analizador / Treemap / Renderizado de texto
- **Tipo** Usabilidad / Layout / Legibilidad
- **Prioridad** Media
- **Estado** Pendiente
- **Detectado en** 0.1.0-alpha.5
- **Versión de resolución** Pendiente

#### Comportamiento observado

Las etiquetas de archivos y directorios se limitan a una línea en la parte superior de sus rectángulos. Los nombres largos se truncan con puntos suspensivos aunque exista espacio vertical disponible. En los archivos, que son nodos hoja, queda superficie interior sin aprovechar.

#### Propuesta de resolución

Diferenciar la representación según el tipo de nodo.

**Archivos**

- Ajustar el texto en varias líneas según el ancho y alto disponibles.
- Aprovechar la superficie interior para mostrar la mayor cantidad posible del nombre.
- Permitir saltos de línea en nombres sin espacios.
- Aplicar puntos suspensivos al final de la última línea visible cuando el nombre no quepa completo.
- Respetar el espacio de iconos e indicadores de selección.

**Directorios**

Añadir una opción persistente en el menú principal, «Etiquetas de directorios», con «Una línea» como valor predeterminado y «Hasta dos líneas» como alternativa.

Con dos líneas habilitadas, usar la segunda únicamente cuando el nombre la necesite y exista espacio. Recalcular el área interior útil según la altura efectiva de la etiqueta y redistribuir los rectángulos descendientes en el espacio restante. Truncar al final de la segunda línea si todavía es necesario.

Mantener las dimensiones exteriores del directorio y las proporciones relativas de almacenamiento de sus descendientes.

#### Criterios de aceptación

- Usar las métricas reales de la fuente para calcular el ajuste.
- Respetar los límites geométricos y el clipping de cada rectángulo.
- Evitar superposiciones entre texto, iconos, indicadores, bordes y descendientes.
- No reducir arbitrariamente el tamaño de la fuente.
- Contemplar nombres largos, nombres sin espacios, caracteres Unicode y rectángulos pequeños.
- Mantener la navegación espacial con D-Pad y joystick después de recalcular la geometría.
- Conservar el foco y la selección al modificar la configuración.
- Persistir la configuración entre sesiones.
- No requerir un nuevo escaneo ni modificar la caché del índice.
- Evitar recalcular el ajuste en cada fotograma cuando geometría y contenido no cambien.
- Mantener un coste de cálculo y memoria adecuado para RK3326 con 1 GB de RAM.
- Aplicar el comportamiento a los elementos reales de agrupaciones virtuales de tamaño cero.

#### Impacto

Reducción de la legibilidad y desaprovechamiento de superficie gráfica, especialmente en pantallas pequeñas y archivos con nombres largos. No hay evidencia de afectación a la integridad del índice ni a las estadísticas de almacenamiento.

Se recomienda resolver esta incidencia antes de Beta 1.


## Historial de incidencias resueltas

- RT-001 — Alpha 4 agrega el atajo START + SELECT con cierre seguro y evita despachar las acciones individuales al formar la combinación. Pruebas automáticas cubren ambos órdenes y el mapeo SDL Start/Back. Validación física pendiente.
- RT-002 — Alpha 4 agrupa los modos en un submenú con modo activo neutral, descripciones breves y preferencia persistente. El modo seleccionado conserva sus reglas de operación. Validación visual y física pendiente.
- RT-003 — Alpha 4 expone entradas completas de tamaño cero mediante «Elementos vacíos (N)», como grupo virtual sin tamaño ni porcentaje asignado. La lista permite acceder a los elementos y el grupo no ofrece selección ni borrado directo. Validación en dispositivo pendiente.



\n
