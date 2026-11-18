# Requirements Document

## Introduction

This document specifies a ColdFusion Markup Language (CFML) to PHP transpiler implemented as a Rust CLI tool named `cf2php`. The transpiler reads `.cfm` and `.cfc` source files, parses them into a typed AST, and emits equivalent PHP source code. It covers tag-based CFML templates, CFScript syntax, all major built-in tags and functions, variable scope mapping, diagnostics, source maps, and a property-based test suite. All deliverables are concrete Rust modules, grammar files, and test fixtures enumerated in the requirements below.

## Glossary

- **cf2php**: The name of the compiled CLI binary produced by this project.
- **CFML**: ColdFusion Markup Language — the templating and scripting language produced by Adobe ColdFusion and Lucee.
- **CFScript**: The script-syntax subset of CFML, syntactically similar to JavaScript/Java, used inside `<cfscript>` blocks or standalone `.cfc` files.
- **CFC**: ColdFusion Component — a `.cfc` file that defines a component (class) in CFML.
- **CFM**: ColdFusion Markup file — a `.cfm` file that mixes HTML and CF tags.
- **AST**: Abstract Syntax Tree — the typed, structured representation of a parsed source file produced between the parser and code generator.
- **Pest**: A PEG (Parsing Expression Grammar) parser generator library for Rust.
- **PEG**: Parsing Expression Grammar — a formal grammar notation where rules are ordered choice expressions.
- **Transpiler**: A source-to-source compiler that converts CFML source text into equivalent PHP source text.
- **Golden file**: A checked-in expected-output file used as the reference in integration tests.
- **Fixture pair**: A pair of files `input.cfm` (or `.cfc`) and `expected.php` stored under `tests/fixtures/`.
- **Diagnostic**: A structured error, warning, or informational message emitted by the transpiler with a code, severity, file, line, and column.
- **Source map**: A JSON file mapping each line of PHP output back to the originating line and column in the CFML source.
- **Scope**: A named variable namespace in CFML (e.g., `variables`, `url`, `form`, `session`).
- **proptest**: A Rust property-based testing library that generates random inputs to falsify invariants.
- **Codegen**: The code generation phase that walks the AST and emits PHP source text.
- **ErrorNode**: An AST node representing a portion of source that could not be parsed successfully.
- **UnsupportedTag**: An AST node representing a CF tag that the transpiler recognises syntactically but cannot emit valid PHP for.
- **PDO**: PHP Data Objects — the PHP database abstraction layer used as the target for `<cfquery>` output.

---

## Requirements

### Requirement 1: CLI Interface

**User Story:** As a developer, I want a command-line tool named `cf2php` with well-defined flags and exit codes, so that I can invoke the transpiler from build scripts and CI pipelines and reliably detect success or failure.

#### Acceptance Criteria

1. THE `cf2php` CLI SHALL be implemented in `src/cli.rs` using the `clap` crate.
2. THE `cf2php` CLI SHALL accept `--input <path>` where `<path>` is a file path, directory path, or glob pattern.
3. THE `cf2php` CLI SHALL accept `--output <path>` where `<path>` is a file path (when `--input` is a single file) or a directory path (when `--input` is a directory or glob).
4. THE `cf2php` CLI SHALL accept `--recursive` to descend into subdirectories when `--input` is a directory.
5. THE `cf2php` CLI SHALL accept `--dry-run` to parse and validate without writing any output files.
6. THE `cf2php` CLI SHALL accept `--strict` to treat warnings as errors and exit non-zero after the full run if any warning or error was emitted.
7. THE `cf2php` CLI SHALL accept `--format <text|json>` to control diagnostic output format, defaulting to `text`.
8. THE `cf2php` CLI SHALL accept `--source-map` to write a `.php.map` file alongside each `.php` output file.
9. THE `cf2php` CLI SHALL accept `--help` and print usage information, then exit with code 0.
10. THE `cf2php` CLI SHALL accept `--version` and print the crate version string, then exit with code 0.
11. WHEN `--input` is a directory, THE `cf2php` CLI SHALL discover all files with the extension `.cfm` and all files with the extension `.cfc` within that directory.
12. WHEN `--input` is a directory and `--recursive` is set, THE `cf2php` CLI SHALL discover `.cfm` and `.cfc` files in all subdirectories to arbitrary depth.
13. WHEN `--input` is a directory, THE `cf2php` CLI SHALL mirror the input directory structure under `--output`, replacing each file's extension with `.php`.
14. WHEN all files transpile without errors, THE `cf2php` CLI SHALL exit with code 0.
15. WHEN any file produces a transpile-level error (codegen failure, unsupported construct in `--strict` mode), THE `cf2php` CLI SHALL exit with code 1.
16. WHEN any file produces a parse error that prevents AST construction, THE `cf2php` CLI SHALL exit with code 2.
17. WHEN an IO error occurs (file not found, permission denied, unwritable output path), THE `cf2php` CLI SHALL exit with code 3.
18. WHEN `--dry-run` is set, THE `cf2php` CLI SHALL emit diagnostics to stdout/stderr but SHALL NOT write any `.php` or `.php.map` files.

---

### Requirement 2: PEG Grammar Deliverable (`cfml.pest`)

**User Story:** As a contributor to the transpiler, I want a single `cfml.pest` file that completely specifies the CFML grammar using Pest PEG notation, so that the parser is derived mechanically from the grammar and all grammar rules map 1:1 to AST node variants.

#### Acceptance Criteria

1. THE Transpiler SHALL include a file named `cfml.pest` at the crate root that is the authoritative grammar file consumed by the Pest code generator.
2. THE `cfml.pest` Grammar SHALL define a top-level rule `document` that matches either a template document (interleaved HTML and CF tags) or a script-only CFC document.
3. THE `cfml.pest` Grammar SHALL define a rule `html_literal` that matches any sequence of characters that is not the start of a CF tag, a `#` interpolation, or a `<cfscript>` opening tag.
4. THE `cfml.pest` Grammar SHALL define rules for every CF tag listed in Requirements 3 through 14 by name, using the form `cf_<tagname>` (e.g., `cf_output`, `cf_set`, `cf_if`).
5. THE `cfml.pest` Grammar SHALL define an `attribute_list` rule that matches zero or more `attribute` rules separated by whitespace.
6. THE `cfml.pest` Grammar SHALL define an `attribute` rule that matches `name = "value"`, `name = 'value'`, `name = #expr#`, or bare `name`.
7. THE `cfml.pest` Grammar SHALL define a `cfscript_block` rule that matches the content between `<cfscript>` and `</cfscript>` and delegates to the `script_statement_list` rule.
8. THE `cfml.pest` Grammar SHALL define an `expression` rule that encodes operator precedence using explicit PEG levels named `expr_ternary`, `expr_or`, `expr_and`, `expr_not`, `expr_compare`, `expr_concat`, `expr_add`, `expr_mul`, `expr_unary`, `expr_power`, `expr_postfix`, `expr_primary`.
9. THE `cfml.pest` Grammar SHALL define a `literal` rule with sub-rules: `string_literal_dq` (double-quoted), `string_literal_sq` (single-quoted), `integer_literal`, `float_literal`, `boolean_literal` (matching `true`, `false`, `yes`, `no` case-insensitively), `null_literal` (matching `null` case-insensitively).
10. THE `cfml.pest` Grammar SHALL define a `variable` rule that matches `scope.name` paths, nested `a.b.c` chains, array index `a[i]`, and struct key `a['k']` or `a["k"]` access.
11. THE `cfml.pest` Grammar SHALL define operators: `+`, `-`, `*`, `/`, `\` (integer division), `MOD`, `^`, `&` (string concatenation), `EQ`, `NEQ`, `LT`, `LTE`, `GT`, `GTE`, `IS`, `IS NOT`, `CONTAINS`, `DOES NOT CONTAIN`, `AND`, `OR`, `NOT`, `&&`, `||`, `!`, and the ternary `? :`.
12. THE `cfml.pest` Grammar SHALL define a `function_call` rule that matches `identifier "(" arg_list ")"` and a `named_arg` rule that matches `identifier "=" expression`.
13. THE `cfml.pest` Grammar SHALL define a `new_expression` rule matching `new identifier "(" arg_list ")"`.
14. THE `cfml.pest` Grammar SHALL define CFScript statement rules named: `stmt_set`, `stmt_var`, `stmt_if`, `stmt_for_index`, `stmt_for_in`, `stmt_while`, `stmt_do_while`, `stmt_switch`, `stmt_return`, `stmt_break`, `stmt_continue`, `stmt_try`, `stmt_throw`, `stmt_include`, `stmt_abort`, `stmt_param`, `stmt_property`, `stmt_function_decl`, `stmt_component_decl`.
15. THE `cfml.pest` Grammar SHALL use rule names such that every rule name corresponds exactly to one variant name in the AST enums defined in `src/ast/`.
16. THE `cfml.pest` Grammar SHALL define whitespace and comment rules (`WHITESPACE`, `line_comment` matching `//...`, `block_comment` matching `/* ... */`) and apply them atomically so they do not appear as nodes in the parse tree.
17. THE `cfml.pest` Grammar SHALL define interpolation syntax as `"#" expression "#"` and use it within string literals and `cf_output` body content.
18. WHEN the Pest compiler processes `cfml.pest`, THE Build Script (`build.rs`) SHALL emit no errors and SHALL generate the `Rule` enum used by `src/parser/`.

---

### Requirement 3: Tag Parser: Output and Variable Tags

