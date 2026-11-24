# Design Document

## Overview

`cf2php` is a ColdFusion Markup Language (CFML) to PHP transpiler implemented as a Rust CLI tool. It reads `.cfm` and `.cfc` source files, parses them into a typed Abstract Syntax Tree (AST) using a PEG grammar, and emits equivalent PHP 8.1 source code. The tool handles tag-based CFML templates, CFScript syntax, all major built-in tags and functions, variable scope mapping, structured diagnostics, and source maps.

The transpiler is organized as a Cargo workspace with two crates: a thin binary (`cf2php`) and a library (`cf2php-core`) that contains all logic. This separation allows the core library to be used independently and makes it straightforward to test via its public API.

The pipeline has three distinct phases:
1. **Pest PEG parse** — source text → Concrete Syntax Tree (CST)
2. **CST → AST lowering** — typed Rust enums representing every CFML construct
3. **Code generation** — AST visitor emitting PHP source lines, tracking source map entries, and collecting diagnostics

This two-pass architecture (parse → AST → PHP) is preferred over single-pass transformation because the AST is an independent, serialisable, testable artifact. It enables property-based testing of round-trip invariants, supports a future optimisation or alternate-target pass, and allows the diagnostic validation phase to run after the full AST is built (e.g. detecting a `<cfquery>` with no `<cfqueryparam>` requires knowing all children of the query block before emitting).

## Architecture

### Cargo Workspace Layout

```
cf2php/                          ← workspace root
  Cargo.toml                     ← workspace manifest
  cfml.pest                      ← PEG grammar (crate-root of cf2php-core)
  build.rs                       ← runs pest_generator on cfml.pest
  cf2php/
    Cargo.toml
    src/
      main.rs                    ← thin binary: parse CLI args, call lib, exit
  cf2php-core/
    Cargo.toml
    src/
      lib.rs                     ← public API: transpile_file(), transpile_str(), transpile_dir()
      cli.rs                     ← clap Args struct and Options
      error.rs                   ← TranspileError enum (thiserror)
      parser/
        mod.rs                   ← drives Pest; orchestrates Phase 1+2; returns Document AST
        tag_parser.rs            ← CF tag Pairs → Statement nodes
        script_parser.rs         ← CFScript stmt Pairs → Statement nodes
        expr_parser.rs           ← expression Pairs → Expression nodes; postfix fold
      ast/
        mod.rs
        nodes.rs                 ← all enums/structs with serde, Debug, Clone, PartialEq derives
        visitor.rs               ← Visitor<Output> trait
        arbitrary.rs             ← #[cfg(test)] Arbitrary impls for proptest
      codegen/
        mod.rs                   ← Visitor impl; dispatches to sub-generators
        php_writer.rs            ← PhpWriter (string buffer, indent, source-map tracking)
        tag_gen.rs               ← tag-origin Statement variants → PHP
        script_gen.rs            ← script-origin Statement variants → PHP
        expr_gen.rs              ← Expression → PHP string
        scope_map.rs             ← map_scope(scope, name) → PHP expression string
        fn_map.rs                ← CF built-in name → PHP expression (phf::Map)
      diagnostics.rs             ← DiagnosticCollector, Diagnostic, Severity, error codes
      sourcemap.rs               ← SourceMapBuilder, SourceMapEntry, SourceMap
  tests/
    integration_tests.rs         ← golden-file tests for all 20 fixture pairs
    properties/
      ast_roundtrip.rs           ← proptest: AST JSON round-trip
      scope_determinism.rs       ← proptest: scope mapping determinism
      fn_determinism.rs          ← proptest: function mapping determinism
      output_idempotency.rs      ← proptest: transpile_str idempotency
      no_panic.rs                ← proptest: parser never panics on arbitrary input
    fixtures/
      hello_world.cfm            ← golden input
      hello_world.php            ← golden expected output
      ... (20 pairs total, see Requirement 24)
```

### Data Flow

```mermaid
flowchart TD
    A[".cfm / .cfc source"] --> B["Pest PEG Parser\n(cfml.pest)"]
    B --> C["CST Pairs&lt;Rule&gt;"]
    C --> D["CST→AST Lowerer\n(tag_parser, script_parser, expr_parser)"]
    D --> E["Document AST"]
    E --> F["Validation Pass\n(unclosed tags, SQL injection check)"]
    F --> G["DiagnosticCollector"]
    F --> H["Annotated AST"]
    H --> I["PHP Code Generator\n(PhpWriter + Visitor)"]
    I --> J["SourceMapBuilder"]
    I --> K["PHP source text"]
    K --> L["output.php"]
    J --> M["output.php.map"]
    G --> N["stderr / stdout diagnostics"]
```

### Module Dependency Graph

```mermaid
graph LR
    cli --> lib
    lib --> parser
    lib --> codegen
    lib --> diagnostics
    lib --> sourcemap
    parser --> ast
    parser --> diagnostics
    codegen --> ast
    codegen --> diagnostics
    codegen --> sourcemap
    codegen --> scope_map
    codegen --> fn_map
    ast --> nodes
    ast --> visitor
```

### Key Dependencies

