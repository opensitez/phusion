<?php
/** Cf runtime group: sql — Datasources + PDO helpers; embedded into phusion. */
namespace Cf;

final class Datasources
{
    /** @var array<string,mixed> */
    private static $map = [];
    /** @var string|null */
    private static $default = null;
    /** @var array<string,\PDO> */
    private static $cache = [];

    public static function register(string $name, $cfg): void
    {
        // Replace any prior case-insensitive match so re-register is stable.
        foreach (\array_keys(self::$map) as $k) {
            if (\strcasecmp((string) $k, $name) === 0) {
                unset(self::$map[$k]);
            }
        }
        if (isset($GLOBALS['datasources']) && \is_array($GLOBALS['datasources'])) {
            foreach (\array_keys($GLOBALS['datasources']) as $k) {
                if (\strcasecmp((string) $k, $name) === 0) {
                    unset($GLOBALS['datasources'][$k]);
                }
            }
        }
        self::$map[$name] = $cfg;
        $GLOBALS['datasources'][$name] = $cfg;
        $GLOBALS['app_defined_datasources'] = true;
        $cacheKey = \strtolower($name);
        unset(self::$cache[$cacheKey], $GLOBALS['pdo_cache'][$cacheKey]);
    }

    public static function unregister(string $name): void
    {
        foreach (\array_keys(self::$map) as $k) {
            if (\strcasecmp((string) $k, $name) === 0) {
                unset(self::$map[$k]);
            }
        }
        if (isset($GLOBALS['datasources']) && \is_array($GLOBALS['datasources'])) {
            foreach (\array_keys($GLOBALS['datasources']) as $k) {
                if (\strcasecmp((string) $k, $name) === 0) {
                    unset($GLOBALS['datasources'][$k]);
                }
            }
        }
        $cacheKey = \strtolower($name);
        unset(self::$cache[$cacheKey], $GLOBALS['pdo_cache'][$cacheKey]);
        if (self::$default !== null && \strcasecmp(self::$default, $name) === 0) {
            self::$default = null;
            unset($GLOBALS['default_datasource']);
        }
    }

    /** Persist registered datasources for later requests (CF admin stand-in). */
    public static function persist(?string $path = null): void
    {
        $path = $path ?? self::persistPath();
        $dir = \dirname($path);
        if (!\is_dir($dir)) {
            @\mkdir($dir, 0775, true);
        }
        $export = [];
        foreach (self::$map as $n => $cfg) {
            if (\strcasecmp((string) $n, 'MuraIntermediateDatasource') === 0) {
                continue;
            }
            if (\is_array($cfg)) {
                $export[$n] = $cfg;
            }
        }
        $default = self::$default;
        $code = "<?php\nreturn " . \var_export(['default' => $default, 'map' => $export], true) . ";\n";
        @\file_put_contents($path, $code);
    }

    public static function loadPersisted(?string $path = null): void
    {
        $path = $path ?? self::persistPath();
        if (!\is_file($path)) {
            return;
        }
        $data = include $path;
        if (!\is_array($data)) {
            return;
        }
        $map = $data['map'] ?? $data;
        if (\is_array($map)) {
            foreach ($map as $n => $cfg) {
                self::register((string) $n, $cfg);
            }
        }
        if (!empty($data['default'])) {
            self::setDefault((string) $data['default']);
        }
    }

    public static function persistPath(): string
    {
        $root = \defined('PHUSION_APP') ? PHUSION_APP : \dirname(__DIR__, 2);
        return $root . '/config/datasources.php';
    }

    public static function setDefault(string $name): void
    {
        self::$default = $name;
        $GLOBALS['default_datasource'] = $name;
    }

    public static function config(string $name)
    {
        foreach (self::$map as $k => $v) {
            if (\strcasecmp((string) $k, $name) === 0) {
                return $v;
            }
        }
        $map = $GLOBALS['datasources'] ?? [];
        foreach ($map as $k => $v) {
            if (\strcasecmp((string) $k, $name) === 0) {
                return $v;
            }
        }
        return null;
    }