**User Story:** As a developer transpiling CFML templates, I want `<cfoutput>`, `<cfset>`, and `<cfparam>` tags correctly converted to PHP output and assignment statements, so that variable display, assignment, and default-value logic behave equivalently in the PHP output.

#### Acceptance Criteria

1. THE Parser SHALL parse `<cfoutput>...</cfoutput>` and produce an `Output` AST node containing a list of `TemplateNode` children, where each `#expr#` interpolation inside the body is parsed as an `Interpolated` expression.
2. THE Codegen SHALL emit `echo` for each `TemplateNode` inside a `cfoutput` block: HTML literals become `echo "literal";` and interpolated expressions become `echo $expr;`.
3. THE Parser SHALL parse `<cfset var = expr>` (self-closing and with body) and produce a `Set` AST node with fields `target: Expression` and `value: Expression`.
4. THE Codegen SHALL emit `$target = $value;` for each `Set` AST node.
5. THE Parser SHALL parse `<cfparam name="x" type="T" default="v" required="true|false">` and produce a `Param` AST node with fields `name: String`, `type_hint: Option<String>`, `default: Option<Expression>`, `required: bool`.
6. WHEN a `Param` AST node has `required = false` and a `default` value, THE Codegen SHALL emit `if (!isset($x)) { $x = $default; }`.
7. WHEN a `Param` AST node has `required = true`, THE Codegen SHALL emit `if (!isset($x)) { throw new \InvalidArgumentException('Parameter x is required.'); }`.
8. THE Parser SHALL accept both attribute quote styles (`name="x"` and `name='x'`) for all three tags.
9. THE Parser SHALL accept `#expr#` as an attribute value for the `default` attribute of `<cfparam>` and parse the inner text as an expression.

---

### Requirement 4: Tag Parser: Control Flow Tags

**User Story:** As a developer transpiling CFML templates, I want `<cfif>`, `<cfelseif>`, and `<cfelse>` tags correctly converted to PHP `if`/`elseif`/`else` blocks, so that all branching logic is preserved including arbitrary nesting.

#### Acceptance Criteria

1. THE Parser SHALL parse `<cfif condition="expr">...</cfif>` and produce an `If` AST node with fields `condition: Expression`, `consequent: Vec<TemplateNode>`, `alternates: Vec<ElseIf>`, `else_body: Option<Vec<TemplateNode>>`.
2. THE Parser SHALL parse `<cfelseif condition="expr">` as a child of an open `<cfif>` block and add an `ElseIf { condition, body }` entry to the `alternates` list.
3. THE Parser SHALL parse `<cfelse>` (no attributes) as a child of an open `<cfif>` block and populate the `else_body` field.
4. THE Parser SHALL support arbitrary nesting of `<cfif>` blocks inside the bodies of other `<cfif>`, `<cfelseif>`, or `<cfelse>` blocks.
5. THE Codegen SHALL emit `if ($condition) { ... }` for the `<cfif>` body.
6. THE Codegen SHALL emit `} elseif ($condition) { ... }` for each `<cfelseif>` block.
7. THE Codegen SHALL emit `} else { ... }` for the `<cfelse>` body.
8. THE Codegen SHALL correctly close the final `}` after all branches.
9. WHEN a `<cfif>` tag is not closed by a matching `</cfif>`, THE Parser SHALL emit an `E001` diagnostic and insert an `ErrorNode` for the unclosed block.

---

### Requirement 5: Tag Parser: Loop Tags (All Variants)

**User Story:** As a developer transpiling CFML templates, I want all five variants of `<cfloop>` as well as `<cfbreak>` and `<cfcontinue>` correctly converted to PHP loop constructs, so that all iteration patterns from the original CFML are preserved.

#### Acceptance Criteria

1. THE Parser SHALL parse `<cfloop index="i" from="1" to="10" step="1">` and produce a `Loop(LoopKind::Index { var, from, to, step })` AST node.
2. THE Codegen SHALL emit `for ($i = $from; $i <= $to; $i += $step) { ... }` for `LoopKind::Index`.
3. WHEN the `step` attribute is omitted on an index loop, THE Codegen SHALL default `$step` to `1`.
4. THE Parser SHALL parse `<cfloop list="#listVar#" index="item" delimiters=",">` and produce a `Loop(LoopKind::List { var, list, delim })` AST node.
5. THE Codegen SHALL emit `foreach (explode($delim, $list) as $item) { ... }` for `LoopKind::List`.
6. WHEN the `delimiters` attribute is omitted on a list loop, THE Codegen SHALL default the delimiter to `','`.
7. THE Parser SHALL parse `<cfloop array="#arr#" index="item">` and produce a `Loop(LoopKind::Array { var, array })` AST node.
8. THE Codegen SHALL emit `foreach ($arr as $item) { ... }` for `LoopKind::Array`.
9. THE Parser SHALL parse `<cfloop query="q">` and produce a `Loop(LoopKind::Query { query_name })` AST node.
10. THE Codegen SHALL emit `foreach ($q as $__row) { ... }` for `LoopKind::Query`, and within the loop body SHALL emit `$col = $__row['col'];` for each column access of the form `q.col`.
11. THE Parser SHALL parse `<cfloop condition="expr">` and produce a `Loop(LoopKind::Condition { cond })` AST node.
12. THE Codegen SHALL emit `while ($cond) { ... }` for `LoopKind::Condition`.
13. THE Parser SHALL parse `<cfbreak>` and produce a `Statement::Break` AST node.
14. THE Codegen SHALL emit `break;` for `Statement::Break`.
15. THE Parser SHALL parse `<cfcontinue>` and produce a `Statement::Continue` AST node.
16. THE Codegen SHALL emit `continue;` for `Statement::Continue`.
17. THE Parser SHALL accept `<cfloop>` tags with attribute values expressed as `#expr#` interpolations for `from`, `to`, `step`, `index`, `list`, `array`, `query`, and `condition`.

---

### Requirement 6: Tag Parser: Function and Component Tags

**User Story:** As a developer transpiling ColdFusion components, I want `<cffunction>`, `<cfargument>`, `<cfreturn>`, `<cfcomponent>`, and `<cfproperty>` tags correctly converted to PHP class and function declarations, so that component APIs are faithfully represented in the PHP output.

#### Acceptance Criteria

1. THE Parser SHALL parse `<cffunction name="n" access="public|private|protected|remote" returntype="T" hint="h" output="true|false">` and produce a `FunctionDecl` AST node with fields `name: String`, `access: AccessModifier`, `return_type: Option<String>`, `hint: Option<String>`, `output: bool`, `args: Vec<ArgumentDecl>`, `body: Vec<Statement>`.
2. THE Parser SHALL parse `<cfargument name="n" type="T" required="true|false" default="v" hint="h">` inside a `<cffunction>` body and produce an `ArgumentDecl` AST node with fields `name: String`, `type_hint: Option<String>`, `required: bool`, `default: Option<Expression>`, `hint: Option<String>`.
3. THE Codegen SHALL emit a PHP function signature `public function n($arg1, $arg2 = $default) { ... }` using the `access` attribute to determine the PHP visibility keyword (`public`, `private`, `protected`).
4. WHEN `access` is `remote`, THE Codegen SHALL emit `public` and append a `/* @remote */` docblock comment.
5. THE Parser SHALL parse `<cfreturn expr>` and produce a `Return(Expression)` AST node.
6. THE Codegen SHALL emit `return $expr;` for each `Return` AST node.
7. THE Parser SHALL parse `<cfcomponent extends="Base" implements="IFoo,IBar" hint="h" displayname="d">` and produce a `ComponentDecl` AST node with fields `extends: Option<String>`, `implements: Vec<String>`, `hint: Option<String>`, `display_name: Option<String>`, `properties: Vec<PropertyDecl>`, `functions: Vec<FunctionDecl>`.
8. THE Codegen SHALL emit `class ClassName extends Base implements IFoo, IBar { ... }` for each `ComponentDecl` AST node.
9. THE Parser SHALL parse `<cfproperty name="x" type="T" default="v" hint="h">` inside a `<cfcomponent>` body and produce a `PropertyDecl` AST node with fields `name: String`, `type_hint: Option<String>`, `default: Option<Expression>`, `hint: Option<String>`.
10. THE Codegen SHALL emit `/** @var T $x h */ public $x = $default;` for each `PropertyDecl` AST node.
11. WHEN a `<cfargument>` has `required="true"` and no `default`, THE Codegen SHALL emit the parameter without a default value: `$arg`.
12. WHEN a `<cfargument>` has `required="false"` or a `default` value, THE Codegen SHALL emit `$arg = $default` (or `$arg = null` if no default is specified).

---

### Requirement 7: Tag Parser: Exception Handling Tags

**User Story:** As a developer transpiling CFML applications, I want `<cftry>`, `<cfcatch>`, `<cffinally>`, and `<cfthrow>` tags correctly converted to PHP try/catch/finally/throw constructs with a defined CFML-to-PHP exception class mapping, so that error-handling logic is structurally equivalent in the output.

#### Acceptance Criteria

