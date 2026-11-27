# Cf runtime — lightweight framework

Hand-written PHP compatibility layer for phusion. Think **small Symfony-like components**, not a second ColdBox.

- Edited here in git as normal PHP.
- Embedded into the `phusion` binary at **compile time** (`include_dir!`).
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
| rest | Rest dispatcher over routes.php (roles live in auth) |
| auth | cflogin / roles / getAuthUser |
| cache | cfcache + cflock |
| async | cfthread |
| schedule | cfschedule + `cron.php` runner |
| search | cfcollection / cfindex / cfsearch (SQLite FTS; Office/PDF extract) |
| net | cfhttp / cfmail (SMTP) / cfpop / cfimap |
| crypto | encrypt / decrypt / hmac |
| pdf | cfpdf / cfdocument / cfhtmltopdf via Composer `dompdf/dompdf` |
| orm | CF ORM (`entity*`, `ormExecuteQuery`, `cfquery dbtype=hql`) via Doctrine; HQL→DQL in `orm_hql.php` (+ `symfony/cache`, `symfony/var-exporter`) |

### Optional Composer deps

**One catalog → generated `composer.json`.** Do not hand-edit require blocks. Only the catalog is committed.

| File | Role |
|------|------|
| `runtime/composer.libs.json` | **Source of truth** (committed) — libs (`pdf`, `spreadsheet`, …) with `enabled` |
| `runtime/composer.json` / `.lock` | Local only (gitignored) — cargo build syncs json; `composer install -d runtime` makes lock/vendor for smoke |
| Converted app / `Cf/composer.json` | Written at transpile from the same catalog; app owner runs `composer install` (their lock) |

Enabled today: **dompdf** (`pdf`), **phpoffice/phpspreadsheet** (`spreadsheet`), **phpoffice/phpword** (`word` → RTF/DOCX), **smalot/pdfparser** (`pdf-parse` → cfindex PDF text), **doctrine/orm** (`orm` + cache/lazy helpers). **`cfreport`** / migration-friendly **`cfdocument format=rtf|docx|html`** → `\Cf\Report`. Declarative **`.report.json`** specs (`fields`, `bands`, nested `groupby`, aggregates incl. `count_distinct`, charts, crosstabs, running totals / percent-of-total, calc columns, row `filter`, group header/footer templates, page breaks + PDF page numbers, themes/rowstyles, `format=xml`, CSS file `style=`, `$P{}`/`$V{}`/`$F{}`, …) are the target for a future CFR migrator — see `groups/report.php` header. Tag attrs still work without a JSON file. **`cfcontent`** → `\Cf\Content`. Not Adobe `.cfr` / Crystal `.rpt` at runtime. **ORM:** set `this.ormEnabled` / `this.ormsettings` in Application; persistent CFCs emit Doctrine attributes; see `groups/orm.php` and `specs/orm.md`. To add another lib: enable a row in `composer.libs.json`, implement the group, rebuild.

### PDF passwords (Dompdf)

Write-time passwords **are supported** via Dompdf/Cpdf (`password=` / `userpassword=` / `ownerpassword=` on `cfdocument` / `cfhtmltopdf` / `cfpdf` write). Encryption is **legacy RC4** (not AES) — fine for casual open-protection, not for strong security. See the header comment in `groups/pdf.php`. Protecting an *existing* PDF (`action="protect"`) needs Ghostscript (`gs`) on PATH.

### PDF watermarks (Dompdf workaround)

`watermark=` / `watermarkimage=` stamp generated pages (not Acrobat OCG). **Front** (default): Cpdf object on every page with rotation/opacity. **Behind** (`watermarklayer="behind"`): CSS `position:fixed` under content. See `groups/pdf.php` header.

If **no** library is `enabled`, **no** `composer.json` is generated (app, `Cf/`, or `runtime/`).

```bash
composer install -d phusion-core/runtime   # runtime vendor/
composer install                          # converted app
```

`bootstrap.php` loads `Cf/vendor/autoload.php` or `../vendor/autoload.php`. Never commit `vendor/`.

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
