# Implementation Tasks

## Task 1: Cargo Workspace Scaffold
Set up the Cargo workspace with two crates (`cf2php` binary, `cf2php-core` library), `build.rs`, and all `Cargo.toml` dependency declarations.

- [ ] 1.1 Create workspace `Cargo.toml` at repo root
- [ ] 1.2 Create `cf2php/Cargo.toml` (binary crate, depends on `cf2php-core`)
- [ ] 1.3 Create `cf2php-core/Cargo.toml` (library crate, all dependencies)
- [ ] 1.4 Create `cf2php/src/main.rs` stub
- [ ] 1.5 Create `cf2php-core/src/lib.rs` stub with public API signatures
- [ ] 1.6 Create `build.rs` that runs pest_generator on `cfml.pest`
- [ ] 1.7 Verify `cargo build` compiles cleanly

## Task 2: Error & Options Types
Define `TranspileError`, `Options`, `DiagnosticFormat`, and `PhpVersion` types.

- [ ] 2.1 Create `cf2php-core/src/error.rs` with `TranspileError` using `thiserror`
- [ ] 2.2 Create `cf2php-core/src/cli.rs` with `Options`, `DiagnosticFormat`, `PhpVersion` structs and the `clap` `Args` struct

## Task 3: AST Node Definitions
Define all AST enums and structs in `cf2php-core/src/ast/nodes.rs` with serde derives.

- [ ] 3.1 Create `cf2php-core/src/ast/mod.rs`
- [ ] 3.2 Define `SourceLocation` struct
- [ ] 3.3 Define `Expression` enum (all variants from design doc)
- [ ] 3.4 Define `PathSegment`, `InterpolatedPart`, `Argument`, `BinaryOperator`, `UnaryOperator`
- [ ] 3.5 Define `LoopKind` enum (Index, List, Array, Query, Condition)
- [ ] 3.6 Define `Statement` enum (all variants from design doc)
- [ ] 3.7 Define supporting structs: `ArgumentDecl`, `PropertyDecl`, `ElseIf`, `CatchClause`, `QueryBodyNode`, `QueryParamNode`, `HttpParamNode`, `MailParamNode`
- [ ] 3.8 Define `Document` and `TemplateNode` enums
- [ ] 3.9 Define `AccessModifier`, `TransactionAction`, `FileAction`, `DirectoryAction` enums
- [ ] 3.10 Create `cf2php-core/src/ast/visitor.rs` with `Visitor` trait

## Task 4: Diagnostics System
Implement `DiagnosticCollector`, `Diagnostic`, `Severity`, all error codes, and text/JSON rendering.

- [ ] 4.1 Create `cf2php-core/src/diagnostics.rs`
- [ ] 4.2 Define `Severity`, `Diagnostic`, `DiagnosticCollector`
- [ ] 4.3 Implement `error()`, `warning()`, `info()` methods
- [ ] 4.4 Implement `render_text()` — format: `[SEVERITY] file:line:col (CODE): message`
- [ ] 4.5 Implement `render_json()` — JSON array of diagnostic objects
- [ ] 4.6 Implement `exit_code(strict: bool) -> i32`

## Task 5: Source Map
Implement `SourceMapBuilder`, `SourceMapEntry`, and `SourceMap` with JSON serialization.

- [ ] 5.1 Create `cf2php-core/src/sourcemap.rs`
- [ ] 5.2 Define `SourceMapEntry`, `SourceMap`, `SourceMapBuilder` structs
- [ ] 5.3 Implement `SourceMapBuilder::record()` and `build()`
- [ ] 5.4 Implement JSON serialization via serde

## Task 6: PhpWriter
Implement the buffered PHP emitter with indentation tracking and source-map integration.

- [ ] 6.1 Create `cf2php-core/src/codegen/php_writer.rs`
- [ ] 6.2 Implement `PhpWriter::new()`, `writeln()`, `write()`, `indent()`, `dedent()`, `finish()`
- [ ] 6.3 Ensure `writeln` records source map entries when enabled
- [ ] 6.4 Ensure synthetic lines (no loc) get `cfm_line: None` in source map

