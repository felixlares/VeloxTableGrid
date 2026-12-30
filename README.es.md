<p align="right">
  🌐 <a href="README.md">English</a> | <strong>Español</strong>
</p>

# ⚡ VeloxTableGrid (`VTG⚡`)

Motor de grillas de datos open-source de alto rendimiento construido en **Rust + WebAssembly + TypeScript** para procesar **millones de filas × 15+ columnas** con latencias de milisegundos en aplicaciones web (Laravel, React, Vue, Angular, HTML puro), escritorio (Electron) y apps móviles (WebView).

## Arquitectura

```
veloxtablegrid/
├── crates/
│   ├── veloxtablegrid-core/     # Motor columnar SoA, escaneo paralelo Rayon, SQL query builder (Deferred Join + Keyset), códec binario VTG1
│   ├── veloxtablegrid-sqlx/     # Adaptador SQL asíncrono (PostgreSQL, MySQL/MariaDB, SQLite) + seeder MySQL de 3M de filas
│   ├── veloxtablegrid-server/   # Servidor API HTTP + binario VTG1 en Axum de ultra baja latencia
│   └── veloxtablegrid-wasm/     # Caché LRU de bloques y decodificador binario VTG1 en WebAssembly
├── packages/
│   └── veloxtablegrid-web/      # SDK TypeScript autocontenido (@veloxtablegrid/web) con Web Worker inline + <velox-table-grid>
├── examples/configs/            # Ejemplos de configuración declarativa SQL (MySQL, PostgreSQL)
└── docs/
    ├── DATABASE_GUIDE.es.md     # Guía de tuning SQL, índices, tips MySQL 8/9 y contrato HTTP universal
    └── FRONTEND_GUIDE.es.md     # DDBs/filtros propios, searchColumns, renderers, eventos y temas
```

## Características Principales
- **Paginación opcional (`paginated`) y Scroll Virtual Infinito (`virtual`)**: scroll sólido sin espacios en blanco dentro de cada página (50–1,000+ filas/página) o scroll virtual continuo sobre 10,000,000+ filas con prefetch proactivo, debounce de 60 ms y filas *skeleton*.
- **Pool fijo de nodos DOM**: solo existen ~30–40 nodos DOM de fila en cualquier momento sin importar si hay 10,000 o 10,000,000 de registros.
- **Aceleración SQL para 3M+ filas**:
  - **Deferred Join** (obtiene primero solo los 500 IDs desde el índice B-Tree y ejecuta los `LEFT JOIN` únicamente sobre esas 500 filas).
  - **Sparse PK Anchor Index** (~2.4 KB de RAM para 3M de filas, 1 ancla cada 10,000 filas — convierte `OFFSET 2,536,107` en `WHERE id <= anchor AND OFFSET 6,107`).
  - **Warm-up secuencial en segundo plano** (precalcula anclas PK y totales base sin bloquear la Página 1).
- **Protocolo binario compacto (`VTG1`)**: 3–5× más pequeño que JSON y sin overhead de `JSON.parse`.
- **Frontend embebible en un solo archivo**: `pnpm run build:lib` empaqueta el Web Worker **inline** (`~11 kB gzip` total) con `schemaUrl`, `queryUrl`, `headers` (CSRF/Bearer), `credentials`, `locale`, `currency` y `columnRenderers` personalizados (para links `<a href>`, botones, badges).

---

## Binarios Precompilados y Bundle Web (Sin Instalar Rust ni Node)