| Crate | Purpose |
|---|---|
| `pest` + `pest_derive` | PEG parser generator; grammar compiled from `cfml.pest` |
| `clap` (derive) | CLI argument parsing |
| `serde` + `serde_json` | AST serialization (JSON), source map output |
| `thiserror` | Ergonomic `TranspileError` enum |
| `glob` | Glob pattern expansion for `--input` |
| `phf` + `phf_codegen` | Compile-time perfect hash map for built-in function lookup |
| `proptest` (dev) | Property-based tests |
| `pretty_assertions` (dev) | Readable diff output on golden-file failures |

## Components and Interfaces

### Public API (`cf2php-core/src/lib.rs`)

```rust
/// Transpile a single CFML source string. Returns the PHP string on success.
/// Diagnostics are appended to the provided collector.
pub fn transpile_str(
    source: &str,
    file_name: &str,
    opts: &Options,
    diag: &mut DiagnosticCollector,
) -> Result<(String, Option<SourceMap>), TranspileError>;

/// Transpile a single file at `input_path`, writing PHP to `output_path`.
pub fn transpile_file(
    input_path: &Path,
    output_path: &Path,
    opts: &Options,
    diag: &mut DiagnosticCollector,
) -> Result<(), TranspileError>;

/// Transpile all `.cfm`/`.cfc` files discovered under `input_dir` into `output_dir`,
/// mirroring the directory structure.
pub fn transpile_dir(
    input_dir: &Path,
    output_dir: &Path,
    opts: &Options,
    diag: &mut DiagnosticCollector,
) -> Result<(), TranspileError>;
```

### Options (`src/cli.rs`)

```rust
#[derive(Debug, Clone)]
pub struct Options {
    pub recursive:  bool,
    pub dry_run:    bool,
    pub strict:     bool,
    pub format:     DiagnosticFormat,   // Text | Json
    pub source_map: bool,
    pub php_target: PhpVersion,         // default: Php81
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DiagnosticFormat { Text, Json }

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PhpVersion { Php81 }
```

### CLI (`src/cli.rs`)

The `clap` `Args` struct maps directly to Options. Exit code logic lives in `main.rs` and reads `DiagnosticCollector::exit_code(strict)`.

### Parser Pipeline (`parser/mod.rs`)

**Phase 1 — Pest parse:**
```rust
let pairs = CfmlParser::parse(Rule::document, &source)
    .map_err(|e| diag.error("E001", file, line, col, &e.to_string()))?;
```

**Phase 2 — CST → AST lowering:**  
Each Pest `Pair` is dispatched to the appropriate lowerer:
- `tag_parser::lower_tag(pair, diag) -> Statement`
- `script_parser::lower_stmt(pair, diag) -> Statement`
- `expr_parser::lower_expr(pair) -> Expression`

Source locations are extracted via `pair.as_span().start_pos().line_col()` and `end_pos().line_col()`.

**Phase 3 — Validation pass:**  
Run after the full AST is constructed. Checks:
- Unclosed tag blocks → E001
- `<cfquery>` with no `<cfqueryparam>` children → E006
- `cffunction` with non-void return type and no `<cfreturn>` → W001

### PhpWriter (`codegen/php_writer.rs`)

```rust
pub struct PhpWriter {
    buf:          String,
    indent_level: usize,
    indent_str:   &'static str,    // "    " (4 spaces)
    current_line: u32,
    source_map:   Option<SourceMapBuilder>,
}

impl PhpWriter {
    pub fn new(enable_source_map: bool) -> Self;

    /// Append a line of PHP. `loc` provides the CFML source location for the
    /// source map; pass `None` for synthetic lines (e.g. `<?php`, blank separators).
    pub fn writeln(&mut self, s: &str, loc: Option<&SourceLocation>);
    pub fn write(&mut self, s: &str);
    pub fn indent(&mut self);
    pub fn dedent(&mut self);

    /// Consume the writer and return the PHP string plus an optional SourceMap.
    pub fn finish(self) -> (String, Option<SourceMap>);
}
```

`writeln` appends `s + "\n"` to `buf`, increments `current_line`, and records a `SourceMapEntry` when both `source_map` is `Some` and `loc` is `Some`. Synthetic lines get `cfm_line: None`.

### Code Generator (`codegen/mod.rs`)

The generator implements the `Visitor` trait over `Document`. Dispatch:
- `visit_statement` matches each `Statement` variant and calls the appropriate sub-generator in `tag_gen.rs` or `script_gen.rs`
- `visit_expression` calls `expr_gen.rs`
- For `ErrorNode` and `UnsupportedTag`, it writes the advisory comment and continues

### Scope Mapper (`codegen/scope_map.rs`)

```rust
/// Map a CF scope prefix and variable name to a PHP expression string.
/// Emits a W004 diagnostic for unknown scopes.
pub fn map_scope(scope: &str, name: &str, diag: &mut DiagnosticCollector) -> String;
```

