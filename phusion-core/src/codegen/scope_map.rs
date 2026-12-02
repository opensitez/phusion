use crate::codegen::emit_ctx;
use crate::diagnostics::{codes, DiagnosticCollector};

const SERVER_OS: &str = "['name' => \\PHP_OS, 'arch' => \\php_uname('m'), 'version' => \\php_uname('r')]";

/// Bare identifier that is a CF scope root (`url`, `form`, …) → PHP bag expression.
fn bare_scope_root(name: &str) -> Option<&'static str> {
    match name.to_lowercase().as_str() {
        "url" => Some("$_GET"),
        "form" => Some("$_POST"),
        "cookie" => Some("$_COOKIE"),
        "session" => Some("$_SESSION"),
        "application" => Some("$application"),
        "request" => Some("$request"),
        "cgi" => Some("$_SERVER"),
        "server" => Some(concat!(
            "['coldfusion' => \\Cf\\server_coldfusion(), 'lucee' => \\Cf\\server_lucee(), ",
            "'os' => ['name' => \\PHP_OS, 'arch' => \\php_uname('m'), 'version' => \\php_uname('r')]]"
        )),
        "local" => Some("$local"),
        "attributes" => Some("$attributes"),
        "caller" => Some("$caller"),
        "thistag" => Some("$thisTag"),
        "client" => Some("\\Cf\\ClientScope::bag()"),
        _ => None,
    }
}

pub(super) fn is_scope_root(name: &str) -> bool {
    bare_scope_root(name).is_some()
        || matches!(name, "variables" | "arguments" | "this" | "super" | "cfcatch")
}

/// Known CGI/server variable names that map directly to `$_SERVER`.
const KNOWN_SERVER_VARS: &[(&str, &str)] = &[
    ("server_name", "SERVER_NAME"),
    ("server_port", "SERVER_PORT"),
    ("server_port_secure", "SERVER_PORT_SECURE"),
    ("server_software", "SERVER_SOFTWARE"),
    ("https", "HTTPS"),
    ("http_host", "HTTP_HOST"),
    ("http_user_agent", "HTTP_USER_AGENT"),
    ("http_accept", "HTTP_ACCEPT"),
    ("http_referer", "HTTP_REFERER"),
    ("http_accept_language", "HTTP_ACCEPT_LANGUAGE"),
    ("remote_addr", "REMOTE_ADDR"),
    ("remote_host", "REMOTE_HOST"),
    ("script_name", "SCRIPT_NAME"),
    ("path_info", "PATH_INFO"),
    ("query_string", "QUERY_STRING"),
    ("request_method", "REQUEST_METHOD"),
    ("content_type", "CONTENT_TYPE"),
    ("content_length", "CONTENT_LENGTH"),
    ("auth_type", "AUTH_TYPE"),
    ("remote_user", "REMOTE_USER"),
];

/// CF `server.coldfusion` / `server.lucee` product bags (not $_SERVER keys).
fn map_server_product(name: &str) -> Option<&'static str> {
    match name.to_lowercase().as_str() {
        "coldfusion" => Some("\\Cf\\server_coldfusion()"),
        "lucee" => Some("\\Cf\\server_lucee()"),
        "os" => Some(SERVER_OS),
        _ => None,
    }
}

fn lookup_server_var(name: &str) -> Option<&'static str> {
    let lower = name.to_lowercase();
    KNOWN_SERVER_VARS
        .iter()
        .find(|(k, _)| *k == lower.as_str())
        .map(|(_, v)| *v)
}

/// Map a ColdFusion scope prefix and variable name to a PHP expression string.
///
/// # Arguments
/// * `scope` – the scope prefix (e.g. `"url"`, `"form"`, `"session"`). Pass `""` for no scope.
/// * `name`  – the variable name within the scope.
/// * `file`, `line`, `col` – location for diagnostics.
/// * `diag`  – diagnostic collector; receives W004 for unknown scopes.
pub fn map_scope(
    scope: &str,
    name: &str,
    file: &str,
    line: u32,
    col: u32,
    diag: &mut DiagnosticCollector,
) -> String {
    map_access(scope, name, file, line, col, diag, false)
}

pub fn map_scope_lvalue(
    scope: &str,
    name: &str,
    file: &str,
    line: u32,
    col: u32,
    diag: &mut DiagnosticCollector,
) -> String {
    map_access(scope, name, file, line, col, diag, true)
}

