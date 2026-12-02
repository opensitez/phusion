# Phusion

Phusion converts ColdFusion and Lucee CFML to readable PHP. It accepts `.cfm` templates, `.cfc` components, and `.cfs` script templates. Components become PHP classes under `App\`, and the `Cf\` runtime handles CFML behavior that needs a compatibility layer.

Design notes live under [`specs/`](./specs/). The [`Cf` runtime README](./phusion-core/runtime/Cf/README.md) describes the runtime and its optional dependencies.

---

## Requirements

- **Rust** (stable, edition 2021) + Cargo
- **PHP** 8.1+ for the base runtime. Composer packages can require a newer PHP version or additional extensions.
- **Composer** for features backed by optional libraries, such as PDF output, spreadsheets, and Doctrine ORM.

---

## Build

From the workspace root, build the CLI and core library.

```bash
cargo build                  # debug → target/debug/phusion
cargo build --release        # release → target/release/phusion
```

Run the CLI without installing it.

```bash
cargo run -p phusion -- --help
```

---

## Quick start

Run these commands from the workspace root after `cargo build`. For a release build, use `target/release` in `PATH`.

```bash
export PATH="$PWD/target/debug:$PATH"
out=$(mktemp -d)

# One file → one PHP file (Inline Cf runtime by default)
phusion -i tests/cf/output/hello_world.cfm -o "$out/hello.php"
php "$out/hello.php"

# Whole app tree (Shared Cf/, recursive conversion, asset copying)
phusion -i examples/application -o "$out/app" --assets
php "$out/app/index.php"