| CF scope | PHP output |
|---|---|
| `variables`, `""`, `local`, `arguments` | `$name` |
| `url` | `$_GET['name']` |
| `form` | `$_POST['name']` |
| `session` | `$_SESSION['name']` |
| `application` | `$GLOBALS['application']['name']` |
| `request` | `$GLOBALS['request']['name']` |
| `server` (known CGI var) | `$_SERVER['NAME']` |
| `server` (unknown) | `$_SERVER['name'] /* stub */` + W004 |
| `cgi` (known CGI var) | `$_SERVER['NAME']` |
| `cgi` (unknown) | `/* CGI var: name — no PHP equivalent */ null` + W004 |
| `cookie` | `$_COOKIE['name']` |
| `this` | `$this->name` |
| `client` | `/* client scope: $name — no direct PHP equivalent */ null` + W004 |
| unknown | `/* unknown scope: scope.name */ null` + W004 |

Known CGI variables: `SERVER_NAME`, `SERVER_PORT`, `SERVER_SOFTWARE`, `HTTP_HOST`, `HTTP_USER_AGENT`, `HTTP_ACCEPT`, `HTTP_REFERER`, `REMOTE_ADDR`, `REMOTE_HOST`, `SCRIPT_NAME`, `PATH_INFO`, `QUERY_STRING`, `REQUEST_METHOD`, `CONTENT_TYPE`, `CONTENT_LENGTH`.

### Function Mapper (`codegen/fn_map.rs`)

A `phf::Map<&'static str, fn(&[String]) -> String>` keyed on uppercase CF function names. Each entry is a code-generating function that receives serialized PHP argument strings and returns the mapped PHP expression.

Functions requiring argument index adjustment (e.g. `Mid(s, start, len)` → `substr($s, $start - 1, $len)`) encode the adjustment inside their mapping function.

Unmapped functions emit `/* UNMAPPED: FnName($arg1, $arg2) */` and an E003 diagnostic.

### Diagnostics (`src/diagnostics.rs`)

```rust
pub enum Severity { Error, Warning, Info }

pub struct Diagnostic {
    pub severity: Severity,
    pub file:     String,
    pub line:     u32,
    pub col:      u32,
    pub code:     &'static str,
    pub message:  String,
}

pub struct DiagnosticCollector {
    items: Vec<Diagnostic>,
}

impl DiagnosticCollector {
    pub fn error  (&mut self, code: &'static str, file: &str, line: u32, col: u32, msg: &str);
    pub fn warning(&mut self, code: &'static str, file: &str, line: u32, col: u32, msg: &str);
    pub fn info   (&mut self, code: &'static str, file: &str, line: u32, col: u32, msg: &str);
    pub fn has_errors(&self) -> bool;
    /// Returns the CLI exit code given strict mode.
    /// strict=false: 0 (no errors), 1 (codegen errors), 2 (parse failure), 3 (IO error)
    /// strict=true:  treats warnings as errors
    pub fn exit_code(&self, strict: bool) -> i32;
    pub fn render_text(&self) -> String;
    pub fn render_json(&self) -> String;
}
```

Error codes:

| Code | Severity | Message |
|---|---|---|
| E001 | Error | Parse error: unexpected token or unclosed construct |
| E002 | Error | Unsupported tag: CF tag has no PHP codegen mapping |
| E003 | Error | Unmapped built-in: CF function name not in mapping table |
| E004 | Error | Unknown scope variable: unrecognised scope prefix |
| E005 | Error | Missing required cfargument |
| E006 | Error | SQL injection risk: cfquery without cfqueryparam |
| W001 | Warning | Lossy type coercion detected |
| W002 | Warning | Dynamic include path |
| W003 | Warning | cflock has no direct PHP equivalent; advisory comment emitted |
| W004 | Warning | Deprecated or unknown scope |
| I001 | Info | Source map generated |
| I002 | Info | CFC transpiled to PHP class file |

### Source Maps (`src/sourcemap.rs`)

```rust
#[derive(Serialize, Deserialize)]
pub struct SourceMapEntry {
    pub php_line: u32,
    pub cfm_file: Option<String>,
    pub cfm_line: Option<u32>,
    pub cfm_col:  Option<u32>,
}

#[derive(Serialize, Deserialize)]
pub struct SourceMap {
    pub version:     u32,          // always 1
    pub source_file: String,
    pub mappings:    Vec<SourceMapEntry>,
}

pub struct SourceMapBuilder {
    source_file: String,
    entries:     Vec<SourceMapEntry>,
}

impl SourceMapBuilder {
    pub fn record(&mut self, php_line: u32, loc: Option<&SourceLocation>);
    pub fn build(self) -> SourceMap;
}
```

Written as `{stem}.php.map` via `serde_json::to_string_pretty`. Each `writeln` call in `PhpWriter` triggers `SourceMapBuilder::record`.

## Data Models

### Core AST Types (`ast/nodes.rs`)

All types derive `Debug`, `Clone`, `Serialize`, `Deserialize`, `PartialEq`.