Descarga los binarios listos para ejecutar en **Windows, Linux y macOS** (`veloxtablegrid-server`) junto con el bundle frontend embebible (`veloxtablegrid-web-dist`) desde **[GitHub Releases](https://github.com/felixlares/VeloxTableGrid/releases)**.

1. Descomprime `veloxtablegrid-server-<tu-os>` desde el último release.
2. Copia `.env.example` a `.env` y configura tu `DATABASE_URL` y `VTG_TABLE_CONFIG` (los ejemplos vienen incluidos en `examples/configs/`).
3. Ejecuta `.\veloxtablegrid-server.exe` (Windows) o `./veloxtablegrid-server` (Linux/macOS), e incluye `web.css` y `veloxtablegrid.umd.js` de `veloxtablegrid-web-dist` en tu aplicación web apuntando a `http://127.0.0.1:8088` *(sirve tu HTML por `http://` o `https://`, ya que los navegadores bloquean Web Workers en `file://`)*.

---

## Inicio Rápido 1: Demo Web Local (1M–3M filas en Web Worker)

```powershell
cd packages\veloxtablegrid-web
pnpm install
pnpm dev
```

Compilar la librería distribuible autocontenida (`dist-lib/veloxtablegrid.umd.js`, `veloxtablegrid.es.js`, `web.css`):

```powershell
pnpm run build:lib
```

---

## Inicio Rápido 2: Servidor Nativo Rust + MySQL / PostgreSQL / SQLite Real (Benchmark 3M filas)

Instala Rust desde https://rustup.rs (`winget install Rustlang.Rustup`).

### Opción A: Poblar y probar 3,000,000 de filas en MySQL 8/9

```powershell
# 1. Copiar la plantilla .env.example a .env y ajustar tu DATABASE_URL
Copy-Item .env.example .env

# 2. Poblar una BD MySQL vacía con 3,000,000 de filas + índices compuestos
$env:DATABASE_URL = "mysql://root:@127.0.0.1:3306/test-3kk-items"
$env:VTG_SEED_ROWS = "3000000"
cargo run --release -p veloxtablegrid-sqlx --bin seed_mysql

# 3. Iniciar el servidor Rust Axum (lee automáticamente .env; las variables de consola/Docker tienen prioridad)
cargo run --release -p veloxtablegrid-server
```

Espera a ver los logs de *warm-up* al arrancar:
- `SQLx table ready: 3000000 total rows`
- `Built 300 sparse PK anchors (stride 10000) ... — deep random jumps accelerated!`
- `Pre-warmed base totals for 3000000 rows ... — initial totals cached!`

Luego abre `http://localhost:5173`, cambia **Engine** a **HTTP Server (VTG1 Binary)** (o **HTTP Server (JSON)**) y observa los tiempos exactos en la terminal de Rust (`data=...ms totals=...ms`).

> **Importante para consultas SQL rápidas**: define siempre `"baseTable"` en tu JSON `VTG_TABLE_CONFIG` y crea los índices compuestos en tu tabla. Revisa **[docs/DATABASE_GUIDE.es.md](docs/DATABASE_GUIDE.es.md)** para la guía completa de producción.

**Importante para frontend**:
**[FRONTEND_GUIDE.es.md](docs/FRONTEND_GUIDE.es.md)**

### Opción B: Benchmark columnar en memoria sin configuración (sin BD)

```powershell
$env:VTG_ROWS = "2000000"
cargo run --release -p veloxtablegrid-server
```

---

## Integración en Cualquier Proyecto Web (Laravel, React, Vue, HTML, Electron)

```html
<link rel="stylesheet" href="/vendor/veloxtablegrid/web.css" />
<script src="/vendor/veloxtablegrid/veloxtablegrid.umd.js"></script>

<velox-table-grid
  id="myGrid"
  api-url="http://127.0.0.1:8088"
  mode="http-binary"
  scroll-mode="paginated"
  page-size="500"
  currency="USD"
  locale="en-US"
></velox-table-grid>

<script>
  VeloxTableGrid.registerVeloxTableGrid();
  const grid = document.getElementById('myGrid');

  // Opcional: pasar headers de autenticación/CSRF (ej. Laravel, Django, APIs JWT)
  grid.setHeaders({ 'X-CSRF-TOKEN': document.querySelector('meta[name="csrf-token"]')?.content || '' });

  // Opcional: renderizar links/acciones de forma segura en el frontend (mantén SQL con datos puros)
  grid.setColumnRenderers({
    id: (value) => {
      const a = document.createElement('a');
      a.href = `/quests/${value}`;
      a.textContent = `#${value}`;
      a.onclick = (e) => e.stopPropagation();
      return a;
    },
  });
</script>
```

---

## Soporte Comercial, Funciones Pro e Integración a Medida

¿Tu equipo tiene tablas lentas con millones de registros y necesitas **soporte comercial**, **funciones Pro** (exportación masiva CSV/Excel desde Rust, edición en línea, adaptadores listos) o **integración a medida** en tu proyecto (Laravel, React, Vue, Node, MySQL/PostgreSQL)?

📩 Contact me at: **felixlares@gmail.com**

---

## Licencia

Distribuido bajo la [Licencia MIT](LICENSE).
