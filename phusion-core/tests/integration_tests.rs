use phusion_core::{cli::Options, diagnostics::DiagnosticCollector, transpile_str};

#[test]
fn included_view_uses_its_directory_for_recursive_custom_tags() {
    let root = std::env::temp_dir().join(format!("phusion_sibling_tag_{}", std::process::id()));
    let source = root.join("source");
    let output = root.join("output");
    let views = source.join("admin/views");
    std::fs::create_dir_all(&views).unwrap();
    std::fs::write(source.join("index.cfm"), r#"<cfinclude template="admin/views/list.cfm">"#).unwrap();
    std::fs::write(views.join("list.cfm"), r#"<cfinclude template="menu.cfm"><cf_render_tree n="2">"#).unwrap();
    std::fs::write(views.join("menu.cfm"), "menu:").unwrap();
    std::fs::write(
        views.join("Render_Tree.cfm"),
        r##"<cfoutput>#attributes.n#</cfoutput><cfif attributes.n GT 1><cf_render_tree n="#attributes.n - 1#"></cfif>"##,
    ).unwrap();
    let options = Options {
        recursive: true,
        app_root: Some(output.clone()),
        runtime_mode: phusion_core::runtime::RuntimeMode::Shared,
        ..Options::default()
    };
    let mut diagnostics = DiagnosticCollector::new();
    phusion_core::transpile_dir(&source, &output, &options, &mut diagnostics).unwrap();
    let template = std::fs::read_to_string(output.join("admin/views/list.php")).unwrap();
    let result = std::process::Command::new("php").arg(output.join("index.php")).output();
    std::fs::remove_dir_all(root).unwrap();
    let result = result.expect("run PHP");
    assert!(!diagnostics.has_errors(), "{}", diagnostics.render_text());
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    assert!(template.contains("include __DIR__ . '/menu.php';"), "{template}");
    assert!(template.contains("run_module(__DIR__ . '/Render_Tree.php'"), "{template}");
    assert_eq!(String::from_utf8_lossy(&result.stdout).trim(), "menu:21");
}

#[test]
fn linked_component_calls_bind_named_values_and_keep_native_signatures() {
    let root = std::env::temp_dir().join(format!("phusion_linked_method_calls_{}", std::process::id()));
    let source = root.join("source");
    let output = root.join("output");
    std::fs::create_dir_all(source.join("Shop")).unwrap();
    std::fs::write(source.join("Shop/Base.cfc"), "component {}").unwrap();
    std::fs::write(source.join("Shop/Cart.cfc"), r#"
        final component extends="Base" {
            public string function Append(required string label, required boolean flag) {
                return arguments.flag ? "wrong" : arguments.label;
            }
        }
    "#).unwrap();
    std::fs::write(source.join("Shop/Factory.cfc"), r#"
        component {
            public Cart function Build() { return new Cart(); }
        }
    "#).unwrap();
    std::fs::write(source.join("index.cfm"), r#"<cfscript>
        writeOutput(new shop.factory().build().APPEND(argumentCollection={FLAG:"no", LABEL:"native"}));
        inputs = {flag:false, label:"fallback"};
        writeOutput(new shop.cart().append(argumentCollection=inputs));
    </cfscript>"#).unwrap();
    let options = Options {
        recursive: true,
        app_root: Some(output.clone()),
        runtime_mode: phusion_core::runtime::RuntimeMode::Shared,
        ..Options::default()
    };
    let mut diagnostics = DiagnosticCollector::new();
    phusion_core::transpile_dir(&source, &output, &options, &mut diagnostics).unwrap();
    let cart = std::fs::read_to_string(output.join("Shop/Cart.php")).unwrap();
    let index = std::fs::read_to_string(output.join("index.php")).unwrap();
    let result = std::process::Command::new("php").arg(output.join("index.php")).output();
    std::fs::remove_dir_all(root).unwrap();
    let result = result.expect("run PHP");
    assert!(!diagnostics.has_errors(), "{}", diagnostics.render_text());
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    let append = cart.lines().find(|line| line.contains("function Append")).unwrap();
    assert!(append.contains("function Append(string $label, "), "{cart}");
    assert!(!append.contains("..."), "{cart}");
    assert!(index.contains(r#"(new \App\Shop\Factory())->Build()->Append(flag: false, label: "native")"#), "{index}");
    assert_eq!(index.matches(r"\Cf\Member::callWithArgs").count(), 1, "{index}");
    assert_eq!(String::from_utf8_lossy(&result.stdout).trim(), "nativefallback");
}

#[test]
fn nested_application_uses_its_own_hooks_once_per_request() {
    let root = std::env::temp_dir().join(format!("phusion_nested_application_{}", std::process::id()));
    std::fs::create_dir_all(root.join("admin")).unwrap();
    phusion_core::runtime::materialize(&root).unwrap();
    std::fs::write(
        root.join("Application.php"),
        "<?php namespace App; class Application { function onRequestStart() { echo 'root|'; } }",
    ).unwrap();
    std::fs::write(
        root.join("admin/Application.php"),
        r#"<?php namespace App\admin;
        class Application {
            function onApplicationStart() { \Cf\Kernel::ensure(__DIR__); echo 'start|'; return true; }
            function onRequestStart() { echo 'admin|'; return true; }
        }"#,
    ).unwrap();
    std::fs::write(root.join("admin/index.php"), "<?php echo 'page';").unwrap();
    std::fs::write(
        root.join("run.php"),
        r#"<?php
        require __DIR__ . '/Cf/bootstrap.php';
        require __DIR__ . '/Application.php';
        \Cf\Kernel::run(__DIR__, 'admin/index.php');"#,
    ).unwrap();
    let result = std::process::Command::new("php").arg(root.join("run.php")).output();
    std::fs::remove_dir_all(root).unwrap();
    let result = result.expect("run PHP");
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    assert_eq!(String::from_utf8_lossy(&result.stdout), "start|admin|page");
}

#[test]
fn private_override_keeps_inherited_dispatch_and_cf_visibility() {
    use std::{fs, process::Command};
    let root = std::env::temp_dir().join(format!("phusion_private_override_{}", std::process::id()));
    let source = root.join("source");
    let output = root.join("output");
    fs::create_dir_all(source.join("library/models")).unwrap();
    fs::write(source.join("library/models/ParentComponent.cfc"), r#"
        component {
            public function label() { return "parent"; }
            public function render() { return label(); }
            public function renderDynamic() { return invoke(this, "label"); }
            public function renderOther(required any target) { return arguments.target.label(); }
        }
    "#).unwrap();
    fs::write(source.join("Child.cfc"), r#"
        component extends="models.ParentComponent" {
            private function label() { return "child"; }
            public function renderParent() { return super.label(); }
        }
    "#).unwrap();
    fs::write(source.join("Leaf.cfc"), r#"
        component extends="Child" {
            private function label() { return "leaf"; }
        }
    "#).unwrap();
    let options = Options { recursive: true, app_root: Some(output.clone()), ..Options::default() };
    let mut diagnostics = DiagnosticCollector::new();
    phusion_core::transpile_dir(&source, &output, &options, &mut diagnostics).unwrap();
    let child = fs::read_to_string(output.join("Child.php")).unwrap();
    fs::write(output.join("run.php"), r#"<?php
        require __DIR__ . '/Cf/bootstrap.php';
        $GLOBALS['app_root'] = __DIR__;
        \Cf\Config::set('mappings', ['/models' => __DIR__ . '/library/models']);
        \Cf\ensure_component_autoload();
        $child = new \App\Child();
        $leaf = new \App\Leaf();
        $parent = new \App\library\models\ParentComponent();
        echo $child->render(), '|', $child->renderDynamic(), '|', $child->renderParent(), '|', $leaf->render();
        foreach ([fn() => $child->label(), fn() => $parent->renderOther($child),
                  fn() => \Cf\Member::call($child, 'label')] as $call) {
            try { $call(); echo '|exposed'; }
            catch (\Cf\ExpressionException $e) { echo '|private'; }
        }
        foreach (\Cf\get_metadata($child)['functions'] as $method) {
            if ($method['name'] === 'label') { echo '|', $method['access']; }
        }
    "#).unwrap();
    let result = Command::new("php").arg(output.join("run.php")).output();
    fs::remove_dir_all(root).unwrap();
    let result = result.unwrap();
    assert!(!diagnostics.has_errors(), "{}", diagnostics.render_text());
    assert!(result.status.success() && result.stderr.is_empty(), "{}", String::from_utf8_lossy(&result.stderr));
    assert!(child.contains(r"\Cf\MetaAttr(access: 'private')"), "{child}");
    assert_eq!(String::from_utf8_lossy(&result.stdout), "child|child|parent|leaf|private|private|private|private");
}

#[test]
fn directory_list_discovers_converted_components_without_treating_pages_as_components() {
    let root = std::env::temp_dir().join(format!("phusion_component_directory_{}", std::process::id()));
    let source = root.join("source");
    let output = root.join("output");
    std::fs::create_dir_all(&source).unwrap();
    std::fs::write(source.join("Shared.cfm"), "page").unwrap();
    std::fs::write(source.join("Shared.cfc"), "component {}").unwrap();
    std::fs::write(source.join("Other.CFC"), "component {}").unwrap();
    std::fs::write(source.join("filter.cfm"), r#"<cfscript>
        names = directoryList(getDirectoryFromPath(getCurrentTemplatePath()), false, "name", "*.cfc");
        excluded = ["Shared.cfc"];
        for (name in names) {
            if (!arrayFindNoCase(excluded, name)) { writeOutput(name); }
        }
    </cfscript>"#).unwrap();
    let options = Options {
        app_root: Some(output.clone()),
        runtime_mode: phusion_core::runtime::RuntimeMode::Shared,
        ..Options::default()
    };
    let mut diagnostics = DiagnosticCollector::new();
    phusion_core::transpile_dir(&source, &output, &options, &mut diagnostics).unwrap();
    assert!(!diagnostics.has_errors(), "{}", diagnostics.render_text());
    std::fs::write(
        output.join("run.php"),
        r#"<?php
        require __DIR__ . '/Cf/bootstrap.php';
        echo implode('|', (array) \Cf\directory_list(__DIR__, false, 'name', '*.cfc'));
        echo \Cf\load_component('Shared') && class_exists(\App\Shared::class, false) ? '|component' : '|missing';
        echo '|';
        include __DIR__ . '/filter.php';
        "#,
    ).unwrap();
    let result = std::process::Command::new("php").arg(output.join("run.php")).output();
    std::fs::remove_dir_all(root).unwrap();
    let result = result.expect("run PHP");
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    assert_eq!(String::from_utf8_lossy(&result.stdout), "Other.CFC|Shared.cfc|component|Other.CFC");
}

#[test]
fn inherited_accessor_and_mapped_templates_run_together() {
    let root = std::env::temp_dir().join(format!("phusion_inherited_accessor_{}", std::process::id()));
    let source = root.join("source");
    let output = root.join("output");
    std::fs::create_dir_all(source.join("includes")).unwrap();
    std::fs::write(
        source.join("Base.cfc"),
        r#"component { public function getLabel() { return "base"; } }"#,
    ).unwrap();
    std::fs::write(
        source.join("Child.cfc"),
        r#"component extends="Base" accessors="true" { property name="label" default="child"; }"#,
    ).unwrap();
    std::fs::write(source.join("includes/value.cfm"), "mapped").unwrap();
    std::fs::write(
        source.join("includes/functions.cfm"),
        r#"<cfscript>function renderExtra() { return "|repeat"; }</cfscript>"#,
    ).unwrap();
    std::fs::write(source.join("entry.cfm"), r#"<cfinclude template="/alias/value.cfm">"#).unwrap();
    let options = Options {
        recursive: true,
        app_root: Some(output.clone()),
        runtime_mode: phusion_core::runtime::RuntimeMode::Shared,
        ..Options::default()
    };
    let mut diagnostics = DiagnosticCollector::new();
    phusion_core::transpile_dir(&source, &output, &options, &mut diagnostics).unwrap();
    assert!(!diagnostics.has_errors(), "{}", diagnostics.render_text());
    std::fs::write(
        output.join("run.php"),
        r#"<?php
        require __DIR__ . '/Cf/bootstrap.php';
        $child = new \App\Child();
        echo $child->getLabel() . '|';
        \Cf\Config::set('mappings', ['/alias' => __DIR__ . '/includes']);
        require __DIR__ . '/entry.php';
        include \Cf\mapped_include('/alias/functions.cfm', __DIR__);
        include \Cf\mapped_include('/alias/functions.cfm', __DIR__);
        echo renderExtra();
        "#,
    ).unwrap();
    let result = std::process::Command::new("php").arg(output.join("run.php")).output();
    std::fs::remove_dir_all(root).unwrap();
    let result = result.expect("run PHP");
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    assert_eq!(String::from_utf8_lossy(&result.stdout), "child|mapped|repeat");
}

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
fn interpolated_output_keeps_all_converted_template_urls() {
    let source = r##"<cfset id = 7>
<cfoutput><script>const path = "/first.cfm?next=/second.cfm&id=#id#";</script></cfoutput>
<cfset path = "/third.cfm?next=/fourth.cfm&id=#id#">
<cfoutput>#path#</cfoutput>"##;
    let php = transpile_fixture(source);
    let mut process = std::process::Command::new("php")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    std::io::Write::write_all(&mut process.stdin.take().unwrap(), php.as_bytes()).unwrap();
    let result = process.wait_with_output().unwrap();
    assert!(result.status.success() && result.stderr.is_empty(), "{}", String::from_utf8_lossy(&result.stderr));
    assert_eq!(
        String::from_utf8_lossy(&result.stdout).trim(),
        "<script>const path = \"/first.php?next=/second.php&id=7\";</script>\n\n/third.php?next=/fourth.php&id=7"
    );
}

#[test]
fn function_style_headers_use_the_same_lowering_as_markup_headers() {
    let source = r##"<cfscript>
        cfheader(statusCode=202);
        name = "X-Result";
        cfheader(name=name, value="ready");
        cfheader(name="Set-Cookie", value="a=1");
    </cfscript><cfheader name="#name#" value="complete">"##;
    let mut diagnostics = DiagnosticCollector::new();
    let options = Options { omit_runtime: true, ..Options::default() };
    let (php, _) = transpile_str(source, "header.cfm", &options, &mut diagnostics).unwrap();
    assert!(!diagnostics.has_errors(), "{}", diagnostics.render_text());
    assert!(php.contains("http_response_code(202);"), "{php}");
    assert!(php.contains(r#"header('Set-Cookie: ' . "a=1", false);"#), "{php}");
    assert!(php.contains(r#" . ': ' . "ready", strcasecmp("#), "{php}");
    assert!(php.contains(r#" . ': ' . "complete", strcasecmp("#), "{php}");
    assert!(!php.contains(r"\Cf\apply"), "{php}");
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
fn cfc_for_bare_init_parses() {
    // Masa bean.cfc: `for (md; structKeyExists(md, "extends"); md = md.extends)`
    let php = transpile_fixture(
        r#"<cfcomponent>
<cffunction name="run">
<cfscript>
for (md; structKeyExists(md, "extends"); md = md.extends) {
  x = 1;
}
</cfscript>
</cffunction>
</cfcomponent>"#,
    );
    assert!(
        php.contains("class ") && !php.contains("echo \"component"),
        "bare for-init must parse as component, got:\n{php}"
    );
    assert!(
        php.contains("for ($md") || php.contains("for (${md"),
        "expected for ($md …), got:\n{php}"
    );
}

#[test]
fn cfc_for_in_local_stays_dollar_not_this() {
    // Loop binders must be note_local'd; otherwise CFC bare reads become `$this->f`.
    let php = transpile_fixture(
        r#"<cfcomponent>
<cffunction name="run">
<cfscript>
for ( var f in variables.folderArray ) {
  discoverBeansInFolder( f );
}
</cfscript>
</cffunction>
</cfcomponent>"#,
    );
    assert!(
        php.contains("as $f") && php.contains("discoverbeansinfolder($f)"),
        "expected bare $f binder/use, got:\n{php}"
    );
    // Avoid false positive on `$this->folderarray`.
    assert!(
        !php.contains("discoverbeansinfolder($this->f)"),
        "for-in local must not emit $this->f:\n{php}"
    );
}

#[test]
fn cfc_catch_local_stays_dollar_not_this() {
    let php = transpile_fixture(
        r#"<cfcomponent>
<cffunction name="run">
<cfscript>
try {
  doIt();
} catch ( any e ) {
  writeOutput( e.message );
}
</cfscript>
</cffunction>
</cfcomponent>"#,
    );
    assert!(
        php.contains("echo $e['message']") || php.contains("echo $e[\"message\"]"),
        "expected echo $e['message'], got:\n{php}"
    );
    assert!(
        !php.contains("$this->e['message']") && !php.contains("$this->e[\"message\"]"),
        "catch local must not emit $this->e[...]:\n{php}"
    );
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
fn cfinclude_preserves_nested_app_paths() {
    let mut diag = DiagnosticCollector::new();
    let (php, _) = transpile_str(
        r#"<cfinclude template="js.cfm"><cfinclude template="includes/nav.cfm"><cfinclude template="../footer.cfm"><cfinclude template="/admin/core/shared.cfm">"#,
        "admin/core/views/list.cfm",
        &Options::default(),
        &mut diag,
    )
    .unwrap();
    assert!(php.contains("include __DIR__ . '/js.php';"), "{php}");
    assert!(php.contains("include __DIR__ . '/includes/nav.php';"), "{php}");
    assert!(php.contains("include __DIR__ . '/../footer.php';"), "{php}");
    assert!(php.contains("include PHUSION_APP . '/admin/core/shared.php';"), "{php}");
}

#[test]
fn cfinclude_links_case_and_extension_in_a_folder_convert() {
    use std::{fs, time::{SystemTime, UNIX_EPOCH}};

    let id = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let temp = std::env::temp_dir().join(format!("phusion-include-{}-{id}", std::process::id()));
    let input = temp.join("input");
    let output = temp.join("output");
    fs::create_dir_all(input.join("admin/layout/Includes")).unwrap();
    fs::create_dir_all(input.join("includes")).unwrap();
    fs::write(input.join("admin/layout/Includes/Nav.cfc"), "component {}").unwrap();
    fs::write(input.join("admin/layout/Includes/Nav.cfm"), "navigation").unwrap();
    fs::write(input.join("includes/nav.cfm"), "root decoy").unwrap();
    fs::write(
        input.join("admin/layout/template.cfm"),
        r#"<cfinclude template="./includes/nav.cfm"><cfinclude template="./includes/nav.cfc">"#,
    ).unwrap();
    let opts = Options { recursive: true, omit_runtime: true, ..Options::default() };
    let mut diag = DiagnosticCollector::new();
    let converted = phusion_core::transpile_dir(&input, &output, &opts, &mut diag);
    let php = fs::read_to_string(output.join("admin/layout/template.php"));
    fs::remove_dir_all(temp).unwrap();
    converted.unwrap();
    let php = php.unwrap();
    assert!(php.contains("include __DIR__ . '/Includes/Nav.php';"), "{php}");
    assert!(php.contains("include __DIR__ . '/Includes/Nav.class.php';"), "{php}");
}

#[test]
fn component_emits_custom_metadata_on_native_declarations() {
    let mut diag = DiagnosticCollector::new();
    let (php, _) = transpile_str(
        r#"component table="titems" {
            property name="itemID" fieldtype="id";
            property name="enabled" type="boolean" default=false;
            function isEnabled() { return variables.enabled; };
        }"#,
        "Item.cfc",
        &Options::default(),
        &mut diag,
    )
    .unwrap();
    assert!(php.contains("#[\\Cf\\MetaAttr(declaredProperties: true, attrs: ['table' => 'titems'])]"), "{php}");
    assert!(php.contains("#[\\Cf\\MetaAttr(attrs: ['fieldtype' => 'id'])]"), "{php}");
    assert!(php.contains("public $enabled = false;"), "{php}");
    assert!(php.to_ascii_lowercase().contains("function isenabled("), "{php}");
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


#[test]
fn malformed_tag_expression_reports_source_line() {
    let opts = Options { omit_runtime: true, ..Options::default() };
    for tag in [
        "<cfset result = 1 ignored>",
        "<cfset (1 + 2) = 3>",
        "<cfif true ignored>body</cfif>",
        "<cfoutput><cfif true>#result ignored#</cfif></cfoutput>",
        "<cfoutput>#result ignored#</cfoutput>",
        "<cffunction name=\"f\"><cfreturn 1 ignored/></cffunction>",
    ] {
        let mut diag = DiagnosticCollector::new();
        let source = format!("\n{tag}");
        let result = transpile_str(&source, "invalid.cfm", &opts, &mut diag);
        assert!(result.is_err() || diag.has_errors(), "no diagnostic for {tag}");
        assert!(diag.render_text().contains("invalid.cfm:2:"), "{}", diag.render_text());
    }
}

#[test]
fn directory_links_component_and_method_spelling_before_emission() {
    use std::{fs, time::{SystemTime, UNIX_EPOCH}};
    let id = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let temp = std::env::temp_dir().join(format!("phusion-case-{}-{id}", std::process::id()));
    let input = temp.join("input");
    let output = temp.join("output");
    fs::create_dir_all(input.join("VendorTools")).unwrap();
    fs::write(input.join("a.cfm"), r#"<cfset result = new vEnDoRtOoLs.cAsEdApi().rEaDvAlUe(PREFIX:"pre")>"#).unwrap();
    fs::write(
        input.join("VendorTools/CasedApi.cfc"),
        r#"component {
            public function ReadValue(required string Prefix) { return this.rEaDbAsE(arguments.PREFIX); }
            private function ReadBase(required string Label) { return arguments.Label & "value"; }
        }"#,
    ).unwrap();
    let opts = Options { recursive: true, omit_runtime: true, ..Options::default() };
    let mut diag = DiagnosticCollector::new();
    let result = phusion_core::transpile_dir(&input, &output, &opts, &mut diag);
    let caller = fs::read_to_string(output.join("a.php"));
    let component = fs::read_to_string(output.join("VendorTools/CasedApi.php"));
    fs::remove_dir_all(temp).unwrap();
    result.unwrap();
    assert!(!diag.has_errors(), "{}", diag.render_text());
    let caller = caller.unwrap();
    let component = component.unwrap();
    assert!(caller.contains(r"new \App\VendorTools\CasedApi()"), "{caller}");
    assert!(caller.contains(r#"->ReadValue(prefix: "pre")"#), "{caller}");
    assert!(component.contains("namespace App\\VendorTools;"), "{component}");
    assert!(component.contains("class CasedApi"), "{component}");
    assert!(component.contains("function ReadValue("), "{component}");
    assert!(component.contains("$this->ReadBase($prefix)"), "{component}");
}

#[test]
fn upload_tags_forward_dynamic_options_to_multipart_helpers() {
    let source = r##"
<cffile action="UPload" filefield="#field#" destination="#dest#"
        nameconflict="#policy#" accept="#mime#" strict="#detect#"
        allowedextensions="#extensions#" result="singleResult">
<cfscript>
file action="uploadAll" destination=dest accept=mime
    allowedExtensions=extensions result="batchResult";
</cfscript>
"##;
    let mut diagnostics = DiagnosticCollector::new();
    let options = Options { omit_runtime: true, ..Options::default() };
    let (php, _) = transpile_str(source, "upload.cfm", &options, &mut diagnostics).unwrap();
    assert!(!diagnostics.has_errors(), "{}", diagnostics.render_text());
    assert!(php.contains(r"$singleresult = \Cf\file_upload(destination: $dest, filefield: $field"), "{php}");
    assert!(php.contains("nameconflict: $policy, accept: $mime, allowedextensions: $extensions, strict: $detect"), "{php}");
    assert!(php.contains(r"$batchresult = \Cf\file_upload_all(destination: $dest, accept: $mime, allowedextensions: $extensions"), "{php}");
}

#[test]
fn computed_savecontent_updates_native_udf_and_component_slots() {
    use std::{fs, process::Command, time::{SystemTime, UNIX_EPOCH}};
    let id = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let root = std::env::temp_dir().join(format!("phusion-savecontent-{}-{id}", std::process::id()));
    let input = root.join("input");
    let output = root.join("output");
    fs::create_dir_all(&input).unwrap();
    fs::write(input.join("Capture.cfc"), r##"<cfcomponent>
<cfset this.PublishedCase = "before">
<cffunction name="capture" output="false">
    <cfargument name="argumentValue" default="before">
    <cfset var localValue = "before">
    <cfset var target = "local.localValue">
    <cfsavecontent variable="#target#"><cfset target = "changed">local</cfsavecontent>
    <cfset target = "arguments.argumentValue">
    <cfsavecontent variable="#target#">argument</cfsavecontent>
    <cfset target = "variables.componentValue">
    <cfsavecontent variable="#target#">component</cfsavecontent>
    <cfset target = "this.publishedcase">
    <cfsavecontent variable="#target#">public</cfsavecontent>
    <cfsavecontent variable="local.#'newValue'#">newlocal</cfsavecontent>
    <cfset target = "bareValue">
    <cfsavecontent variable="#target#">bare</cfsavecontent>
    <cfset target = "arguments.extra.deep">
    <cfsavecontent variable="#target#">extra</cfsavecontent>
    <cfreturn [localValue, argumentValue, variables.componentValue, this.PublishedCase, newValue, variables.bareValue, arguments.extra.deep]>
</cffunction>
</cfcomponent>"##).unwrap();
    fs::write(input.join("index.cfm"), r##"<cffunction name="capturePage" output="false">
    <cfargument name="sourceValue" default="before">
    <cfset var result = { nested: {} }>
    <cfset var target = "result.nested.before">
    <cfsavecontent variable="#target#"><cfset target = "result.nested.changed">page</cfsavecontent>
    <cfset target = "arguments.sourceValue">
    <cfsavecontent variable="#target#">argument</cfsavecontent>
    <cfreturn [result.nested.before, arguments.sourceValue]>
</cffunction><cfset returnSets = {}><cfset tab = "advanced"><cfset context = "top"><cfsavecontent variable="returnSets.#tab##context#"><cfset context = "bottom">fixed root</cfsavecontent><cfoutput>#serializeJSON([capturePage(), (new Capture()).capture(), returnSets.advancedTop])#</cfoutput>"##).unwrap();
    let options = Options {
        app_root: Some(output.clone()),
        runtime_mode: phusion_core::runtime::RuntimeMode::Shared,
        ..Options::default()
    };
    let mut diagnostics = DiagnosticCollector::new();
    let generated = phusion_core::transpile_dir(&input, &output, &options, &mut diagnostics);
    let source = fs::read_to_string(output.join("index.php"));
    let result = Command::new("php").arg(output.join("index.php")).output();
    fs::remove_dir_all(root).unwrap();
    generated.unwrap();
    assert!(!diagnostics.has_errors(), "{}", diagnostics.render_text());
    assert!(source.unwrap().contains(r"\Cf\write_capture_value($returnsets,"));
    let result = result.unwrap();
    assert!(result.status.success() && result.stderr.is_empty(), "{}", String::from_utf8_lossy(&result.stderr));
    assert_eq!(String::from_utf8_lossy(&result.stdout).trim(),
        r#"[["page","argument"],["local","argument","component","public","newlocal","bare","extra"],"fixed root"]"#);
}

#[test]
fn framework_request_paths_lengths_and_split_keep_cf_behavior() {
    use std::{fs, process::Command, time::{SystemTime, UNIX_EPOCH}};
    let id = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let root = std::env::temp_dir().join(format!("phusion-framework-{}-{id}", std::process::id()));
    let options = Options {
        app_root: Some(root.clone()),
        runtime_mode: phusion_core::runtime::RuntimeMode::Shared,
        ..Options::default()
    };
    let template = r#"<cfscript>
function tap(required numeric value) {
    request.order = request.order & value;
    return value;
}
request.order = "";
letters = "é𐍈";
windows = "C:\dir\file";
bare = "file";
parts = "a//b/";
empty = arrayNew(1);
alias = empty;
arrayAppend(alias, "shared");
flags = {ready:true};
gate = false;
if (structKeyExists(flags, "ready") && find("a", parts)) {
    gate = true;
}
writeOutput(serializeJSON([
    getPageContext().getRequest().getRequestURI(),
    getPageContext().getRequest().getMethod(),
    getDirectoryFromPath("/file"), getDirectoryFromPath(windows), getDirectoryFromPath(bare),
    getDirectoryFromPath("a//b"), len("é𐍈"), len(letters), letters.len(),
    len(letters) > 2, len(request.order) == 0,
    arrayLen([tap(1), tap(2)]), [tap(3), tap(4)][2], request.order,
    parts.split("/"), right("xa//b/", 5).split("/"), "a.b.".split("\.", -1),
    "".split("/"), "/".split("/"), arrayLen(empty), isArray(empty), gate
]));
</cfscript>"#;
    let mut diagnostics = DiagnosticCollector::new();
    let (php, _) = transpile_str(template, "index.cfm", &options, &mut diagnostics).unwrap();
    assert!(!diagnostics.has_errors(), "{}", diagnostics.render_text());
    assert!(php.contains("$_SERVER['REQUEST_URI']"), "{php}");
    assert!(!php.contains(r"\Cf\get_page_context()"), "{php}");
    assert!(php.contains(r"(\Cf\len($letters) > 2)"), "{php}");
    assert!(php.contains("count([tap("), "{php}");
    assert!(php.contains(r"\Cf\java_string_split(substr("), "{php}");
    assert!(!php.contains(r"\Cf\Value::asBool(\Cf\struct_key_exists("), "{php}");
    assert!(php.contains(r#"(\Cf\find("a", $parts) !== 0)"#), "{php}");
    fs::create_dir_all(&root).unwrap();
    phusion_core::runtime::materialize(&root).unwrap();
    fs::write(root.join("index.php"), php).unwrap();
    let result = Command::new("php").arg(root.join("index.php"))
        .env("REQUEST_URI", "/native?key=value").env("REQUEST_METHOD", "PATCH").output();
    fs::remove_dir_all(root).unwrap();
    let result = result.unwrap();
    assert!(result.status.success() && result.stderr.is_empty(), "{}", String::from_utf8_lossy(&result.stderr));
    let actual: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    let expected: serde_json::Value = serde_json::from_str(
        r#"["/native?key=value","PATCH","/","C:\\dir\\","/","a//",3,3,3,true,true,2,4,"1234",["a","","b"],["a","","b"],["a","b",""],[""],[],1,true,true]"#
    ).unwrap();
    assert_eq!(actual, expected);
}