```rust
/// Source location carried by every AST node that corresponds to a CFML construct.
pub struct SourceLocation {
    pub file:       String,
    pub start_line: u32,
    pub start_col:  u32,
    pub end_line:   u32,
    pub end_col:    u32,
}

pub enum Document {
    Template { nodes: Vec<TemplateNode>, loc: SourceLocation },
    Component(ComponentDecl),
}

pub enum TemplateNode {
    HtmlLiteral { text: String,           loc: SourceLocation },
    CfTag       { stmt: Box<Statement>,   loc: SourceLocation },
    ScriptBlock { stmts: Vec<Statement>,  loc: SourceLocation },
}

pub enum Expression {
    StringLiteral { value: String,                             loc: SourceLocation },
    NumberLiteral { value: f64,                                loc: SourceLocation },
    BoolLiteral   { value: bool,                               loc: SourceLocation },
    NullLiteral   {                                            loc: SourceLocation },
    Variable      { scope: Option<String>, name: String,
                    path: Vec<PathSegment>,                    loc: SourceLocation },
    BinaryOp      { op: BinaryOperator, lhs: Box<Expression>,
                    rhs: Box<Expression>,                      loc: SourceLocation },
    UnaryOp       { op: UnaryOperator, expr: Box<Expression>,  loc: SourceLocation },
    FunctionCall  { name: String, args: Vec<Argument>,         loc: SourceLocation },
    MethodCall    { object: Box<Expression>, method: String,
                    args: Vec<Argument>,                       loc: SourceLocation },
    FieldAccess   { object: Box<Expression>, field: String,    loc: SourceLocation },
    Subscript     { base: Box<Expression>, index: Box<Expression>, loc: SourceLocation },
    ArrayLiteral  { elements: Vec<Expression>,                 loc: SourceLocation },
    StructLiteral { entries: Vec<(Expression, Expression)>,    loc: SourceLocation },
    Ternary       { cond: Box<Expression>, then_expr: Box<Expression>,
                    else_expr: Box<Expression>,                loc: SourceLocation },
    Interpolated  { parts: Vec<InterpolatedPart>,              loc: SourceLocation },
    New           { class_name: String, args: Vec<Argument>,   loc: SourceLocation },
}

pub enum PathSegment {
    Field(String),
    Index(Box<Expression>),
}

pub enum InterpolatedPart {
    Literal(String),
    Expr(Box<Expression>),
}

pub enum Argument {
    Positional(Expression),
    Named { name: String, value: Expression },
}

pub enum BinaryOperator {
    Add, Sub, Mul, Div, IntDiv, Mod, Pow, Concat,
    Eq, Neq, Lt, Lte, Gt, Gte,
    And, Or, Contains, NotContains,
}

pub enum UnaryOperator { Neg, Not }

pub enum LoopKind {
    Index     { var: String, from: Expression, to: Expression, step: Option<Expression> },
    List      { var: String, list: Expression, delim: Option<Expression> },
    Array     { var: String, array: Expression },
    Query     { query_name: String },
    Condition { cond: Expression },
}

pub enum AccessModifier { Public, Private, Protected, Remote }
pub enum TransactionAction { Begin, Commit, Rollback }
pub enum FileAction { Read, Write, Append, Delete, Move, Copy, Upload }
pub enum DirectoryAction { List, Create, Delete, Rename }

pub struct ArgumentDecl {
    pub name:      String,
    pub type_hint: Option<String>,
    pub required:  bool,
    pub default:   Option<Expression>,
    pub hint:      Option<String>,
}

pub struct PropertyDecl {
    pub name:      String,
    pub type_hint: Option<String>,
    pub default:   Option<Expression>,
    pub hint:      Option<String>,
    pub loc:       SourceLocation,
}

pub struct ElseIf {
    pub condition: Expression,
    pub body:      Vec<Statement>,
}

pub struct CatchClause {
    pub cf_type: String,
    pub body:    Vec<Statement>,
}

pub struct QueryBodyNode {
    // Either literal SQL text or an interpolated cfqueryparam
    pub kind: QueryBodyKind,
}

pub enum QueryBodyKind {
    SqlLiteral(String),
    QueryParam(QueryParamNode),
}

pub struct QueryParamNode {
    pub value:       Expression,
    pub cf_sql_type: String,
    pub null:        bool,
    pub list:        bool,
    pub separator:   Option<String>,
}
```

The `Statement` enum contains one variant per CF construct:

