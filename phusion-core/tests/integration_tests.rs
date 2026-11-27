use cf2php_core::{cli::Options, diagnostics::DiagnosticCollector, transpile_str};

/// Run a fixture file through the transpiler and return the PHP output.
fn transpile_fixture(cfm: &str) -> String {
    let mut diag = DiagnosticCollector::new();
    let opts = Options::default();
    match transpile_str(cfm, "test.cfm", &opts, &mut diag) {
        Ok((php, _)) => php,
        Err(e) => panic!("transpile_str failed: {}\nDiagnostics:\n{}", e, diag.render_text()),

    }
}

/// Assert that the transpiler output matches the expected PHP string exactly.
macro_rules! fixture_test {
    ($name:ident, $cfm:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let result = transpile_fixture($cfm);
            pretty_assertions::assert_str_eq!($expected, result);
        }
    };
}

fixture_test!(
    hello_world,
    include_str!("fixtures/hello_world.cfm"),
    include_str!("fixtures/hello_world.php")
);

fixture_test!(
    variables_and_scopes,
    include_str!("fixtures/variables_and_scopes.cfm"),
    include_str!("fixtures/variables_and_scopes.php")
);

fixture_test!(
    cfif_cfelseif,
    include_str!("fixtures/cfif_cfelseif.cfm"),
    include_str!("fixtures/cfif_cfelseif.php")
);

fixture_test!(
    cfloop_all_variants,
    include_str!("fixtures/cfloop_all_variants.cfm"),
    include_str!("fixtures/cfloop_all_variants.php")
);

// ─── Parser smoke tests ───────────────────────────────────────────────────────

#[test]
fn parses_without_panic() {
    let inputs = [
        "<cfset x = 1>",
        "<cfoutput>Hello</cfoutput>",
        "<cfif 1 EQ 1><cfoutput>yes</cfoutput></cfif>",
        "<cfloop index=\"i\" from=\"1\" to=\"5\"></cfloop>",
        "<cfscript>var x = 42;</cfscript>",
        "plain html with no cf tags",
        "",
    ];
    for input in &inputs {
        let mut diag = DiagnosticCollector::new();
        let opts = Options::default();
        let _ = transpile_str(input, "test.cfm", &opts, &mut diag);
        // Must not panic regardless of output
    }
}

#[test]
fn set_emits_assignment() {
    let php = transpile_fixture("<cfset x = 42>");
    assert!(php.contains("$x = 42"), "expected '$x = 42' in:\n{}", php);
}

#[test]
fn output_emits_echo() {
    let php = transpile_fixture("<cfoutput>hello</cfoutput>");
    assert!(php.contains("echo"), "expected 'echo' in:\n{}", php);
}

#[test]
fn cfif_emits_if() {
    let php = transpile_fixture("<cfif 1 EQ 1><cfoutput>yes</cfoutput></cfif>");
    assert!(php.contains("if"), "expected 'if' in:\n{}", php);
}

#[test]
fn cfloop_index_emits_for() {
    let php = transpile_fixture("<cfloop index=\"i\" from=\"1\" to=\"5\"></cfloop>");
    assert!(php.contains("for"), "expected 'for' in:\n{}", php);
}

#[test]
fn cfloop_list_emits_foreach() {
    let php = transpile_fixture("<cfloop list=\"a,b,c\" index=\"item\"></cfloop>");
    assert!(php.contains("foreach"), "expected 'foreach' in:\n{}", php);
}

#[test]
fn cfscript_var_assignment() {
    let php = transpile_fixture("<cfscript>var x = 10;</cfscript>");
    assert!(php.contains("$x = 10"), "expected '$x = 10' in:\n{}", php);
}

#[test]
fn cffunction_emits_function() {
    let php = transpile_fixture(
        "<cffunction name=\"greet\" access=\"public\"><cfreturn \"hello\"></cffunction>",
    );
    assert!(php.contains("function greet"), "expected 'function greet' in:\n{}", php);
}

#[test]
fn cfcomponent_emits_class() {
    let php = transpile_fixture(
        "<cfcomponent displayname=\"MyClass\"></cfcomponent>",
    );
    assert!(php.contains("class MyClass"), "expected 'class MyClass' in:\n{}", php);
}

#[test]
fn cftry_emits_try() {
    let php = transpile_fixture(
        "<cftry><cfcatch type=\"Any\"></cfcatch></cftry>",
    );
    assert!(php.contains("try {"), "expected 'try {{' in:\n{}", php);
    assert!(php.contains("catch"), "expected 'catch' in:\n{}", php);
}

#[test]
fn cfinclude_emits_plain_php_include() {
    let php = transpile_fixture("<cfinclude template=\"header.cfm\">");
    assert!(
        php.contains("include __DIR__ . '/header.php';"),
        "expected idiomatic include, got:\n{}",
        php
    );
    assert!(
        !php.contains("include \\Cf\\php_include_path")
            && !php.contains("include \\Cf\\resolve_include_php"),
        "static include should be a plain path, got:\n{}",
        php
    );
}

#[test]
fn cfabort_emits_cf_abort() {
    let php = transpile_fixture("<cfabort>");
    assert!(
        php.contains("cf_abort"),
        "expected cf_abort (onAbort + exit), got:\n{}",
        php
    );
}

#[test]
fn cflocation_emits_header_and_exit() {
    let php = transpile_fixture("<cflocation url=\"/home\">");
    assert!(php.contains("header("), "expected 'header(' in:\n{}", php);
    assert!(php.contains("exit"), "expected 'exit' in:\n{}", php);
}

#[test]
fn cfdump_emits_var_dump() {
    let php = transpile_fixture("<cfdump var=\"#x#\">");
    assert!(php.contains("var_dump"), "expected 'var_dump' in:\n{}", php);
}

#[test]
fn unsupported_tag_emits_comment() {
    let php = transpile_fixture("<cfcalendar />");
    assert!(php.contains("UNSUPPORTED") || php.contains("ERROR"),
        "expected unsupported/error comment in:\n{}", php);
}

#[test]
fn persistent_cfc_emits_doctrine_attrs() {
    let php = transpile_fixture(
        r#"<cfcomponent persistent="true" table="products" entityName="Product">
  <cfproperty name="id" fieldtype="id" generator="identity" ormtype="integer">
  <cfproperty name="name" ormtype="string" length="100">
</cfcomponent>"#,
    );
    assert!(
        php.contains("Doctrine\\ORM\\Mapping\\Entity"),
        "missing Entity attr:\n{php}"
    );
    assert!(php.contains("registerEntity"), "missing registerEntity:\n{php}");
    assert!(
        php.contains("Mapping\\Column") || php.contains("Mapping\\Id"),
        "missing column/id:\n{php}"
    );
}

