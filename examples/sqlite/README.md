# SQLite PDO example

End-to-end CFML database demo against **PDO SQLite**.

Datasources are configured the ColdFusion way in **`Application.cfc`** (`this.datasources` / `this.datasource`).

```
examples/sqlite/
  Application.cfc           this.datasources → sqlite :memory:
  index.cfm                 entry + self-checks
  includes/schema.cfm       CREATE TABLE
  includes/seed.cfm         parameterized INSERTs
  includes/crud.cfm         SELECT / UPDATE / DELETE + cfloop query
  includes/transactions.cfm commit + rollback + join report
  includes/advanced.cfm     result meta, list params, QoQ, dbinfo, queryExecute
```

## Run

```sh
./cfrun examples/sqlite/index.cfm
```

`cfrun` transpiles `Application.cfc`, boots it (`__cf_app_run`), then runs `index.cfm`.

## Datasource config

In `Application.cfc`:

```cfml
this.datasources = {
  demo = { driver = "sqlite", path = ":memory:" }
};
this.datasource = "demo";
```

Point `demo` at another engine by changing the struct (MySQL / Postgres / SQL Server) without changing the CFML query tags.

Requires the matching PHP PDO extension (`pdo_sqlite`, `pdo_mysql`, …).
