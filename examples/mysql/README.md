# MySQL stored-procedure example

Exercises `cfstoredproc` / `cfprocparam` / `cfprocresult` (tag + script) against MySQL/MariaDB via PDO.

Datasources are configured the ColdFusion way in **`Application.cfc`** (`this.datasources` / `this.datasource`).

```
examples/mysql/
  Application.cfc     this.datasources + this.datasource
  schema.sql          tables + procedures
  index.cfm           OUT / INOUT / multi-resultset / script form
```

## Credentials

`Application.cfc` ships with **default local MySQL** settings:

| field | default |
| --- | --- |
| host | `127.0.0.1` |
| username | `root` |
| password | _(empty)_ |
| database | `test` |

**Use your own credentials** — edit `this.datasources.demo` in `Application.cfc` (and the `mysql` load command below) so they match an account and database you control.

## Setup

Load the schema into the same database configured in `Application.cfc`:

```sh
# defaults — replace -u/-p/database with your own credentials
mysql -h 127.0.0.1 -u root test < examples/mysql/schema.sql
```

If your database is not named `test`, change `USE` in `schema.sql` and `database` in `Application.cfc` to match.

## Run

```sh
./cfrun examples/mysql/index.cfm
```

`cfrun` transpiles `Application.cfc`, boots it (`__cf_app_run`), then runs `index.cfm`.
