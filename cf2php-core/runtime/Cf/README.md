# Cf runtime (source of truth)

Hand-written / maintained PHP compatibility shims for cf2php.

- Edited here in git as normal PHP.
- Embedded into the `cf2php` binary at **compile time** (`include_dir!`), so you never hunt for these files when running the transpiler.
- On **folder convert**, the binary writes these files into `phpapp/Cf/`.
- On **inline** (tests / single file), the binary prepends only the groups you need.

## Groups

| Group | Role |
|-------|------|
| core | exceptions, coercion, lists |
| struct | CfStruct, struct ops, dot access |
| array | arrays / higher-order |
| date | dates, times, timezones |
| query | in-memory query objects |
| sql | PDO / datasources |
| app | Application.cfc lifecycle |

Later: move symbols into `namespace Cf` and drop `__cf_` prefixes as call sites migrate.
