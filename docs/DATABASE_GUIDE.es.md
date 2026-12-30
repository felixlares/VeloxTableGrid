<p align="right">
  🌐 <a href="DATABASE_GUIDE.md">English</a> | <strong>Español</strong>
</p>

# VeloxTableGrid — Guía de Rendimiento y Tuning de Base de Datos

VeloxTableGrid es **agnóstico a la base de datos**. Ya sea que uses el servidor nativo en Rust (`veloxtablegrid-sqlx`) o conectes tu propio backend (Laravel, Node.js, Go, Python, .NET), lograr **respuestas en milisegundos** sobre **3,000,000+ filas × 15–20 columnas** requiere seguir esta guía.

---

## 0. Conectar tu Propia Base de Datos (MySQL / PostgreSQL / SQLite)

Para conectar `veloxtablegrid-server` a cualquier tabla existente de tu base de datos:

### Paso 1: Configura `DATABASE_URL` y `VTG_TABLE_CONFIG` en `.env`

```env
VTG_PORT=8088
VTG_TABLE_CONFIG=my-orders.json

# Elige tu motor de base de datos:
# MySQL / MariaDB:
DATABASE_URL=mysql://user:password@127.0.0.1:3306/my_database

# PostgreSQL:
# DATABASE_URL=postgres://user:password@127.0.0.1:5432/my_database

# SQLite:
# DATABASE_URL=sqlite://./my_database.db
```

### Paso 2: Crea un JSON mínimo para tu tabla (`my-orders.json`)

```json
{
  "baseTable": "orders",
  "fromClause": "orders",
  "primaryKey": "orders.id",
  "defaultSort": { "column": "id", "direction": "desc" },
  "columns": [
    { "id": "id", "label": "ID", "type": "number", "sqlExpr": "orders.id", "sortable": true },
    { "id": "code", "label": "Código", "type": "string", "sqlExpr": "orders.code", "searchable": true, "sortable": true },
    { "id": "customer", "label": "Cliente", "type": "string", "sqlExpr": "orders.customer_name", "searchable": true },
    { "id": "status", "label": "Estado", "type": "string", "sqlExpr": "orders.status", "filterable": true, "sortable": true },
    { "id": "total", "label": "Total", "type": "currency", "sqlExpr": "orders.total_amount", "sortable": true, "aggregate": "sum" },
    { "id": "created_at", "label": "Fecha", "type": "string", "sqlExpr": "orders.created_at", "sortable": true }
  ]
}
```

### Paso 3: Arranca el servidor

Ejecuta `.\veloxtablegrid-server.exe` (Windows) o `./veloxtablegrid-server` (Linux/macOS) — lee `.env` automáticamente y se conecta a tu base de datos.

Para ejemplos completos con múltiples `LEFT JOIN`, revisa `examples/configs/mysql-quests.example.json` y `examples/configs/postgres-quests.example.json`.

---

## 1. Define siempre `"baseTable"` cuando uses `JOIN`s (¡Crítico!)

Si tu `fromClause` incluye `LEFT JOIN`s (por ejemplo uniendo `kingdoms`, `adventurers`, `guild_masters`, `quest_statuses`), define **siempre** `"baseTable"` en tu configuración JSON:

```json
{
  "baseTable": "guild_quests",
  "fromClause": "guild_quests LEFT JOIN kingdoms AS k ON guild_quests.kingdom_id = k.id ...",
  "baseWhere": "guild_quests.archived_at IS NULL",
  "primaryKey": "guild_quests.id"
}
```

Por qué es decisivo en 3,000,000 de filas:
1. **Deferred Join**: en lugar de unir 3,000,000 de filas y ordenar antes del `LIMIT 500`, `SqlQueryBuilder` ejecuta primero una subconsulta en `baseTable` usando el índice B-Tree para traer **solo los 500 IDs**, y luego aplica todos los `LEFT JOIN` **únicamente sobre esas 500 filas**.
2. **Totales sin JOINs**: las consultas de `COUNT`/`SUM` omiten todos los `LEFT JOIN` innecesarios cuando ningún filtro toca columnas de tablas unidas.

---

## 2. Cómo mantener rápidos los saltos profundos: Sparse PK Anchor Index

