# Requirements Document

## Introduction

The ColdFusion-to-PHP Transpiler is a command-line tool written in Rust that converts legacy ColdFusion Markup Language (CFML) source files — both tag-based `.cfm` files and component-based `.cfc` files — into semantically equivalent PHP source files. The tool uses a PEG grammar (via the Pest crate) to parse CFML into an Abstract Syntax Tree (AST), then walks the AST to emit PHP code. The goal is to allow teams running legacy ColdFusion applications to migrate to modern PHP stacks without manual rewrites.

---

## Glossary

- **Transpiler**: The top-level Rust binary that orchestrates parsing, AST construction, and PHP code generation.
- **Parser**: The Pest-based PEG grammar component responsible for turning raw CFML source text into a parse tree.
- **AST**: Abstract Syntax Tree — the language-neutral intermediate representation built from the parse tree.
- **AST Builder**: The Rust module that converts a Pest parse tree into AST nodes.
- **Code Generator**: The Rust module that walks the AST and emits PHP source text.
- **Pretty Printer**: The module that formats emitted PHP source text with consistent indentation and line breaks.
- **CFML**: ColdFusion Markup Language — umbrella term covering both tag-based syntax (`.cfm`) and script-based syntax (`.cfc` or `<cfscript>` blocks).
- **Tag-based syntax**: CFML written as XML-like tags, e.g. `<cfset>`, `<cfif>`, `<cfloop>`.
- **Script-based syntax**: CFML written inside `<cfscript>` blocks or `.cfc` files using a JavaScript-like syntax.
- **CFC**: ColdFusion Component — an object-oriented CFML file (`.cfc`) analogous to a PHP class.
- **CFM**: A ColdFusion page file (`.cfm`) that mixes HTML and CFML tags.
- **Diagnostic**: A structured error or warning message produced during parsing or transpilation, containing a severity level, human-readable description, and source location (file, line, column).
- **Source Map**: A file that records the mapping from each output PHP line/column back to the originating CFML line/column.

---

## Requirements

### Requirement 1: Command-Line Interface

**User Story:** As a developer, I want to invoke the transpiler from the command line so that I can integrate it into build pipelines and migration scripts.

#### Acceptance Criteria

1. THE Transpiler SHALL accept a required positional argument specifying the path to a single CFML input file or a directory of CFML files.
2. THE Transpiler SHALL accept an `--output` (`-o`) option specifying the destination file or directory for generated PHP files.
3. WHEN the `--output` option is omitted, THE Transpiler SHALL write generated PHP files to the same directory as the input files, replacing the file extension with `.php`.
4. THE Transpiler SHALL accept a `--recursive` (`-r`) flag that, when set, causes the Transpiler to process all `.cfm` and `.cfc` files found recursively under the input directory.
5. THE Transpiler SHALL accept a `--source-map` flag that, when set, causes the Transpiler to emit a source map file alongside each generated PHP file.
6. THE Transpiler SHALL accept a `--strict` flag that, when set, causes the Transpiler to treat all warnings as errors and exit with a non-zero status code when any warning is encountered.
7. WHEN invoked with `--help`, THE Transpiler SHALL print usage documentation and exit with status code 0.
8. WHEN invoked with `--version`, THE Transpiler SHALL print the tool version and exit with status code 0.
9. WHEN processing completes without errors, THE Transpiler SHALL exit with status code 0.
10. WHEN any error is encountered during processing, THE Transpiler SHALL exit with a non-zero status code.

---

### Requirement 2: CFML Parsing — Tag-Based Syntax

**User Story:** As a developer, I want the tool to correctly parse tag-based CFML so that constructs like `<cfset>`, `<cfif>`, `<cfloop>`, and `<cfoutput>` are understood.

#### Acceptance Criteria

1. THE Parser SHALL parse `<cfset>` tags that assign values to simple variables, struct keys, and array elements.
2. THE Parser SHALL parse `<cfif>`, `<cfelseif>`, and `<cfelse>` tag blocks with arbitrarily nested conditions.
3. THE Parser SHALL parse `<cfloop>` tags in list, array, collection, query, index, and condition variants.
4. THE Parser SHALL parse `<cfoutput>` tags and treat content inside `#` delimiters as CFML expressions.
5. THE Parser SHALL parse `<cfinclude>` tags and record the referenced template path as an AST node.
6. THE Parser SHALL parse `<cffunction>`, `<cfargument>`, and `<cfreturn>` tags within CFC files.
7. THE Parser SHALL parse `<cftry>`, `<cfcatch>`, and `<cffinally>` tags for exception handling.
8. THE Parser SHALL parse `<cfquery>` tags and preserve the SQL body as a raw string AST node.
9. THE Parser SHALL parse `<cfparam>` tags and record variable name, type, and default value.
10. WHEN a tag is encountered that is not in the supported tag set, THE Parser SHALL emit a Diagnostic at warning severity and produce an `UnsupportedTag` AST node rather than failing.
11. THE Parser SHALL preserve raw HTML content between CFML tags as `HtmlLiteral` AST nodes.