```rust
pub enum Statement {
    Set        { target: Expression, value: Expression, loc: SourceLocation },
    Param      { name: String, type_hint: Option<String>,
                 default: Option<Expression>, required: bool, loc: SourceLocation },
    Output     { body: Vec<TemplateNode>, loc: SourceLocation },
    If         { condition: Expression, consequent: Vec<Statement>,
                 alternates: Vec<ElseIf>, else_body: Option<Vec<Statement>>,
                 loc: SourceLocation },
    Loop       { kind: LoopKind, body: Vec<Statement>, loc: SourceLocation },
    Break      { loc: SourceLocation },
    Continue   { loc: SourceLocation },
    Return     { value: Option<Expression>, loc: SourceLocation },
    FunctionDecl  { name: String, access: AccessModifier,
                    return_type: Option<String>, output: bool,
                    args: Vec<ArgumentDecl>, body: Vec<Statement>,
                    loc: SourceLocation },
    ComponentDecl { name: String, extends: Option<String>,
                    implements: Vec<String>, properties: Vec<PropertyDecl>,
                    functions: Vec<Statement>, loc: SourceLocation },
    Try        { body: Vec<Statement>, catches: Vec<CatchClause>,
                 finally: Option<Vec<Statement>>, loc: SourceLocation },
    Throw      { cf_type: String, message: Option<Expression>,
                 detail: Option<Expression>, error_code: Option<Expression>,
                 loc: SourceLocation },
    Query      { name: Option<String>, datasource: Option<Expression>,
                 result: Option<String>, body: Vec<QueryBodyNode>,
                 loc: SourceLocation },
    Include    { template: Expression, loc: SourceLocation },
    Invoke     { component: Option<Expression>, method: String,
                 arg_collection: Option<Expression>,
                 named_args: Vec<(String, Expression)>,
                 return_var: Option<String>, loc: SourceLocation },
    Abort      { status_code: Option<Expression>, message: Option<Expression>,
                 loc: SourceLocation },
    Location   { url: Expression, add_token: bool, loc: SourceLocation },
    Lock       { name: Option<Expression>, scope: Option<String>,
                 timeout: Option<Expression>, lock_type: String,
                 body: Vec<Statement>, loc: SourceLocation },
    Transaction { action: TransactionAction, loc: SourceLocation },
    Application { name: String, session_management: bool,
                  session_timeout: Option<Expression>,
                  application_timeout: Option<Expression>, loc: SourceLocation },
    Http       { method: String, url: Expression, username: Option<Expression>,
                 password: Option<Expression>, timeout: Option<Expression>,
                 result: Option<String>, params: Vec<HttpParamNode>,
                 loc: SourceLocation },
    File       { action: FileAction, file: Option<Expression>,
                 output: Option<Expression>, source: Option<Expression>,
                 destination: Option<Expression>, variable: Option<String>,
                 filefield: Option<String>, nameconflict: Option<String>,
                 loc: SourceLocation },
    Directory  { action: DirectoryAction, directory: Expression,
                 name: Option<String>, filter: Option<Expression>,
                 new_directory: Option<Expression>, loc: SourceLocation },
    Mail       { to: Expression, from: Expression, subject: Expression,
                 mail_type: String, server: Option<Expression>,
                 port: Option<Expression>, body: Vec<TemplateNode>,
                 params: Vec<MailParamNode>, loc: SourceLocation },
    Header     { name: Option<String>, value: Option<Expression>,
                 status_code: Option<Expression>, status_text: Option<Expression>,
                 loc: SourceLocation },
    Cookie     { name: Expression, value: Expression, expires: Option<Expression>,
                 domain: Option<Expression>, path: Option<Expression>,
                 secure: bool, httponly: bool, loc: SourceLocation },
    Content    { content_type: Option<Expression>, reset: bool,
                 file: Option<Expression>, loc: SourceLocation },
    Log        { text: Expression, log_type: String,
                 file: Option<Expression>, application: Option<Expression>,
                 loc: SourceLocation },
    Dump       { var: Expression, label: Option<Expression>, loc: SourceLocation },
    Flush      { interval: Option<Expression>, loc: SourceLocation },
    UnsupportedTag { name: String, raw: String, loc: SourceLocation },
    ErrorNode      { message: String, raw: String, loc: SourceLocation },
}
```

### PEG Grammar Architecture (`cfml.pest`)

The grammar is organized into 8 sections:

**Section 1 — Whitespace and comments:**
```pest
WHITESPACE    = _{ " " | "\t" | "\r" | "\n" }
line_comment  = _{ "//" ~ (!"\n" ~ ANY)* }
block_comment = _{ "/*" ~ (!"*/" ~ ANY)* ~ "*/" }
COMMENT       = _{ line_comment | block_comment }
```

**Section 2 — Document structure:**
```pest
document           = { SOI ~ (template_document | component_document) ~ EOI }
template_document  = { template_node* }
component_document = { cf_component }
template_node      = { cf_script | cf_tag | html_literal }
```

**Section 3 — HTML and interpolation:**

`#` is only active inside `<cfoutput>` body content and interpolation-aware attribute values. Two distinct production rules handle this without true context sensitivity:

- `html_literal` — used outside `<cfoutput>`. Treats `#` as an ordinary character (escaped `##` becomes `#`).
- `interpolated_text` — used inside `<cfoutput>` body. Alternates between `html_chars` and `interpolation`.

```pest
html_literal      = { (!("<" ~ ASCII_ALPHA) ~ ANY)+ }
interpolated_text = { (interpolation | html_chars)* }
interpolation     = { "#" ~ expression ~ "#" }
html_chars        = { (!"#" ~ !("<" ~ ASCII_ALPHA) ~ ANY)+ }
```

Attribute values use `attr_value_interp` for attributes that accept `#expr#`:
```pest
attr_value_interp = { (interpolation | attr_char)* }
attr_char         = { !"#" ~ !"\"" ~ !"'" ~ ANY }
```