1. THE Parser SHALL parse `<cftry>` and produce a `Try` AST node with fields `body: Vec<Statement>`, `catches: Vec<CatchClause>`, `finally: Option<Vec<Statement>>`.
2. THE Parser SHALL parse `<cfcatch type="T">` inside a `<cftry>` body and produce a `CatchClause` AST node with fields `cf_type: String`, `body: Vec<Statement>`.
3. THE Codegen SHALL map CF exception type names to PHP exception class names according to the following table:
   - `Application` → `CfApplicationException`
   - `Database` → `CfDatabaseException`
   - `Template` → `CfTemplateException`
   - `Security` → `CfSecurityException`
   - `Object` → `CfObjectException`
   - `MissingInclude` → `CfMissingIncludeException`
   - `Expression` → `CfExpressionException`
   - `Lock` → `CfLockException`
   - `SearchEngine` → `CfSearchEngineException`
   - `Any` → `\Throwable`
   - Any other type string `T` → `Cf${T}Exception`
4. THE Codegen SHALL emit `try { ... }` for the `<cftry>` body.
5. THE Codegen SHALL emit `} catch (PhpExceptionClass $e) { ... }` for each `CatchClause`.
6. THE Parser SHALL parse `<cffinally>` inside a `<cftry>` block and populate the `finally` field of the `Try` AST node.
7. THE Codegen SHALL emit `} finally { ... }` when the `finally` field is present.
8. THE Parser SHALL parse `<cfthrow type="T" message="m" detail="d" errorcode="c">` and produce a `Throw` AST node with fields `cf_type: String`, `message: Option<Expression>`, `detail: Option<Expression>`, `error_code: Option<Expression>`.
9. THE Codegen SHALL emit `throw new Cf${T}Exception($message, $detail);` for each `Throw` AST node, where `Cf${T}Exception` follows the same mapping table as catch clauses.
10. WHEN `<cfcatch>` appears without a `type` attribute, THE Parser SHALL treat it as `type="Any"`.

---

### Requirement 8: Tag Parser: Include and Invocation Tags

**User Story:** As a developer transpiling CFML applications, I want `<cfinclude>`, `<cfmodule>`, `<cfinvoke>`, and `<cfinvokeargument>` tags correctly converted to PHP file inclusion and method invocation statements, so that modular code composition is preserved.

#### Acceptance Criteria

1. THE Parser SHALL parse `<cfinclude template="path.cfm">` and produce an `Include` AST node with field `template: Expression`.
2. THE Codegen SHALL emit `require_once __DIR__ . '/path.php';` for each `Include` AST node, replacing the `.cfm` or `.cfc` extension with `.php`.
3. WHEN the `template` attribute of `<cfinclude>` is a dynamic expression (contains a variable), THE Codegen SHALL emit `require_once __DIR__ . '/' . $path;` and emit a `W002` diagnostic.
4. THE Parser SHALL parse `<cfmodule template="path.cfm" name="n" attributecollection="#attrs#">` and produce a `Module` AST node with fields `template: Expression`, `name: Option<String>`, `attribute_collection: Option<Expression>`.
5. THE Codegen SHALL emit `require_once __DIR__ . '/path.php';` followed by a function-call stub comment `/* module call: n($attrs) */` for each `Module` AST node.
6. THE Parser SHALL parse `<cfinvoke component="C" method="m" argumentcollection="#args#" returnvariable="r">` and produce an `Invoke` AST node with fields `component: Option<Expression>`, `method: String`, `argument_collection: Option<Expression>`, `return_variable: Option<String>`, `named_args: Vec<(String, Expression)>`.
7. THE Codegen SHALL emit `$r = (new C())->m(...$args);` when both `component` and `returnvariable` are present.
8. THE Codegen SHALL emit `(new C())->m(...$args);` when `component` is present and `returnvariable` is absent.
9. THE Parser SHALL parse `<cfinvokeargument name="n" value="v">` as a child of `<cfinvoke>` and append a `(name, value)` tuple to the `named_args` list of the enclosing `Invoke` AST node.
10. THE Codegen SHALL emit named arguments as `$r = $obj->m(n: $v, ...);` when `<cfinvokeargument>` children are present.

---

### Requirement 9: Tag Parser: Database Tags

**User Story:** As a developer transpiling CFML database code, I want `<cfquery>`, `<cfqueryparam>`, `<cfloop query="...">`, and `<cftransaction>` tags correctly converted to PHP PDO code, so that database interactions are structurally equivalent and safe from SQL injection.

#### Acceptance Criteria

1. THE Parser SHALL parse `<cfquery name="q" datasource="ds" result="r">SQL body</cfquery>` and produce a `Query` AST node with fields `name: Option<String>`, `datasource: Option<Expression>`, `result: Option<String>`, `body: Vec<QueryBodyNode>` where `QueryBodyNode` is either `SqlLiteral(String)` or `QueryParam(CfQueryParamNode)`.
2. THE Codegen SHALL emit a PDO prepare/execute pattern for each `Query` AST node:
   ```php
   $stmt = $pdo->prepare("SQL_WITH_PLACEHOLDERS");
   $stmt->execute([$param1, $param2]);
   $q = $stmt->fetchAll(PDO::FETCH_ASSOC);
   ```
3. THE Parser SHALL parse `<cfqueryparam value="v" cfsqltype="CF_SQL_T" null="true|false" list="true|false" separator=",">` and produce a `QueryParam` AST node with fields `value: Expression`, `cf_sql_type: String`, `null: bool`, `list: bool`, `separator: Option<String>`.
4. THE Codegen SHALL replace each `<cfqueryparam>` in the SQL body with a positional `?` placeholder and add the value to the execute parameter array.
5. THE Codegen SHALL map `cfsqltype` values to PDO constants according to the following table:
   - `CF_SQL_INTEGER` → `PDO::PARAM_INT`
   - `CF_SQL_BIGINT` → `PDO::PARAM_INT`
   - `CF_SQL_SMALLINT` → `PDO::PARAM_INT`
   - `CF_SQL_TINYINT` → `PDO::PARAM_INT`
   - `CF_SQL_VARCHAR` → `PDO::PARAM_STR`
   - `CF_SQL_CHAR` → `PDO::PARAM_STR`
   - `CF_SQL_LONGVARCHAR` → `PDO::PARAM_STR`
   - `CF_SQL_BIT` → `PDO::PARAM_BOOL`
   - `CF_SQL_CLOB` → `PDO::PARAM_LOB`
   - `CF_SQL_BLOB` → `PDO::PARAM_LOB`
   - All other `CF_SQL_*` values → `PDO::PARAM_STR`
6. WHEN a `<cfquery>` body contains no `<cfqueryparam>` tags, THE Diagnostics System SHALL emit a `E006` diagnostic with the message "cfquery without cfqueryparam — potential SQL injection risk".
7. THE Codegen SHALL emit `foreach ($q as $__row) { $col = $__row['col']; ... }` for `LoopKind::Query` as specified in Requirement 5, Criterion 10.
8. THE Parser SHALL parse `<cftransaction action="begin">` and produce a `Transaction { action: TransactionAction }` AST node where `action` is `Begin`, `Commit`, or `Rollback`.
9. THE Codegen SHALL emit `$pdo->beginTransaction();` for `TransactionAction::Begin`, `$pdo->commit();` for `TransactionAction::Commit`, and `$pdo->rollBack();` for `TransactionAction::Rollback`.

---

### Requirement 10: Tag Parser: Scope and Application Tags

**User Story:** As a developer transpiling CFML applications, I want `<cflock>` and `<cfapplication>` tags handled with appropriate PHP equivalents or advisory stubs, so that the output is syntactically valid PHP that documents the original intent.

#### Acceptance Criteria

1. THE Parser SHALL parse `<cflock name="n" scope="s" timeout="t" type="exclusive|readOnly">` and produce a `Lock` AST node with fields `name: Option<Expression>`, `scope: Option<String>`, `timeout: Option<Expression>`, `lock_type: String`, `body: Vec<Statement>`.
2. THE Codegen SHALL emit `// LOCK (scope: $s, name: $n, type: exclusive|readOnly) { ` before the lock body and `// } END LOCK` after it, because PHP has no direct equivalent to named CF locks.
3. THE Diagnostics System SHALL emit a `W003` diagnostic for every `Lock` AST node with the message "cflock has no direct PHP equivalent; advisory comment emitted".
4. THE Parser SHALL parse `<cfapplication name="app" sessionmanagement="true|false" sessiontimeout="#CreateTimeSpan(0,0,30,0)#" applicationtimeout="#CreateTimeSpan(1,0,0,0)#">` and produce an `Application` AST node with fields `name: String`, `session_management: bool`, `session_timeout: Option<Expression>`, `application_timeout: Option<Expression>`.
5. WHEN `sessionmanagement` is `true`, THE Codegen SHALL emit `session_start();`.
6. THE Codegen SHALL emit `define('APP_NAME', 'app');` for the application name.
7. THE Codegen SHALL emit `define('SESSION_TIMEOUT', $sessiontimeout_expr);` when `session_timeout` is present.
8. THE Codegen SHALL emit `define('APP_TIMEOUT', $applicationtimeout_expr);` when `application_timeout` is present.

---

### Requirement 11: Tag Parser: HTTP and Redirect Tags

**User Story:** As a developer transpiling CFML HTTP client code, I want `<cfhttp>`, `<cfhttpparam>`, and `<cflocation>` tags converted to PHP cURL and header calls, so that HTTP requests and redirects function equivalently in PHP.

#### Acceptance Criteria

1. THE Parser SHALL parse `<cfhttp method="m" url="u" username="user" password="pass" timeout="t" result="r">` with zero or more `<cfhttpparam>` children and produce an `Http` AST node with fields `method: String`, `url: Expression`, `username: Option<Expression>`, `password: Option<Expression>`, `timeout: Option<Expression>`, `result: Option<String>`, `params: Vec<HttpParamNode>`.
2. THE Codegen SHALL emit a `curl_init` chain for each `Http` AST node:
   ```php
   $ch = curl_init($url);
   curl_setopt($ch, CURLOPT_RETURNTRANSFER, true);
   curl_setopt($ch, CURLOPT_TIMEOUT, $timeout);
   $r = curl_exec($ch);
   curl_close($ch);
   ```