Incluso con índice, `LIMIT 200 OFFSET 2536107` obliga a MySQL/PostgreSQL a recorrer y descartar 2.5 millones de entradas (~1,100 ms).

`veloxtablegrid-sqlx` lo resuelve automáticamente al arrancar:
- Ejecuta un único escaneo solo de índice (`ROW_NUMBER() OVER (ORDER BY pk DESC)`) para guardar en RAM **1 clave primaria cada 10,000 filas** (**apenas ~2.4 KB para 3,000,000 de filas**).
- Cuando un usuario salta a `offset = 2,536,107`, VeloxTableGrid reescribe automáticamente el SQL a:
  ```sql
  WHERE deleted_at IS NULL AND id <= <anchor_2530000>
  ORDER BY id DESC
  LIMIT 200 OFFSET 6107
  ```
- La base de datos nunca recorre más de `9,999` entradas del índice, manteniendo los saltos aleatorios en 3M+ filas en pocos milisegundos.
- **Requisito**: MySQL 8/9+, PostgreSQL 8.4+ o SQLite 3.25+ (versiones anteriores hacen fallback automático a `OFFSET` estándar).

---

## 3. Warm-Up Secuencial al Arranque (Sin bloqueo en Página 1)

Ejecutar `SUM(...)` sobre 3,000,000 de filas con disco en frío puede tardar 5–15 segundos.
Para evitar que la Página 1 quede congelada:
- Al iniciar, `veloxtablegrid-sqlx` construye primero las **anclas PK dispersas** y luego precalcula los **totales base sin filtros** de forma secuencial en una sola tarea en segundo plano (nunca compitiendo por disco).
- Las peticiones entrantes de Página 1 **nunca** lanzan un segundo escaneo duplicado de `SUM()` sobre 3M de filas mientras corre el *warm-up*: las filas responden de inmediato.
- Una vez cacheados, los totales base se sirven en **0 ms**.

---

## 4. Índices Compuestos Recomendados

Crea los índices **después** de importaciones masivas:

```sql
-- 1. Orden principal de la grilla (coincide con baseWhere + ORDER BY id DESC)
CREATE INDEX idx_gq_main ON guild_quests (archived_at, id DESC);

-- 2. Combinaciones frecuentes de filtros + ordenamiento
CREATE INDEX idx_gq_filters ON guild_quests (archived_at, status_id, realm, posted_year, id DESC);

-- 3. Índices de ordenamiento rápido (combinados con `sortExpr` + Deferred Join)
CREATE INDEX idx_gq_kingdom ON guild_quests (archived_at, kingdom_id, id DESC);
CREATE INDEX idx_gq_bounty  ON guild_quests (archived_at, gold_bounty, id DESC);
CREATE INDEX idx_gq_rank    ON guild_quests (archived_at, rank_id, id DESC);
CREATE INDEX idx_gq_posted  ON guild_quests (archived_at, posted_on, id DESC);

-- 4. Búsqueda exacta/prefijo en columna de código
CREATE INDEX idx_gq_code ON guild_quests (quest_code);
```

### Usa `"sortExpr"` para ordenar columnas con `JOIN` o formateadas en milisegundos
Si muestras un texto proveniente de un `LEFT JOIN` (como `qs.code` o `qr.code`) o una fecha formateada (`DATE_FORMAT(...)`), ordenar directamente por `sqlExpr` desactiva el **Deferred Join** y obliga a la BD a unir y ordenar millones de filas.

Agrega `"sortExpr"` apuntando a la columna indexada de `baseTable`:

```json
{ "name": "status_code", "sqlExpr": "qs.code", "sortExpr": "guild_quests.status_id", "label": "Status", "colType": "badge", "align": "center" },
{ "name": "posted_on", "sqlExpr": "DATE_FORMAT(guild_quests.posted_on, '%Y-%m-%d')", "sortExpr": "guild_quests.posted_on", "label": "Posted On", "colType": "date", "align": "center" }
```

- Con `sortExpr` + índice compuesto, el ordenamiento sobre 3,000,000 filas baja de **~100 s** a **~5–15 ms**.
- Para columnas que no quieras indexar, pon `"sortable": false` para evitar `filesort` accidentales sobre millones de filas.