**Section 4 — Attributes:**
```pest
attribute_list = { attribute* }
attribute      = { identifier ~ ("=" ~ attr_value)? }
attr_value     = { attr_value_dq | attr_value_sq | attr_value_hash }
attr_value_dq  = { "\"" ~ attr_value_interp_dq ~ "\"" }
attr_value_sq  = { "'" ~ attr_value_interp_sq ~ "'" }
attr_value_hash= { "#" ~ expression ~ "#" }
```

**Section 5 — CF tag rules:** One rule per tag, named `cf_<tagname>`. Each rule matches the tag's attribute list and optional body. Examples:
```pest
cf_output   = { "<cfoutput" ~ attribute_list ~ ">" ~ interpolated_text ~ "</cfoutput>" }
cf_set      = { "<cfset" ~ attribute_list ~ (">" | "/>") }
cf_if       = { "<cfif" ~ attribute_list ~ ">" ~ cf_body
                ~ cf_elseif* ~ cf_else? ~ "</cfif>" }
cf_query    = { "<cfquery" ~ attribute_list ~ ">" ~ query_body ~ "</cfquery>" }
```

**Section 6 — CFScript statements:** `cfscript_block` matches the content between `<cfscript>` and `</cfscript>` and delegates to `script_statement_list`, which dispatches to `stmt_if`, `stmt_for_index`, `stmt_for_in`, `stmt_while`, `stmt_do_while`, `stmt_switch`, `stmt_return`, `stmt_break`, `stmt_continue`, `stmt_try`, `stmt_throw`, `stmt_function_decl`, `stmt_component_decl`, `stmt_param`, `stmt_set`, `stmt_var`.

**Section 7 — Expressions (operator precedence):**

Pest has no left-recursion support. The grammar encodes precedence as 11 explicit levels. The postfix level (`expr_postfix`) produces a flat list; `expr_parser.rs` folds it left into a tree:

```pest
expression   =  { expr_ternary }
expr_ternary =  { expr_or ~ ("?" ~ expression ~ ":" ~ expression)? }
expr_or      =  { expr_and ~ (("OR" | "||") ~ expr_and)* }
expr_and     =  { expr_not ~ (("AND" | "&&") ~ expr_not)* }
expr_not     =  { ("NOT" | "!") ~ expr_not | expr_compare }
expr_compare =  { expr_concat ~ (compare_op ~ expr_concat)* }
expr_concat  =  { expr_add ~ ("&" ~ expr_add)* }
expr_add     =  { expr_mul ~ (("+" | "-") ~ expr_mul)* }
expr_mul     =  { expr_unary ~ (("*" | "/" | "\\" | "MOD") ~ expr_unary)* }
expr_unary   =  { ("-" | "+" | "!") ~ expr_unary | expr_power }
expr_power   =  { expr_postfix ~ ("^" ~ expr_unary)? }
expr_postfix =  { expr_primary ~ postfix_op* }
postfix_op   =  { subscript | method_call | field_access }
subscript    =  { "[" ~ expression ~ "]" }
method_call  =  { "." ~ identifier ~ "(" ~ arg_list ~ ")" }
field_access =  { "." ~ identifier }
expr_primary =  { literal | function_call | new_expression | variable
                | "(" ~ expression ~ ")" }
```

`expr_parser::lower_expr` folds the flat `postfix_op*` list into left-associative `Expression::MethodCall`, `Expression::FieldAccess`, or `Expression::Subscript` nodes.

**Section 8 — Literals and identifiers:**
```pest
literal          = { string_literal_dq | string_literal_sq | float_literal
                   | integer_literal | boolean_literal | null_literal }
boolean_literal  = { ^"true" | ^"false" | ^"yes" | ^"no" }
null_literal     = { ^"null" }
integer_literal  = { ASCII_DIGIT+ }
float_literal    = { ASCII_DIGIT+ ~ "." ~ ASCII_DIGIT* }
identifier       = { ASCII_ALPHA ~ (ASCII_ALPHANUMERIC | "_")* }
scoped_name      = { (identifier ~ ".")* ~ identifier }
```

**Build script (`build.rs`):** Calls `pest_generator::derive_parser(cfml.pest, ...)` to emit the `CfmlParser` struct and `Rule` enum into `$OUT_DIR/cfml_parser.rs`, which is included in `parser/mod.rs` via `include!(concat!(env!("OUT_DIR"), "/cfml_parser.rs"))`.

### Error Recovery

**Parser-level:** Pest errors are caught per-file. On parse failure:
1. Record E001 diagnostic with `file`, `line`, `col` from `pest::error::LineColLocation`
2. Attempt to skip to the next `>` (tag context) or `;` / `}` (CFScript context)
3. Wrap unrecoverable spans in `Statement::ErrorNode { message, raw }`

**Codegen-level:** `visit_statement` matches `ErrorNode` and `UnsupportedTag` variants:
```php
/* ERROR (file.cfm:12:3): unexpected token '<' */
/* RAW: <cfunknown attr="x"> */
```

The generator then continues to the next sibling node.

**`--strict` mode:** After all files are processed, `DiagnosticCollector::exit_code(strict=true)` returns 1 if any Warning or Error is present. `--strict` mode does not stop processing mid-run; it gates the final exit code.

### CFML Exception Type Mapping