3. THE Parser SHALL parse `<cfhttpparam type="t" name="n" value="v">` as a child of `<cfhttp>` and produce an `HttpParamNode` with fields `param_type: String`, `name: Option<String>`, `value: Expression`.
4. THE Codegen SHALL emit cURL options for each `HttpParamNode` according to the following type mapping:
   - `url` → append to query string using `http_build_query`
   - `formfield` → `curl_setopt($ch, CURLOPT_POSTFIELDS, ...)`
   - `header` → `curl_setopt($ch, CURLOPT_HTTPHEADER, [...])`
   - `cookie` → `curl_setopt($ch, CURLOPT_COOKIE, ...)`
   - `body` → `curl_setopt($ch, CURLOPT_POSTFIELDS, $value)`
   - `file` → `curl_setopt($ch, CURLOPT_INFILE, fopen($value, 'r'))`
5. WHEN `method` is `POST`, THE Codegen SHALL emit `curl_setopt($ch, CURLOPT_POST, true);`.
6. WHEN `username` and `password` are both present, THE Codegen SHALL emit `curl_setopt($ch, CURLOPT_USERPWD, "$username:$password");`.
7. THE Parser SHALL parse `<cflocation url="u" addtoken="true|false">` and produce a `Location` AST node with fields `url: Expression`, `add_token: bool`.
8. THE Codegen SHALL emit `header('Location: ' . $url); exit;` for each `Location` AST node.

---

### Requirement 12: Tag Parser: File and Directory Tags

**User Story:** As a developer transpiling CFML file I/O code, I want all `<cffile>` and `<cfdirectory>` actions correctly converted to PHP filesystem function calls, so that file and directory operations are functionally equivalent in the output.

#### Acceptance Criteria

1. THE Parser SHALL parse `<cffile action="read" file="#path#" variable="v">` and produce a `File { action: FileAction::Read, file: Expression, variable: Some(String), ... }` AST node.
2. THE Codegen SHALL emit `$v = file_get_contents($path);` for `FileAction::Read`.
3. THE Parser SHALL parse `<cffile action="write" file="#path#" output="#content#">` and produce a `File { action: FileAction::Write, file: Expression, output: Some(Expression), ... }` AST node.
4. THE Codegen SHALL emit `file_put_contents($path, $content);` for `FileAction::Write`.
5. THE Parser SHALL parse `<cffile action="append" file="#path#" output="#content#">` and produce a `File { action: FileAction::Append, ... }` AST node.
6. THE Codegen SHALL emit `file_put_contents($path, $content, FILE_APPEND);` for `FileAction::Append`.
7. THE Parser SHALL parse `<cffile action="delete" file="#path#">` and produce a `File { action: FileAction::Delete, file: Expression, ... }` AST node.
8. THE Codegen SHALL emit `unlink($path);` for `FileAction::Delete`.
9. THE Parser SHALL parse `<cffile action="move" source="#src#" destination="#dst#">` and produce a `File { action: FileAction::Move, source: Expression, destination: Expression, ... }` AST node.
10. THE Codegen SHALL emit `rename($src, $dst);` for `FileAction::Move`.
11. THE Parser SHALL parse `<cffile action="copy" source="#src#" destination="#dst#">` and produce a `File { action: FileAction::Copy, ... }` AST node.
12. THE Codegen SHALL emit `copy($src, $dst);` for `FileAction::Copy`.
13. THE Parser SHALL parse `<cffile action="upload" filefield="f" destination="#dst#" nameconflict="overwrite|makeunique|skip">` and produce a `File { action: FileAction::Upload, ... }` AST node.
14. THE Codegen SHALL emit `move_uploaded_file($_FILES['$f']['tmp_name'], $dst);` for `FileAction::Upload` and append a `/* nameconflict: overwrite|makeunique|skip — handle manually */` comment.
15. THE Parser SHALL parse `<cfdirectory action="list" directory="#path#" name="n" filter="*.cfm">` and produce a `Directory { action: DirAction::List, directory: Expression, name: String, filter: Option<Expression> }` AST node.
16. THE Codegen SHALL emit `$n = scandir($path);` for `DirAction::List` (filter handling emitted as a stub comment).
17. THE Parser SHALL parse `<cfdirectory action="create" directory="#path#">` and produce a `Directory { action: DirAction::Create, directory: Expression }` AST node.
18. THE Codegen SHALL emit `mkdir($path, 0755, true);` for `DirAction::Create`.
19. THE Parser SHALL parse `<cfdirectory action="delete" directory="#path#">` and produce a `Directory { action: DirAction::Delete, directory: Expression }` AST node.
20. THE Codegen SHALL emit `rmdir($path);` for `DirAction::Delete`.
21. THE Parser SHALL parse `<cfdirectory action="rename" directory="#path#" newdirectory="#newpath#">` and produce a `Directory { action: DirAction::Rename, directory: Expression, new_directory: Expression }` AST node.
22. THE Codegen SHALL emit `rename($path, $newpath);` for `DirAction::Rename`.

---

### Requirement 13: Tag Parser: Email Tags

**User Story:** As a developer transpiling CFML email code, I want `<cfmail>` and `<cfmailparam>` tags converted to PHP `mail()` calls or PHPMailer stub comments, so that email-sending code is structurally present in the output with clear integration guidance.

#### Acceptance Criteria

1. THE Parser SHALL parse `<cfmail to="t" from="f" subject="s" type="html|text" server="srv" port="p">body</cfmail>` and produce a `Mail` AST node with fields `to: Expression`, `from: Expression`, `subject: Expression`, `mail_type: String`, `server: Option<Expression>`, `port: Option<Expression>`, `body: Vec<TemplateNode>`, `params: Vec<MailParamNode>`.
2. THE Codegen SHALL emit `mail($to, $subject, $body, "From: $from");` for each `Mail` AST node when no `<cfmailparam>` children specify attachments or custom headers.
3. WHEN any `<cfmailparam>` child of `<cfmail>` has `file` attribute set, THE Codegen SHALL emit `/* TODO: Use PHPMailer or similar library to handle attachments. */` as a stub comment in place of the mail call.
4. THE Parser SHALL parse `<cfmailparam name="n" value="v" file="#path#">` as a child of `<cfmail>` and produce a `MailParamNode` with fields `name: Option<String>`, `value: Option<Expression>`, `file: Option<Expression>`.
5. WHEN a `<cfmailparam>` has `name` and `value` but no `file`, THE Codegen SHALL append the header to the `mail()` call's headers argument as `"$name: $value\r\n"`.
6. WHEN a `<cfmailparam>` has a `file` attribute, THE Codegen SHALL emit a `/* attachment: $path — handle with PHPMailer */` comment.

---

### Requirement 14: Tag Parser: Utility and Response Tags

**User Story:** As a developer transpiling CFML utility code, I want `<cfabort>`, `<cfdump>`, `<cflog>`, `<cfflush>`, `<cfheader>`, `<cfcookie>`, and `<cfcontent>` tags correctly converted to their PHP equivalents, so that application control flow, debugging, logging, and HTTP response management work equivalently.

#### Acceptance Criteria

1. THE Parser SHALL parse `<cfabort statuscode="n" message="m">` and produce an `Abort` AST node with fields `status_code: Option<Expression>`, `message: Option<Expression>`.
2. THE Codegen SHALL emit `http_response_code($n); exit;` for `Abort` when `status_code` is present, and `exit;` when it is absent.
3. THE Parser SHALL parse `<cfdump var="#v#" label="l">` and produce a `Dump` AST node with fields `var: Expression`, `label: Option<Expression>`.
4. THE Codegen SHALL emit `echo '<pre>'; var_dump($v); echo '</pre>';` for `Dump`.
5. WHEN `label` is present on `<cfdump>`, THE Codegen SHALL emit `echo '<strong>$l</strong>';` before the `var_dump`.
6. THE Parser SHALL parse `<cflog text="#t#" type="Information|Warning|Error|Fatal" file="f" application="a">` and produce a `Log` AST node with fields `text: Expression`, `log_type: String`, `file: Option<Expression>`, `application: Option<Expression>`.
7. THE Codegen SHALL emit `error_log($t);` for each `Log` AST node.
8. THE Parser SHALL parse `<cfflush interval="n">` and produce a `Flush` AST node with field `interval: Option<Expression>`.
9. THE Codegen SHALL emit `ob_flush(); flush();` for each `Flush` AST node.
10. THE Parser SHALL parse `<cfheader name="n" value="v" statuscode="c" statustext="t">` and produce a `Header` AST node with fields `name: Option<String>`, `value: Option<Expression>`, `status_code: Option<Expression>`, `status_text: Option<Expression>`.
11. WHEN `name` and `value` are present on `<cfheader>`, THE Codegen SHALL emit `header('$n: ' . $v);`.
12. WHEN `statuscode` is present on `<cfheader>`, THE Codegen SHALL emit `http_response_code($c);`.
13. THE Parser SHALL parse `<cfcookie name="n" value="v" expires="e" domain="d" path="p" secure="true|false" httponly="true|false">` and produce a `Cookie` AST node with the corresponding fields.
14. THE Codegen SHALL emit `setcookie($n, $v, ['expires' => strtotime($e), 'domain' => $d, 'path' => $p, 'secure' => $secure, 'httponly' => $httponly]);` for each `Cookie` AST node.
15. THE Parser SHALL parse `<cfcontent type="t" reset="true|false" file="#path#">` and produce a `Content` AST node with fields `content_type: Option<Expression>`, `reset: bool`, `file: Option<Expression>`.
16. WHEN `type` is present on `<cfcontent>`, THE Codegen SHALL emit `header('Content-Type: ' . $t);`.
17. WHEN `file` is present on `<cfcontent>`, THE Codegen SHALL emit `readfile($path);`.
18. WHEN `reset` is `true` on `<cfcontent>`, THE Codegen SHALL emit `ob_clean();` before the content-type header.

