//! PDO DSN builders for CF datasource configs (mysql / pgsql / sqlsrv / sqlite).
//!
//! Mirrors the runtime `\\Cf\\dsn` / `\\Cf\\normalize_driver` helpers emitted in PHP.

use std::collections::HashMap;

/// Normalize a CF/JDBC-ish driver label to a PDO family name.
pub fn normalize_driver(raw: &str) -> Result<&'static str, String> {
    let d = raw.trim().to_lowercase();
    let d = d
        .trim_start_matches("jdbc:")
        .trim_start_matches("com.mysql.jdbc.")
        .trim_start_matches("com.mysql.cj.jdbc.")
        .trim_start_matches("org.postgresql.")
        .trim_start_matches("com.microsoft.sqlserver.jdbc.");
    if d.is_empty() {
        return Err("missing datasource driver".to_string());
    }
    if d.contains("mysql") || d == "mariadb" || d == "myql" {
        return Ok("mysql");
    }
    if d.contains("postgres") || d == "pgsql" || d == "pg" {
        return Ok("pgsql");
    }
    if d.contains("sqlserver")
        || d.contains("mssql")
        || d == "sqlsrv"
        || d.contains("sqlserverdriver")
    {
        return Ok("sqlsrv");
    }
    if d.contains("sqlite") {
        return Ok("sqlite");
    }
    Err(format!("unsupported datasource driver: {raw}"))
}

/// Build a PDO DSN from a CF-like datasource config map.
///
/// Recognized keys: `dsn` (override), `driver`/`type`/`dbtype`/`class`,
/// `host`/`server`, `port`, `database`/`dbname`, `charset`,
/// `path`/`file` (sqlite).
pub fn build_dsn(cfg: &HashMap<String, String>) -> Result<String, String> {
    if let Some(dsn) = cfg_get(cfg, &["dsn"]) {
        if !dsn.is_empty() {
            return Ok(dsn.to_string());
        }
    }
    let driver_raw = cfg_get(cfg, &["driver", "type", "dbtype", "class"]).unwrap_or("");
    let driver = normalize_driver(driver_raw)?;
    match driver {
        "mysql" => {
            let host = cfg_get(cfg, &["host", "server"]).unwrap_or("127.0.0.1");
            let port = cfg_get(cfg, &["port"]).unwrap_or("3306");
            let db = cfg_get(cfg, &["database", "dbname"]).unwrap_or("");
            let charset = cfg_get(cfg, &["charset"]).unwrap_or("utf8mb4");
            let mut dsn = format!("mysql:host={host};port={port}");
            if !db.is_empty() {
                dsn.push_str(&format!(";dbname={db}"));
            }
            if !charset.is_empty() {
                dsn.push_str(&format!(";charset={charset}"));
            }
            Ok(dsn)
        }
        "pgsql" => {
            let host = cfg_get(cfg, &["host", "server"]).unwrap_or("127.0.0.1");
            let port = cfg_get(cfg, &["port"]).unwrap_or("5432");
            let db = cfg_get(cfg, &["database", "dbname"]).unwrap_or("");
            let mut dsn = format!("pgsql:host={host};port={port}");
            if !db.is_empty() {
                dsn.push_str(&format!(";dbname={db}"));
            }
            Ok(dsn)
        }
        "sqlsrv" => {
            let host = cfg_get(cfg, &["host", "server"]).unwrap_or("127.0.0.1");
            let port = cfg_get(cfg, &["port"]).unwrap_or("1433");
            let db = cfg_get(cfg, &["database", "dbname"]).unwrap_or("");
            let mut dsn = format!("sqlsrv:Server={host},{port}");
            if !db.is_empty() {
                dsn.push_str(&format!(";Database={db}"));
            }
            Ok(dsn)
        }
        "sqlite" => {
            let path = cfg_get(cfg, &["path", "file", "database", "dbname"]).unwrap_or(":memory:");
            if path == ":memory:" || path.eq_ignore_ascii_case("memory") {
                Ok("sqlite::memory:".to_string())
            } else {
                Ok(format!("sqlite:{path}"))
            }
        }
        other => Err(format!("unsupported datasource driver: {other}")),
    }
}

fn cfg_get<'a>(cfg: &'a HashMap<String, String>, keys: &[&str]) -> Option<&'a str> {
    for k in keys {
        for (ck, cv) in cfg {
            if ck.eq_ignore_ascii_case(k) {
                return Some(cv.as_str());
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn mysql_dsn() {
        let d = build_dsn(&cfg(&[
            ("driver", "mysql"),
            ("host", "db.local"),
            ("port", "3307"),
            ("database", "app"),
        ]))
        .unwrap();
        assert_eq!(d, "mysql:host=db.local;port=3307;dbname=app;charset=utf8mb4");
    }

    #[test]
    fn mariadb_alias() {
        assert_eq!(normalize_driver("mariadb").unwrap(), "mysql");
        assert_eq!(normalize_driver("myql").unwrap(), "mysql");
    }

    #[test]
    fn pgsql_dsn() {
        let d = build_dsn(&cfg(&[
            ("type", "postgresql"),
            ("host", "127.0.0.1"),
            ("database", "cf"),
        ]))
        .unwrap();
        assert_eq!(d, "pgsql:host=127.0.0.1;port=5432;dbname=cf");
    }

    #[test]
    fn sqlsrv_dsn() {
        let d = build_dsn(&cfg(&[
            ("driver", "mssql"),
            ("server", "sql"),
            ("database", "erp"),
        ]))
        .unwrap();
        assert_eq!(d, "sqlsrv:Server=sql,1433;Database=erp");
    }

    #[test]
    fn sqlite_file_and_memory() {
        assert_eq!(
            build_dsn(&cfg(&[("driver", "sqlite"), ("path", "/tmp/a.db")])).unwrap(),
            "sqlite:/tmp/a.db"
        );
        assert_eq!(
            build_dsn(&cfg(&[("driver", "sqlite3"), ("path", ":memory:")])).unwrap(),
            "sqlite::memory:"
        );
        assert_eq!(
            build_dsn(&cfg(&[("driver", "sqlite")])).unwrap(),
            "sqlite::memory:"
        );
    }

    #[test]
    fn raw_dsn_override() {
        let d = build_dsn(&cfg(&[
            ("driver", "mysql"),
            ("dsn", "pgsql:host=x;dbname=y"),
        ]))
        .unwrap();
        assert_eq!(d, "pgsql:host=x;dbname=y");
    }

    #[test]
    fn unknown_driver_errors() {
        assert!(build_dsn(&cfg(&[("driver", "oracle")])).is_err());
    }
}