| CF type | PHP class |
|---|---|
| `Application` | `CfApplicationException` |
| `Database` | `CfDatabaseException` |
| `Template` | `CfTemplateException` |
| `Security` | `CfSecurityException` |
| `Object` | `CfObjectException` |
| `MissingInclude` | `CfMissingIncludeException` |
| `Expression` | `CfExpressionException` |
| `Lock` | `CfLockException` |
| `SearchEngine` | `CfSearchEngineException` |
| `Any` | `\Throwable` |
| Any other type `T` | `Cf${T}Exception` |

The `Cf*Exception` class stubs are written to `cf_exceptions.php` alongside the first transpiled file that uses `<cftry>` or `<cfthrow>`.

### cfsqltype → PDO Constant Mapping

| CF SQL type | PDO constant |
|---|---|
| `CF_SQL_INTEGER`, `CF_SQL_BIGINT`, `CF_SQL_SMALLINT`, `CF_SQL_TINYINT` | `PDO::PARAM_INT` |
| `CF_SQL_VARCHAR`, `CF_SQL_CHAR`, `CF_SQL_LONGVARCHAR` | `PDO::PARAM_STR` |
| `CF_SQL_BIT` | `PDO::PARAM_BOOL` |
| `CF_SQL_CLOB`, `CF_SQL_BLOB` | `PDO::PARAM_LOB` |
| All other `CF_SQL_*` values | `PDO::PARAM_STR` |

### Key Design Decisions

**Two-pass vs single-pass:** Two-pass (parse → AST → PHP) is used. The AST is an independent, serialisable, testable artifact. It enables property-based testing of the JSON round-trip invariant (Requirement 25.2), supports a future optimisation pass, and allows diagnostics like E006 (cfquery without cfqueryparam) to be emitted after the full AST is built rather than requiring lookahead in a streaming pass.

**Pest vs nom vs hand-written parser:** Pest is used because `cfml.pest` is a deliverable in its own right (Requirement 2). The grammar file is human-readable, reviewable against the requirements spec, and compiled mechanically into a parser. `nom` embeds grammar inside Rust code, making it harder to audit. A hand-written recursive descent parser would take significantly longer to build and verify.

**PHP 8.1 as minimum target:** PHP 8.1 has broad hosting support as of 2024 and avoids PHP 7.x quirks (nullable types, union types, named arguments, and `match` expressions are all stable). Named arguments generated from `<cfinvokeargument>` require PHP 8.0+.

**Stub comments for unmapped constructs:** The generator emits `/* UNSUPPORTED TAG: ... */` rather than aborting. Partial output with advisory comments lets the developer identify exactly what needs manual attention. `--strict` mode gives CI the ability to fail on these stubs.

**PDO for `<cfquery>`:** PDO is the modern PHP database abstraction with native prepared statement support, which directly maps to `<cfqueryparam>`'s parameterisation intent. Raw `mysqli` would require manual escaping and cannot express named parameters.

**No runtime library:** Generated PHP is self-contained — no `cf2php_runtime.php` include is required. The only exception is `cf_exceptions.php` (a small file of `Cf*Exception` class stubs), emitted once per output directory when `<cftry>`/`<cfthrow>` are present.

**`phf` for function mapping:** A compile-time perfect hash map gives O(1) lookup with zero runtime allocation, which is appropriate for the hot path in expression code generation (every function call in every expression traversal).

## Correctness Properties

*A property is a characteristic or behavior that should hold true across all valid executions of a system — essentially, a formal statement about what the system should do. Properties serve as the bridge between human-readable specifications and machine-verifiable correctness guarantees.*

### Property 1: AST JSON round-trip

*For any* valid `Document` AST value, serializing it to JSON and deserializing it back produces a structurally identical value, and serializing that result again produces byte-for-byte identical JSON.

**Validates: Requirements 16.11, 16.12, 25.2**

### Property 2: Scope mapping determinism

*For any* CF scope name from the defined scope set and any variable name string, two successive calls to `map_scope(scope, name)` return structurally identical PHP expression strings.

**Validates: Requirements 17.1, 17.2, 17.3, 17.4, 17.5, 17.6, 17.7, 17.8, 17.9, 17.10, 17.11, 17.12, 17.13, 17.14, 17.15, 17.16, 25.3**

### Property 3: Function mapping determinism

*For any* CF built-in function name in the mapping tables and any argument list, two successive calls to `map_function(name, args)` produce byte-for-byte identical PHP expression strings.

**Validates: Requirements 18.1, 19.1, 20.1, 25.4**

### Property 4: Transpilation output idempotency

*For any* CFML source string, running `transpile_str` twice on the same input with the same options produces byte-for-byte identical PHP output strings.

**Validates: Requirements 23.1, 23.2, 23.3, 23.4, 23.5, 23.6, 23.7, 25.6**

### Property 5: Parser never panics

*For any* arbitrary byte string as input to `transpile_str`, the function must not panic — it may return an `Err` or emit diagnostics, but must always terminate.

**Validates: Requirements 23.1, 23.2, 25.5**

### Property 6: Diagnostic stability

*For any* valid CFML expression string, running the full parse-codegen pipeline twice on the same string produces diagnostics with identical codes and identical source locations.