---

### Requirement 15: CFScript Parser

**User Story:** As a developer transpiling CFScript code, I want all CFScript statement and expression constructs correctly converted to their PHP equivalents, so that logic written in CFScript syntax is faithfully represented in the PHP output.

#### Acceptance Criteria

1. THE CFScript Parser SHALL parse `var x = expr;` and `x = expr;` and produce `Set` AST nodes; THE Codegen SHALL emit `$x = $expr;`.
2. THE CFScript Parser SHALL parse `local.x = expr;` inside a function scope and produce a `Set` AST node with the `local` scope stripped; THE Codegen SHALL emit `$x = $expr;`.
3. THE CFScript Parser SHALL parse scoped variable access and THE Codegen SHALL map each scope according to Requirement 17's scope mapping table: `variables.x`→`$x`, `arguments.x`→`$x`, `url.x`→`$_GET['x']`, `form.x`→`$_POST['x']`, `session.x`→`$_SESSION['x']`, `application.x`→`$application['x']`, `request.x`→`$GLOBALS['request']['x']`, `server.x`→`$_SERVER['x']`, `cookie.x`→`$_COOKIE['x']`, `cgi.x`→`$_SERVER['x']`.
4. THE CFScript Parser SHALL parse `if (cond) { } else if (cond) { } else { }` and produce an `If` AST node; THE Codegen SHALL emit the equivalent PHP `if`/`elseif`/`else` chain.
5. THE CFScript Parser SHALL parse `for (var i = 0; i < n; i++) { }` and produce a `Loop(LoopKind::Index)` AST node; THE Codegen SHALL emit `for ($i = 0; $i < $n; $i++) { }`.
6. THE CFScript Parser SHALL parse `for (item in collection) { }` and produce a `Loop(LoopKind::Array)` AST node; THE Codegen SHALL emit `foreach ($collection as $item) { }`.
7. THE CFScript Parser SHALL parse `while (cond) { }` and `do { } while (cond);` and produce `Loop(LoopKind::Condition)` AST nodes; THE Codegen SHALL emit `while ($cond) { }` and `do { } while ($cond);` respectively.
8. THE CFScript Parser SHALL parse `switch (expr) { case v: ... break; default: ... }` and produce a `Switch` AST node; THE Codegen SHALL emit equivalent PHP `switch`/`case`/`default`.
9. THE CFScript Parser SHALL parse `function name(arg, arg = default) { }` and produce a `FunctionDecl` AST node; THE Codegen SHALL emit `function name($arg, $arg = $default) { }`.
10. THE CFScript Parser SHALL parse `component extends="Base" { property ...; function ...; }` and produce a `ComponentDecl` AST node; THE Codegen SHALL emit a PHP `class` declaration.
11. THE CFScript Parser SHALL parse `property name="x" type="string" default="" hint="";` and produce a `PropertyDecl` AST node; THE Codegen SHALL emit a PHP class property with a docblock.
12. THE CFScript Parser SHALL parse `try { } catch (any e) { } finally { }` and produce a `Try` AST node; THE Codegen SHALL emit `try { } catch (\Throwable $e) { } finally { }`.
13. THE CFScript Parser SHALL parse `throw new ExceptionType(message)` and produce a `Throw` AST node; THE Codegen SHALL emit `throw new ExceptionType($message);`.
14. THE CFScript Parser SHALL parse `new Component(args)` and produce a `NewExpression` AST node; THE Codegen SHALL emit `new Component($args)`.
15. THE CFScript Parser SHALL parse `obj.method(args)` and produce a `MethodCall` AST node; THE Codegen SHALL emit `$obj->method($args)`.
16. THE CFScript Parser SHALL parse `include "path"` and produce an `Include` AST node; THE Codegen SHALL emit `require_once __DIR__ . '/path.php';`.
17. THE CFScript Parser SHALL parse `abort` and produce an `Abort` AST node; THE Codegen SHALL emit `exit();`.
18. THE CFScript Parser SHALL parse `param name=x type=T default=v` and produce a `Param` AST node; THE Codegen SHALL emit `if (!isset($x)) { $x = $v; }`.

---

### Requirement 16: AST Node Definitions

**User Story:** As a contributor to the transpiler, I want a complete, formally typed set of AST node definitions in `src/ast/`, so that every parser output and codegen input is unambiguously typed and serializable to JSON for debugging and tooling.

#### Acceptance Criteria

1. THE `src/ast/` Module SHALL define a `SourceLocation` struct with fields: `file: String`, `start_line: u32`, `start_col: u32`, `end_line: u32`, `end_col: u32`.
2. THE `src/ast/` Module SHALL define a `Document` enum with variants: `Template(Vec<TemplateNode>)` and `Component(ComponentDecl)`.
3. THE `src/ast/` Module SHALL define a `TemplateNode` enum with variants: `HtmlLiteral(String)`, `CfTag(CfTagNode)`, `CfScriptBlock(Vec<Statement>)`.
4. THE `src/ast/` Module SHALL define an `Expression` enum with variants: `StringLiteral(String)`, `NumberLiteral(f64)`, `BoolLiteral(bool)`, `NullLiteral`, `Variable { scope: Option<String>, name: String, path: Vec<PathSegment> }`, `BinaryOp { op: BinaryOperator, lhs: Box<Expression>, rhs: Box<Expression> }`, `UnaryOp { op: UnaryOperator, expr: Box<Expression> }`, `FunctionCall { name: String, args: Vec<Argument> }`, `MethodCall { object: Box<Expression>, method: String, args: Vec<Argument> }`, `ArrayLiteral(Vec<Expression>)`, `StructLiteral(Vec<(Expression, Expression)>)`, `Subscript { base: Box<Expression>, index: Box<Expression> }`, `Ternary { condition: Box<Expression>, then_expr: Box<Expression>, else_expr: Box<Expression> }`, `Interpolated(Vec<InterpolationSegment>)`, `NewExpression { class: String, args: Vec<Argument> }`.
5. THE `src/ast/` Module SHALL define a `Statement` enum with variants: `Set`, `Param`, `Output`, `If`, `Loop(LoopKind)`, `FunctionDecl`, `ComponentDecl`, `PropertyDecl`, `Return`, `Switch`, `Break`, `Continue`, `Try`, `Throw`, `Query`, `Include`, `Abort`, `Lock`, `Application`, `Http`, `File`, `Directory`, `Mail`, `Header`, `Cookie`, `Content`, `Log`, `Dump`, `Flush`, `Location`, `Transaction`, `Invoke`, `Module`, `UnsupportedTag { name: String, raw: String }`, `ErrorNode { message: String, raw: String }`.
6. THE `src/ast/` Module SHALL define a `LoopKind` enum with variants: `Index { var: String, from: Expression, to: Expression, step: Option<Expression> }`, `List { var: String, list: Expression, delim: Option<Expression> }`, `Array { var: String, array: Expression }`, `Query { query_name: String }`, `Condition { condition: Expression }`.
7. THE `src/ast/` Module SHALL define a `BinaryOperator` enum with variants: `Add`, `Sub`, `Mul`, `Div`, `IntDiv`, `Mod`, `Pow`, `Concat`, `Eq`, `Neq`, `Lt`, `Lte`, `Gt`, `Gte`, `And`, `Or`, `Contains`, `NotContains`.
8. THE `src/ast/` Module SHALL define a `UnaryOperator` enum with variants: `Neg`, `Not`.
9. THE `src/ast/` Module SHALL define an `Argument` enum with variants: `Positional(Expression)` and `Named { name: String, value: Expression }`.
10. THE `src/ast/` Module SHALL define an `InterpolationSegment` enum with variants: `Literal(String)` and `Expr(Expression)`.
11. EVERY type in `src/ast/` SHALL derive `serde::Serialize` and `serde::Deserialize`.
12. EVERY type in `src/ast/` SHALL derive `Debug` and `Clone`.
13. EVERY AST node type that corresponds to a source construct SHALL carry a `loc: SourceLocation` field.

---

### Requirement 17: Variable Scope Mapping

**User Story:** As a developer transpiling CFML applications, I want every CFML variable scope correctly mapped to its PHP equivalent, so that variables read from and written to the correct PHP superglobals or local variables.

#### Acceptance Criteria