fn map_access(
    scope: &str,
    name: &str,
    file: &str,
    line: u32,
    col: u32,
    diag: &mut DiagnosticCollector,
    write: bool,
) -> String {
    match scope.to_lowercase().as_str() {
        // Bare `this` / `super` in a CFC are the instance / parent.
        "" if emit_ctx::in_class() && name.eq_ignore_ascii_case("this") => "$this".to_string(),
        "" if emit_ctx::in_class() && name.eq_ignore_ascii_case("super") => "$this".to_string(),
        "" if name.eq_ignore_ascii_case("arguments") => emit_ctx::arguments_scope_php(),
        "" if !write && emit_ctx::in_class() && name.eq_ignore_ascii_case("variables") => {
            "get_object_vars($this)".to_string()
        }
        "" if !write && !emit_ctx::in_function() && name.eq_ignore_ascii_case("variables") => {
            "\\Cf\\template_variable_slots(get_defined_vars())".to_string()
        }
        // Bare CF scope root (`structKeyExists(url, …)`, `isDefined("form")`, scan(url)) —
        // never `$this->url` / `$this->form`.
        "" if bare_scope_root(name).is_some() => bare_scope_root(name).unwrap().to_string(),
        "" if emit_ctx::static_initializer_slot(name) => format!("self::${}", emit_ctx::php_ident(name)),
        // CFC methods: formals / `var` locals → `$name`; else `$this->name`.
        "" if emit_ctx::in_class() && emit_ctx::in_function() => {
            if let Some(sp) = emit_ctx::formal_spelling(name) {
                format!("${}", sp)
            } else if let Some(sp) = emit_ctx::local_spelling(name) {
                format!("${}", sp)
            } else if name.eq_ignore_ascii_case("local") {
                "$local".to_string()
            } else if !write && emit_ctx::has_computed_capture() && !emit_ctx::in_static_method() {
                let local = emit_ctx::php_ident(name);
                let args = emit_ctx::arguments_scope_php();
                let property = emit_ctx::current_component_property(name);
                format!("(${local} ?? {args}['{local}'] ?? $this->{property})")
            } else {
                format!("$this->{}", emit_ctx::current_component_property(name))
            }
        }
        // CFC constructor / init body: real instance properties.
        "" if emit_ctx::in_class() => {
            format!("$this->{}", emit_ctx::current_component_property(name))
        }
        // Page: plain PHP variables — never $GLOBALS.
        "" => format!("${}", emit_ctx::php_ident(name)),
        // CFC `variables.x` / page `variables.x` → real property / plain var.
        "variables" if emit_ctx::in_class() => {
            format!("$this->{}", emit_ctx::current_component_property(name))
        }
        "variables" => format!("${}", emit_ctx::php_ident(name)),
        // `local.foo` / `var foo` → plain `$foo` (PHP function scope is already local).
        "local" => format!("${}", emit_ctx::php_ident(name)),
        // Declared formals → real PHP `$configBean` (not `$arguments['configBean']`).
        "arguments" => {
            if name.is_empty() {
                emit_ctx::arguments_scope_php()
            } else if let Some(sp) = emit_ctx::formal_spelling(name) {
                format!("${}", sp)
            } else {
                format!("{}['{}']", emit_ctx::arguments_scope_php(), name.to_lowercase())
            }
        }

        "session" => format!("$_SESSION['{}']", name.to_lowercase()),
        // Scope bags stay lowercase keys (CF case-insensitive).
        "application" => format!("$application['{}']", name.to_lowercase()),
        "request" => format!("$request['{}']", name.to_lowercase()),
        "url" => format!("$_GET['{}']", name.to_lowercase()),
        "form" => format!("$_POST['{}']", name.to_lowercase()),
        "cookie" => format!("$_COOKIE['{}']", name.to_lowercase()),
        // `this.foo` → real PHP property (source spelling).
        "this" => format!("$this->{}", emit_ctx::current_component_property(name)),

        // Lucee/Adobe `static.foo` → native PHP static property.
        "static" => format!("self::${}", emit_ctx::php_ident(name)),

        // Custom tag / cfmodule scopes
        "attributes" => format!("$attributes['{}']", name.to_lowercase()),
        "caller" => format!("$caller['{}']", name.to_lowercase()),
        "thistag" => format!("$thisTag['{}']", name.to_lowercase()),

        "server" => {
            if let Some(php) = map_server_product(name) {
                php.to_string()
            } else if let Some(sv) = lookup_server_var(name) {
                format!("$_SERVER['{}']", sv)
            } else {
                diag.warning(
                    codes::W004,
                    file,
                    line,
                    col,
                    &format!("Unknown server scope variable: server.{}", name),
                );
                format!("$_SERVER['{}'] /* stub */", name.to_uppercase())
            }
        }

        "cgi" => {
            // Boot already normalizes .cfm→.php on SCRIPT_NAME / PATH_INFO.
            // Missing CGI keys are empty strings in CF — never warn/notice on unset.
            let key = if let Some(sv) = lookup_server_var(name) {
                sv.to_owned()
            } else {
                diag.warning(
                    codes::W004,
                    file,
                    line,
                    col,
                    &format!("Unknown CGI variable: cgi.{}", name),
                );
                name.to_uppercase()
            };
            if write {
                format!("$_SERVER['{key}']")
            } else {
                format!("($_SERVER['{key}'] ?? '')")
            }
        }

        "client" => format!(
            "\\Cf\\ClientScope::bag()['{}']",
            name.to_lowercase()
        ),

        unknown => {
            // Not a CF scope — a normal struct/object (e.g. sessionData.mura.x).
            // Never emit `$foo.bar` (invalid PHP).
            diag.warning(
                codes::W004,
                file,
                line,
                col,
                &format!("Unknown scope '{}' for variable '{}'", unknown, name),
            );
            let base = if emit_ctx::in_class() {
                format!("$this->{}", emit_ctx::current_component_property(unknown))
            } else {
                format!("${}", emit_ctx::php_ident(unknown))
            };
            let keys: String = name
                .split('.')
                .filter(|p| !p.is_empty())
                .map(|p| format!("['{}']", p.to_lowercase()))
                .collect();
            format!("{}{}", base, keys)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diagnostics::DiagnosticCollector;

    fn map(scope: &str, name: &str) -> String {
        let mut diag = DiagnosticCollector::new();
        map_scope(scope, name, "test.cfm", 1, 1, &mut diag)
    }

    #[test]
    fn bare_variable() {
        assert_eq!(map("", "myVar"), "$myvar");
    }

    #[test]
    fn variables_scope() {
        assert_eq!(map("variables", "x"), "$x");
    }

    #[test]
    fn bare_component_variables_reads_native_properties() {
        emit_ctx::with_in_class(true, || {
            assert_eq!(map("", "variables"), "get_object_vars($this)");
            assert_eq!(map("variables", "x"), "$this->x");
        });
    }

    #[test]
    fn url_scope() {
        assert_eq!(map("url", "id"), "\\Cf\\SuperBag::bag('get')['id']");
        assert_eq!(map("url", "Foo"), "\\Cf\\SuperBag::bag('get')['foo']");
    }

    #[test]
    fn form_scope() {
        assert_eq!(map("form", "email"), "\\Cf\\SuperBag::bag('post')['email']");
    }

    #[test]
    fn cookie_scope() {
        assert_eq!(
            map("cookie", "CFID"),
            "\\Cf\\SuperBag::bag('cookie')['cfid']"
        );
    }

    #[test]
    fn session_scope() {
        assert_eq!(map("session", "userId"), "$_SESSION['userId']");
    }

    #[test]
    fn application_scope_uses_cf_object() {
        assert_eq!(
            map("application", "booted"),
            "\\Cf\\ApplicationScope::bag()['booted']"
        );
    }

    #[test]
    fn request_scope_uses_cf_object() {
        assert_eq!(map("request", "flag"), "$request['flag']");
    }

    #[test]
    fn client_scope_uses_cf_object() {
        assert_eq!(map("client", "hitCount"), "\\Cf\\ClientScope::bag()['hitcount']");
    }

    #[test]
    fn this_scope() {
        assert_eq!(map("this", "name"), "$this->name");
    }

    #[test]
    fn server_known() {
        assert_eq!(map("server", "remote_addr"), "$_SERVER['REMOTE_ADDR']");
    }

    #[test]
    fn determinism() {
        // Same input → same output every time
        assert_eq!(map("url", "foo"), map("url", "foo"));
        assert_eq!(map("session", "bar"), map("session", "bar"));
    }
}