    public static function default(): \PDO
    {
        return self::get(null);
    }

    public static function get($name = null): \PDO
    {
        if ($name === null || $name === '') {
            if (self::$default !== null && self::$default !== '') {
                $name = self::$default;
            } elseif (!empty($GLOBALS['default_datasource'])) {
                $name = $GLOBALS['default_datasource'];
            } else {
                $keys = \array_keys(self::$map ?: ($GLOBALS['datasources'] ?? []));
                $name = (\count($keys) === 1) ? $keys[0] : 'default';
            }
        }
        $name = (string) $name;
        $cacheKey = \strtolower($name);
        if (!empty(self::$cache[$cacheKey])) {
            return self::$cache[$cacheKey];
        }
        if (!isset($GLOBALS['pdo_cache']) || !\is_array($GLOBALS['pdo_cache'])) {
            $GLOBALS['pdo_cache'] = [];
        }
        if (!empty($GLOBALS['pdo_cache'][$cacheKey])) {
            self::$cache[$cacheKey] = $GLOBALS['pdo_cache'][$cacheKey];
            return self::$cache[$cacheKey];
        }
        $cfg = self::config($name);
        if ($cfg === null) {
            throw new DatabaseException('Unknown datasource: ' . $name);
        }
        if ($cfg instanceof \PDO) {
            self::$cache[$cacheKey] = $cfg;
            $GLOBALS['pdo_cache'][$cacheKey] = $cfg;
            return $cfg;
        }
        if (!\is_array($cfg)) {
            throw new DatabaseException('Invalid datasource config: ' . $name);
        }
        $dsnStr = dsn($cfg);
        $user = cfg_get($cfg, ['username', 'user']);
        $pass = cfg_get($cfg, ['password', 'pass']);
        $pdoOpts = [\PDO::ATTR_ERRMODE => \PDO::ERRMODE_EXCEPTION];
        try {
            $driver = normalize_driver(cfg_get($cfg, ['driver', 'type', 'dbtype', 'class'], ''));
            if ($driver === 'mysql' && to_bool(cfg_get($cfg, ['allowMultiQueries', 'allowmultiqueries'], true))) {
                if (\class_exists('Pdo\\Mysql')) {
                    $pdoOpts[\Pdo\Mysql::ATTR_MULTI_STATEMENTS] = true;
                } elseif (\defined('\PDO::MYSQL_ATTR_MULTI_STATEMENTS')) {
                    $pdoOpts[(int) \constant('\PDO::MYSQL_ATTR_MULTI_STATEMENTS')] = true;
                }
            }
        } catch (\Throwable $e) {
        }
        $pdo = new \PDO($dsnStr, $user, $pass, $pdoOpts);
        self::$cache[$cacheKey] = $pdo;
        $GLOBALS['pdo_cache'][$cacheKey] = $pdo;
        return $pdo;
    }
}