1. THE Scope Mapper SHALL map `variables.x` and bare `x` in a template context to `$x`.
2. THE Scope Mapper SHALL map `arguments.x` inside a function body to `$x`.
3. THE Scope Mapper SHALL map `local.x` inside a function body to `$x`.
4. THE Scope Mapper SHALL map `url.x` to `$_GET['x']`.
5. THE Scope Mapper SHALL map `form.x` to `$_POST['x']`.
6. THE Scope Mapper SHALL map `session.x` to `$_SESSION['x']`.
7. THE Scope Mapper SHALL map `application.x` to `$application['x']` with a `/* application scope: ensure $application is initialized globally */` comment emitted once per file.
8. THE Scope Mapper SHALL map `request.x` to `$GLOBALS['request']['x']`.
9. THE Scope Mapper SHALL map `server.x` to `$_SERVER['x']` for the following known CGI variable names: `SERVER_NAME`, `SERVER_PORT`, `SERVER_SOFTWARE`, `HTTP_HOST`, `HTTP_USER_AGENT`, `HTTP_ACCEPT`, `HTTP_REFERER`, `REMOTE_ADDR`, `REMOTE_HOST`, `SCRIPT_NAME`, `PATH_INFO`, `QUERY_STRING`, `REQUEST_METHOD`, `CONTENT_TYPE`, `CONTENT_LENGTH`.
10. WHEN `server.x` is used with a name not in the known list, THE Diagnostics System SHALL emit a `W004` diagnostic and THE Codegen SHALL emit `$_SERVER['x'] /* stub */`.
11. THE Scope Mapper SHALL map `cookie.x` to `$_COOKIE['x']`.
12. THE Scope Mapper SHALL map `cgi.x` to `$_SERVER['x']` for known CGI variable names (same list as criterion 9).
13. WHEN `cgi.x` is used with an unknown name, THE Diagnostics System SHALL emit a `W004` diagnostic and THE Codegen SHALL emit `/* CGI var: x — no PHP equivalent */ null`.
14. THE Scope Mapper SHALL map `client.x` to `/* client scope: $x — no direct PHP equivalent */ null` and emit a `W004` diagnostic.
15. THE Scope Mapper SHALL map `this.x` inside a component function body to `$this->x`.
16. THE Scope Mapper SHALL be implemented in a dedicated function `map_scope(scope: &str, name: &str) -> PhpExpression` within `src/codegen/`.

---

### Requirement 18: Built-in Function Mapping: Array Functions

**User Story:** As a developer transpiling CFML code that uses built-in array functions, I want every CFML array function mapped to its PHP equivalent, so that array manipulation logic is correct in the PHP output.

#### Acceptance Criteria

1. THE Function Mapper SHALL map `ArrayNew(n)` to `[]`; WHEN `n > 1`, THE Codegen SHALL emit `[] /* ArrayNew($n): multi-dimensional stub */`.
2. THE Function Mapper SHALL map `ArrayAppend(a, v)` to `array_push($a, $v)`.
3. THE Function Mapper SHALL map `ArrayPrepend(a, v)` to `array_unshift($a, $v)`.
4. THE Function Mapper SHALL map `ArrayLen(a)` to `count($a)`.
5. THE Function Mapper SHALL map `ArrayIsEmpty(a)` to `empty($a)`.
6. THE Function Mapper SHALL map `ArrayDeleteAt(a, i)` to `array_splice($a, $i - 1, 1)`.
7. THE Function Mapper SHALL map `ArrayFind(a, v)` to `array_search($v, $a)`.
8. THE Function Mapper SHALL map `ArrayFindNoCase(a, v)` to `/* ArrayFindNoCase stub */ array_search(strtolower($v), array_map('strtolower', $a))`.
9. THE Function Mapper SHALL map `ArraySort(a, type, order)` to a `usort` stub with a `/* sort type: $type, order: $order */` comment.
10. THE Function Mapper SHALL map `ArrayToList(a, delim)` to `implode($delim, $a)`.
11. THE Function Mapper SHALL map `ArrayInsertAt(a, i, v)` to `array_splice($a, $i - 1, 0, [$v])`.
12. THE Function Mapper SHALL map `ArraySet(a, m, n, v)` to `/* ArraySet stub */ array_fill($m - 1, $n - $m + 1, $v)`.
13. THE Function Mapper SHALL map `ArraySlice(a, offset, len)` to `array_slice($a, $offset - 1, $len)`.
14. THE Function Mapper SHALL map `ArrayResize(a, n)` to `/* ArrayResize stub */`.
15. THE Function Mapper SHALL map `ArrayContains(a, v)` to `in_array($v, $a)`.
16. THE Function Mapper SHALL map `ArrayClear(a)` to `$a = []`.
17. THE Function Mapper SHALL map `ArraySwap(a, i, j)` to `/* ArraySwap stub */ [$a[$i-1], $a[$j-1]] = [$a[$j-1], $a[$i-1]]`.
18. THE Function Mapper SHALL map `ArrayAvg(a)` to `array_sum($a) / count($a)`.
19. THE Function Mapper SHALL map `ArraySum(a)` to `array_sum($a)`.
20. THE Function Mapper SHALL map `ArrayMin(a)` to `min($a)`.
21. THE Function Mapper SHALL map `ArrayMax(a)` to `max($a)`.
22. WHEN a built-in function name is not in the mapping table, THE Diagnostics System SHALL emit an `E003` diagnostic with the unmapped function name.

---

### Requirement 19: Built-in Function Mapping: String Functions

**User Story:** As a developer transpiling CFML code that uses built-in string functions, I want every CFML string function mapped to its PHP equivalent, so that string manipulation logic is correct in the PHP output.

#### Acceptance Criteria

1. THE Function Mapper SHALL map `Len(s)` to `strlen($s)`.
2. THE Function Mapper SHALL map `Left(s, n)` to `substr($s, 0, $n)`.
3. THE Function Mapper SHALL map `Right(s, n)` to `substr($s, -$n)`.
4. THE Function Mapper SHALL map `Mid(s, start, len)` to `substr($s, $start - 1, $len)`.
5. THE Function Mapper SHALL map `Trim(s)` to `trim($s)`.
6. THE Function Mapper SHALL map `LTrim(s)` to `ltrim($s)`.
7. THE Function Mapper SHALL map `RTrim(s)` to `rtrim($s)`.
8. THE Function Mapper SHALL map `UCase(s)` to `strtoupper($s)`.
9. THE Function Mapper SHALL map `LCase(s)` to `strtolower($s)`.
10. THE Function Mapper SHALL map `Find(sub, str, start)` to `strpos($str, $sub, $start - 1)`.
11. THE Function Mapper SHALL map `FindNoCase(sub, str, start)` to `stripos($str, $sub, $start - 1)`.
12. THE Function Mapper SHALL map `Replace(str, sub1, sub2, scope)` to `str_replace($sub1, $sub2, $str)`; WHEN `scope` is `ALL`, emit `str_replace`; WHEN `scope` is `ONE`, emit a `preg_replace` stub that replaces only the first occurrence.
13. THE Function Mapper SHALL map `ReplaceNoCase(str, sub1, sub2)` to `str_ireplace($sub1, $sub2, $str)`.
14. THE Function Mapper SHALL map `ReplaceList(str, list1, list2)` to `strtr($str, array_combine(explode(',', $list1), explode(',', $list2)))`.
15. THE Function Mapper SHALL map `REFind(pattern, str)` to `preg_match($pattern, $str)`.
16. THE Function Mapper SHALL map `REFindNoCase(pattern, str)` to `preg_match('/' . $pattern . '/i', $str)`.
17. THE Function Mapper SHALL map `REReplace(str, pattern, sub)` to `preg_replace($pattern, $sub, $str)`.
18. THE Function Mapper SHALL map `Reverse(s)` to `strrev($s)`.
19. THE Function Mapper SHALL map `RepeatString(s, n)` to `str_repeat($s, $n)`.
20. THE Function Mapper SHALL map `StripCR(s)` to `str_replace("\r", "", $s)`.
21. THE Function Mapper SHALL map `HTMLEditFormat(s)` to `htmlspecialchars($s)`.
22. THE Function Mapper SHALL map `HTMLCodeFormat(s)` to `'<pre>' . htmlspecialchars($s) . '</pre>'`.
23. THE Function Mapper SHALL map `URLEncodedFormat(s)` to `urlencode($s)`.
24. THE Function Mapper SHALL map `JSStringFormat(s)` to `addslashes($s) /* JSStringFormat stub */`.
25. THE Function Mapper SHALL map `NumberFormat(n, mask)` to `number_format($n) /* mask: $mask */`.
26. THE Function Mapper SHALL map `DollarFormat(n)` to `'$' . number_format($n, 2)`.
27. THE Function Mapper SHALL map `DecimalFormat(n)` to `number_format($n, 2)`.
28. THE Function Mapper SHALL map `FormatBaseN(n, base)` to `base_convert((string)$n, 10, $base)`.
29. THE Function Mapper SHALL map `InputBaseN(s, base)` to `base_convert($s, $base, 10)`.
30. THE Function Mapper SHALL map `Asc(s)` to `ord($s)`.
31. THE Function Mapper SHALL map `Chr(n)` to `chr($n)`.
32. THE Function Mapper SHALL map `Compare(s1, s2)` to `strcmp($s1, $s2)`.
33. THE Function Mapper SHALL map `CompareNoCase(s1, s2)` to `strcasecmp($s1, $s2)`.
34. THE Function Mapper SHALL map `ParagraphFormat(s)` to `nl2br($s)`.
35. THE Function Mapper SHALL map `Wrap(s, n)` to `wordwrap($s, $n)`.
36. THE Function Mapper SHALL map `ToString(v)` to `strval($v)`.
37. THE Function Mapper SHALL map `SpanExcluding(s, set)`, `SpanIncluding(s, set)`, and `GetToken(s, i, delim)` to `/* stub: $functionName */` with an `E003` diagnostic.

---