## Task 7: Scope & Function Mappers
Implement the CF scope → PHP superglobal mapping and the CF built-in → PHP function mapping table.

- [ ] 7.1 Create `cf2php-core/src/codegen/scope_map.rs` with `map_scope()`
- [ ] 7.2 Implement all 13 CF scope mappings from design doc
- [ ] 7.3 Create `cf2php-core/src/codegen/fn_map.rs` with the `phf::Map`
- [ ] 7.4 Implement array function mappings (21 functions, Requirement 18)
- [ ] 7.5 Implement string function mappings (37 functions, Requirement 19)
- [ ] 7.6 Implement number, date, list, struct, type-check function mappings (~60 functions, Requirement 20)
- [ ] 7.7 Implement unmapped function fallback: emit `/* UNMAPPED: FnName(...) */` + E003 diagnostic

## Task 8: PEG Grammar — Foundation
Write the first sections of `cfml.pest`: whitespace, document structure, HTML/interpolation, attribute grammar.

- [ ] 8.1 Create `cf2php-core/cfml.pest`
- [ ] 8.2 Write Section 1: WHITESPACE, line_comment, block_comment, COMMENT
- [ ] 8.3 Write Section 2: document, template_document, component_document, template_node
- [ ] 8.4 Write Section 3: html_literal, interpolated_text, interpolation, html_chars
- [ ] 8.5 Write Section 4: attribute_list, attribute, attr_value_dq, attr_value_sq, attr_value_hash, attr_value_interp
- [ ] 8.6 Write Section 8: literal rules, identifier, scoped_name
- [ ] 8.7 Verify `build.rs` compiles the partial grammar without errors

## Task 9: PEG Grammar — Expression Grammar
Write the 11-level operator precedence expression rules.

- [ ] 9.1 Write all 11 `expr_*` precedence level rules
- [ ] 9.2 Write `postfix_op`, `subscript`, `method_call`, `field_access`
- [ ] 9.3 Write `expr_primary`, `function_call`, `named_arg`, `new_expression`, `arg_list`
- [ ] 9.4 Write `compare_op` rule covering all CF comparison operators
- [ ] 9.5 Verify grammar compiles and parses simple expressions

## Task 10: PEG Grammar — CF Tag Rules
Write all CF tag rules (Sections 5) for every tag category.

- [ ] 10.1 Output & variable tags: `cf_output`, `cf_set`, `cf_param`
- [ ] 10.2 Control flow tags: `cf_if`, `cf_elseif`, `cf_else`
- [ ] 10.3 Loop tags: `cf_loop`, `cf_break`, `cf_continue`
- [ ] 10.4 Function/component tags: `cf_function`, `cf_argument`, `cf_return`, `cf_component`, `cf_property`
- [ ] 10.5 Exception tags: `cf_try`, `cf_catch`, `cf_finally`, `cf_throw`
- [ ] 10.6 Include/invocation tags: `cf_include`, `cf_module`, `cf_invoke`, `cf_invokeargument`
- [ ] 10.7 Database tags: `cf_query`, `cf_queryparam`, `cf_transaction`
- [ ] 10.8 Scope/application tags: `cf_lock`, `cf_application`
- [ ] 10.9 HTTP/redirect tags: `cf_http`, `cf_httpparam`, `cf_location`
- [ ] 10.10 File/directory tags: `cf_file`, `cf_directory`
- [ ] 10.11 Email tags: `cf_mail`, `cf_mailparam`
- [ ] 10.12 Utility/response tags: `cf_abort`, `cf_dump`, `cf_log`, `cf_flush`, `cf_header`, `cf_cookie`, `cf_content`

## Task 11: PEG Grammar — CFScript Rules
Write Section 6: `cfscript_block`, `script_statement_list`, and all `stmt_*` rules.

- [ ] 11.1 Write `cfscript_block`, `script_statement_list`, `script_statement`
- [ ] 11.2 Write `stmt_set`, `stmt_var`
- [ ] 11.3 Write `stmt_if`, `stmt_for_index`, `stmt_for_in`, `stmt_while`, `stmt_do_while`
- [ ] 11.4 Write `stmt_switch`, `stmt_return`, `stmt_break`, `stmt_continue`
- [ ] 11.5 Write `stmt_try`, `stmt_throw`
- [ ] 11.6 Write `stmt_function_decl`, `stmt_component_decl`, `stmt_property`, `stmt_param`
- [ ] 11.7 Write `stmt_include`, `stmt_abort`
- [ ] 11.8 Verify grammar compiles and parses CFScript snippets