**Validates: Requirements 21.8, 25.5**

## Error Handling

### Error Taxonomy

`TranspileError` (defined in `src/error.rs` using `thiserror`) covers four classes:

```rust
#[derive(Debug, thiserror::Error)]
pub enum TranspileError {
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Parse failed with no recoverable AST: {file}")]
    ParseFailed { file: String },

    #[error("Glob pattern error: {0}")]
    GlobError(String),

    #[error("Output path is a file but input is a directory")]
    OutputPathConflict,
}
```

Parse errors that allow recovery (Requirement 23) are not `TranspileError` variants — they produce `Statement::ErrorNode` entries and E001 diagnostics, and processing continues. Only a total parse failure (zero AST nodes from non-empty input) is surfaced as `TranspileError::ParseFailed`.

### CLI Exit Codes

| Code | Condition |
|---|---|
| 0 | All files transpiled without errors |
| 1 | At least one codegen error or (in `--strict`) warning |
| 2 | At least one file produced zero AST nodes from non-empty input |
| 3 | IO error (file not found, permission denied, unwritable output) |

### Partial Output Policy

When a file has recoverable parse errors (E001) or unsupported tags (E002), the output `.php` file is still written. `ErrorNode` and `UnsupportedTag` statements become advisory PHP comments. This policy ensures the developer sees maximum useful output from imperfect source files and allows the codebase to be partially transpiled incrementally.

### `--dry-run` Mode

Parsing and AST construction run normally. Codegen runs normally (to exercise diagnostic detection). No `.php` or `.php.map` files are written to disk. Diagnostics are still emitted to stdout/stderr.

## Testing Strategy

### Unit Tests

Unit tests live alongside each module (`src/**/*_test.rs` via `#[cfg(test)]` modules). They cover:

- `expr_parser`: specific expression inputs → expected `Expression` variants (operator precedence, postfix fold)
- `scope_map`: each scope prefix with known and unknown variable names
- `fn_map`: each mapped CF function with representative argument lists
- `diagnostics`: `render_text` and `render_json` output format
- `sourcemap`: `SourceMapBuilder::record` accumulates correctly, `SourceMap` JSON structure
- `codegen`: individual `Statement` and `Expression` variants → expected PHP string fragments

Unit tests avoid exhaustive coverage of every argument combination — that is handled by property tests.

### Property-Based Tests

All five property tests from the Correctness Properties section are implemented using `proptest` with `ProptestConfig::with_cases(256)`.

The `src/ast/arbitrary.rs` module (gated behind `#[cfg(test)]`) provides `Arbitrary` implementations for `Expression`, `Statement`, `LoopKind`, `BinaryOperator`, and `UnaryOperator`. These generators produce structurally valid AST nodes without requiring them to represent semantically meaningful CFML programs (the round-trip test only exercises serialization, not transpilation).

For `output_idempotency` and `parser_no_panic`, `arb_valid_cfm_snippet()` generates small, syntactically valid CFML fragments by composing known-good templates.

Property test tag format: `// Feature: coldfusion-php-transpiler, Property N: <property_text>`

### Integration Tests (Golden Files)

`tests/integration_tests.rs` uses a `fixture_test!` macro:

```rust
macro_rules! fixture_test {
    ($name:ident) => {
        #[test]
        fn $name() {
            let input  = include_str!(concat!("fixtures/", stringify!($name), ".cfm"));
            let golden = include_str!(concat!("fixtures/", stringify!($name), ".php"));
            let mut diag = DiagnosticCollector::new();
            let (result, _) = transpile_str(input, stringify!($name), &Options::default(), &mut diag).unwrap();
            pretty_assertions::assert_str_eq!(golden, result);
        }
    }
}

fixture_test!(hello_world);
fixture_test!(variables_and_scopes);
fixture_test!(cfif_cfelseif);
fixture_test!(cfloop_all_variants);
fixture_test!(cffunction_cfargument);
fixture_test!(cfcomponent_basic);
fixture_test!(cfcomponent_extends);
fixture_test!(cfquery_cfqueryparam);
fixture_test!(cftry_cfcatch_cffinally);
fixture_test!(cfinclude);
fixture_test!(cffile_all_actions);
fixture_test!(cfhttp_post);
fixture_test!(cfmail_basic);
fixture_test!(builtin_array_functions);
fixture_test!(builtin_string_functions);
fixture_test!(builtin_struct_functions);
fixture_test!(cfscript_full);
fixture_test!(mixed_tag_and_script);
fixture_test!(unsupported_tags);
fixture_test!(error_recovery);
```

All 20 fixture pairs from Requirement 24 are covered. The `.cfc` fixtures (`cfcomponent_basic`, `cfcomponent_extends`) use a `.cfc` extension for the input file and require the macro to be parameterised with the extension.

### Test Pyramid Balance

Property-based tests provide broad coverage of the pure-function hot paths (expression parsing, scope mapping, function mapping, serialization). Integration tests pin the exact output for all major CFML constructs. Unit tests cover specific edge cases and error conditions not naturally exercised by either. The goal is to minimize the number of unit tests while maximizing confidence through the other two layers.
