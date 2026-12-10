<p align="center"><img src="cami/artwork/App.svg" width="128" alt="Cami"></p>

# Cami

Editor de diseño, componentes y prototipos con identidad y conexión MCP propias.

- [Descargas para Mac con Apple Silicon](https://github.com/Marcceron/Cami/releases)
- [Compilar, instalar y publicar](cami/README.md)
- [Iconos originales de Cami](cami/artwork/)

El icono interior es verde en modo oscuro y negro en modo claro. El paquete se llama
`Cami.app`, sus ejecutables son `cami` y `cami-cli`, y su entrada MCP es `cami-mcp`.

## Conectar MCP

Activa personalmente el acceso de agentes en Preferencias de Cami. Su permiso propio
empieza desactivado y se conserva después de activarlo. Los permisos y las carpetas
permitidas se siguen comprobando en cada llamada.

```sh
codex mcp add cami -- "/Applications/Cami.app/Contents/MacOS/cami-mcp"
```

Reinicia el servidor MCP después de registrarlo. Los enlaces `cami://node/<id>` se
consultan directamente con `get_node`; son recursos MCP, no comandos para abrir otra app.

## Desarrollo

```sh
cargo run -p cami
cargo build --release -p cami -p cami-cli
sh cami/mcp-test.sh
```

Las bibliotecas internas y los formatos heredados conservan compatibilidad. Cami está
basado en FigCraft; se mantienen las atribuciones y licencias correspondientes en
[NOTICE](NOTICE), [LICENSE-MIT](LICENSE-MIT), [LICENSE-APACHE](LICENSE-APACHE) y
[ATTRIBUTION.md](ATTRIBUTION.md). Las marcas suministradas para Cami se documentan aparte.
