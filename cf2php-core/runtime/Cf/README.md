# Cf runtime — lightweight framework

Hand-written PHP compatibility layer for cf2php. Think **small Symfony-like components**, not a second ColdBox.

- Edited here in git as normal PHP.
- Embedded into the `cf2php` binary at **compile time** (`include_dir!`).
- Folder convert writes `app_root/Cf/`; inline mode prepends selected groups.

## Mental model

| Layer | Role |
|-------|------|
| **`Cf\`** | Framework: only CF-specific needs (Kernel, Query, scopes, Rest, ComponentMeta, …). Prefer PHP-native first so this stays small. |
| **`App\`** | Clean, improved application PHP from the transpiler — typed classes, ctor DI, `new \App\…`. No `__CF_META` on classes. |
| **`config/`** | `di.php` + `routes.php` — wiring humans edit (Symfony-style). |

## Groups

| Group | Role |
|-------|------|
| core | exceptions, coercion, lists, Binary, file helpers, encode |
| struct | Struct, Access, struct ops |
| array | arrays / higher-order |
| date | dates, times, locales (+ `create_object` helper) |
| query | in-memory query + QoQ |
| sql | PDO / datasources |
| xml | DOM Xml helpers |
| app | Kernel, Config, Module, Taglib, Application lifecycle, includes, custom tags, component load/import |
| meta | ComponentMeta / get_metadata via Reflection (+ di.php overlay) |
| rest | Rest dispatcher over routes.php, isUserInRole |

### Delivery modes

| Mode | Mechanism |
|------|-----------|
| **Inline** | Binary prepends selected groups (guarded by `CF_RUNTIME_LOADED`). Default for single-file. |
| **Shared** | Binary writes `app_root/Cf/`. Generated files `require_once` bootstrap. Folder convert / `cfrun`. |

## Public APIs (prefer these)

- `Cf\Config::get/set/apply/appRoot` — not `__CF_APP_ROOT__`
- `Cf\Module` / `Cf\Taglib` — not `$GLOBALS['__cf_module_stack'|__cf_taglib']`
- `Cf\ComponentMeta::of` / `get_metadata` — Reflection, not class JSON consts
- `Cf\Rest::dispatch` — `config/routes.php`
- `Cf\Kernel::boot` / `run` — front controller (pages, `rest/…`, `?method=`)

Full write-up: `specs/design.md` → *Lightweight Cf framework vs clean App PHP*.