### Requirement 20: Built-in Function Mapping: Number, Date, List, Struct, and Type-Check Functions

**User Story:** As a developer transpiling CFML code that uses built-in numeric, date, list, struct, and type-checking functions, I want every such function mapped to its PHP equivalent, so that all business logic involving these functions is correctly represented in the output.

#### Acceptance Criteria

**Number functions:**
1. THE Function Mapper SHALL map `Abs(n)`→`abs($n)`, `Ceiling(n)`→`ceil($n)`, `Floor(n)`→`floor($n)`, `Round(n, places)`→`round($n, $places)`, `Int(n)`→`intval($n)`, `Fix(n)`→`intval($n)`, `Sqr(n)`→`sqrt($n)`, `Log(n)`→`log($n)`, `Log10(n)`→`log10($n)`, `Exp(n)`→`exp($n)`, `Max(a, b)`→`max($a, $b)`, `Min(a, b)`→`min($a, $b)`, `Pi()`→`M_PI`, `Rand(min, max)`→`rand($min, $max)`, `Randomize(seed)`→`srand($seed)`, `Val(s)`→`floatval($s)`, `Sin(n)`→`sin($n)`, `Cos(n)`→`cos($n)`, `Tan(n)`→`tan($n)`, `ATan(n)`→`atan($n)`.
2. THE Function Mapper SHALL map bitwise functions: `BitAnd(a,b)`→`$a & $b`, `BitOr(a,b)`→`$a | $b`, `BitXor(a,b)`→`$a ^ $b`, `BitNot(a)`→`~$a`, `BitShiftLeft(a,n)`→`$a << $n`, `BitShiftRight(a,n)`→`$a >> $n`.

**Date functions:**
3. THE Function Mapper SHALL map `Now()`→`new \DateTime()`, `Date()`→`date('Y-m-d')`, `Time()`→`date('H:i:s')`.
4. THE Function Mapper SHALL map `DateAdd(part, n, date)`→`/* DateAdd stub */ (clone $date)->modify("+$n $part")`, `DateDiff(part, d1, d2)`→`/* DateDiff stub */ $d1->diff($d2)`, `DateFormat(date, mask)`→`/* DateFormat stub */ $date->format($mask)`, `TimeFormat(date, mask)`→`/* TimeFormat stub */ $date->format($mask)`.
5. THE Function Mapper SHALL map `DatePart(part, date)`→`/* DatePart stub */`, `IsDate(s)`→`(bool)strtotime($s)`, `ParseDateTime(s)`→`new \DateTime($s)`, `CreateDate(y, m, d)`→`new \DateTime("$y-$m-$d")`.
6. THE Function Mapper SHALL map `Year(d)`→`(int)$d->format('Y')`, `Month(d)`→`(int)$d->format('m')`, `Day(d)`→`(int)$d->format('d')`, `Hour(d)`→`(int)$d->format('H')`, `Minute(d)`→`(int)$d->format('i')`, `Second(d)`→`(int)$d->format('s')`.
7. THE Function Mapper SHALL map `DayOfWeek(d)`, `DayOfYear(d)`, `WeekOfYear(d)`, and `GetTimeZoneInfo()` to `/* stub: $functionName */` with an `E003` diagnostic.

**List functions:**
8. THE Function Mapper SHALL map `ListAppend(list, val, delim)`→`implode($delim, array_merge(explode($delim, $list), [$val]))`.
9. THE Function Mapper SHALL map `ListLen(list, delim)`→`count(explode($delim, $list))`.
10. THE Function Mapper SHALL map `ListGetAt(list, i, delim)`→`explode($delim, $list)[$i - 1]`.
11. THE Function Mapper SHALL map `ListToArray(list, delim)`→`explode($delim, $list)`.
12. THE Function Mapper SHALL map `ArrayToList(a, delim)`→`implode($delim, $a)`.
13. THE Function Mapper SHALL map `ListFirst(list, delim)`→`explode($delim, $list)[0]`.
14. THE Function Mapper SHALL map `ListLast(list, delim)`→`end(explode($delim, $list))`.
15. THE Function Mapper SHALL map `ListRest(list, delim)`→`implode($delim, array_slice(explode($delim, $list), 1))`.
16. THE Function Mapper SHALL map `ListFind(list, val, delim)`→`array_search($val, explode($delim, $list))`.
17. THE Function Mapper SHALL map `ListRemoveDuplicates(list, delim)`→`implode($delim, array_unique(explode($delim, $list)))`.
18. THE Function Mapper SHALL map `ListChangeDelims(list, newdelim, delim)`→`str_replace($delim, $newdelim, $list)`.
19. THE Function Mapper SHALL map `ListPrepend`, `ListSetAt`, `ListDeleteAt`, `ListFindNoCase`, `ListContains`, `ListSort`, `ListValueCount` to `/* stub: $functionName */` with an `E003` diagnostic.

**Struct functions:**
20. THE Function Mapper SHALL map `StructNew()`→`[]`, `StructInsert(s, k, v)`→`$s[$k] = $v`, `StructDelete(s, k)`→`unset($s[$k])`, `StructKeyExists(s, k)`→`isset($s[$k])`, `StructFind(s, k)`→`$s[$k]`, `StructKeyList(s)`→`implode(',', array_keys($s))`, `StructKeyArray(s)`→`array_keys($s)`, `StructCount(s)`→`count($s)`, `StructCopy(s)`→`$s /* shallow copy */`, `Duplicate(v)`→`unserialize(serialize($v)) /* deep copy */`, `StructUpdate(s, k, v)`→`$s[$k] = $v`, `StructAppend(s1, s2)`→`array_merge($s1, $s2)`, `StructIsEmpty(s)`→`empty($s)`.
21. THE Function Mapper SHALL map `StructFindKey(s, key)` and `StructFindValue(s, val)` to `/* stub: $functionName */` with an `E003` diagnostic.

**Type-check functions:**
22. THE Function Mapper SHALL map `IsArray(v)`→`is_array($v)`, `IsStruct(v)`→`is_array($v)`, `IsNumeric(v)`→`is_numeric($v)`, `IsBoolean(v)`→`is_bool($v) /* stub: CF bool includes "yes"/"no" */`, `IsNull(v)`→`is_null($v)`, `IsObject(v)`→`is_object($v)`, `IsCustomFunction(v)`→`is_callable($v)`, `TypeOf(v)`→`gettype($v)`, `IsInstanceOf(obj, type)`→`$obj instanceof $type`.
23. THE Function Mapper SHALL map `IsSimpleValue(v)`, `IsDefined(name)`, `IsQuery(v)` to `/* stub: $functionName */` with an `E003` diagnostic.

---

### Requirement 21: Diagnostics System

**User Story:** As a developer using the transpiler, I want structured diagnostics with defined error codes emitted in both text and JSON formats, so that I can programmatically process errors and understand exactly what failed and where.

#### Acceptance Criteria

1. THE Diagnostics System SHALL be implemented in `src/diagnostics.rs`.
2. THE Diagnostics System SHALL define the following error codes and associated messages:
   - `E001` — Parse error: unexpected token or unclosed construct.
   - `E002` — Unsupported tag: CF tag is recognised but has no PHP codegen mapping.
   - `E003` — Unmapped built-in: CF built-in function name has no entry in the function mapping table.
   - `E004` — Unknown scope variable: variable access uses an unrecognised scope prefix.
   - `E005` — Missing required cfargument: a required argument has no corresponding value at a call site (where statically detectable).
   - `E006` — SQL injection risk: a `<cfquery>` body contains no `<cfqueryparam>` tags.
3. THE Diagnostics System SHALL define the following warning codes and associated messages:
   - `W001` — Lossy type coercion: a CF string-to-integer or similar implicit coercion was detected.
   - `W002` — Dynamic include path: a `<cfinclude template="...">` or `include` statement uses a variable path.
   - `W003` — cflock no-op: `<cflock>` has no direct PHP equivalent; advisory comment was emitted.
   - `W004` — Deprecated or unknown scope: a CF scope variable could not be fully resolved.
4. THE Diagnostics System SHALL define the following info codes:
   - `I001` — Source map generated: a `.php.map` file was written.
   - `I002` — CFC transpiled: a `.cfc` component was transpiled to a PHP class file.
5. WHEN `--format text` is active, THE Diagnostics System SHALL emit each diagnostic as: `[SEVERITY] file:line:col (CODE): message`.
6. WHEN `--format json` is active, THE Diagnostics System SHALL emit diagnostics as a JSON array where each element is an object with fields: `severity: "error"|"warning"|"info"`, `file: String`, `line: u32`, `col: u32`, `code: String`, `message: String`.
7. THE Diagnostics System SHALL emit a summary line after all diagnostics: `N error(s), M warning(s), K info(s)`.
8. THE Diagnostics System SHALL collect all diagnostics during a run and emit them together at the end, not interleaved with PHP output.
9. THE Diagnostics System SHALL accept a `DiagnosticSink` trait implemented by both a text writer and a JSON writer, so that output format is determined at runtime by the `--format` flag.

---

### Requirement 22: Source Maps

**User Story:** As a developer debugging transpiled PHP, I want a source map file that links every line of PHP output back to the originating line and column in the CFML source, so that I can trace PHP errors back to the original CFML.

#### Acceptance Criteria

