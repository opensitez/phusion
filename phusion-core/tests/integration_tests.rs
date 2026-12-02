use phusion_core::{cli::Options, diagnostics::DiagnosticCollector, transpile_str};

#[test]
fn coldfusion_portability_preserves_regex_captures_and_local_slots() {
    let php = transpile_fixture(r#"<cfscript>
        i = 7;
        match = reFindNoCase("^(api)/(x)?(item)$", "API/item", 1, true);
        missing = reFind("unused", "item", 1, true);
        index = arrayFindNoCase(["Alpha", "Beta"], "BETA");
        localPath = "views/Main.cfm";
        name = reReplace(localPath, "\.cfm$", "");
        writeOutput(match.pos[4] & "|" & match.match[4] & "|" & missing.len[1]
            & "|" & index & "|" & i & "|" & name);
    </cfscript>"#);
    let mut php_process = std::process::Command::new("php")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    std::io::Write::write_all(&mut php_process.stdin.take().unwrap(), php.as_bytes()).unwrap();
    let result = php_process.wait_with_output().unwrap();
    assert!(result.status.success() && result.stderr.is_empty(), "{}", String::from_utf8_lossy(&result.stderr));
    assert_eq!(String::from_utf8_lossy(&result.stdout).trim(), "5|item|0|2|7|views/Main");
}

#[test]
fn coldfusion_portability_keeps_lifecycle_arguments_and_module_scope() {
    let root = std::env::temp_dir().join(format!("phusion_script_module_{}", std::process::id()));
    let source = root.join("source");
    let output = root.join("output");
    std::fs::create_dir_all(source.join("render")).unwrap();
    std::fs::write(source.join("index.cfm"), "ignored").unwrap();
    std::fs::write(source.join("server.json"), r#"{"web":{"rewrites":{"enable":true}}}"#).unwrap();
    std::fs::write(source.join("Application.cfc"), r#"component {
        function onRequestStart(targetPage) {
            writeOutput(targetPage & "|");
            (new render.Page()).render();
            return false;
        }
    }"#).unwrap();
    std::fs::write(source.join("render/Page.cfc"), r#"component {
        /** @title.inject provider:title */
        function render(required title="none") {
            param arguments.title = "none";
            cfmodule(template="panel.cfm", owner=variables, slots={label:"ready"});
        }
        function titleText() {
            lock name="phusion-test:module-title" type="exclusive" timeout=1 {
                return "panel";
            }
        }
    }"#).unwrap();
    std::fs::write(source.join("render/panel.cfm"), r#"<cfscript>
        variables.append(attributes.owner);
        variables.append(attributes.slots);
        writeOutput(titleText() & "|" & label);
    </cfscript>"#).unwrap();
    let options = Options {
        recursive: true,
        copy_assets: true,
        app_root: Some(output.clone()),
        runtime_mode: phusion_core::runtime::RuntimeMode::Shared,
        ..Options::default()
    };
    let mut diagnostics = DiagnosticCollector::new();
    phusion_core::transpile_dir(&source, &output, &options, &mut diagnostics).unwrap();
    let generated = std::fs::read_to_string(output.join("render/Page.php")).unwrap();
    let rewrites = std::fs::read_to_string(output.join(".htaccess")).unwrap();
    let result = std::process::Command::new("php").arg(output.join("index.php")).output();
    std::fs::remove_dir_all(root).unwrap();
    let result = result.expect("run PHP");
    assert!(!diagnostics.has_errors(), "{}", diagnostics.render_text());
    assert!(result.status.success() && result.stderr.is_empty(), "{}", String::from_utf8_lossy(&result.stderr));
    assert!(generated.contains("'inject' => 'provider:title'"), "{generated}");
    assert!(rewrites.contains("index.php/$1"), "{rewrites}");
    assert_eq!(String::from_utf8_lossy(&result.stdout).trim(), "index.cfm|panel|ready");
}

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
    fs::write(source.join("Peer.cfc"), r#"
        component extends="models.ParentComponent" {
            private function label() { return "peer"; }
            public function onMissingMethod(required string missingMethodName, required struct missingMethodArguments) {
                return arguments.missingMethodName & ":" & arguments.missingMethodArguments.suffix;
            }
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
        $peer = new \App\Peer();
        echo $child->render(), '|', $child->renderDynamic(), '|', $child->renderParent(), '|', $leaf->render();
        foreach ([fn() => $child->label(), fn() => $parent->renderOther($child),
                  fn() => \Cf\Member::call($child, 'label')] as $call) {
            try { $call(); echo '|exposed'; }
            catch (\Cf\ExpressionException $e) { echo '|private'; }
        }
        foreach (\Cf\get_metadata($child)['functions'] as $method) {
            if ($method['name'] === 'label') { echo '|', $method['access']; }
        }
        echo '|', $peer->renderOther(new \App\Peer()), '|', $peer->label(suffix: 'missing');
        foreach (\Cf\get_metadata($parent)['functions'] as $method) {
            if ($method['name'] === 'renderOther') {
                echo $method['parameters'][0]['required'] ? '|required' : '|optional';
            }
        }
    "#).unwrap();
    let result = Command::new("php").arg(output.join("run.php")).output();
    fs::remove_dir_all(root).unwrap();
    let result = result.unwrap();
    assert!(!diagnostics.has_errors(), "{}", diagnostics.render_text());
    assert!(result.status.success() && result.stderr.is_empty(), "{}", String::from_utf8_lossy(&result.stderr));
    assert!(child.contains(r"\Cf\MetaAttr(access: 'private')"), "{child}");
    assert_eq!(String::from_utf8_lossy(&result.stdout), "child|child|parent|leaf|private|private|private|private|peer|label:missing|required");
}

#[test]
fn reserved_component_names_link_load_and_keep_their_cf_identity() {
    use std::{fs, process::Command};
    let root = std::env::temp_dir().join(format!("phusion_reserved_names_{}", std::process::id()));
    let source = root.join("source");
    let output = root.join("output");
    fs::create_dir_all(source.join("model/Print")).unwrap();
    for (path, cfml) in [
        ("model/Print.cfc", "component persistent=true table='Printed' { public function identify() { return 'print'; } }"),
        ("model/Cf_Print.cfc", "component { public function identify() { return 'prefixed'; } }"),
        ("model/Receipt.cfc", "component extends='Print' { public function inherited() { return super.identify(); } }"),
        ("model/Print/Item.cfc", "component { public function identify() { return 'package'; } }"),
        ("model/Break.cfc", "interface { public function identify(); }"),
        ("model/Contract.cfc", "component implements='Break' { public function identify() { return 'interface'; } }"),
        ("index.cfm", r#"<cfscript>
            name = "model.Print";
            reserved = createObject("component", name);
            name = "model.Cf_Print";
            prefixed = createObject("component", name);
            meta = getMetadata(reserved);
            writeOutput(reserved.identify() & "|" & prefixed.identify() & "|");
            writeOutput(new model.Print().identify() & "|" & new model.Receipt().inherited() & "|");
            writeOutput(new model.Print.Item().identify() & "|" & new model.Contract().identify() & "|");
            writeOutput(meta.name & "|" & getMetadata(prefixed).name & "|" & entityName(reserved));
        </cfscript>"#),
    ] {
        fs::write(source.join(path), cfml).unwrap();
    }
    let options = Options { recursive: true, app_root: Some(output.clone()), ..Options::default() };
    let mut diagnostics = DiagnosticCollector::new();
    phusion_core::transpile_dir(&source, &output, &options, &mut diagnostics).unwrap();
    let declarations = [
        fs::read_to_string(output.join("model/Print.php")).unwrap(),
        fs::read_to_string(output.join("model/Cf_Print.php")).unwrap(),
        fs::read_to_string(output.join("model/Break.php")).unwrap(),
        fs::read_to_string(output.join("model/Print/Item.php")).unwrap(),
    ];
    let result = Command::new("php").arg(output.join("index.php")).output();
    fs::remove_dir_all(root).unwrap();
    let result = result.unwrap();
    assert!(!diagnostics.has_errors(), "{}", diagnostics.render_text());
    assert!(result.status.success() && result.stderr.is_empty(), "{}", String::from_utf8_lossy(&result.stderr));
    assert!(declarations[0].contains("class Cf_Print"));
    assert!(declarations[1].contains("class Cf_Cf_Print"));
    assert!(declarations[2].contains("interface Cf_Break"));
    assert!(declarations[3].contains(r"namespace App\model\Print;"));
    assert_eq!(String::from_utf8_lossy(&result.stdout).trim(),
        "print|prefixed|print|print|package|interface|model.Print|model.Cf_Print|Print");
}

#[test]
fn namespaced_markup_and_taglibs_keep_their_distinct_output() {
    use std::{fs, process::Command};
    let root = std::env::temp_dir().join(format!("phusion_namespaced_markup_{}", std::process::id()));
    let source = root.join("source");
    let output = root.join("output");
    fs::create_dir_all(source.join("tags")).unwrap();
    fs::write(source.join("tags/label.cfm"), r#"<cfoutput>#attributes.value#</cfoutput>"#).unwrap();
    fs::write(source.join("index.cfm"), concat!(
        r##"<cfimport prefix="ui" taglib="./tags"><doc:raw ref="urn:#fragment"/>"##,
        r##"<cfset payload = "label"><cfoutput><box xmlns:doc="urn:doc">"##,
        r##"<doc:Element doc:id = '##literal#1+2#'><cfif true><ui:Label value="#payload#"/></cfif></doc:Element>"##,
        r##"</box></cfoutput>"##,
    )).unwrap();
    let options = Options { recursive: true, app_root: Some(output.clone()), ..Options::default() };
    let mut diagnostics = DiagnosticCollector::new();
    phusion_core::transpile_dir(&source, &output, &options, &mut diagnostics).unwrap();
    let result = Command::new("php").arg(output.join("index.php")).output().unwrap();
    fs::remove_dir_all(root).unwrap();
    assert!(!diagnostics.has_errors(), "{}", diagnostics.render_text());
    assert!(result.status.success() && result.stderr.is_empty(), "{}", String::from_utf8_lossy(&result.stderr));
    assert_eq!(String::from_utf8_lossy(&result.stdout).trim(), concat!(
        r##"<doc:raw ref="urn:#fragment"/><box xmlns:doc="urn:doc">"##,
        r##"<doc:Element doc:id = '#literal3'>label</doc:Element></box>"##,
    ));
}

#[test]
fn cfml_dialect_constructs_keep_their_values_after_conversion() {
    use std::{fs, process::Command};
    let root = std::env::temp_dir().join(format!("phusion_dialect_constructs_{}", std::process::id()));
    let source = root.join("source");
    let output = root.join("output");
    fs::create_dir_all(&source).unwrap();
    fs::write(source.join("Probe.cfc"), r##"<cfcomponent>
        <cffunction name="compute" returntype="string" output="false" api:format="application/json">
            <cfset variables.count = 40>
            <cfset var count = 2>
            <cfset var count += 3>
            <cfscript>
                var count += 4;
                var values = {nested:{1:"one", "01":"leading"}};
                if (true || // the right operand must remain short-circuited
                    neverCalled()) {
                    if (true && // the result still depends on the right operand
                        local.count == 9) {
                        return "#values.nested.1#|#values.nested.01#|#count#|#variables.count#";
                    }
                }
                return "wrong";
            </cfscript>
        </cffunction>
    </cfcomponent>"##).unwrap();
    fs::write(source.join("Flow.cfc"), r#"final component {
        public string function earlyExit(required boolean stop) {
            if (stop) { break; }
            return "after";
        }
        public string function loopAndSwitch() {
            var result = "";
            for (var i=1; i<=3; i++) {
                if (i>1) { break; }
                result = "loop";
            }
            switch (result) {
                case "loop": result &= "|switch"; break;
                default: result = "wrong";
            }
            return result;
        }
    }"#).unwrap();
    fs::write(source.join("index.cfm"), r##"<cfobject type="java" class="java.text.DateFormat" action="create" name="df">
        <cfscript>
            probe = new Probe();
            flow = new Flow();
            meta = getMetadata(probe).functions;
            writeOutput(probe.compute() & "|" & meta[1]["api:format"] & "|");
            writeOutput(serializeJSON(isObject(df.getDateInstance(3))) & "|");
            writeOutput(serializeJSON([flow.earlyExit(false), flow.earlyExit(true)]) & "|");
            writeOutput(flow.loopAndSwitch());
        </cfscript>"##).unwrap();
    let options = Options { recursive: true, app_root: Some(output.clone()), ..Options::default() };
    let mut diagnostics = DiagnosticCollector::new();
    phusion_core::transpile_dir(&source, &output, &options, &mut diagnostics).unwrap();
    let flow = fs::read_to_string(output.join("Flow.php")).unwrap();
    let result = Command::new("php").arg(output.join("index.php")).output().unwrap();
    fs::remove_dir_all(root).unwrap();
    assert!(!diagnostics.has_errors(), "{}", diagnostics.render_text());
    assert!(result.status.success() && result.stderr.is_empty(), "{}", String::from_utf8_lossy(&result.stderr));
    assert!(flow.lines().any(|line| line.contains("function loopAndSwitch(") && line.contains("): string")), "{flow}");
    assert_eq!(String::from_utf8_lossy(&result.stdout).trim(),
        r#"one|leading|9|40|application/json|true|["after",null]|loop|switch"#);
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
        echo implode('|', \Cf\Value::toArray(\Cf\directory_list(__DIR__, false, 'name', '*.cfc')));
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
fn generated_templates_keep_cf_values_and_comma_joined_query_sources() {
    let php = transpile_fixture(r#"
        <cfset stamp = createDateTime(2024, 6, 12, 10, 30, 0)>
        <cfif NOT isSimpleValue(value=stamp) OR isObject(stamp) OR isSimpleValue({}) OR isObject([])>
            <cfthrow message="Expected CFML date and collection types">
        </cfif>
        <cfif listDeleteAt("status.label", 1, "._") NEQ "label" OR listDeleteAt("a.b_c", 1, "._") NEQ "b_c">
            <cfthrow message="Expected ListDeleteAt to honor each separator and preserve the remaining list">
        </cfif>
        <cfset prices = queryNew("itemID,amount", "integer,integer", [{itemID:1,amount:24},{itemID:2,amount:39}])>
        <cfset allowed = queryNew("allowedID", "integer", [{allowedID:2}])>
        <cfquery name="matched" dbtype="query">
            SELECT prices.itemID, prices.amount FROM prices, Allowed WHERE prices.itemID = allowed.allowedID
        </cfquery>
        <cfif matched.recordCount NEQ 1 OR matched.amount[1] NEQ 39>
            <cfthrow message="Expected both input queries to participate in the join">
        </cfif>
        <cfset allowed = queryNew("allowedID", "integer")>
        <cfquery name="emptyResult" dbtype="query">
            SELECT prices.itemID FROM prices, Allowed WHERE prices.itemID = allowed.allowedID
        </cfquery>
        <cfif emptyResult.recordCount NEQ 0 OR NOT listFindNoCase(queryColumnList(emptyResult), "itemID")>
            <cfthrow message="Expected the empty input query to retain its columns">
        </cfif>
    "#);
    let mut process = std::process::Command::new("php")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    std::io::Write::write_all(&mut process.stdin.take().unwrap(), php.as_bytes()).unwrap();
    let result = process.wait_with_output().unwrap();
    assert!(result.status.success() && result.stderr.is_empty(), "{}", String::from_utf8_lossy(&result.stderr));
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
    assert!(php.contains("public mixed $enabled = false;"), "{php}");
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
fn lazy_orm_associations_expose_the_mapped_component_metadata() {
    use std::{fs, process::Command};

    let root = std::env::temp_dir().join(format!("phusion_orm_proxy_metadata_{}", std::process::id()));
    let source = root.join("source");
    let output = root.join("output");
    fs::create_dir_all(&source).unwrap();
    fs::write(
        source.join("Warehouse.cfc"),
        r#"component persistent="true" entityName="InventoryWarehouse" table="warehouses" {
            property name="warehouseID" fieldtype="id";
            public function describe() { return "warehouse"; }
        }"#,
    )
    .unwrap();
    let options = Options {
        app_root: Some(output.clone()),
        runtime_mode: phusion_core::runtime::RuntimeMode::Shared,
        ..Options::default()
    };
    let mut diagnostics = DiagnosticCollector::new();
    phusion_core::transpile_dir(&source, &output, &options, &mut diagnostics).unwrap();
    assert!(!diagnostics.has_errors(), "{}", diagnostics.render_text());

    let probe = output.join("verify.php");
    fs::write(
        &probe,
        r#"<?php
        namespace Doctrine\Persistence {
            interface Proxy {
                public function __load(): void;
                public function __isInitialized(): bool;
            }
        }
        namespace {
            require __DIR__ . '/Warehouse.php';
            class LazyWarehouse extends \App\Warehouse implements \Doctrine\Persistence\Proxy {
                public function __load(): void { throw new \LogicException('Metadata must not hydrate the proxy'); }
                public function __isInitialized(): bool { return false; }
            }
            $proxy = new LazyWarehouse();
            $meta = \Cf\get_metadata($proxy);
            echo $meta['name'], '|', $meta['entityName'], '|', $meta['table'], '|', $meta['properties'][0]['name'];
            foreach ($meta['functions'] as $method) {
                if ($method['name'] === 'describe') echo '|', $method['name'];
            }
        }"#,
    )
    .unwrap();
    let result = Command::new("php").arg(probe).output();
    fs::remove_dir_all(root).unwrap();
    let result = result.expect("run PHP");
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&result.stdout).trim(),
        "Warehouse|InventoryWarehouse|warehouses|warehouseID|describe"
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
fn function_style_savecontent_captures_nested_output() {
    let php = transpile_fixture(r#"<cfscript>
        writeOutput("before|");
        target = "variables.inner";
        cfsavecontent(variable="variables.outer") {
            writeOutput("[");
            CFSaveContent(VARIABLE=target) {
                writeOutput("inner");
            }
            writeOutput(inner & "]");
        }
        savecontent variable="control" {
            writeOutput("control");
        }
        writeOutput(outer & "|" & inner & "|" & control & "|");
    </cfscript><cfsavecontent variable="markup">tag</cfsavecontent><cfoutput>#markup#</cfoutput>"#);
    let mut process = std::process::Command::new("php")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    std::io::Write::write_all(&mut process.stdin.take().unwrap(), php.as_bytes()).unwrap();
    let output = process.wait_with_output().unwrap();
    assert!(
        output.status.success() && output.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "before|[inner]|inner|control|tag");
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


mod grammar_compatibility {
    use std::fs;
    use std::io::Write;
    use std::process::{Command, Stdio};

    use phusion_core::cli::Options;
    use phusion_core::diagnostics::DiagnosticCollector;
    use phusion_core::runtime::RuntimeMode;
    use phusion_core::{transpile_dir, transpile_str};

    fn transpile(source: &str, file: &str, options: &Options) -> String {
        let mut diagnostics = DiagnosticCollector::new();
        let (php, _) = transpile_str(source, file, options, &mut diagnostics)
            .unwrap_or_else(|error| panic!("{error}\n{}", diagnostics.render_text()));
        assert!(!diagnostics.has_errors(), "{}", diagnostics.render_text());
        php
    }

    fn run_inline(source: &str) -> String {
        let php = transpile(source, "index.cfm", &Options::default());
        let mut process = Command::new("php")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        process
            .stdin
            .take()
            .unwrap()
            .write_all(php.as_bytes())
            .unwrap();
        checked_stdout(process.wait_with_output().unwrap())
    }

    fn checked_stdout(output: std::process::Output) -> String {
        assert!(
            output.status.success() && output.stderr.is_empty(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap()
    }

    #[test]
    fn collection_lowering_uses_native_storage_and_preserves_aliases() {
        let source = r#"<cfscript>
            cfsetting(showdebugoutput=false);
            list = [1];
            alias = list;
            arrayAppend(alias, 2);
            fields = {"DisplayName": "first"};
            fields["displayNAME"] = "second";
            writeOutput(serializeJSON([list[1], list[2], fields["DISPLAYNAME"], structCount(fields)]));
        </cfscript>"#;
        let php = transpile(source, "index.cfm", &Options::default());
        assert!(!php.contains("ArrayObject"));
        assert!(php.contains("serialize_json(["));
        assert_eq!(run_inline(source), r#"[1,2,"second",1]"#);
    }

    #[test]
    fn quoted_struct_keys_keep_their_spelling_when_serialized() {
        let source = r#"<cfscript>
            fields = {"DisplayName": "first", "API.Token": "external"};
            fields["displayNAME"] = "updated";
            fields["NewKey"] = 4;
            key = "RequestID";
            fields[key] = 3;
            strict = structNew("casesensitive");
            strict["Code"] = 1;
            strict["code"] = 2;
            writeOutput(serializeJSON([
                fields, fields["DISPLAYNAME"], fields.displayname,
                strict["Code"], strict["code"], structKeyExists(strict, "CODE")
            ]));
        </cfscript>"#;
        assert_eq!(
            run_inline(source),
            r#"[{"DisplayName":"updated","API.Token":"external","NewKey":4,"RequestID":3},"updated","updated",1,2,false]"#
        );
    }

    #[test]
    fn bare_and_dot_keys_follow_the_templates_case_directive() {
        let source = r#"<cfscript>
            person = {UserName: "Ada"};
            person.Address.Line1 = "Main";
            person.DisplayName = "First";
            person["displayname"] = "Updated";
            strict = structNew("casesensitive");
            strict.Name = 1;
            strict.name = 2;
            strict.Rows = [0];
            strict.Rows[1] = 3;
            writeOutput(serializeJSON([person, strict.Name, strict.name, strict.Rows[1]]));
        </cfscript>"#;
        assert_eq!(
            run_inline(source),
            r#"[{"USERNAME":"Ada","ADDRESS":{"LINE1":"Main"},"DISPLAYNAME":"Updated"},2,2,3]"#
        );
        let preserved = format!(r#"<cfprocessingdirective preserveCase="true">{source}"#);
        assert_eq!(
            run_inline(&preserved),
            r#"[{"UserName":"Ada","Address":{"Line1":"Main"},"DisplayName":"Updated"},1,2,3]"#
        );
    }

    #[test]
    fn http_urls_keep_remote_cfml_extensions() {
        let options = Options { omit_runtime: true, ..Options::default() };
        let php = transpile(
            r##"<cfhttp url="https://api.example.test/search.cfm?q=1"><cfscript>
                endpoint = "https://api.example.test/query.cfm?callback=remote.cfm";
                cfhttp(url=endpoint);
                origin = "https://api.example.test";
                cfhttp(url="#origin#/data.cfm?format=json");
                dynamicEndpoint = "#origin#/external.cfm?format=json";
                cfhttp(url=dynamicEndpoint);
            </cfscript>"##,
            "index.cfm",
            &options,
        );
        assert!(php.contains(r#""https://api.example.test/search.cfm?q=1""#), "{php}");
        assert!(php.contains(r#""https://api.example.test/query.cfm?callback=remote.cfm""#), "{php}");
        assert!(php.contains(r#""/data.cfm?format=json""#), "{php}");
        assert!(php.contains(r#""/external.cfm?format=json""#), "{php}");
        assert!(!php.contains("search.php"), "{php}");
    }

    #[test]
    fn script_tags_use_existing_tag_lowering() {
        let source = r#"<cfscript>
            cfloop(from=1, to=2, index="i") { writeOutput(i); }
            loop from=3 to=4 item="i" { writeOutput(i); }
            cflock(name="grammar-probe", type="exclusive", timeout=1) { writeOutput("|lock|"); }
            cfsilent() { writeOutput("hidden"); }
            cfsavecontent(variable="captured") { writeOutput("saved"); }
            writeOutput(captured);
        </cfscript>"#;
        assert_eq!(run_inline(source), "1234|lock|saved");

        let options = Options {
            omit_runtime: true,
            ..Options::default()
        };
        let php = transpile(
            r#"<cfscript>
            cfhttp(url="http://localhost", method="get", result="response", throwOnError=true);
            cfhttp(url="http://localhost") { cfhttpparam(type="url", name="k", value=1); }
            cfcookie(name="probe", value="one", httpOnly=false);
            </cfscript>"#,
            "index.cfm",
            &options,
        );
        assert!(php.contains(r"$response = \Cf\Http::run('get',"), "{php}");
        assert!(php.contains("'name' => 'k'"), "{php}");
        assert!(php.contains("'throwonerror' => true"), "{php}");
        assert!(php.contains("setcookie("), "{php}");

        let mut diagnostics = DiagnosticCollector::new();
        transpile_str(
            r#"<cfscript>cferror(template="error.cfm");</cfscript>"#,
            "index.cfm",
            &options,
            &mut diagnostics,
        )
        .unwrap();
        assert!(diagnostics
            .render_text()
            .contains("Unsupported tag: <cferror>"));
    }

    #[test]
    fn tag_options_preserve_capture_and_query_loop_behavior() {
        let source = r##"<cfset captured="start|"><cfsavecontent variable="captured" append="true" trim="true">  end  </cfsavecontent><cfscript>
            target = "captured";
            trimIt = true;
            cfsavecontent(variable=target, append=true, trim=trimIt) { writeOutput("  ! "); }
            cfloop(times=2) { writeOutput("x"); }
            cfflush();
        </cfscript><cfloop list="red,blue" index="i" item="color"><cfoutput>#i#:#color#|</cfoutput></cfloop><cfset s={"key":"value"}><cfloop struct="#s#" index="keyName" item="entry"><cfoutput>#keyName#=#entry#|</cfoutput></cfloop><cfset rows=queryNew("team,person","varchar,varchar",[["A","Ada"],["A","Bea"],["B","Cam"]])><cfloop query="rows" group="team"><cfoutput>#team#|</cfoutput></cfloop><cfloop query="rows" maxrows="1"><cfoutput>#person#|</cfoutput></cfloop><cfoutput query="rows" group="team">#team#: <cfoutput>#person# </cfoutput>|</cfoutput><cfoutput>#captured#</cfoutput>"##;
        assert_eq!(
            run_inline(source),
            "xx1:red|2:blue|key=value|A|B|Ada|A: Ada Bea |B: Cam |start|end!"
        );
    }

    #[test]
    fn timeout_checks_body_deadlines_without_changing_variable_scope() {
        let source = r#"<cfscript>
            value = "before";
            cftimeout(timespan=1) { value = "inside"; }
            cftimeout(timespan=0.005, onTimeout=function(duration) { writeOutput("timeout|"); }) {
                sleep(30);
                writeOutput("late");
            }
            cftimeout(onError=function(error) { writeOutput(error.message & "|"); }) {
                throw(message="caught");
            }
            writeOutput(value);
        </cfscript>"#;
        assert_eq!(run_inline(source), "timeout|caught|inside");
    }

    #[cfg(unix)]
    #[test]
    fn multipart_mail_renders_separate_mime_alternatives() {
        let source = r#"<cfmail to="to@example.test" from="from@example.test" subject="fixture"><cfmailpart type="text/plain">Plain fixture</cfmailpart><cfif true><cfmailpart type="text/html"><b>HTML fixture</b></cfmailpart></cfif></cfmail>"#;
        let php = transpile(source, "index.cfm", &Options::default());
        let path = std::env::temp_dir().join(format!("phusion_mail_{}.txt", std::process::id()));
        let quoted_path = path.to_string_lossy().replace('\'', "'\\''");
        let mut process = Command::new("php")
            .arg("-d")
            .arg(format!("sendmail_path=cat > '{quoted_path}'"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        process.stdin.take().unwrap().write_all(php.as_bytes()).unwrap();
        checked_stdout(process.wait_with_output().unwrap());
        let message = fs::read_to_string(&path).unwrap();
        fs::remove_file(path).unwrap();
        assert!(message.contains("Content-Type: multipart/alternative;"), "{message}");
        assert!(message.contains("Content-Type: text/plain; charset=UTF-8"), "{message}");
        assert!(message.contains("Content-Type: text/html; charset=UTF-8"), "{message}");
        assert!(message.contains("Plain fixture") && message.contains("<b>HTML fixture</b>"), "{message}");
        assert!(!message.contains("<cfmailpart"), "{message}");
    }

    #[test]
    fn omitted_loop_clauses_and_labels_preserve_control_flow() {
        let source = r#"<cfscript>
            ; ; i=1;
            for (; i<=2; i++) writeOutput(i);
            for (i=3; ; i++) { writeOutput(i); if (i==4) break; }
            for (i=5; i<=6; ) { writeOutput(i); i++; }
            do i--; while (i > 5);
            writeOutput(i);
            while ( // comment before the condition
                false) { writeOutput("hidden"); }
            outer: for (i=7; i<=9; i++) {
                for (j=1; j<=2; j++) {
                    switch (i) {
                        case 7: writeOutput(i); continue outer;
                        case 8: writeOutput(i); break outer;
                    }
                }
            }
        </cfscript><cfloop from="1" to="2" index="i" label="tagLoop"><cfloop from="1" to="2" index="j"><cfoutput>#i#</cfoutput><cfcontinue "tagLoop"></cfloop></cfloop>"#;
        assert_eq!(run_inline(source), "12345657812");
    }

    #[test]
    fn local_declarations_assignment_chains_retry_and_islands_execute() {
        let source = r#"<cfscript>
            function capture(value,) {
                var fresh;
                var outer = local.inner = value;
                return serializeJSON([structKeyExists(local, "fresh"), local.fresh, outer, inner]);
            }
            writeOutput(capture(1 + // comment after the operator
                2));
            i=0;
            history="";
            try {
                i++;
                history &= "t";
                if (i==1) throw(message="again");
            } catch (any e) {
                history &= "c";
                retry;
            } finally {
                history &= "f";
            }
            if (true) {
                ```<strong><cfoutput>#history#</cfoutput></strong>```
            }
        </cfscript><cfif true>ok</cfif >"#;
        assert_eq!(
            run_inline(source),
            r#"[true,"",3,3]<strong>tctf</strong>ok"#
        );
    }

    #[test]
    fn directory_conversion_links_script_templates_and_static_fields() {
        let root = std::env::temp_dir().join(format!("phusion_grammar_{}", std::process::id()));
        let input = root.join("input");
        let output = root.join("output");
        fs::create_dir_all(input.join("views")).unwrap();
        fs::write(input.join("views/shared.cfm"), "markup|").unwrap();
        fs::write(input.join("views/shared.cfs"), r#"writeOutput("script|");"#).unwrap();
        fs::write(input.join("views/header.cfm"), "header|").unwrap();
        fs::write(input.join("views/lines.txt"), "first\nsecond\n").unwrap();
        fs::write(
            input.join("marker.cfm"),
            "<cfoutput>#attributes.value#</cfoutput>",
        )
        .unwrap();
        fs::write(
            input.join("Base.cfc"),
            r#"<cfcomponent><cfstatic><cfset static.label="static"></cfstatic><cffunction name="displayLabel"><cfreturn "method"></cffunction></cfcomponent>"#,
        )
        .unwrap();
        fs::write(
            input.join("Child.cfc"),
            r#"component extends="Base" { static { static.other="child"; } }"#,
        )
        .unwrap();
        fs::write(
            input.join("index.cfm"),
            r##"<cfinclude template=views/header.cfm /><cfinclude template=views/header.cfm runOnce="true"><cf_marker value="self|" /><cfscript>
                cfinclude(template="views/header.cfm",runOnce=true);
                cf_marker(value="tag|");
                cf_marker(value="pair|") { writeOutput("body|"); }
                cfinclude(template="views/shared.cfm");
                cfinclude(template="views/shared.cfs");
                ext = "cfs";
                cfinclude(template="/views/shared." & ext);
                method = (new Child()).displayLabel;
                writeOutput(Child::label & "|" & Child::other & "|" & method());
                cfdirectory(action="list",directory=getDirectoryFromPath(getCurrentTemplatePath()) & "views",name="files",filter="lines.txt");
                writeOutput("|" & files.recordCount & "|");
            </cfscript><cfloop file="#expandPath("views/lines.txt")#" index="line" startLine="2"><cfoutput>#line#</cfoutput></cfloop>"##,
        )
        .unwrap();

        let options = Options {
            recursive: true,
            copy_all: true,
            runtime_mode: RuntimeMode::Shared,
            ..Options::default()
        };
        let mut diagnostics = DiagnosticCollector::new();
        let conversion = transpile_dir(&input, &output, &options, &mut diagnostics);
        let result = Command::new("php").arg(output.join("index.php")).output();
        fs::remove_dir_all(root).unwrap();
        conversion.unwrap();
        assert!(!diagnostics.has_errors(), "{}", diagnostics.render_text());
        assert_eq!(
            checked_stdout(result.unwrap()),
            "header|self|self|tag|pair|body|pair|markup|script|script|static|child|method|1|second"
        );
    }
}
