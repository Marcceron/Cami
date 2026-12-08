# Mantener FigCraft Camaleón

La rama local `codex/camaleon` contiene las personalizaciones. `origin` apunta al repositorio
oficial de FigCraft. La etiqueta `camaleon-v8` guarda la versión original de esta rama, junto con
el icono de macOS, el icono de la interfaz, el arte original y las fuentes de Camaleón.

## Incorporar una versión oficial

Desde la carpeta `figcraft-source`, comprueba que la rama esté limpia y trae la etiqueta de la
versión que quieras incorporar. Sustituye `vX.Y.Z` por la etiqueta de FigCraft.

```sh
git switch codex/camaleon
git status --short
git fetch origin tag vX.Y.Z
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

Para recuperar la rama en una carpeta nueva, clona el archivo `.bundle` y vuelve a conectar
el repositorio oficial.

```sh
git clone -b codex/camaleon "/ruta/al/respaldo.bundle" figcraft-source
git -C figcraft-source remote set-url origin https://github.com/storytold/figcraft.git
```
