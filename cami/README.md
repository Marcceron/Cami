# Desarrollar y publicar Cami

Cami usa el repositorio [Marcceron/Cami](https://github.com/Marcceron/Cami) y la rama `codex/cami`.
El paquete se llama `Cami.app`; contiene `cami`, `cami-cli` y `cami-mcp`.
El identificador de macOS es `dev.marcceron.cami`. Las bibliotecas internas y los formatos
heredados conservan los nombres necesarios para la compatibilidad.

## Iconos

`artwork/App.svg` y `artwork/Inside.svg` son los SVG suministrados por el propietario.
La marca interior usa una máscara blanca transparente: se pinta #00FF8F en modo oscuro y
#000000 en modo claro, sin cambiar su geometría ni reutilizar un color de otro tema.
El icono de macOS usa App.svg con margen transparente en Dock.png; los documentos conservan
la hoja y la marca sin ese margen. El logo interior se filtra a sus píxeles físicos y se
alinea con ellos al cambiar de tamaño o de densidad de pantalla.

Para regenerar los recursos después de compilar el CLI:

```sh
sh cami/make-icons.sh
```

## Compilar y distribuir

```sh
cargo build --release -p cami -p cami-cli
sh cami/mcp-test.sh
./cami/prepare-release.sh
```

`cami/VERSION` y `CFBundleVersion` identifican cada versión. El empaquetador genera un DMG y
`SHA256SUMS.txt` en `target/cami/releases/<versión>/`, verifica su integridad y no reemplaza
la app instalada. La distribución actual usa firma local, sin Developer ID ni notarización
de Apple, por lo que macOS puede impedir abrirla.

El paquete público no contiene documentos, preferencias, credenciales ni rutas del equipo de
compilación. Sus preferencias se guardan en `~/Library/Application Support/Cami`.
La versión de desarrollo puede usar `CAMI_CONFIG_DIR` para otro perfil.

## Permiso propio de agentes y conexión MCP

Cami tiene su propio permiso, inicialmente desactivado. Cada persona debe activar
**Preferences → AI agents → Let AI agents use this window** personalmente. El estado se guarda
con las preferencias de Cami. El permiso del Launcher para otras aplicaciones no activa Cami.
Las carpetas autorizadas y Allow Agent Control siguen limitando todas las llamadas.

```sh
codex mcp add cami -- "/Applications/Cami.app/Contents/MacOS/cami-mcp"
```

Reinicia el servidor MCP después de registrarlo. El punto de entrada usa `--require-live` y
`--when-closed launch`: pide abrir Cami y conecta a su ventana mientras se haya concedido
el permiso inicial. Si el cliente requiere otro comportamiento puede pasar `--when-closed error`.

La conexión se identifica como `cami`; los recursos publicados usan `cami://node/<id>` y
`cami://file/<id>`. Los enlaces de nodo se consultan con `get_node`, sin abrirlos mediante macOS.
Los enlaces antiguos de nodos se aceptan como entrada para conservar compatibilidad.

## Actualizaciones

Cami consulta las versiones estables de este repositorio al abrirse y desde
**Help → Check for Updates**. Solo ofrece un DMG posterior que lleve el prefijo `cami-`.
El aviso abre la descarga; la persona guarda y cierra la app antes de sustituirla. Las
actualizaciones no copian tokens ni conceden permisos nuevos.

Publica cada versión probada con su etiqueta y las notas de `cami/releases/`, adjuntando el
DMG y su archivo de comprobación. Los borradores y las versiones preliminares no se ofrecen
como actualizaciones estables.

## Carpetas locales y guardado

Home → Folders permite añadir carpetas reales o crear Cami en el Escritorio. Sus accesos
se guardan en las preferencias; quitar uno conserva el contenido en disco. La vista muestra
la ruta, permite copiarla y revelar la ubicación en Finder, crear subcarpetas y guardar
archivos desde la carpeta elegida. El listado se lee en segundo plano.

Los comandos `folder.list {path}`, `folder.add {path}`, `folder.remove {path}` y
`folder.create {parent, name}` están disponibles también por MCP, sujetos a sus carpetas
permitidas. `ui.inspect` informa `homeFolders` y `savingDocuments`.

Los guardados nativos muestran una rueda en la pestaña del documento correspondiente,
incluso al cambiar de pestaña. Guardar como utiliza el mismo trabajador de escritura;
se confirma el resultado al terminar y se informa el error si no se completa.
