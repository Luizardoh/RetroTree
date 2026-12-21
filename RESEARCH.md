# RetroTree — evaluación de reutilización

21-12-2026. Fase 2 en pausa hasta aprobación. Se conserva Rust + SDL2 y el código existente. No se añadieron dependencias a la aplicación.

## Estado comprobado

Git en main, último commit 6867fb1 (diagnóstico SDL2 Windows), anterior 38b5d89. PROGRESS.md tenía cambios preparados previamente. El repositorio no contiene un escáner de fase 2; se usó una referencia experimental independiente. Rust 1.97.1, Windows x64 MSVC, Go 1.27.5. Zig y ncdu no estaban disponibles en PATH.

## Fuentes y código

| Candidato | Revisión | Hallazgos |
|---|---|---|
| [Duit](https://github.com/Kosaaaaa/duit) | 2df167ad9213199e387cc9ae0e71a309194f73dd, 0.3.0 | MIT con avisos de Duit y ncdu. Separación en crates. El workspace declara Rust 1.98. `crates/duit-scan/src/scan.rs` usa descriptores Unix y rustix; `Sink` permite recibir entradas. `crates/duit-format/src/bin_reader.rs` ofrece lectura de un directorio mediante referencias y caché de 8 bloques. |
| [Lintree](https://github.com/PatchMon/lintree) | 7df089f3b62507aabb7616538c8463c1b6c8dbe1 | MIT. `internal/treemap/layout.go` implementa squarify con corrección de aspecto de caracteres 2:1. Requiere adaptación a píxeles y a nuestro modelo. El escáner Go no es una biblioteca Rust. |
| [ncdu](https://dev.yorhel.nl/ncdu) | Documentación 2.9 | [Manual](https://dev.yorhel.nl/ncdu/man), [formato binario](https://dev.yorhel.nl/ncdu/binfmt). Bloques Zstandard e índice de referencias. Ejecutable no disponible en Windows; no se probó proceso externo ni cancelación. Licencia MIT indicada por el aviso de código derivado en LICENSE de Duit; falta verificar revisión concreta de ncdu antes de reutilizarla. |
| [streemap](https://docs.rs/streemap/0.1.0/streemap/) | 0.1.0 | API squarify con rectángulos flotantes. Evaluación documental; licencia, dependencias y pruebas pendientes antes de adoptar. |

## Pruebas realizadas en Windows

- `cargo test --manifest-path target/research-20261221/duit/Cargo.toml -p duit-format --lib --locked --ignore-rust-version`: 5 aprobadas. La opción omite el mínimo declarado de Rust solo en la prueba.
- `cargo check --manifest-path target/research-20261221/duit/Cargo.toml -p duit-scan --lib --locked --ignore-rust-version`: falla por std::os::fd, rustix::fs y libc::fnmatch ausentes en Windows. No se modificó Duit.
- `go -C target/research-20261221/lintree test ./internal/treemap`: aprobado.
- Un programa aislado exportó árboles sintéticos con BinaryExport y abrió BinaryReader para leer raíz y un hijo. Se compiló release con `--ignore-rust-version`. Los datos repetitivos favorecen la compresión. Una ejecución por tamaño, sin calentamiento controlado.

| Archivos | Índice bytes | Exportación ms | Lectura raíz + hijo ms | Pico de memoria observado del proceso, bytes |
|---:|---:|---:|---:|---:|
| 1.000 | 988 | 1,698 | 10,884 | 4.812.800 |
| 10.000 | 6.311 | 4,329 | 10,743 | 2.797.568 |
| 100.000 | 56.701 | 34,519 | 15,463 | 4.550.656 |

El pico es PeakWorkingSet64 muestreado cada 5 ms y puede perder picos. Incluye proceso, exportación y lectura. No mide memoria exclusiva del índice. La lectura parcial no prueba actualización incremental. El formato es una instantánea y no se verificó modificación de una rama in situ.

### Referencia Rust propia experimental

Escáner independiente release con std::fs, pila explícita, nombres nativos y padre por índice. Fixtures de archivos vacíos creados exclusivamente para esta prueba, distribuidos en 100 directorios. Se midió el escaneo y construcción del vector, sin creación de fixtures. Solo tamaño lógico; no se implementaron límites de volumen, identidad, cancelación ni manejo completo de errores en este prototipo.

| Archivos | Nodos | Escaneo ms | Capacidad del vector bytes | Unidades de nombre (len de OsString) |
|---:|---:|---:|---:|---:|
| 1.000 | 1.100 | 59,579 | 114.688 | 16.600 |
| 10.000 | 10.100 | 406,730 | 917.504 | 160.600 |
| 100.000 | 100.100 | 6.886,891 | 7.340.032 | 1.600.600 |

La capacidad excluye asignaciones de nombres y memoria del proceso. Los tiempos del escáner y del exportador sintético miden trabajos distintos y no permiten ordenar su velocidad. No se midieron archivos con contenido, memoria base/final, cancelación ni escritura incremental. Fuentes de las sondas y revisiones quedaron en target/research-20261221, ignorado por Git.

## Comparación y recomendación

1. Mantener una interfaz StorageAdapter propia y desarrollar el escáner Windows de solo lectura. La referencia demuestra viabilidad básica, sin satisfacer todavía los criterios de fase 2.
2. Evaluar Duit para Linux ARM64 cuando exista entorno validado. Su lector compila por separado en Windows con la excepción de versión indicada. Antes de adoptarlo, probar nombres no Unicode, enlaces duros, enlaces simbólicos, montajes, errores, cancelación y consumo en Linux. Un Sink puede comunicar progreso o abortar con error, pero el escaneo no ofrece token de cancelación directo.
3. Evitar ncdu externo como dependencia inicial. Requiere distribución del ejecutable, supervisión y control de configuración; sus exportaciones no resuelven la caché incremental mutable. No se ejecutó en Windows ni ROCKNIX.
4. Para fase 4, estudiar Lintree o probar streemap antes de decidir. La adaptación de Lintree debe conservar su aviso MIT y retirar la corrección de aspecto de terminal. No se portó código al proyecto.

Quedan pendientes pruebas equivalentes de escaneo y cancelación en Linux, memoria por entrada y del proceso, enlaces y montajes reales, rendimiento ARM64 y revisión de licencias transitivas. No se validó ROCKNIX. Si se incorpora código ajeno, conservar avisos y textos de licencia y preparar THIRD_PARTY_NOTICES.md. La licencia de RetroTree sigue sin decidirse.

## Decisión pendiente

Solicitar aprobación de la dirección antes de implementar fase 2 o incorporar dependencias. No se hicieron commits ni se modificó la arquitectura.

## Evaluación independiente del motor híbrido

La propuesta del usuario permite avanzar con un escáner propio y conservar opciones de reutilización. Las siguientes decisiones son recomendaciones para revisión. No se han integrado componentes nuevos.

| Componente | Recomendación | Evidencia y motivo |
|---|---|---|
| duit-format | Reutilización opcional para importar/exportar ncdu | El proyecto de prueba independiente compiló en Windows con solo duit-format y duit-model como dependencias directas, sin duit-scan. Las 5 pruebas de duit-format pasaron con Rust 1.97.1 usando `--ignore-rust-version`; upstream declara 1.98. No se recomienda omitir ese requisito en producción. |
| BinaryReader | Conservar como candidato para importación | Se leyó raíz y un hijo de un índice sintético generado por BinaryExport. Requiere validar la firma antes de `open`. Lee el índice final y descomprime bloques bajo demanda, con hasta 8 bloques en caché. No se comprobó interoperabilidad con exportaciones reales de ncdu ni entradas malformadas. Su API no modifica ramas. |
| Técnicas ncdu | Reutilizar conceptos | Nombres compactos, referencias padre/hijo, tamaños acumulados y lectura por bloques son útiles. Evaluar una tabla de nombres y nodos con índices, conservar nombres nativos reversibles y distinguir tamaños desconocidos. Comprimir bloques solo si las mediciones lo justifican. |
| Caché propia | Recomendada | La exportación ncdu es una instantánea con referencias a bloques y un índice al final. Actualizar una rama puede requerir reescrituras y ajustar referencias y agregados. Diseñar persistencia versionada por volumen/raíz y ramas reemplazables, con validación de integridad, límites y escritura segura. Mantener snapshots consistentes en RAM. Medir coste de escritura antes de elegir formato o compresión. |
| streemap | Primera opción para prueba de integración en fase 4 | 0.1.0, licencia declarada MIT OR Apache-2.0, dependencia normal num-traits. Dos pruebas propias release en Windows aprobaron límites, áreas proporcionales, ausencia de solapamiento en un caso y entrada vacía. Aún faltan casos extremos, redondeo a píxeles, determinismo y rendimiento. Filtrar pesos cero y valores inválidos antes de invocar; ordenar establemente y convertir u64 con cuidado. |
| Lintree | Referencia y alternativa de portado | Sus pruebas Go del paquete treemap pasaron. El código mezcla tipos del escáner Go y corrección de aspecto de terminal. Portarlo exige adaptación y conservar avisos MIT. Evita añadir una dependencia Rust de algoritmo si streemap resulta insuficiente, a cambio de mantenimiento propio. |
| StorageAdapter | API común con implementaciones por plataforma | `cfg(windows)` y `cfg(target_os = "linux")` aíslan metadatos, identidad, montajes y capacidades. Exponer tipos comunes, errores parciales y capacidades opcionales. El worker comparte protocolo de progreso/cancelación y el modelo de índice. Windows puede usar APIs nativas si std no basta; Linux puede aprovechar descriptores y stat cuando se validen. No se ha probado aún el adaptador Linux. |

### Alcance de la recomendación

El motor de escaneo y el índice mutable serían propios. El escáner de Duit depende de APIs Unix y no compiló en Windows. El lector de Duit queda desacoplado de la ruta principal de arranque. La caché propia debe permitir refrescar ramas sin reconstruir todo el árbol y registrar frescura y resultados parciales. La caché nunca autoriza borrado.

Para el Treemap se recomienda probar primero streemap detrás de una interfaz pequeña. Lintree queda como alternativa si las pruebas de geometría o rendimiento revelan problemas. La navegación digital, los bloques mínimos y la representación de «Otros» pertenecen a RetroTree.

La API de almacenamiento debe distinguir capacidad disponible de capacidad desconocida. Las implementaciones deben evitar enlaces internos y cruces de montaje no autorizados. Las garantías sobre junctions y montajes requieren pruebas específicas. Las operaciones de disco permanecen fuera del hilo SDL.

No se incorporaron dependencias a Cargo.toml ni se implementó fase 2. Las pruebas aisladas de streemap están en `target/research-20261221/treemap-probe`. Falta validar integración, seguridad, licencia transitiva y hardware destino antes de adoptar.