## Task 12: Expression Parser (CST → AST)
Implement `expr_parser.rs` to lower Pest expression rules to `Expression` AST nodes, including the left-fold for postfix chains.

- [ ] 12.1 Create `cf2php-core/src/parser/expr_parser.rs`
- [ ] 12.2 Implement literal lowering (string, number, bool, null)
- [ ] 12.3 Implement variable lowering (scope, name, path segments)
- [ ] 12.4 Implement binary operator lowering for all 11 precedence levels
- [ ] 12.5 Implement unary operator lowering
- [ ] 12.6 Implement postfix left-fold: `a.b.c` → `FieldAccess(FieldAccess(a,b),c)`
- [ ] 12.7 Implement function call and named argument lowering
- [ ] 12.8 Implement `new` expression lowering
- [ ] 12.9 Implement array and struct literal lowering
- [ ] 12.10 Implement interpolated string lowering

## Task 13: Tag Parser (CST → AST)
Implement `tag_parser.rs` to lower CF tag Pest nodes to `Statement` AST nodes.

- [ ] 13.1 Create `cf2php-core/src/parser/tag_parser.rs`
- [ ] 13.2 Implement output/variable tag lowering: `cf_output`, `cf_set`, `cf_param`
- [ ] 13.3 Implement control flow tag lowering: `cf_if`, `cf_elseif`, `cf_else`
- [ ] 13.4 Implement loop tag lowering: all 5 `cf_loop` variants, `cf_break`, `cf_continue`
- [ ] 13.5 Implement function/component tag lowering: `cf_function`, `cf_argument`, `cf_return`, `cf_component`, `cf_property`
- [ ] 13.6 Implement exception tag lowering: `cf_try`, `cf_catch`, `cf_finally`, `cf_throw`
- [ ] 13.7 Implement include/invocation tag lowering: `cf_include`, `cf_module`, `cf_invoke`, `cf_invokeargument`
- [ ] 13.8 Implement database tag lowering: `cf_query`, `cf_queryparam`, `cf_transaction`
- [ ] 13.9 Implement HTTP/redirect tag lowering: `cf_http`, `cf_httpparam`, `cf_location`
- [ ] 13.10 Implement file/directory tag lowering: `cf_file`, `cf_directory`
- [ ] 13.11 Implement email tag lowering: `cf_mail`, `cf_mailparam`
- [ ] 13.12 Implement utility tag lowering: `cf_abort`, `cf_dump`, `cf_log`, `cf_flush`, `cf_header`, `cf_cookie`, `cf_content`
- [ ] 13.13 Implement scope/application tag lowering: `cf_lock`, `cf_application`
- [ ] 13.14 Implement `UnsupportedTag` and `ErrorNode` fallback for unrecognised tags

## Task 14: Script Parser (CST → AST)
Implement `script_parser.rs` to lower CFScript Pest nodes to `Statement` AST nodes.

- [ ] 14.1 Create `cf2php-core/src/parser/script_parser.rs`
- [ ] 14.2 Implement assignment and var declaration lowering
- [ ] 14.3 Implement control flow lowering: if/else, for, while, do/while, switch
- [ ] 14.4 Implement loop control: break, continue, return
- [ ] 14.5 Implement try/catch/finally/throw lowering
- [ ] 14.6 Implement function and component declaration lowering
- [ ] 14.7 Implement property declaration, param, include, abort lowering

## Task 15: Parser Orchestration & Validation
Wire up `parser/mod.rs` to run Pest, call tag/script/expr parsers, run the validation pass, and collect diagnostics.