---

### Requirement 3: CFML Parsing — Script-Based Syntax

**User Story:** As a developer, I want the tool to correctly parse script-based CFML inside `<cfscript>` blocks and `.cfc` files so that object-oriented and procedural script code is understood.

#### Acceptance Criteria

1. THE Parser SHALL parse variable assignment statements using `=` within `<cfscript>` blocks.
2. THE Parser SHALL parse `if`, `else if`, and `else` control flow statements.
3. THE Parser SHALL parse `for`, `for...in`, `while`, and `do...while` loop statements.
4. THE Parser SHALL parse `function` declarations with named parameters and return type annotations.
5. THE Parser SHALL parse `component` declarations with `property` and `function` members in `.cfc` files.
6. THE Parser SHALL parse `try`, `catch`, and `finally` statements.
7. THE Parser SHALL parse `throw` statements.
8. THE Parser SHALL parse `return` statements.
9. THE Parser SHALL parse `switch` and `case` statements.
10. THE Parser SHALL parse `new ComponentName(args)` object instantiation expressions.
11. THE Parser SHALL parse method-call chains using dot notation, e.g. `obj.method().property`.
12. THE Parser SHALL parse built-in CFML functions (e.g. `ArrayNew`, `StructNew`, `ListToArray`) as function-call AST nodes.
13. WHEN a script construct is encountered that cannot be parsed, THE Parser SHALL emit a Diagnostic at error severity and record the unparseable region as a `ParseError` AST node containing the raw source text.

---

### Requirement 4: AST Construction

**User Story:** As a developer building on the tool, I want a well-defined AST so that additional analysis passes or code-generation backends can be added without touching the parser.

#### Acceptance Criteria

1. THE AST Builder SHALL produce an AST where every node records its source file path, start line, start column, end line, and end column.
2. THE AST Builder SHALL represent every CFML expression (literals, variables, binary operations, function calls, member accesses) as typed AST nodes distinct from statement nodes.
3. THE AST Builder SHALL represent the top level of a `.cfm` file as a `TemplateNode` containing an ordered list of child nodes (HTML literals, CFML statements, and output expressions).
4. THE AST Builder SHALL represent the top level of a `.cfc` file as a `ComponentNode` containing property declarations and function declarations.
5. THE AST Builder SHALL distinguish between tag-based and script-based origins of semantically equivalent constructs using an origin flag on each node, without duplicating the node types.
6. FOR ALL valid CFML source strings `s`, parsing `s` then serializing the AST to JSON then deserializing the JSON then serializing again SHALL produce identical JSON output (round-trip property).

---

### Requirement 5: PHP Code Generation

**User Story:** As a developer, I want the transpiler to emit correct, readable PHP code so that the output can be used in a PHP application with minimal manual adjustment.

#### Acceptance Criteria

1. THE Code Generator SHALL emit a valid PHP opening tag (`<?php`) at the top of every generated `.php` file.
2. THE Code Generator SHALL map CFML variable assignments to PHP variable assignments, prefixing variable names with `$`.
3. THE Code Generator SHALL map CFML `<cfif>` / `if` constructs to PHP `if` / `elseif` / `else` blocks.
4. THE Code Generator SHALL map CFML loop constructs to their closest PHP equivalent (`foreach`, `for`, `while`).
5. THE Code Generator SHALL map CFML `<cfoutput>` and `#expression#` interpolations to PHP `echo` statements with inline expressions.
6. THE Code Generator SHALL map CFC component declarations to PHP classes, preserving property declarations as class properties and `<cffunction>` / `function` declarations as class methods.
7. THE Code Generator SHALL map CFML `<cfinclude>` to a PHP `require_once` call using the same relative path.
8. THE Code Generator SHALL map CFML `<cftry>` / `<cfcatch>` / `<cffinally>` to PHP `try` / `catch` / `finally` blocks.
9. THE Code Generator SHALL map `<cfquery>` tags to a parameterized PDO call, preserving the SQL body as a string argument.
10. WHEN the AST contains an `UnsupportedTag` node, THE Code Generator SHALL emit a PHP comment `// UNSUPPORTED CFML TAG: <tagname>` in place of generated code and record a Diagnostic at warning severity.
11. WHEN the AST contains a `ParseError` node, THE Code Generator SHALL emit the raw source text as a PHP block comment and record a Diagnostic at error severity.
12. THE Pretty Printer SHALL format generated PHP with 4-space indentation and a newline at end-of-file.
13. FOR ALL valid CFML input files, the generated PHP SHALL be parseable by the PHP 8.1 parser without syntax errors.