function normalize_driver($d) { $d = \strtolower(\trim((string)$d)); $d = \preg_replace('/^jdbc:/', '', $d); if ($d === '') throw new DatabaseException('missing datasource driver'); if (\strpos($d, 'mysql') !== false || $d === 'mariadb' || $d === 'myql') return 'mysql'; if (\strpos($d, 'postgres') !== false || $d === 'pgsql' || $d === 'pg') return 'pgsql'; if (\strpos($d, 'sqlserver') !== false || \strpos($d, 'mssql') !== false || $d === 'sqlsrv') return 'sqlsrv'; if (\strpos($d, 'sqlite') !== false) return 'sqlite'; throw new DatabaseException('unsupported datasource driver: ' . $d); }
function cfg_get($cfg, $keys, $default = null) { foreach ((array)$keys as $k) { foreach ($cfg as $ck => $cv) { if (\strcasecmp((string)$ck, (string)$k) === 0) return $cv; } } return $default; }
function dsn($cfg) { if (!\is_array($cfg)) throw new DatabaseException('Invalid datasource config'); $raw = cfg_get($cfg, ['dsn']); if ($raw !== null && $raw !== '') return (string)$raw; $driver = normalize_driver(cfg_get($cfg, ['driver', 'type', 'dbtype', 'class'], '')); if ($driver === 'mysql') { $host = (string)cfg_get($cfg, ['host', 'server'], '127.0.0.1'); if (\strcasecmp($host, 'localhost') === 0) $host = '127.0.0.1'; $port = (string)cfg_get($cfg, ['port'], '3306'); $db = (string)cfg_get($cfg, ['database', 'dbname'], ''); $charset = (string)cfg_get($cfg, ['charset'], 'utf8mb4'); $dsn = 'mysql:host=' . $host . ';port=' . $port; if ($db !== '') $dsn .= ';dbname=' . $db; if ($charset !== '') $dsn .= ';charset=' . $charset; return $dsn; } if ($driver === 'pgsql') { $host = (string)cfg_get($cfg, ['host', 'server'], '127.0.0.1'); if (\strcasecmp($host, 'localhost') === 0) $host = '127.0.0.1'; $port = (string)cfg_get($cfg, ['port'], '5432'); $db = (string)cfg_get($cfg, ['database', 'dbname'], ''); $dsn = 'pgsql:host=' . $host . ';port=' . $port; if ($db !== '') $dsn .= ';dbname=' . $db; return $dsn; } if ($driver === 'sqlsrv') { $host = (string)cfg_get($cfg, ['host', 'server'], '127.0.0.1'); $port = (string)cfg_get($cfg, ['port'], '1433'); $db = (string)cfg_get($cfg, ['database', 'dbname'], ''); $dsn = 'sqlsrv:Server=' . $host . ',' . $port; if ($db !== '') $dsn .= ';Database=' . $db; return $dsn; } $path = (string)cfg_get($cfg, ['path', 'file', 'database', 'dbname'], ':memory:'); if ($path === ':memory:' || \strcasecmp($path, 'memory') === 0) return 'sqlite::memory:'; return 'sqlite:' . $path; }
function pdo($name = null) { return Datasources::get($name); }