1. THE Source Map Generator SHALL be implemented in `src/sourcemap.rs`.
2. WHEN `--source-map` is passed, THE Source Map Generator SHALL write a file named `{inputname}.php.map` in the same directory as the output `.php` file.
3. THE Source Map Generator SHALL write the `.php.map` file as a JSON object with the following structure:
   ```json
   {
     "version": 1,
     "sourceFile": "path/to/input.cfm",
     "mappings": [
       { "phpLine": 1, "cfmFile": "path/to/input.cfm", "cfmLine": 10, "cfmCol": 1 },
       { "phpLine": 2, "cfmFile": null, "cfmLine": null, "cfmCol": null }
     ]
   }
   ```
4. EVERY mapping entry SHALL contain `phpLine: u32` (1-indexed), `cfmFile: Option<String>`, `cfmLine: Option<u32>`, `cfmCol: Option<u32>`.
5. WHEN a PHP output line is a synthetic line (e.g., `<?php`, blank separator lines emitted by the code generator with no corresponding CFML source), THE Source Map Generator SHALL set `cfmFile`, `cfmLine`, and `cfmCol` to `null` for that entry.
6. WHEN a PHP output line corresponds to a CFML source construct, THE Source Map Generator SHALL set `cfmLine` and `cfmCol` to the `start_line` and `start_col` values from the `SourceLocation` of the originating AST node.
7. THE Source Map Generator SHALL produce exactly one mapping entry per line of PHP output.
8. THE Codegen SHALL pass each emitted PHP line's originating `SourceLocation` to the Source Map Generator as it emits output.
9. WHEN `--source-map` is not passed, THE Source Map Generator SHALL not write any `.php.map` file and SHALL not accumulate mapping data.
10. THE Diagnostics System SHALL emit an `I001` diagnostic after each `.php.map` file is successfully written.

---

### Requirement 23: Error Recovery Strategy

**User Story:** As a developer running the transpiler on a large legacy CFML codebase, I want the transpiler to continue processing after encountering parse errors or unsupported constructs so that it produces maximum useful output even from imperfect source files.

#### Acceptance Criteria

1. THE Parser SHALL implement error recovery at the tag level: WHEN an unexpected token is encountered inside a CF tag, THE Parser SHALL skip tokens until it reaches the next `>` character or CF tag boundary, emit an `E001` diagnostic, and produce an `ErrorNode { message, raw }` AST node containing the skipped text.
2. THE Parser SHALL implement error recovery at the statement level in CFScript: WHEN an unexpected token is encountered inside a statement, THE Parser SHALL skip tokens until it reaches the next `;` or `}` boundary, emit an `E001` diagnostic, and produce an `ErrorNode`.
3. THE Codegen SHALL emit `/* ERROR: {message} */` as a PHP comment in place of any `ErrorNode` or `UnsupportedTag` AST node and continue processing subsequent nodes.
4. THE Codegen SHALL emit `/* UNSUPPORTED TAG: <cf_tagname> */ ` for any `UnsupportedTag` node and emit an `E002` diagnostic.
5. WHEN `--strict` is set, THE CLI SHALL collect all `E001`, `E002`, `E003`, and `W001`–`W004` diagnostics, emit them all, and exit with code 1 after completing the full run.
6. WHEN `--strict` is NOT set, THE CLI SHALL emit all diagnostics and exit with code 0 if the output file was successfully written, or code 2 if the parse phase produced zero AST nodes.
7. WHEN the parse phase produces zero AST nodes from a non-empty input file, THE CLI SHALL emit an `E001` diagnostic with the message "File produced no AST nodes — output is empty" and exit with code 2.

---

### Requirement 24: Integration Test Fixture Corpus

**User Story:** As a contributor to the transpiler, I want a corpus of golden file pairs under `tests/fixtures/` covering all major CFML constructs, so that every regression in codegen output is detected automatically by running the test suite.

#### Acceptance Criteria

1. THE `tests/fixtures/` Directory SHALL exist and SHALL contain the following input/expected output pairs, each verified by running `cf2php --input <input> --output <actual>` and byte-comparing `<actual>` against the golden file:
   - `hello_world.cfm` → `hello_world.php` (basic `<cfoutput>` with literal text and one `#variable#` interpolation)
   - `variables_and_scopes.cfm` → `variables_and_scopes.php` (every scope from Requirement 17: `variables`, `url`, `form`, `session`, `application`, `request`, `server`, `cookie`, `cgi`, `this`)
   - `cfif_cfelseif.cfm` → `cfif_cfelseif.php` (nested `<cfif>`, `<cfelseif>`, `<cfelse>`)
   - `cfloop_all_variants.cfm` → `cfloop_all_variants.php` (`index`, `list`, `array`, `query`, `condition` loops; `<cfbreak>`; `<cfcontinue>`)
   - `cffunction_cfargument.cfm` → `cffunction_cfargument.php` (function with required and optional arguments, all four access modifiers, `<cfreturn>`)
   - `cfcomponent_basic.cfc` → `cfcomponent_basic.php` (component with properties and methods, no inheritance)
   - `cfcomponent_extends.cfc` → `cfcomponent_extends.php` (component with `extends` and `implements`)
   - `cfquery_cfqueryparam.cfm` → `cfquery_cfqueryparam.php` (SELECT with multiple `<cfqueryparam>` tags covering CF_SQL_INTEGER, CF_SQL_VARCHAR, CF_SQL_BIT)
   - `cftry_cfcatch_cffinally.cfm` → `cftry_cfcatch_cffinally.php` (`<cftry>` with `Application`, `Database`, and `Any` catch types plus `<cffinally>`)
   - `cfinclude.cfm` → `cfinclude.php` (static and dynamic `<cfinclude template>`)
   - `cffile_all_actions.cfm` → `cffile_all_actions.php` (all seven `<cffile>` actions: read, write, append, delete, move, copy, upload)
   - `cfhttp_post.cfm` → `cfhttp_post.php` (`<cfhttp method="POST">` with `url`, `formfield`, `header`, and `cookie` `<cfhttpparam>` children)
   - `cfmail_basic.cfm` → `cfmail_basic.php` (`<cfmail>` with a `<cfmailparam>` header and a `<cfmailparam>` file attachment)
   - `builtin_array_functions.cfm` → `builtin_array_functions.php` (every array function from Requirement 18)
   - `builtin_string_functions.cfm` → `builtin_string_functions.php` (every string function from Requirement 19)
   - `builtin_struct_functions.cfm` → `builtin_struct_functions.php` (every struct function from Requirement 20)
   - `cfscript_full.cfm` → `cfscript_full.php` (a `<cfscript>` block exercising every CFScript statement from Requirement 15)
   - `mixed_tag_and_script.cfm` → `mixed_tag_and_script.php` (interleaved HTML, CF tags, and `<cfscript>` blocks in a single file)
   - `unsupported_tags.cfm` → `unsupported_tags.php` (file containing CF tags with no codegen mapping, verifying that `/* UNSUPPORTED TAG: ... */` comments appear in output)
   - `error_recovery.cfm` → `error_recovery.php` (intentionally malformed CFML with an unclosed tag, verifying that `/* ERROR: ... */` comments appear and partial output is produced)
2. THE Integration Test Runner SHALL be a Rust test in `tests/integration_tests.rs` that iterates over every fixture pair, invokes `cf2php` as a subprocess with `--input` and `--output`, reads the actual output, reads the golden file, and asserts byte equality.
3. WHEN a golden file does not exist for a fixture input, THE Integration Test Runner SHALL fail with a message identifying the missing golden file.
4. THE `tests/fixtures/` Directory SHALL contain the actual `.cfm` / `.cfc` source files and the corresponding expected `.php` files checked into the repository.

---

### Requirement 25: Property-Based Tests

**User Story:** As a contributor to the transpiler, I want property-based tests in `tests/properties/` that verify determinism, round-trip correctness, and mapping stability, so that random inputs continuously probe invariants that unit tests cannot exhaustively cover.

#### Acceptance Criteria

1. THE `tests/properties/` Directory SHALL contain property-based tests implemented using the `proptest` crate.
2. THE Property Test Suite SHALL include an **AST round-trip test**: generate a random `Expression` AST node using `proptest::arbitrary::Arbitrary` derived on the `Expression` enum, serialize it to a JSON string using `serde_json`, deserialize it back to an `Expression`, serialize again to JSON, and assert that both JSON strings are byte-for-byte identical.
3. THE Property Test Suite SHALL include a **scope mapping determinism test**: for each scope name in the set `{variables, arguments, local, url, form, session, application, request, server, cookie, cgi, client, this}` and an arbitrary variable name string, assert that two successive calls to `map_scope(scope, name)` return structurally identical `PhpExpression` values.
4. THE Property Test Suite SHALL include a **function mapping determinism test**: for each built-in function name in the mapping tables of Requirements 18, 19, and 20 and an arbitrary argument list, assert that two successive calls to `map_function(name, args)` produce byte-for-byte identical PHP expression strings.
5. THE Property Test Suite SHALL include a **diagnostic stability test**: generate a random valid CFML expression string, run the full parse-codegen pipeline twice on the same string, and assert that both runs produce diagnostics with identical codes and identical source locations.
6. THE Property Test Suite SHALL include an **output idempotency test**: take any fixture file from `tests/fixtures/`, run `cf2php` on it twice, and assert that both output files are byte-for-byte identical.
7. THE `proptest` test runner SHALL be configured with a minimum of 256 cases per property.
8. THE `Arbitrary` trait SHALL be derived or manually implemented for `Expression`, `Statement`, `LoopKind`, `BinaryOperator`, and `UnaryOperator` in a `src/ast/arbitrary.rs` module gated behind `#[cfg(test)]`.