---

### Requirement 6: Built-In Function Mapping

**User Story:** As a developer, I want common CFML built-in functions mapped to PHP equivalents so that I do not need to manually replace them after transpilation.

#### Acceptance Criteria

1. THE Code Generator SHALL map `ArrayNew(1)` to `[]` and `ArrayNew(2)` to a nested empty array literal.
2. THE Code Generator SHALL map `ArrayAppend(arr, val)` to `$arr[] = $val`.
3. THE Code Generator SHALL map `ArrayLen(arr)` to `count($arr)`.
4. THE Code Generator SHALL map `StructNew()` to `[]`.
5. THE Code Generator SHALL map `StructKeyExists(struct, key)` to `array_key_exists($key, $struct)`.
6. THE Code Generator SHALL map `ListToArray(list, delim)` to `explode($delim, $list)`.
7. THE Code Generator SHALL map `ArrayToList(arr, delim)` to `implode($delim, $arr)`.
8. THE Code Generator SHALL map `Len(str)` and `Len(arr)` to `strlen($str)` and `count($arr)` respectively, inferring the correct mapping from the inferred type of the argument.
9. THE Code Generator SHALL map `UCase(str)` to `strtoupper($str)` and `LCase(str)` to `strtolower($str)`.
10. THE Code Generator SHALL map `Trim(str)` to `trim($str)`.
11. THE Code Generator SHALL map `DateFormat(date, mask)` to a `date()` call with an equivalent PHP format string.
12. WHEN a CFML built-in function has no defined mapping, THE Code Generator SHALL emit a PHP comment `// UNMAPPED CFML FUNCTION: <functionName>(...)` and record a Diagnostic at warning severity.

---

### Requirement 7: Diagnostics and Reporting

**User Story:** As a developer, I want clear, actionable error and warning messages so that I can quickly identify and resolve issues the transpiler cannot handle automatically.

#### Acceptance Criteria

1. THE Transpiler SHALL collect all Diagnostics produced during a run and emit them to standard error after processing completes.
2. WHEN emitting Diagnostics, THE Transpiler SHALL format each Diagnostic as `<severity>: <file>:<line>:<column>: <message>`.
3. THE Transpiler SHALL support `--format json` to emit Diagnostics as a JSON array to standard error instead of plain text.
4. THE Transpiler SHALL emit a summary line to standard output stating the total number of files processed, the number of errors, and the number of warnings.
5. WHEN no Diagnostics are produced, THE Transpiler SHALL omit the Diagnostics section from standard error output.

---

### Requirement 8: Source Map Generation

**User Story:** As a developer debugging transpiled code, I want source maps so that PHP runtime errors and stack traces can be traced back to the original CFML source lines.

#### Acceptance Criteria

1. WHEN the `--source-map` flag is set, THE Transpiler SHALL emit a `.php.map` JSON file alongside each generated `.php` file.
2. THE Source Map file SHALL contain, for each line in the generated PHP file, the corresponding source CFML file path, line number, and column number.
3. WHEN a generated PHP line has no direct CFML source counterpart (e.g. a boilerplate comment emitted for an unsupported tag), THE Source Map SHALL record `null` for that line's source location.
4. FOR ALL valid source map files produced by the Transpiler, re-parsing the source map JSON and re-serializing it SHALL produce identical JSON (round-trip property).

---

### Requirement 9: Error Recovery

**User Story:** As a developer processing large legacy codebases, I want the transpiler to continue processing remaining files after encountering errors so that I can assess the full scope of migration work in a single run.

#### Acceptance Criteria

1. WHEN a parse error is encountered in one file, THE Transpiler SHALL record a Diagnostic at error severity for that file and continue processing remaining input files.
2. WHEN a code-generation error is encountered for one AST node, THE Transpiler SHALL emit a PHP comment placeholder for that node, record a Diagnostic, and continue generating code for the remaining nodes in the same file.
3. WHEN the `--strict` flag is set and any Diagnostic is at warning severity or above, THE Transpiler SHALL complete processing of all input files before exiting with a non-zero status code.

---

### Requirement 10: Round-Trip Fidelity

**User Story:** As a developer verifying migration correctness, I want assurance that the transpiler's output is structurally stable so that re-transpiling the same input always produces the same output.

#### Acceptance Criteria

1. FOR ALL valid CFML input files, running the Transpiler twice on the same input file SHALL produce byte-identical PHP output files.
2. FOR ALL valid CFML source strings `s` that parse without errors, the AST serialized to JSON and deserialized SHALL produce an AST that the Code Generator renders into PHP identical to the PHP produced from the original parse of `s`.
