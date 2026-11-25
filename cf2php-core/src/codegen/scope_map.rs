use crate::codegen::emit_ctx;
use crate::diagnostics::{codes, DiagnosticCollector};

/// Known CGI/server variable names that map directly to `$_SERVER`.
const KNOWN_SERVER_VARS: &[(&str, &str)] = &[
    ("server_name", "SERVER_NAME"),
    ("server_port", "SERVER_PORT"),
    ("server_software", "SERVER_SOFTWARE"),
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
    match scope.to_lowercase().as_str() {
        // Page/variables scope is a real array so structKeyExists(variables, ...) works.
        // Identifiers are lowercased to mirror CF case-insensitive lookup.
        // Inside functions, unscoped names resolve local → arguments → variables (CF).
        "" if emit_ctx::in_function() => format!(
            "\\Cf\\var_get('{}', isset($local) ? $local : null, isset($arguments) ? $arguments : null)",
            name.to_lowercase()
        ),
        "" => format!("${}", name.to_lowercase()),
        // Inside a CFC, `variables` is per-instance private state — not the page scope.
        "variables" if emit_ctx::in_class() => {
            format!("$this->variables['{}']", name.to_lowercase())
        }
        "variables" => format!("$GLOBALS['variables']['{}']", name.to_lowercase()),
        "local" => format!("$local['{}']", name.to_lowercase()),
        "arguments" => format!("$arguments['{}']", name.to_lowercase()),

        "url" => format!("$_GET['{}']", name),
        "form" => format!("$_POST['{}']", name),
        "session" => format!("$_SESSION['{}']", name),
        // CF application / request scopes are case-insensitive like variables.
        "application" => format!(
            "\\Cf\\ApplicationScope::bag()['{}']",
            name.to_lowercase()
        ),
        "request" => format!("\\Cf\\Request::bag()['{}']", name.to_lowercase()),
        "cookie" => format!("$_COOKIE['{}']", name),
        "this" => format!("$this->{}", name),

        // Custom tag / cfmodule scopes
        "attributes" => format!("$attributes['{}']", name.to_lowercase()),
        "caller" => format!("$caller['{}']", name.to_lowercase()),
        "thistag" => format!("$thisTag['{}']", name.to_lowercase()),

        "server" => {
            if let Some(sv) = lookup_server_var(name) {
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
            if let Some(sv) = lookup_server_var(name) {
                format!("$_SERVER['{}']", sv)
            } else {
                diag.warning(
                    codes::W004,
                    file,
                    line,
                    col,
                    &format!("Unknown CGI variable: cgi.{}", name),
                );
                format!("/* CGI var: {} — no PHP equivalent */ null", name)
            }
        }

        "client" => {
            diag.warning(
                codes::W004,
                file,
                line,
                col,
                &format!("client scope has no direct PHP equivalent: client.{}", name),
            );
            format!("/* client scope: {} — no direct PHP equivalent */ null", name)
        }

        unknown => {
            diag.warning(
                codes::W004,
                file,
                line,
                col,
                &format!("Unknown scope '{}' for variable '{}'", unknown, name),
            );
            format!("/* unknown scope: {}.{} */ ${}", unknown, name, name)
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
        assert_eq!(map("", "myVar"), "$myVar");
    }

    #[test]
    fn variables_scope() {
        assert_eq!(map("variables", "x"), "$GLOBALS['variables']['x']");
    }

    #[test]
    fn url_scope() {
        assert_eq!(map("url", "id"), "$_GET['id']");
    }

    #[test]
    fn form_scope() {
        assert_eq!(map("form", "email"), "$_POST['email']");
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
        assert_eq!(map("request", "flag"), "\\Cf\\Request::bag()['flag']");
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