- [ ] 15.1 Create `cf2php-core/src/parser/mod.rs`
- [ ] 15.2 Implement Phase 1: call `CfmlParser::parse()`, convert pest errors to E001 diagnostics
- [ ] 15.3 Implement Phase 2: dispatch Pairs to tag_parser / script_parser / expr_parser
- [ ] 15.4 Implement Phase 3 validation: unclosed tags (E001), cfquery without cfqueryparam (E006), cffunction missing cfreturn (W001)
- [ ] 15.5 Implement per-file error isolation: one bad file must not abort processing of others

## Task 16: Code Generator — Expression Emitter
Implement `expr_gen.rs` to convert `Expression` AST nodes to PHP expression strings.

- [ ] 16.1 Create `cf2php-core/src/codegen/expr_gen.rs`
- [ ] 16.2 Emit literals (string, number, bool, null)
- [ ] 16.3 Emit variables using `scope_map::map_scope()`
- [ ] 16.4 Emit binary operators with correct PHP operator strings
- [ ] 16.5 Emit unary operators
- [ ] 16.6 Emit function calls, routing through `fn_map`
- [ ] 16.7 Emit method calls, field access, subscript
- [ ] 16.8 Emit array literals `[]`, struct literals `[]` (PHP associative arrays)
- [ ] 16.9 Emit ternary expressions
- [ ] 16.10 Emit interpolated strings

## Task 17: Code Generator — Tag Statements
Implement `tag_gen.rs` to emit PHP for every tag-origin `Statement` variant.

- [ ] 17.1 Create `cf2php-core/src/codegen/tag_gen.rs`
- [ ] 17.2 Emit `Set` → `$target = $value;`
- [ ] 17.3 Emit `Param` → `isset` guard or `throw` for required params
- [ ] 17.4 Emit `Output` → `echo` statements
- [ ] 17.5 Emit `If` → `if/elseif/else` blocks
- [ ] 17.6 Emit all 5 `Loop` variants → correct PHP loop constructs
- [ ] 17.7 Emit `FunctionDecl` → PHP function/method signature + body
- [ ] 17.8 Emit `ComponentDecl` → PHP class with extends/implements
- [ ] 17.9 Emit `Try/Throw` → PHP try/catch/finally/throw with exception class mapping
- [ ] 17.10 Emit `Query` → PDO prepare/execute/fetchAll
- [ ] 17.11 Emit `Include` → `require_once`
- [ ] 17.12 Emit `Http` → `curl_init` chain
- [ ] 17.13 Emit `File` → all 7 `cffile` action mappings
- [ ] 17.14 Emit `Directory` → all 4 `cfdirectory` action mappings
- [ ] 17.15 Emit `Mail` → `mail()` or PHPMailer stub comment
- [ ] 17.16 Emit `Location` → `header('Location:...')` + `exit`
- [ ] 17.17 Emit `Abort` → `http_response_code()` + `exit`
- [ ] 17.18 Emit `Dump` → `echo '<pre>'; var_dump(); echo '</pre>';`
- [ ] 17.19 Emit `Log` → `error_log()`
- [ ] 17.20 Emit `Header`, `Cookie`, `Content`, `Flush` → PHP header/setcookie/ob_flush equivalents
- [ ] 17.21 Emit `Lock` → advisory comment block + W003 diagnostic
- [ ] 17.22 Emit `Application` → `session_start()` + `define()` constants
- [ ] 17.23 Emit `Transaction` → PDO begin/commit/rollBack
- [ ] 17.24 Emit `UnsupportedTag` and `ErrorNode` → `/* ERROR|UNSUPPORTED: ... */` comments

## Task 18: Code Generator — Script Statements
Implement `script_gen.rs` to emit PHP for CFScript-origin `Statement` variants (reuses tag_gen where the PHP output is identical).

- [ ] 18.1 Create `cf2php-core/src/codegen/script_gen.rs`
- [ ] 18.2 Emit CFScript-origin Set, Param, If, Loop, Return, Break, Continue (delegate to tag_gen where identical)
- [ ] 18.3 Emit CFScript-origin FunctionDecl, ComponentDecl, PropertyDecl
- [ ] 18.4 Emit CFScript-origin Try, Throw, Include, Abort

## Task 19: Codegen Orchestration
Wire up `codegen/mod.rs` as the top-level visitor that opens the `<?php` header, delegates to tag_gen/script_gen/expr_gen, and finalises via `PhpWriter::finish()`.