# Serve the converted app locally
php -S localhost:8080 -t "$out/app"
```

The first example prints `Hello, World!`. The second prints `lifecycle ok` after loading `Application.cfc` and running its lifecycle hooks. Both run with the base runtime. [`./cfrun`](./cfrun) can also convert and execute an entry template in a temporary app directory.

---

## CLI options

| Flag | Short | Description |
|------|-------|-------------|
| `--input <path>` | `-i` | Input `.cfm`, `.cfc`, or `.cfs` file, or a directory to convert |
| `--output <path>` | `-o` | Output PHP file or directory. Defaults to the input file with a `.php` extension or the input directory for an in-place conversion |
| `--recursive` | `-r` | Recurse into subdirectories when `--input` is a directory |
| `--assets` | | Copy common web assets and recreate directories. Implies `--recursive` |
| `--all` | | Copy non-CFML files and recreate directories, subject to the exclusions below. Implies `--recursive` |
| `--dry-run` | | Parse and generate diagnostics without writing files |
| `--strict` | | Treat warnings as errors (non-zero exit) |
| `--format <text\|json>` | | Diagnostic format (default: `text`) |
| `--source-map` | | Write `.php.map` source maps next to outputs |
| `--omit-runtime` | | Do not embed or `require` the Cf runtime (module bodies / special cases) |
| `--shared` | | Use **Shared** runtime: materialize `Cf/` and `require_once` bootstrap instead of inlining |
| `--app-root <dir>` | | App root for Shared materialization and relative bootstrap paths (**implies Shared**) |

Use `--help` for the CLI reference and `--version` for the installed version.

### Exit codes

| Code | Meaning |
|------|---------|
| `0` | Success (warnings allowed unless `--strict`) |
| `1` | Error diagnostics (or warnings with `--strict`) |
| `3` | I/O failure |

---

## Runtime and dependencies

| Mode | When | What you get |
|------|------|----------------|
| **Inline** | Single file by default | The generated PHP embeds the `Cf` runtime groups it needs |
| **Shared** | Directory conversion, `--shared`, `--app-root`, or `cfrun` | Generated files use `require_once` to load a single `Cf/bootstrap.php` |

The shared app root defaults to the output directory for a directory conversion and the output file’s parent for a single-file conversion. Use `--app-root` to set it explicitly when converting files into an existing shared app.

The [Composer catalog](./phusion-core/runtime/composer.libs.json) controls which dependencies Phusion lists in the generated manifests. When using a library-backed feature, run `composer install` at the generated app root. For a single file converted with `--shared` that has only a runtime manifest, run `composer install -d Cf` from the generated app root.

Datasources use PHP PDO and the driver extension for your database. The [SQLite example](./examples/sqlite/) shows how to configure a datasource in `Application.cfc`. CF ORM uses Doctrine for persistent CFCs when `this.ormEnabled` is enabled.

---

## Folder convert behavior

```bash
phusion -i ./src -o ./out --recursive          # CF only
phusion -i ./src -o ./out --assets             # CF + web assets + empty dirs
phusion -i ./src -o ./out --all                # CF + all other files + empty dirs
```

- Preserves the source tree’s relative paths and uses the filename rules below.
- Writes `config/di.php` for dependency injection metadata and `config/routes.php` for REST routing. Regeneration rewrites both files.
- Skips `.git`, `.svn`, `.hg`, `node_modules`, `vendor`, `target`, and `.phusion` when traversing the input. Asset copying also skips `Cf/` directories.
- Continues converting after a per-file failure and writes a PHP stub that throws the conversion error. Use `--dry-run` to collect diagnostics without writing a partial output tree.

### Output filenames

Each source normally becomes `Stem.php`. When source files share a stem in one directory, Phusion uses these names.

| Source | Output |
|--------|--------|
| `Foo.cfm` | `Foo.php` |
| `Foo.cfc` alongside `Foo.cfm` | `Foo.class.php` |
| `Foo.cfs` alongside `Foo.cfm` or `Foo.cfc` | `Foo.cfs.php` |

### Includes

Phusion resolves static include targets during conversion, using the planned output names. A local `header.cfm` include can become `include __DIR__ . '/header.php';`. Dynamic targets are resolved at runtime. `cfinclude runOnce="true"` uses PHP’s `include_once`.

---

## Generated PHP and CFML compatibility

| Layer | Role |
|-------|------|
| **`Cf\`** | Small framework: Kernel, scopes, Query, HTTP/mail, ORM helpers, … |
| **`App\`** | Converted CFCs as PHP classes (`new \App\…`) |
| **`config/`** | Generated dependency injection and REST routing metadata |

Phusion emits native PHP constructs for operations such as control flow, function calls, component construction, and includes. Statically resolved `new pkg.Foo()` and `createObject("component", "pkg.Foo")` become `new \App\pkg\Foo(...)`. Dynamic component names go through the runtime loader.

- **Arrays and structs.** Phusion uses native PHP arrays where it can preserve CFML behavior directly. Shared mutable lists use `Cf\ArrayValue` backed by a PHP array so aliases see each other’s edits. `Cf\Struct` supports case-insensitive lookup while keeping the stored spelling for iteration and JSON. Bare struct keys and dot-notation keys follow Lucee’s uppercase default. `<cfprocessingdirective preserveCase="true">` keeps their source spelling, and quoted keys retain the spelling supplied when created.
- **Script, tags, and output.** Compatibility tests cover function-style CFScript tags, Lucee tag islands, labeled loops, `cfsavecontent` with `append` and `trim`, grouped query loops, and `cfinclude` with `runOnce`.
- **HTTP, mail, and timeouts.** `cfhttp` keeps remote `.cfm` URLs intact and supports `throwOnError`. `cfmailpart` builds MIME alternatives. `cftimeout` checks deadlines between PHP statements, so a blocking call can delay its timeout handler.

---

## Diagnostics (high level)

The CLI writes diagnostics to stderr. Use `--format json` for structured diagnostics.

| Code | Meaning |
|------|---------|
| `E001` | Parse error |
| `E002` | Unsupported tag |
| `E003` | Known CF builtin with no mapping (catalogue miss) |
| `E006` | Warning for `cfquery` without `cfqueryparam` |
| `W00x` | Warnings (unknown CGI/server keys, etc.) |

Unresolved function calls can use `\Cf\apply` to look up application functions at runtime.

---

## Compatibility checks

| Tool | Role |
|------|------|
| [`cfrun`](./cfrun) | Transpile entry (+ related tree) to a temp Shared app and `php` it |
| [`lurun`](./lurun) | Run the original CFML through Lucee using `lucli` |

Use the same fixture with both runners to compare behavior. Run the grammar compatibility tests with PHP on `PATH`.

```bash
cargo test -p phusion-core --test integration_tests grammar_compatibility

# Compare a fixture with Lucee when lucli is installed
./cfrun tests/cf/output/hello_world.cfm
lucli tests/cf/output/hello_world.cfm
```

ColdBox, Slatwall, and Masa CMS exercise conversion and runtime behavior across full apps. Reproduce compatibility fixes by regenerating the PHP from CFML with the updated Phusion build.

---

## Project layout

```
infusion/
├── Cargo.toml           # workspace
├── phusion/              # CLI binary
├── phusion-core/         # parser, codegen, embedded Cf runtime
│   └── runtime/Cf/      # PHP source of truth for Cf\
├── specs/               # design, roadmap, gaps
├── examples/            # small CF samples
├── tests/cf/            # behavioral suite (via cfrun)
├── cfrun
└── README.md            # this file
```

---

## Status

Phusion is in active development. Compatibility varies by CFML feature, engine dialect, and tag options. Use the checks above to validate the behavior your app depends on. The [roadmap](./specs/roadmap.md) and [gap notes](./specs/missinggaps.md) record historical design and compatibility work.
