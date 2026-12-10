# Mantener FigCraft Camaleón

La rama `codex/camaleon` contiene las personalizaciones y se respalda en el fork
[Marcceron/figcraft](https://github.com/Marcceron/figcraft). `origin` apunta a ese fork;
`upstream` apunta al original `storytold/figcraft` y tiene desactivado el envío desde esta copia
local. Las versiones oficiales se incorporan manualmente, revisando sus conflictos y pruebas.
La etiqueta `camaleon-v22` conserva el código de la versión 22 instalada, y `camaleon-v8`
conserva la primera versión de esta rama, junto con los recursos originales de Camaleón.

## Guardar nuevas correcciones

Trabaja en `codex/camaleon` o crea una rama `codex/` para cada cambio. Revisa los archivos antes
de crear el commit y envíalo al fork. Los documentos de diseño, las credenciales y el perfil de
la aplicación se conservan fuera de este repositorio.

```sh
git status --short
git diff
git add <archivos-revisados>
git commit -m "Describe la corrección"
git push origin HEAD
```

Las etiquetas de versiones anteriores permiten consultar y recuperar el código guardado sin
reemplazar el trabajo actual. Conserva también un respaldo local con `git bundle`.

## Incorporar una versión oficial

Desde la carpeta `figcraft-source`, comprueba que la rama esté limpia y trae la etiqueta de la
versión que quieras incorporar. Sustituye `vX.Y.Z` por la etiqueta de FigCraft.

```sh
git switch codex/camaleon
git status --short
git fetch upstream tag vX.Y.Z
git merge --no-ff --no-commit vX.Y.Z
```

Deja que Git integre los cambios de ambas versiones. Si hay conflictos, revisa cada archivo
combinando los cambios de FigCraft con los de Camaleón. Puedes cancelar la integración con
`git merge --abort` mientras no la hayas guardado en un commit.

Sube el número `CFBundleVersion` en [macos/Info.plist](macos/Info.plist). El empaquetador toma la
versión de FigCraft de `Cargo.toml` y conserva el identificador `dev.local.figcraft.chameleon`,
los recursos de esta carpeta y el perfil `.figcraft-grid-profile` junto a la app instalada.
Los paquetes de Camaleón hechos con este proceso desactivan el actualizador integrado de FigCraft.

```sh
cargo fmt --all -- --check
cargo test --locked -p figcraft-engine -p figcraft-ui-egui --lib grid
./camaleon/package-macos.sh
```

El empaquetador firma y verifica la app, y devuelve su ruta en `target/camaleon/build.*`.
Antes de instalar, revisa el icono, las fuentes, el arrastre de cuadrículas y el panel Agente con
un documento de prueba. Para abrir un paquete de prueba con preferencias independientes, puedes
ejecutar su binario directamente con un perfil temporal.

```sh
FIGCRAFT_MANAGED_UPDATES=1 \
FIGCRAFT_CONFIG_DIR="$(mktemp -d)" \
PATH="/Applications/ChatGPT.app/Contents/Resources/codex-cli/bin:$PATH" \
  "/ruta/al/FigCraft Camaleón.app/Contents/MacOS/figcraft"
```

Guarda la integración y etiqueta la versión de Camaleón después de probarla. Guarda también el
archivo `.bundle` de respaldo en otra ubicación si necesitas recuperar la rama tras perder este
equipo. Puedes regenerarlo desde `figcraft-source` con:

```sh
git bundle create "../FigCraft-Camaleon-$(git rev-parse --short HEAD).bundle" codex/camaleon --glob='refs/tags/camaleon-*'
```

## Instalar el paquete verificado

Guarda tus documentos y cierra Camaleón. El instalador comprueba la firma, el identificador y el
perfil, y guarda la app anterior bajo `target/camaleon/previous.*`. La ubicación de la app y el
lanzador de siempre siguen siendo los mismos.

```sh
./camaleon/package-macos.sh --install "/ruta/al/FigCraft Camaleón.app"
```

Para volver a una versión respaldada, restaura el paquete completo de `previous.*` con la app
cerrada. También puedes recuperar el código desde su etiqueta en Git.

Para recuperar la rama en una carpeta nueva, clona el fork y conecta el original como referencia.
También puedes clonar el archivo `.bundle` y después apuntar `origin` al fork.

```sh
git clone -b codex/camaleon https://github.com/Marcceron/figcraft.git figcraft-source
git -C figcraft-source remote add upstream https://github.com/storytold/figcraft.git
git -C figcraft-source remote set-url --push upstream DISABLED
```

## Icono de los documentos

Los archivos `.figcraft` usan `CamaleonDocument.icns`: una hoja original con la marca de
Camaleón. `macos/Info.plist` declara el formato y su icono de documento. Para regenerarlo
con las herramientas de macOS, ejecuta `sh camaleon/make-document-icon.sh` desde el repositorio.
El icono de la aplicación se conserva por separado.

## Conexión persistente con Codex

El Codex integrado prefiere el cliente nativo que incluye la app de Codex en macOS y prepara el
PATH de sus procesos para que un lanzamiento desde Finder encuentre los runtimes instalados.
Su selector consulta `model/list` del cliente autenticado, incluyendo paginación: los modelos
dependen de la cuenta. El predeterminado de Camaleón es `gpt-6.1-sol` con razonamiento `low`;
ambos se cambian en Connections → Advanced y se conservan al reabrir. Cada turno envía el modelo
de forma explícita y los turnos reanudados conservan el razonamiento elegido. No se cambia a un
modelo inferior automáticamente ante un error de acceso; el error de la cuenta se muestra sin
el JSON ni los eventos duplicados.

El paquete incluye su propio `figcraft-cli` y el punto de entrada estable
`Contents/MacOS/figcraft-codex-mcp`. Este último lee el perfil de Camaleón del paquete y las
carpetas que la persona autorizó en Preferences → AI agents. No guarda puertos ni copia tokens,
y se niega a iniciar una sesión invisible cuando todavía no se ha autorizado la conexión.

Configura una vez Codex con ese punto de entrada (`codex mcp add figcraft-app -- /ruta/al/paquete/Contents/MacOS/figcraft-codex-mcp`)
y activa personalmente **Let AI agents use this window** en Camaleón, o el interruptor de
**ArtCraft Launcher → Settings → AI agents** si está activa la función de la suite `AI-MCP`. Después abre la app desde
Finder, Dock o el lanzador normal, sin `--control` ni opciones `--automation-*-root` para la ventana.
La elección se conserva en `.figcraft-grid-profile`, fuera del paquete que reemplazan las actualizaciones.
El cliente descubre la ventana en cada llamada; con **When FigCraft is closed → launch** puede
volver a abrir el mismo paquete. Las carpetas autorizadas se siguen aplicando solo a los agentes.

El Launcher de macOS que busca el CLI junto al paquete ([#1653](https://github.com/storytold/craft-launcher/issues/1653))
puede descubrir Camaleón mediante `/Applications/figcraft-cli`, un enlace al punto de entrada
anterior. El wrapper resuelve el enlace antes de leer su perfil y admite el argumento `mcp` del
Launcher. Así se puede usar un único servidor `ArtCraft` en Codex, con `craft-ai-mcp --stdio`.
El interruptor de acceso del Launcher sigue decidiendo; este enlace no lo activa.

## Rendimiento de las animaciones

El paquete para uso diario se compila con `--release`, incluidas las rutinas de interpolación, interfaz y render. La primera compilación optimizada tarda más; las siguientes reutilizan sus dependencias. La miniatura de Interacción usa una demostración vectorial predeterminada que muestra la dirección y el tipo de movimiento, con la duración y la curva elegidas. Solicita el siguiente cuadro sin una espera adicional y no rasteriza los componentes del archivo. El diseño real se reproduce en Play.