- [ ] 19.1 Create `cf2php-core/src/codegen/mod.rs`
- [ ] 19.2 Implement `generate(doc: &Document, opts: &Options, diag: &mut DiagnosticCollector) -> (String, Option<SourceMap>)`
- [ ] 19.3 Emit `<?php` header as synthetic line (no source location)
- [ ] 19.4 Dispatch each `TemplateNode` to the correct sub-generator
- [ ] 19.5 Emit `cf_exceptions.php` stub file when `cftry`/`cfthrow` nodes are present

## Task 20: Public API & CLI
Wire up `lib.rs` (`transpile_str`, `transpile_file`, `transpile_dir`) and `main.rs` with clap, exit codes, and diagnostic output.

- [ ] 20.1 Implement `transpile_str()` in `lib.rs`
- [ ] 20.2 Implement `transpile_file()` in `lib.rs`
- [ ] 20.3 Implement `transpile_dir()` in `lib.rs` with glob/recursive discovery
- [ ] 20.4 Implement `main.rs`: parse clap args, call lib, print diagnostics, exit with correct code
- [ ] 20.5 Verify `cargo build --release` produces a working binary

## Task 21: Integration Test Fixtures — Core Set
Create the first 10 golden `.cfm`/`.cfc` → `.php` fixture pairs and wire up the test runner.

- [ ] 21.1 Set up `tests/integration_tests.rs` with the `fixture_test!` macro
- [ ] 21.2 `hello_world.cfm` → `hello_world.php`
- [ ] 21.3 `variables_and_scopes.cfm` → `variables_and_scopes.php`
- [ ] 21.4 `cfif_cfelseif.cfm` → `cfif_cfelseif.php`
- [ ] 21.5 `cfloop_all_variants.cfm` → `cfloop_all_variants.php`
- [ ] 21.6 `cffunction_cfargument.cfm` → `cffunction_cfargument.php`
- [ ] 21.7 `cfcomponent_basic.cfc` → `cfcomponent_basic.php`
- [ ] 21.8 `cfcomponent_extends.cfc` → `cfcomponent_extends.php`
- [ ] 21.9 `cfquery_cfqueryparam.cfm` → `cfquery_cfqueryparam.php`
- [ ] 21.10 `cftry_cfcatch_cffinally.cfm` → `cftry_cfcatch_cffinally.php`

## Task 22: Integration Test Fixtures — Extended Set
Create the remaining 10 golden fixture pairs.

- [ ] 22.1 `cfinclude.cfm` → `cfinclude.php`
- [ ] 22.2 `cffile_all_actions.cfm` → `cffile_all_actions.php`
- [ ] 22.3 `cfhttp_post.cfm` → `cfhttp_post.php`
- [ ] 22.4 `cfmail_basic.cfm` → `cfmail_basic.php`
- [ ] 22.5 `builtin_array_functions.cfm` → `builtin_array_functions.php`
- [ ] 22.6 `builtin_string_functions.cfm` → `builtin_string_functions.php`
- [ ] 22.7 `builtin_struct_functions.cfm` → `builtin_struct_functions.php`
- [ ] 22.8 `cfscript_full.cfm` → `cfscript_full.php`
- [ ] 22.9 `mixed_tag_and_script.cfm` → `mixed_tag_and_script.php`
- [ ] 22.10 `unsupported_tags.cfm` → `unsupported_tags.php`

## Task 23: Property-Based Tests
Implement the 5 proptest property suites.

- [ ] 23.1 Create `ast/arbitrary.rs` with `Arbitrary` impls for AST types
- [ ] 23.2 `tests/properties/ast_roundtrip.rs` — AST JSON round-trip identity
- [ ] 23.3 `tests/properties/scope_determinism.rs` — scope mapping determinism
- [ ] 23.4 `tests/properties/fn_determinism.rs` — function mapping determinism
- [ ] 23.5 `tests/properties/output_idempotency.rs` — transpile_str idempotency
- [ ] 23.6 `tests/properties/no_panic.rs` — parser never panics on arbitrary input
