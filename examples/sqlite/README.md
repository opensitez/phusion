# SQLite PDO example

End-to-end CFML database demo against **PDO SQLite** (same patterns work for MySQL / Postgres / SQL Server by changing `datasources.php`).

```
examples/sqlite/
  index.cfm                 entry + self-checks
  datasources.php           named datasource → PDO DSN
  includes/schema.cfm       CREATE TABLE
  includes/seed.cfm         parameterized INSERTs
  includes/crud.cfm         SELECT / UPDATE / DELETE + cfloop query
  includes/transactions.cfm commit + rollback + join report
```

## Run

```sh
./cfrun examples/sqlite/index.cfm
```

`cfrun` copies `datasources.php` into the temp app root, sets `__cf_app_root`, transpiles the CFML tree, then runs PHP.

## Datasource config

`datasources.php` registers CF name `demo`:

```php
$GLOBALS['__cf_datasources']['demo'] = [
  'driver' => 'sqlite',
  'path' => ':memory:',
];
```

Point the same name at another engine without changing the CFML:

```php
// MySQL
['driver'=>'mysql','host'=>'127.0.0.1','database'=>'app','username'=>'u','password'=>'p']

// Postgres
['driver'=>'pgsql','host'=>'127.0.0.1','database'=>'app','username'=>'u','password'=>'p']

// SQL Server
['driver'=>'sqlsrv','host'=>'127.0.0.1','database'=>'app','username'=>'u','password'=>'p']
```

Requires the matching PHP PDO extension (`pdo_sqlite`, `pdo_mysql`, …).