// Load any datasources persisted by setup / admin (once per request).
Datasources::loadPersisted();
function pdo_param_type($t) { $t = \strtoupper(\preg_replace('/^CF_SQL_/', '', (string)$t)); if (\in_array($t, ['INTEGER','INT','BIGINT','SMALLINT','TINYINT'], true)) return \PDO::PARAM_INT; if (\in_array($t, ['BIT','BOOLEAN','BOOL'], true)) return \PDO::PARAM_BOOL; if (\in_array($t, ['BLOB','CLOB','BINARY','LONGVARBINARY'], true)) return \PDO::PARAM_LOB; return \PDO::PARAM_STR; }
function sql_expand($sqlParts, $binds) { $sql = ''; $params = []; $types = []; $bi = 0; foreach ((array)$sqlParts as $part) { if ($part === '__CF_PARAM__') { $b = $binds[$bi++] ?? ['v'=>null,'t'=>'CF_SQL_VARCHAR','null'=>false,'list'=>false,'sep'=>',']; if (!empty($b['null'])) { $sql .= '?'; $params[] = null; $types[] = \PDO::PARAM_NULL; continue; } if (!empty($b['list'])) { $items = \array_values(list_items($b['v'], $b['sep'] ?? ',')); if (!$items) { $sql .= '?'; $params[] = null; $types[] = \PDO::PARAM_NULL; } else { $sql .= \implode(',', \array_fill(0, \count($items), '?')); foreach ($items as $it) { $params[] = $it; $types[] = pdo_param_type($b['t'] ?? 'CF_SQL_VARCHAR'); } } continue; } $sql .= '?'; $params[] = $b['v']; $types[] = pdo_param_type($b['t'] ?? 'CF_SQL_VARCHAR'); } else { $sql .= $part; } } return [$sql, $params, $types]; }
function sp_drain_sets($stmt) { $rawSets = []; do { try { $rows = $stmt->fetchAll(\PDO::FETCH_ASSOC); if ($rows === false) $rows = []; $rawSets[] = $rows; } catch (\Throwable $e) { /* non-rowset (e.g. DONE / update count) */ } $more = false; try { $more = $stmt->nextRowset(); } catch (\Throwable $e) { $more = false; } } while ($more); return $rawSets; }
function quote_proc_name($procedure, $driver = 'mysql') { $procedure = \trim((string)$procedure); if ($procedure === '') throw new DatabaseException('cfstoredproc: empty procedure'); $parts = \preg_split('/\\./', $procedure); $out = []; foreach ($parts as $p) { $p = \trim($p, " \t`\"[]"); if ($p === '') continue; if ($driver === 'mysql') $out[] = '`' . \str_replace('`', '``', $p) . '`'; elseif ($driver === 'pgsql') $out[] = '"' . \str_replace('"', '""', $p) . '"'; elseif ($driver === 'sqlsrv') $out[] = '[' . \str_replace(']', ']]', $p) . ']'; else $out[] = $p; } return $out ? \implode('.', $out) : $procedure; }
function sp_assign_out(&$outs, $var, $val) { $var = (string)$var; if ($var === '') return; $lk = \strtolower($var); $outs[$lk] = $val; $GLOBALS['variables'][$lk] = $val; }
function sp_mysql_literal($v) { if ($v === null) return 'NULL'; if (\is_bool($v)) return $v ? '1' : '0'; if (\is_int($v) || (\is_float($v) && !is_nan($v))) return (string)(0 + $v); return "'" . \str_replace(["\\","'"], ["\\\\","\\'"], (string)$v) . "'"; }
function storedproc($pdo, $procedure, $params = [], $resultSpecs = []) { $t0 = \microtime(true); $driver = \strtolower((string)$pdo->getAttribute(\PDO::ATTR_DRIVER_NAME)); if ($driver === 'mariadb') $driver = 'mysql'; $params = \array_values((array)$params); $procSql = quote_proc_name($procedure, $driver); $status = 0; $sql = ''; $rawSets = []; $outs = []; try { if ($driver === 'mysql') { $callArgs = []; $outMap = []; foreach ($params as $i => $p) { $dir = \strtolower($p['dir'] ?? 'in'); $uv = '@sp_' . $i; if ($dir === 'out' || $dir === 'inout') { $init = null; if ($dir === 'inout' && empty($p['null'])) $init = $p['v'] ?? null; $pdo->exec('SET ' . $uv . ' = ' . sp_mysql_literal($init)); $callArgs[] = $uv; $outMap[$i] = ['uv'=>$uv,'var'=>$p['var'] ?? ('out' . $i)]; } else { $callArgs[] = '?'; } } $sql = 'CALL ' . $procSql . '(' . \implode(',', $callArgs) . ')'; $stmt = $pdo->prepare($sql); $bi = 1; foreach ($params as $p) { $dir = \strtolower($p['dir'] ?? 'in'); if ($dir === 'out' || $dir === 'inout') continue; $val = !empty($p['null']) ? null : ($p['v'] ?? null); $stmt->bindValue($bi++, $val, $val === null ? \PDO::PARAM_NULL : pdo_param_type($p['t'] ?? 'CF_SQL_VARCHAR')); } $stmt->execute(); $rawSets = sp_drain_sets($stmt); try { $stmt->closeCursor(); } catch (\Throwable $e) {} foreach ($outMap as $om) { $row = $pdo->query('SELECT ' . $om['uv'] . ' AS v')->fetch(\PDO::FETCH_ASSOC); sp_assign_out($outs, $om['var'], $row['v'] ?? null); } } elseif ($driver === 'pgsql') { /* PG CALL: OUT/INOUT come back as a result row, not PARAM_INPUT_OUTPUT. */ $placeholders = \array_fill(0, \count($params), '?'); $sql = 'CALL ' . $procSql . '(' . \implode(',', $placeholders) . ')'; $stmt = $pdo->prepare($sql); $hasOut = false; foreach ($params as $i => $p) { $dir = \strtolower($p['dir'] ?? 'in'); if ($dir === 'out' || $dir === 'inout') $hasOut = true; $val = !empty($p['null']) ? null : ($p['v'] ?? null); if ($dir === 'out') $val = null; $stmt->bindValue($i + 1, $val, $val === null ? \PDO::PARAM_NULL : pdo_param_type($p['t'] ?? 'CF_SQL_VARCHAR')); } $stmt->execute(); $rawSets = sp_drain_sets($stmt); if ($hasOut) { $outIdx = null; $outRow = null; foreach ($rawSets as $i => $rows) { if ($rows) { $outIdx = $i; $outRow = $rows[0]; break; } } if (\is_array($outRow)) { $vals = \array_values($outRow); $oi = 0; foreach ($params as $i => $p) { $dir = \strtolower($p['dir'] ?? 'in'); if ($dir !== 'out' && $dir !== 'inout') continue; $var = $p['var'] ?? ('out' . $i); $val = null; $key = $p['dbvarname'] ?? null; if ($key !== null) { foreach ($outRow as $ck => $cv) { if (\strcasecmp((string)$ck, \ltrim((string)$key, ':@')) === 0) { $val = $cv; break; } } } if ($val === null && \array_key_exists($oi, $vals)) $val = $vals[$oi]; $oi++; sp_assign_out($outs, $var, $val); } if ($outIdx !== null) { \array_splice($rawSets, $outIdx, 1); } } } } else { /* sqlsrv and others: ODBC escape {CALL ...} + INPUT_OUTPUT when supported */ $placeholders = \array_fill(0, \count($params), '?'); $sql = '{CALL ' . $procSql . '(' . \implode(',', $placeholders) . ')}'; $stmt = $pdo->prepare($sql); $outRefs = []; foreach ($params as $i => $p) { $dir = \strtolower($p['dir'] ?? 'in'); $val = !empty($p['null']) ? null : ($p['v'] ?? null); if ($dir === 'out' || $dir === 'inout') { $var = $p['var'] ?? ('out' . $i); $len = isset($p['maxlength']) && (int)$p['maxlength'] > 0 ? (int)$p['maxlength'] : 4000; $GLOBALS['variables'][\strtolower((string)$var)] = $val; $outRefs[$i] =& $GLOBALS['variables'][\strtolower((string)$var)]; $stmt->bindParam($i + 1, $outRefs[$i], pdo_param_type($p['t'] ?? 'CF_SQL_VARCHAR') | \PDO::PARAM_INPUT_OUTPUT, $len); } else { $stmt->bindValue($i + 1, $val, $val === null ? \PDO::PARAM_NULL : pdo_param_type($p['t'] ?? 'CF_SQL_VARCHAR')); } } $stmt->execute(); $rawSets = sp_drain_sets($stmt); foreach ($params as $i => $p) { $dir = \strtolower($p['dir'] ?? 'in'); if ($dir !== 'out' && $dir !== 'inout') continue; $var = $p['var'] ?? ('out' . $i); sp_assign_out($outs, $var, $GLOBALS['variables'][\strtolower((string)$var)] ?? null); } } } catch (\PDOException $e) { $status = (int)($e->errorInfo[1] ?? 1); throw $e; } $named = sp_normalize_results($rawSets, $resultSpecs); $meta = ['sql'=>$sql,'executiontime'=>(\microtime(true)-$t0)*1000,'cached'=>false,'statuscode'=>$status,'recordcount'=>0]; return ['results'=>$named,'result'=>$meta,'outs'=>$outs]; }