### Errores de índices que debes evitar
- **Nunca envuelvas columnas indexadas en funciones dentro del `WHERE`**:
  - Mal: `WHERE YEAR(posted_on) = 2026` (¡rompe el índice y escanea toda la tabla!)
  - Bien: guarda una columna indexada `posted_year SMALLINT` o usa un rango sargable `posted_on >= '2026-01-01' AND posted_on < '2027-01-01'`.
- **Comodín inicial `LIKE '%texto%'` sobre 3M+ filas**:
  - **PostgreSQL**: habilita `pg_trgm` y crea índices GIN trigram (`USING gin (col gin_trgm_ops)`).
  - **MySQL / MariaDB**: usa índices `FULLTEXT` o búsqueda por prefijo (`LIKE 'texto%'`).

---

## 5. Tips de Compatibilidad para MySQL 8/9 + `sqlx::Any`

1. **Columnas numéricas / dinero**: usa `DOUBLE` en MySQL (o `CAST(col AS DOUBLE)` en `sqlExpr`). `sqlx::Any` mapea `DOUBLE` nativamente a `f64`, evitando errores de decodificación con `NEWDECIMAL`.
2. **Columnas `DATE` / `DATETIME`**: formatea fechas en `sqlExpr` para entregar texto UTF-8 limpio a `sqlx::Any`:
   - MySQL: `DATE_FORMAT(guild_quests.posted_on, '%Y-%m-%d')`
   - PostgreSQL: `TO_CHAR(guild_quests.posted_on, 'YYYY-MM-DD')`
3. **MySQL 8/9 local sin certificados SSL**: si aparece un error de handshake TLS en localhost, agrega `?ssl-mode=DISABLED` a `DATABASE_URL`:
   ```powershell
   $env:DATABASE_URL = "mysql://root:@127.0.0.1:3306/test-3kk-items?ssl-mode=DISABLED"
   ```
4. **Nunca devuelvas HTML (`<a href>`) desde SQL**: devuelve siempre datos puros (y columnas ID ocultas con `"visible": false` si las necesitas) y renderiza links/botones en el frontend con `grid.setColumnRenderers(...)`.

---

## 6. Inspeccionar Tiempos SQL en Vivo

`veloxtablegrid-server` imprime los tiempos exactos de cada consulta para detectar cuellos de botella al instante:

```text
SQL query offset=2536107 limit=200 anchor=470000:6107 | data=4.12ms totals=0.00ms rows=200
```

- `anchor=none` indica `OFFSET` estándar; `anchor=<pk>:<delta>` confirma que el *Sparse PK Anchor Index* aceleró el salto.
- Si `data` es lento en un filtro u ordenamiento específico, corre `EXPLAIN` sobre esa consulta y agrega un índice compuesto.

---

## 7. Contrato HTTP Universal (Backends propios: Laravel, Node, Go, Python, .NET)

Cualquier backend puede alimentar `<velox-table-grid>` exponiendo dos endpoints:

- **`GET <schemaUrl>`** → devuelve `ColumnSchema[]`.
- **`POST <queryUrl>`** → recibe:
  ```json
  {
    "offset": 0,
    "limit": 500,
    "cursor": null,
    "search": "aurelia",
    "smartMatch": true,
    "filters": [{ "column": "status_code", "op": "in", "values": ["OPEN", "CLEARED"] }],
    "sort": [{ "column": "id", "desc": true }],
    "includeTotals": true
  }
  ```
  y devuelve filas posicionales (sin repetir los nombres de columna en cada registro):
  ```json
  {
    "offset": 0,
    "limit": 500,
    "totalRows": 3000000,
    "filteredRows": 42150,
    "queryTimeUs": 4200,
    "columns": ["id", "kingdom_name", "gold_bounty", "status_code"],
    "rows": [[3000000, "Aurelia Citadel", 121895.41, "CLEARED"]],
    "totals": {
      "count": 42150,
      "sums": { "supply_cost": 18200000, "gold_bounty": 24900000, "net_gold": 6700000 },
      "computed": { "roi_pct": 26.9 }
    },
    "nextCursor": "2999501"
  }
  ```
