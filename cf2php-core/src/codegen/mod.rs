pub mod emit_ctx;
pub mod expr_gen;
pub mod fn_map;
pub mod pdo_dsn;
pub mod php_writer;
pub mod scope_map;
pub mod tag_gen;
pub mod script_gen;

use crate::ast::nodes::*;
use crate::cli::Options;
use crate::diagnostics::DiagnosticCollector;
use crate::sourcemap::SourceMap;
use php_writer::PhpWriter;

/// Top-level code generation entry point.
/// Returns the PHP source string and an optional source map.
pub fn generate(
    doc: &Document,
    file_name: &str,
    opts: &Options,
    diag: &mut DiagnosticCollector,
) -> (String, Option<SourceMap>) {
    let mut w = PhpWriter::new(file_name, opts.source_map);

    // Emit PHP opening tag (synthetic line — no CFML source location)
    w.writeln("<?php", None);
    w.blank_line();
    emit_runtime_helpers(&mut w);
    w.blank_line();

    match doc {
        Document::Template { nodes, .. } => {
            // Settings boot (datasources / session). Full lifecycle runs via __cf_app_run (cfrun).
            w.writeln(
                "if (empty($GLOBALS['__cf_app_booted'])) { __cf_app_boot(!empty($GLOBALS['__cf_app_root']) ? $GLOBALS['__cf_app_root'] : __DIR__, __DIR__); }",
                None,
            );
            w.writeln("$application = &$GLOBALS['application'];", None);
            w.blank_line();
            for node in nodes {
                emit_template_node(node, &mut w, file_name, diag);
            }
        }
        Document::Component { decl, .. } => {
            tag_gen::emit_statement(decl, &mut w, file_name, diag);
        }
    }

    w.finish()
}

fn emit_runtime_helpers(w: &mut PhpWriter) {
    // Compact CF semantics helpers used by expression/builtin lowering.
    w.writeln("if (!function_exists('__cf_i')) {", None);
    w.indent();
    // Numeric indexes are 1-based; string keys (incl. "7") stay as case-folded strings.
    w.writeln("function __cf_i($i) { if (is_int($i) || is_float($i)) return ((int)$i) - 1; if (is_string($i)) return strtolower($i); return $i; }", None);
    w.writeln("function __cf_as_array($a) { if ($a instanceof \\ArrayObject) return $a->getArrayCopy(); if (is_array($a)) return $a; if ($a instanceof \\Traversable) return iterator_to_array($a); return $a; }", None);
    w.writeln("function __cf_map_get($m, $keys, $default = null) { $m = __cf_as_array($m); if (!is_array($m)) return $default; foreach ((array)$keys as $k) { foreach ($m as $ck => $cv) { if (is_string($ck) && strcasecmp($ck, (string)$k) === 0) return $cv; } } return $default; }", None);
    // CfStruct tags CF structs so empty `{}` is not mistaken for an array list.
    w.writeln("if (!class_exists('CfStruct', false)) { class CfStruct extends \\ArrayObject {} }", None);
    w.writeln("function __cf_is_list($a) { if ($a instanceof \\CfStruct) return false; $a = __cf_as_array($a); return is_array($a) && array_is_list($a); }", None);
    w.writeln("function __cf_idx($a, $i) { if (__cf_is_list($a) && (is_int($i) || is_float($i) || (is_string($i) && preg_match('/^[+-]?\\d+$/', trim($i))))) { $n = (int)$i; if ($n < 1) throw new CfExpressionException('Array index less than 1 is not valid'); return $n - 1; } if (is_string($i)) return strtolower($i); return $i; }", None);
    w.writeln("function __cf_aget($a, $i) { $k = __cf_idx($a, $i); if (__cf_is_list($a)) { $arr = __cf_as_array($a); if (!array_key_exists($k, $arr)) throw new CfExpressionException('Array index out of range'); return $a instanceof \\ArrayObject ? $a[$k] : $arr[$k]; } if ($a instanceof \\ArrayObject || is_array($a)) return $a[$k] ?? null; return $a[$k]; }", None);
    w.writeln("function __cf_str($v) { if (is_bool($v)) return $v ? 'true' : 'false'; if ($v === null) return ''; if (is_object($v) && method_exists($v, '__toString')) return (string)$v; return strval($v); }", None);
    w.writeln("function __cf_eq($a, $b) { if (is_string($a) && is_string($b)) return strcasecmp($a, $b) === 0; return $a == $b; }", None);
    w.writeln("function __cf_neq($a, $b) { return !__cf_eq($a, $b); }", None);
    w.writeln("function __cf_bool($v) { if (is_array($v) || $v instanceof \\ArrayObject || $v instanceof \\stdClass) { throw new \\CfExpressionException('Complex object types cannot be converted to a boolean'); } if (is_bool($v)) return $v; if ($v === null) return false; if (is_int($v) || is_float($v)) return ((float)$v) != 0.0; if (is_string($v)) { if ($v === '') { throw new \\CfExpressionException('Empty string cannot be converted to a boolean'); } $l = strtolower(trim($v)); if ($l === 'false' || $l === 'no') return false; if ($l === 'true' || $l === 'yes') return true; if (is_numeric($v)) return ((float)$v) != 0.0; return true; } return (bool)$v; }", None);
    w.writeln("function __cf_list_items($list, $delims = ',') { if ($list === null || $list === '') return []; $delims = (string)$delims; if ($delims === '') $delims = ','; $chars = preg_split('//u', $delims, -1, PREG_SPLIT_NO_EMPTY); if (count($chars) <= 1) { $parts = explode($delims, (string)$list); } else { $class = ''; foreach ($chars as $c) { $class .= preg_quote($c, '/'); } $parts = preg_split('/[' . $class . ']/', (string)$list); } return array_values(array_filter($parts, function($p) { return $p !== ''; })); }", None);
    w.writeln("function __cf_for_in($c) { if ($c instanceof \\ArrayObject) { $a = $c->getArrayCopy(); return array_is_list($a) ? $a : array_keys($a); } if (is_array($c) && !array_is_list($c)) return array_keys($c); return $c; }", None);
    w.writeln("function __cf_dt($d) { if ($d instanceof \\DateTimeInterface) return \\DateTime::createFromInterface($d); return new \\DateTime($d); }", None);
    w.writeln("function __cf_struct_delete(&$s, $k) { $k = is_string($k) ? strtolower($k) : $k; if ($s instanceof \\ArrayObject) { foreach ($s->getArrayCopy() as $sk => $_) { if (is_string($sk) && strcasecmp($sk, (string)$k) === 0) { $s->offsetUnset($sk); return true; } if ($sk === $k) { $s->offsetUnset($sk); return true; } } return false; } foreach ($s as $sk => $_) { if (is_string($sk) && strcasecmp($sk, (string)$k) === 0) { $k = $sk; break; } } if (!is_array($s) || !array_key_exists($k, $s)) return false; unset($s[$k]); return true; }", None);
    // In-memory CF query object (queryNew / queryAddRow / …). Column names keep
    // declaration case; cell keys are lowercased for case-insensitive access.
    w.writeln("function __cf_query_colkey($q, $col) { $want = strtolower((string)$col); foreach ($q['columns'] as $c) { if (strtolower($c) === $want) return strtolower($c); } return $want; }", None);
    w.writeln("function __cf_query_coerce($type, $val) { if ($val === null) return null; $t = strtolower((string)$type); if ($t === 'integer' || $t === 'int' || $t === 'bigint' || $t === 'smallint' || $t === 'tinyint') { if (is_numeric($val)) return (int)$val; return $val; } if ($t === 'double' || $t === 'float' || $t === 'decimal' || $t === 'numeric') { if (is_numeric($val)) return 0 + $val; return $val; } if ($t === 'bit' || $t === 'boolean' || $t === 'bool') return __cf_to_bool($val); return $val; }", None);
    w.writeln("function __cf_query_row_get($row, $col) { $want = strtolower((string)$col); foreach ($row as $k => $v) { if (is_string($k) && strcasecmp($k, $want) === 0) return $v; } return null; }", None);
    w.writeln("function __cf_query_new($cols, $types = null, $data = null) { if (is_string($cols)) { $cols = preg_split('/\\s*,\\s*/', trim($cols)); } $columns = []; foreach ((array)$cols as $c) { $c = trim((string)$c); if ($c !== '') $columns[] = $c; } $typeMap = []; if (is_string($types) && $types !== '') { $tl = preg_split('/\\s*,\\s*/', trim($types)); foreach ($columns as $i => $c) { $typeMap[strtolower($c)] = isset($tl[$i]) ? strtolower(trim($tl[$i])) : 'varchar'; } } elseif (is_array($types) || $types instanceof \\ArrayObject) { $data = $types; $types = null; } $q = ['__cf_query'=>true,'columns'=>$columns,'types'=>$typeMap,'data'=>[]]; if ($data !== null) { foreach (__cf_as_array($data) as $src) { $row = []; foreach ($columns as $c) { $k = strtolower($c); $v = __cf_query_row_get(__cf_as_array($src), $c); if (isset($typeMap[$k])) $v = __cf_query_coerce($typeMap[$k], $v); $row[$k] = $v; } $q['data'][] = $row; } } return $q; }", None);
    w.writeln("function __cf_query_add_row(&$q, $count = 1) { $count = max(1, (int)$count); for ($i = 0; $i < $count; $i++) { $row = []; foreach ($q['columns'] as $c) { $row[strtolower($c)] = null; } $q['data'][] = $row; } return count($q['data']); }", None);
    w.writeln("function __cf_query_set_cell(&$q, $col, $val, $row = 1) { $col = __cf_query_colkey($q, $col); $i = ((int)$row) - 1; if ($i < 0 || $i >= count($q['data'])) throw new \\CfExpressionException('querySetCell row out of range'); if (!empty($q['types'][$col])) $val = __cf_query_coerce($q['types'][$col], $val); $q['data'][$i][$col] = $val; return true; }", None);
    w.writeln("function __cf_query_get_cell($q, $col, $row = 1) { $col = __cf_query_colkey($q, $col); $i = ((int)$row) - 1; return $q['data'][$i][$col] ?? null; }", None);
    w.writeln("function __cf_query_record_count($q) { return isset($q['data']) ? count($q['data']) : 0; }", None);
    w.writeln("function __cf_query_column_list($q) { return implode(',', $q['columns'] ?? []); }", None);
    w.writeln("function __cf_query_column_exists($q, $col) { $want = strtolower((string)$col); foreach (($q['columns'] ?? []) as $c) { if (strtolower($c) === $want) return true; } return false; }", None);
    w.writeln("function __cf_query_add_column(&$q, $name, $typeOrData = null, $data = null) { $name = trim((string)$name); if ($name === '') return false; if ($data === null && (is_array($typeOrData) || $typeOrData instanceof \\ArrayObject)) { $data = $typeOrData; $type = null; } else { $type = $typeOrData; } if ($data === null) $data = []; $data = array_values(__cf_as_array($data)); if (!__cf_query_column_exists($q, $name)) { $q['columns'][] = $name; } $key = strtolower($name); if ($type !== null && $type !== '') $q['types'][$key] = strtolower((string)$type); $n = count($q['data']); $m = count($data); if ($m > $n) { for ($i = $n; $i < $m; $i++) { $row = []; foreach ($q['columns'] as $c) { $row[strtolower($c)] = null; } $q['data'][] = $row; } $n = $m; } for ($i = 0; $i < $n; $i++) { $v = array_key_exists($i, $data) ? $data[$i] : null; if (!empty($q['types'][$key])) $v = __cf_query_coerce($q['types'][$key], $v); $q['data'][$i][$key] = $v; } return true; }", None);
    w.writeln("function __cf_query_delete_row(&$q, $row) { $i = ((int)$row) - 1; if ($i < 0 || $i >= count($q['data'])) throw new \\CfExpressionException('queryDeleteRow row out of range'); array_splice($q['data'], $i, 1); return true; }", None);
    w.writeln("function __cf_query_clear(&$q) { $q['data'] = []; return true; }", None);
    w.writeln("function __cf_query_column_data($q, $col) { $col = __cf_query_colkey($q, $col); $out = []; foreach ($q['data'] as $row) { $out[] = $row[$col] ?? null; } return new \\ArrayObject($out); }", None);
    w.writeln("function __cf_query_row_data($q, $row) { $i = ((int)$row) - 1; if ($i < 0 || $i >= count($q['data'])) throw new \\CfExpressionException('queryRowData row out of range'); $src = $q['data'][$i]; $out = []; foreach ($q['columns'] as $c) { $out[strtolower($c)] = $src[strtolower($c)] ?? null; } return new \\CfStruct($out); }", None);
    w.writeln("function __cf_is_query($q) { return is_array($q) && !empty($q['__cf_query']); }", None);
    // Turn PDO::FETCH_ASSOC rows into the in-memory CF query shape.
    w.writeln("function __cf_query_from_rows($rows) { $rows = array_values(__cf_as_array($rows)); if (!$rows) return ['__cf_query'=>true,'columns'=>[],'types'=>[],'data'=>[],'__cf_currentrow'=>0]; $columns = []; foreach (array_keys($rows[0]) as $c) { $columns[] = (string)$c; } $data = []; foreach ($rows as $src) { $row = []; foreach ($columns as $c) { $row[strtolower($c)] = $src[$c] ?? null; } $data[] = $row; } return ['__cf_query'=>true,'columns'=>$columns,'types'=>[],'data'=>$data,'__cf_currentrow'=>0]; }", None);
    w.writeln("function __cf_date_add($unit, $n, $date) { $d = __cf_dt($date); $u = strtolower($unit); if ($u === 'm' || $u === 'm' || $u === 'month' || $u === 'months') { $day = (int)$d->format('d'); $d->modify('first day of this month')->modify((int)$n . ' month'); $last = (int)$d->format('t'); $d->setDate((int)$d->format('Y'), (int)$d->format('m'), min($day, $last)); return $d; } $map = ['yyyy'=>'year','yy'=>'year','y'=>'year','q'=>'month','d'=>'day','w'=>'week','h'=>'hour','n'=>'minute','s'=>'second']; $part = $map[$u] ?? $u; if ($u === 'q' || $u === 'quarter') { $n = ((int)$n) * 3; $part = 'month'; } $d->modify(((int)$n) . ' ' . $part); return $d; }", None);
    w.writeln("function __cf_date_diff($unit, $d1, $d2) { $a = __cf_dt($d1); $b = __cf_dt($d2); $diff = $a->diff($b); $sign = ($diff->invert ? -1 : 1); $u = strtolower($unit); if ($u === 'd' || $u === 'd' || $u === 'day' || $u === 'days') return $sign * (int)$diff->days; if ($u === 'yyyy' || $u === 'yy' || $u === 'y') return $sign * (int)$diff->y; if ($u === 'm' || $u === 'month') return $sign * ((int)$diff->y * 12 + (int)$diff->m); if ($u === 'h' || $u === 'hour') return $sign * ((int)$diff->days * 24 + (int)$diff->h); if ($u === 'n' || $u === 'minute') return $sign * (((int)$diff->days * 24 + (int)$diff->h) * 60 + (int)$diff->i); if ($u === 's' || $u === 'second') return $sign * ((((int)$diff->days * 24 + (int)$diff->h) * 60 + (int)$diff->i) * 60 + (int)$diff->s); return $sign * (int)$diff->days; }", None);
    w.writeln("function __cf_date_format($date, $mask = 'dd-mmm-yy') { $d = __cf_dt($date); $m = $mask; $map = ['yyyy'=>'Y','yy'=>'y','mm'=>'m','dd'=>'d','HH'=>'H','hh'=>'h','nn'=>'i','ss'=>'s','mmm'=>'M']; $php = ''; $i = 0; $ml = strlen($m); while ($i < $ml) { $matched = false; foreach ($map as $cf => $phpTok) { $len = strlen($cf); if (substr($m, $i, $len) === $cf) { $php .= $phpTok; $i += $len; $matched = true; break; } } if (!$matched) { $php .= '\\\\' . $m[$i]; $i++; } } return $d->format($php); }", None);
    w.writeln("if (!class_exists('CfException', false)) { class CfException extends \\RuntimeException { public $cfType; public $cfMessage; public $cfDetail; public $cfErrorCode; public $cfExtendedInfo; public function __construct($type, $message = '', $detail = '', $errorCode = '', $extendedInfo = '') { $this->cfType = (string)$type; $this->cfMessage = (string)$message; $this->cfDetail = (string)$detail; $this->cfErrorCode = (string)$errorCode; $this->cfExtendedInfo = (string)$extendedInfo; parent::__construct($this->cfMessage !== '' ? $this->cfMessage : $this->cfType); } } }", None);
    w.writeln("if (!class_exists('CfApplicationException', false)) { class CfApplicationException extends CfException { public function __construct($m = '', $d = '') { parent::__construct('Application', $m, $d); } } }", None);
    w.writeln("if (!class_exists('CfDatabaseException', false)) { class CfDatabaseException extends CfException { public function __construct($m = '', $d = '') { parent::__construct('Database', $m, $d); } } }", None);
    w.writeln("if (!class_exists('CfExpressionException', false)) { class CfExpressionException extends CfException { public function __construct($m = '', $d = '') { parent::__construct('Expression', $m, $d); } } }", None);
    w.writeln("if (!class_exists('CfMissingIncludeException', false)) { class CfMissingIncludeException extends CfException { public function __construct($m = '', $d = '') { parent::__construct('MissingInclude', $m, $d); } } }", None);
    w.writeln("function __cf_catch_match($e, $type) { $t = $e instanceof CfException ? $e->cfType : get_class($e); $type = (string)$type; return strcasecmp($t, $type) === 0 || strncasecmp($t, $type . '.', strlen($type) + 1) === 0; }", None);
    w.writeln("function __cf_catch_wrap($e) { if ($e instanceof CfException) return ['message'=>$e->cfMessage,'detail'=>$e->cfDetail,'type'=>$e->cfType,'errorcode'=>$e->cfErrorCode,'extendedinfo'=>$e->cfExtendedInfo]; return ['message'=>$e->getMessage(),'detail'=>'','type'=>get_class($e),'errorcode'=>'','extendedinfo'=>'']; }", None);
    w.writeln("function __cf_is_date($v) { if ($v instanceof \\DateTimeInterface) return true; if (!is_string($v) && !is_numeric($v)) return false; $parts = date_parse((string)$v); if (!empty($parts['error_count'])) return false; if (isset($parts['month']) && $parts['month'] !== false && ($parts['month'] < 1 || $parts['month'] > 12)) return false; if (isset($parts['day'], $parts['month'], $parts['year']) && $parts['day'] !== false && $parts['month'] !== false && $parts['year'] !== false && !checkdate((int)$parts['month'], (int)$parts['day'], (int)$parts['year'])) return false; try { new \\DateTime((string)$v); return true; } catch (\\Throwable $ex) { return false; } }", None);
    w.writeln("function __cf_number_format($n, $mask = '0.00') { $mask = (string)$mask; if (preg_match('/\\.(0+|9+)/', $mask, $m)) return number_format((float)$n, strlen($m[1]), '.', ''); return number_format((float)$n, 0, '.', ''); }", None);
    w.writeln("function __cf_precision_evaluate($expr) { $expr = trim((string)$expr); if ($expr === '' || !preg_match('/^[0-9.+\\-*\\/()\\s]+$/', $expr)) throw new CfExpressionException('Invalid precisionEvaluate expression'); $r = 0 + eval('return (' . $expr . ');'); return 0 + round($r, 12); }", None);
    w.writeln("function __cf_is_valid($type, $value) { $type = strtolower((string)$type); $value = (string)$value; switch ($type) { case 'email': return filter_var($value, FILTER_VALIDATE_EMAIL) !== false; case 'integer': case 'int': return (bool)preg_match('/^[+-]?\\d+$/', $value); case 'url': return filter_var($value, FILTER_VALIDATE_URL) !== false; case 'uuid': return (bool)preg_match('/^[0-9A-Fa-f]{8}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{12}$/', $value); default: return false; } }", None);
    w.writeln("function __cf_to_bool($v) { if (is_bool($v)) return $v; if (is_numeric($v)) return ((float)$v) != 0.0; if (is_string($v)) { $l = strtolower(trim($v)); if (in_array($l, ['false','no','0',''], true)) return false; if (in_array($l, ['true','yes','1'], true)) return true; } return (bool)$v; }", None);
    w.writeln("function __cf_as_numeric($v) { if (is_int($v) || is_float($v)) return $v + 0; if (is_bool($v)) return $v ? 1 : 0; if (is_string($v) && is_numeric(trim($v))) return 0 + trim($v); throw new CfExpressionException('value is not numeric'); }", None);
    w.writeln("function __cf_write_output($v) { echo __cf_str($v); return ''; }", None);
    w.writeln("function __cf_find($sub, $str, $start = 1) { $p = strpos((string)$str, (string)$sub, max(0, ((int)$start) - 1)); return ($p === false) ? 0 : $p + 1; }", None);
    w.writeln("function __cf_find_nocase($sub, $str, $start = 1) { $p = stripos((string)$str, (string)$sub, max(0, ((int)$start) - 1)); return ($p === false) ? 0 : $p + 1; }", None);
    w.writeln("function __cf_find_oneof($set, $str, $start = 1) { $str = (string)$str; $set = (string)$set; $from = max(0, ((int)$start) - 1); $len = strlen($str); for ($i = $from; $i < $len; $i++) { if (strpos($set, $str[$i]) !== false) return $i + 1; } return 0; }", None);
    w.writeln("function __cf_replace($str, $sub, $repl, $scope = 'all') { if (strtolower((string)$scope) === 'one') { $p = strpos((string)$str, (string)$sub); if ($p === false) return (string)$str; return substr_replace((string)$str, (string)$repl, $p, strlen((string)$sub)); } return str_replace((string)$sub, (string)$repl, (string)$str); }", None);
    w.writeln("function __cf_replace_nocase($str, $sub, $repl, $scope = 'all') { if (strtolower((string)$scope) === 'one') { $p = stripos((string)$str, (string)$sub); if ($p === false) return (string)$str; return substr_replace((string)$str, (string)$repl, $p, strlen((string)$sub)); } return str_ireplace((string)$sub, (string)$repl, (string)$str); }", None);
    w.writeln("function __cf_replace_list($str, $list1, $list2, $delim = ',') { $a = __cf_list_items($list1, $delim); $b = __cf_list_items($list2, $delim); $n = min(count($a), count($b)); for ($i = 0; $i < $n; $i++) { $str = str_replace($a[$i], $b[$i], (string)$str); } return (string)$str; }", None);
    w.writeln("function __cf_refind($pat, $str, $start = 1, $nocase = false) { $flags = ($nocase ? 'i' : '') . 'u'; $offset = max(0, ((int)$start) - 1); if (!preg_match('/' . str_replace('/', '\\/', (string)$pat) . '/' . $flags, (string)$str, $m, PREG_OFFSET_CAPTURE, $offset)) return 0; return $m[0][1] + 1; }", None);
    w.writeln("function __cf_rereplace($str, $pat, $repl, $scope = 'all', $nocase = false) { $flags = ($nocase ? 'i' : '') . 'u'; $limit = (strtolower((string)$scope) === 'one') ? 1 : -1; return preg_replace('/' . str_replace('/', '\\/', (string)$pat) . '/' . $flags, (string)$repl, (string)$str, $limit); }", None);
    w.writeln("function __cf_rematch($pat, $str, $nocase = false) { $flags = ($nocase ? 'i' : '') . 'u'; if (!preg_match_all('/' . str_replace('/', '\\/', (string)$pat) . '/' . $flags, (string)$str, $m)) return []; return array_values($m[0]); }", None);
    w.writeln("function __cf_span_excluding($str, $set) { $str = (string)$str; $set = (string)$set; $out = ''; for ($i = 0, $n = strlen($str); $i < $n; $i++) { if (strpos($set, $str[$i]) !== false) break; $out .= $str[$i]; } return $out; }", None);
    w.writeln("function __cf_span_including($str, $set) { $str = (string)$str; $set = (string)$set; $out = ''; for ($i = 0, $n = strlen($str); $i < $n; $i++) { if (strpos($set, $str[$i]) === false) break; $out .= $str[$i]; } return $out; }", None);
    w.writeln("function __cf_list_contains($list, $substr, $delim = ',') { $parts = __cf_list_items($list, $delim); foreach ($parts as $i => $p) { if (strpos((string)$p, (string)$substr) !== false) return $i + 1; } return 0; }", None);
    w.writeln("function __cf_list_find($list, $item, $delim = ',', $nocase = false) { $parts = __cf_list_items($list, $delim); foreach ($parts as $i => $p) { if ($nocase ? strcasecmp((string)$p, (string)$item) === 0 : (string)$p === (string)$item) return $i + 1; } return 0; }", None);
    w.writeln("function __cf_list_prepend($list, $item, $delim = ',') { $list = (string)$list; return ($list === '') ? (string)$item : ((string)$item . (string)$delim . $list); }", None);
    w.writeln("function __cf_list_set_at($list, $pos, $value, $delim = ',') { $a = __cf_list_items($list, $delim); $i = ((int)$pos) - 1; if ($i < 0 || $i >= count($a)) throw new CfExpressionException('Invalid list index'); $a[$i] = $value; return implode((string)$delim, $a); }", None);
    w.writeln("function __cf_list_qualify($list, $qual, $delim = ',') { $a = __cf_list_items($list, $delim); foreach ($a as &$p) { $p = (string)$qual . $p . (string)$qual; } return implode((string)$delim, $a); }", None);
    w.writeln("function __cf_list_sort($list, $sort = 'text', $order = 'asc', $delim = ',') { $a = __cf_list_items($list, $delim); $sort = strtolower((string)$sort); $desc = strtolower((string)$order) === 'desc'; if ($sort === 'numeric') { usort($a, function($x,$y){ return ((float)$x <=> (float)$y); }); } elseif ($sort === 'textnocase') { usort($a, function($x,$y){ return strcasecmp((string)$x,(string)$y); }); } else { usort($a, function($x,$y){ return strcmp((string)$x,(string)$y); }); } if ($desc) $a = array_reverse($a); return implode((string)$delim, $a); }", None);
    w.writeln("function __cf_array_sort($arr, $sort = 'text', $order = 'asc') { $data = __cf_as_array($arr); $sort = strtolower((string)$sort); $desc = strtolower((string)$order) === 'desc'; if ($sort === 'numeric') { usort($data, function($x,$y){ return ((float)$x <=> (float)$y); }); } elseif ($sort === 'textnocase') { usort($data, function($x,$y){ return strcasecmp((string)$x,(string)$y); }); } else { usort($data, function($x,$y){ return strcmp((string)$x,(string)$y); }); } if ($desc) $data = array_reverse($data); if ($arr instanceof \\ArrayObject) { $arr->exchangeArray($data); } else { foreach ($data as $i => $v) { $arr[$i] = $v; } array_splice($arr, count($data)); } return true; }", None);
    w.writeln("function __cf_array_slice($arr, $offset, $length = null) { $arr = __cf_as_array($arr); $offset = ((int)$offset) - 1; $slice = ($length === null) ? array_slice($arr, $offset) : array_slice($arr, $offset, (int)$length); return new \\ArrayObject(array_values($slice)); }", None);
    w.writeln("function __cf_array_append($arr, $val, $merge = false) { if ($merge && (is_array($val) || $val instanceof \\ArrayObject)) { foreach ($val as $v) { $arr[] = $v; } } else { $arr[] = $val; } return true; }", None);
    w.writeln("function __cf_array_prepend($arr, $val) { $data = __cf_as_array($arr); array_unshift($data, $val); if ($arr instanceof \\ArrayObject) { $arr->exchangeArray($data); } else { for ($i = count($data) - 1; $i >= 0; $i--) { $arr[$i] = $data[$i]; } } return true; }", None);
    w.writeln("function __cf_array_insert_at($arr, $pos, $val) { $data = __cf_as_array($arr); array_splice($data, ((int)$pos) - 1, 0, [$val]); if ($arr instanceof \\ArrayObject) { $arr->exchangeArray(array_values($data)); } else { foreach (array_values($data) as $i => $v) { $arr[$i] = $v; } } return true; }", None);
    w.writeln("function __cf_array_delete_at($arr, $pos) { $data = __cf_as_array($arr); array_splice($data, ((int)$pos) - 1, 1); if ($arr instanceof \\ArrayObject) { $arr->exchangeArray(array_values($data)); } else { array_splice($arr, ((int)$pos) - 1, 1); } return true; }", None);
    w.writeln("function __cf_array_delete($arr, $val, $nocase = false) { $data = __cf_as_array($arr); foreach ($data as $i => $v) { $match = $nocase ? (strcasecmp((string)$v,(string)$val)===0) : ($v == $val); if ($match) { array_splice($data, $i, 1); if ($arr instanceof \\ArrayObject) { $arr->exchangeArray(array_values($data)); } else { array_splice($arr, $i, 1); } return true; } } return false; }", None);
    // CF ArrayResize: grow only (never shrink below current length) — matches Lucee-style tests.
    w.writeln("function __cf_array_resize($arr, $size) { $size = (int)$size; if ($arr instanceof \\ArrayObject) { $data = __cf_as_array($arr); if ($size < count($data)) { $data = array_slice($data, 0, $size); } else { while (count($data) < $size) { $data[] = null; } } $arr->exchangeArray($data); } else { $n = count($arr); if ($size < $n) { array_splice($arr, $size); } else { while (count($arr) < $size) { $arr[] = null; } } } return true; }", None);
    w.writeln("function __cf_array_set($arr, $from, $to, $val) { $from = (int)$from; $to = (int)$to; for ($i = $from; $i <= $to; $i++) { $arr[$i - 1] = $val; } return true; }", None);
    w.writeln("function __cf_array_swap($arr, $i, $j) { $i=((int)$i)-1; $j=((int)$j)-1; $t=$arr[$i]; $arr[$i]=$arr[$j]; $arr[$j]=$t; return true; }", None);
    w.writeln("function __cf_array_each($arr, $cb) { $i = 1; $n = (new \\ReflectionFunction($cb))->getNumberOfParameters(); foreach ($arr as $v) { if ($n >= 3) { $cb($v, $i, $arr); } elseif ($n === 2) { $cb($v, $i); } else { $cb($v); } $i++; } return true; }", None);
    w.writeln("function __cf_array_contains_nocase($arr, $val) { foreach ($arr as $v) { if (strcasecmp((string)$v, (string)$val) === 0) return true; } return false; }", None);
    // Multi-file CFC resolve: dotted package → path under app root / __DIR__.
    w.writeln("function __cf_component_roots() { $roots = []; if (!empty($GLOBALS['__cf_app_root'])) $roots[] = $GLOBALS['__cf_app_root']; if (defined('__CF_APP_ROOT__')) $roots[] = __CF_APP_ROOT__; $roots[] = __DIR__; $roots[] = dirname(__DIR__); return array_values(array_unique(array_filter($roots))); }", None);
    w.writeln("function __cf_resolve_component_path($name) { $name = str_replace(['\\\\','/'], '.', (string)$name); $parts = array_values(array_filter(explode('.', $name), function($p){ return $p !== ''; })); if (!$parts) return null; $rel = implode('/', $parts) . '.php'; $base = end($parts) . '.php'; foreach (__cf_component_roots() as $root) { $root = rtrim($root, '/'); foreach ([$root . '/' . $rel, $root . '/' . $base] as $cand) { if (is_file($cand)) return $cand; } $it = new \\RecursiveDirectoryIterator($root, \\FilesystemIterator::SKIP_DOTS); $rit = new \\RecursiveIteratorIterator($it); foreach ($rit as $f) { if (strcasecmp($f->getFilename(), $base) === 0) return $f->getPathname(); } } return null; }", None);
    w.writeln("function __cf_load_component($name) { static $loaded = []; $key = strtolower((string)$name); if (isset($loaded[$key])) return true; $path = __cf_resolve_component_path($name); if ($path === null) return false; require_once $path; $loaded[$key] = true; return true; }", None);
    w.writeln("function __cf_find_class($name) { $parts = explode('.', str_replace(['\\\\','/'], '.', (string)$name)); $want = end($parts); if (class_exists($want, false)) return $want; foreach (get_declared_classes() as $c) { if (strcasecmp($c, $want) === 0) return $c; } return $want; }", None);
    w.writeln("function __cf_create_object($type, $name = null, ...$ctor) { if ($name === null) { $name = $type; $type = 'component'; } $type = strtolower((string)$type); if ($type !== 'component') { throw new \\CfException('Object', 'createObject type not supported: ' . $type); } if (!__cf_load_component($name)) { throw new \\CfException('Object', 'Cannot find component ' . $name); } $class = __cf_find_class($name); if (!class_exists($class, false)) { throw new \\CfException('Object', 'Component class not defined: ' . $name); } return $ctor ? new $class(...$ctor) : new $class(); }", None);
    // CF `.` is both struct-key and object-property; resolve at runtime.
    w.writeln("function __cf_dot($o, $k) { $k = (string)$k; if (__cf_is_query($o)) { $lk = strtolower($k); if ($lk === 'recordcount' || $lk === 'record_count') return __cf_query_record_count($o); if ($lk === 'columnlist' || $lk === 'column_list') return __cf_query_column_list($o); if ($lk === 'currentrow' || $lk === 'current_row') return $o['__cf_currentrow'] ?? 1; if (__cf_query_column_exists($o, $lk)) { $r = (int)($o['__cf_currentrow'] ?? 1); if ($r < 1) $r = 1; return __cf_query_get_cell($o, $lk, $r); } return null; } if (is_object($o) && !($o instanceof \\ArrayObject)) { if ($o instanceof \\stdClass) { foreach ((array)$o as $pk => $pv) { if (strcasecmp((string)$pk, $k) === 0) return $pv; } return null; } foreach (get_object_vars($o) as $pk => $_) { if (strcasecmp($pk, $k) === 0) return $o->$pk; } return null; } if ($o instanceof \\ArrayObject || is_array($o)) { foreach ($o as $pk => $pv) { if (is_string($pk) && strcasecmp($pk, $k) === 0) return $pv; if ((string)$pk === $k) return $pv; } return null; } return null; }", None);
    w.writeln("function __cf_dot_set(&$o, $k, $v) { $k = (string)$k; if (is_object($o) && !($o instanceof \\ArrayObject) && !($o instanceof \\stdClass)) { foreach (get_object_vars($o) as $pk => $_) { if (strcasecmp($pk, $k) === 0) { $o->$pk = $v; return; } } $o->$k = $v; return; } $kk = is_string($k) ? strtolower($k) : $k; $o[$kk] = $v; }", None);
    // PDO datasource → DSN (mysql / pgsql / sqlsrv / sqlite).
    w.writeln("function __cf_normalize_driver($d) { $d = strtolower(trim((string)$d)); $d = preg_replace('/^jdbc:/', '', $d); if ($d === '') throw new \\CfDatabaseException('missing datasource driver'); if (strpos($d, 'mysql') !== false || $d === 'mariadb' || $d === 'myql') return 'mysql'; if (strpos($d, 'postgres') !== false || $d === 'pgsql' || $d === 'pg') return 'pgsql'; if (strpos($d, 'sqlserver') !== false || strpos($d, 'mssql') !== false || $d === 'sqlsrv') return 'sqlsrv'; if (strpos($d, 'sqlite') !== false) return 'sqlite'; throw new \\CfDatabaseException('unsupported datasource driver: ' . $d); }", None);
    w.writeln("function __cf_cfg_get($cfg, $keys, $default = null) { foreach ((array)$keys as $k) { foreach ($cfg as $ck => $cv) { if (strcasecmp((string)$ck, (string)$k) === 0) return $cv; } } return $default; }", None);
    w.writeln("function __cf_dsn($cfg) { if (!is_array($cfg)) throw new \\CfDatabaseException('Invalid datasource config'); $raw = __cf_cfg_get($cfg, ['dsn']); if ($raw !== null && $raw !== '') return (string)$raw; $driver = __cf_normalize_driver(__cf_cfg_get($cfg, ['driver', 'type', 'dbtype', 'class'], '')); if ($driver === 'mysql') { $host = (string)__cf_cfg_get($cfg, ['host', 'server'], '127.0.0.1'); $port = (string)__cf_cfg_get($cfg, ['port'], '3306'); $db = (string)__cf_cfg_get($cfg, ['database', 'dbname'], ''); $charset = (string)__cf_cfg_get($cfg, ['charset'], 'utf8mb4'); $dsn = 'mysql:host=' . $host . ';port=' . $port; if ($db !== '') $dsn .= ';dbname=' . $db; if ($charset !== '') $dsn .= ';charset=' . $charset; return $dsn; } if ($driver === 'pgsql') { $host = (string)__cf_cfg_get($cfg, ['host', 'server'], '127.0.0.1'); $port = (string)__cf_cfg_get($cfg, ['port'], '5432'); $db = (string)__cf_cfg_get($cfg, ['database', 'dbname'], ''); $dsn = 'pgsql:host=' . $host . ';port=' . $port; if ($db !== '') $dsn .= ';dbname=' . $db; return $dsn; } if ($driver === 'sqlsrv') { $host = (string)__cf_cfg_get($cfg, ['host', 'server'], '127.0.0.1'); $port = (string)__cf_cfg_get($cfg, ['port'], '1433'); $db = (string)__cf_cfg_get($cfg, ['database', 'dbname'], ''); $dsn = 'sqlsrv:Server=' . $host . ',' . $port; if ($db !== '') $dsn .= ';Database=' . $db; return $dsn; } $path = (string)__cf_cfg_get($cfg, ['path', 'file', 'database', 'dbname'], ':memory:'); if ($path === ':memory:' || strcasecmp($path, 'memory') === 0) return 'sqlite::memory:'; return 'sqlite:' . $path; }", None);
    w.writeln("function __cf_pdo($name = null) { if ($name === null || $name === '') { if (!empty($GLOBALS['__cf_default_datasource'])) { $name = $GLOBALS['__cf_default_datasource']; } else { $keys = array_keys($GLOBALS['__cf_datasources'] ?? []); $name = (count($keys) === 1) ? $keys[0] : 'default'; } } $name = (string)$name; $cacheKey = strtolower($name); if (!isset($GLOBALS['__cf_pdo_cache']) || !is_array($GLOBALS['__cf_pdo_cache'])) { $GLOBALS['__cf_pdo_cache'] = []; } if (!empty($GLOBALS['__cf_pdo_cache'][$cacheKey])) return $GLOBALS['__cf_pdo_cache'][$cacheKey]; $map = $GLOBALS['__cf_datasources'] ?? []; $cfg = null; foreach ($map as $k => $v) { if (strcasecmp((string)$k, $name) === 0) { $cfg = $v; break; } } if ($cfg === null) throw new \\CfDatabaseException('Unknown datasource: ' . $name); if ($cfg instanceof \\PDO) { $GLOBALS['__cf_pdo_cache'][$cacheKey] = $cfg; return $cfg; } if (!is_array($cfg)) throw new \\CfDatabaseException('Invalid datasource config: ' . $name); $dsn = __cf_dsn($cfg); $user = __cf_cfg_get($cfg, ['username', 'user']); $pass = __cf_cfg_get($cfg, ['password', 'pass']); $pdoOpts = [\\PDO::ATTR_ERRMODE => \\PDO::ERRMODE_EXCEPTION]; try { $driver = __cf_normalize_driver(__cf_cfg_get($cfg, ['driver', 'type', 'dbtype', 'class'], '')); if ($driver === 'mysql' && __cf_to_bool(__cf_cfg_get($cfg, ['allowMultiQueries', 'allowmultiqueries'], true))) { if (class_exists('Pdo\\\\Mysql')) { $pdoOpts[\\Pdo\\Mysql::ATTR_MULTI_STATEMENTS] = true; } elseif (defined('PDO::MYSQL_ATTR_MULTI_STATEMENTS')) { $pdoOpts[(int)constant('PDO::MYSQL_ATTR_MULTI_STATEMENTS')] = true; } } } catch (\\Throwable $e) {} $pdo = new \\PDO($dsn, $user, $pass, $pdoOpts); $GLOBALS['__cf_pdo_cache'][$cacheKey] = $pdo; return $pdo; }", None);
    w.writeln("function __cf_pdo_param_type($t) { $t = strtoupper(preg_replace('/^CF_SQL_/', '', (string)$t)); if (in_array($t, ['INTEGER','INT','BIGINT','SMALLINT','TINYINT'], true)) return \\PDO::PARAM_INT; if (in_array($t, ['BIT','BOOLEAN','BOOL'], true)) return \\PDO::PARAM_BOOL; if (in_array($t, ['BLOB','CLOB','BINARY','LONGVARBINARY'], true)) return \\PDO::PARAM_LOB; return \\PDO::PARAM_STR; }", None);
    w.writeln("function __cf_sql_expand($sqlParts, $binds) { $sql = ''; $params = []; $types = []; $bi = 0; foreach ((array)$sqlParts as $part) { if ($part === '__CF_PARAM__') { $b = $binds[$bi++] ?? ['v'=>null,'t'=>'CF_SQL_VARCHAR','null'=>false,'list'=>false,'sep'=>',']; if (!empty($b['null'])) { $sql .= '?'; $params[] = null; $types[] = \\PDO::PARAM_NULL; continue; } if (!empty($b['list'])) { $items = array_values(__cf_list_items($b['v'], $b['sep'] ?? ',')); if (!$items) { $sql .= '?'; $params[] = null; $types[] = \\PDO::PARAM_NULL; } else { $sql .= implode(',', array_fill(0, count($items), '?')); foreach ($items as $it) { $params[] = $it; $types[] = __cf_pdo_param_type($b['t'] ?? 'CF_SQL_VARCHAR'); } } continue; } $sql .= '?'; $params[] = $b['v']; $types[] = __cf_pdo_param_type($b['t'] ?? 'CF_SQL_VARCHAR'); } else { $sql .= $part; } } return [$sql, $params, $types]; }", None);
    // Drain all rowsets (SQL Server / MySQL batches); CF cfquery exposes only the first resultset.
    // Drivers without multi-rowset (sqlite) throw on nextRowset — treat as end of sets.
    w.writeln("function __cf_sp_drain_sets($stmt) { $rawSets = []; do { try { $rows = $stmt->fetchAll(\\PDO::FETCH_ASSOC); if ($rows === false) $rows = []; $rawSets[] = $rows; } catch (\\Throwable $e) { /* non-rowset (e.g. DONE / update count) */ } $more = false; try { $more = $stmt->nextRowset(); } catch (\\Throwable $e) { $more = false; } } while ($more); return $rawSets; }", None);
    w.writeln("function __cf_query_cache_dir() { $root = $GLOBALS['__cf_app_root'] ?? (defined('__CF_APP_ROOT__') ? __CF_APP_ROOT__ : sys_get_temp_dir()); $dir = rtrim((string)$root, \"/\\\\\") . DIRECTORY_SEPARATOR . '.cf2php' . DIRECTORY_SEPARATOR . 'qcache'; if (!is_dir($dir)) { @mkdir($dir, 0777, true); } return $dir; }", None);
    w.writeln("function __cf_query_cache_key($sql, $params, $opts = []) { $opts = __cf_as_array($opts); $id = __cf_map_get($opts, ['cacheID', 'cacheId', 'cacheid'], null); if ($id !== null && $id !== '') return 'id_' . md5((string)$id); return 'q_' . md5((string)$sql . \"\\0\" . serialize($params)); }", None);
    w.writeln("function __cf_query_cache_get($key, $cachedWithin, $cachedAfter) { $path = __cf_query_cache_dir() . DIRECTORY_SEPARATOR . $key . '.cache'; if (!is_file($path)) return null; $raw = @file_get_contents($path); if ($raw === false || $raw === '') return null; $entry = @unserialize($raw); if (!is_array($entry) || !isset($entry['q'], $entry['meta'], $entry['stored_at'])) return null; $stored = (float)$entry['stored_at']; if ($cachedAfter !== null && $cachedAfter !== '') { $afterTs = is_numeric($cachedAfter) ? (float)$cachedAfter : (float)strtotime((string)$cachedAfter); if ($afterTs > 0 && $stored < $afterTs) return null; } if ($cachedWithin !== null && $cachedWithin !== '') { $ttl = is_numeric($cachedWithin) ? (float)$cachedWithin : (float)strtotime((string)$cachedWithin, 0); if ($ttl > 0 && (microtime(true) - $stored) > $ttl) return null; } $meta = $entry['meta']; $meta['cached'] = true; $meta['executiontime'] = 0; return ['q'=>$entry['q'], 'meta'=>$meta]; }", None);
    w.writeln("function __cf_query_cache_put($key, $q, $meta) { $path = __cf_query_cache_dir() . DIRECTORY_SEPARATOR . $key . '.cache'; $entry = ['stored_at'=>microtime(true), 'q'=>$q, 'meta'=>$meta]; @file_put_contents($path, serialize($entry), LOCK_EX); }", None);
    w.writeln("function __cf_sql_run($pdo, $sqlJoined, $binds, $maxRows = -1, $opts = []) { $t0 = microtime(true); $opts = __cf_as_array($opts); if (!is_array($opts)) $opts = []; $parts = preg_split('/(__CF_PARAM__)/', (string)$sqlJoined, -1, PREG_SPLIT_DELIM_CAPTURE); $clean = []; foreach ($parts as $p) { if ($p === '') continue; $clean[] = ($p === '__CF_PARAM__') ? '__CF_PARAM__' : $p; } list($sql, $params, $types) = __cf_sql_expand($clean, $binds); $cachedWithin = __cf_map_get($opts, ['cachedWithin', 'cachedwithin'], null); $cachedAfter = __cf_map_get($opts, ['cachedAfter', 'cachedafter'], null); $useCache = ($cachedWithin !== null && $cachedWithin !== '' && $cachedWithin !== false) || ($cachedAfter !== null && $cachedAfter !== '' && $cachedAfter !== false) || (__cf_map_get($opts, ['cacheID', 'cacheId', 'cacheid'], null) !== null); $cacheKey = $useCache ? __cf_query_cache_key($sql, $params, $opts) : null; if ($useCache) { $hit = __cf_query_cache_get($cacheKey, $cachedWithin, $cachedAfter); if ($hit !== null) return [$hit['q'], $hit['meta']]; } $timeout = __cf_map_get($opts, ['timeout'], null); if ($timeout !== null && $timeout !== '') { $sec = (int)$timeout; if ($sec < 0) $sec = 0; try { $pdo->setAttribute(\\PDO::ATTR_TIMEOUT, $sec); } catch (\\Throwable $e) {} if (defined('PDO::MYSQL_ATTR_READ_TIMEOUT')) { try { $pdo->setAttribute(\\PDO::MYSQL_ATTR_READ_TIMEOUT, $sec); } catch (\\Throwable $e) {} } } $stmt = $pdo->prepare($sql); foreach ($params as $i => $v) { $stmt->bindValue($i + 1, $v, $types[$i] ?? \\PDO::PARAM_STR); } $stmt->execute(); $rawSets = __cf_sp_drain_sets($stmt); try { $stmt->closeCursor(); } catch (\\Throwable $e) {} $rows = $rawSets[0] ?? []; if ((int)$maxRows >= 0) $rows = array_slice($rows, 0, (int)$maxRows); $q = __cf_query_from_rows($rows); $meta = ['sql'=>$sql,'sqlparameters'=>$params,'recordcount'=>__cf_query_record_count($q),'columnlist'=>__cf_query_column_list($q),'executiontime'=>(microtime(true)-$t0)*1000,'cached'=>false,'generatedkey'=>$pdo->lastInsertId()]; if ($useCache) { __cf_query_cache_put($cacheKey, $q, $meta); } return [$q, $meta]; }", None);
    w.writeln("function __cf_qoq($sqlJoined, $binds, $maxRows = -1) { $t0 = microtime(true); $parts = preg_split('/(__CF_PARAM__)/', (string)$sqlJoined, -1, PREG_SPLIT_DELIM_CAPTURE); $clean = []; foreach ($parts as $p) { if ($p === '') continue; $clean[] = ($p === '__CF_PARAM__') ? '__CF_PARAM__' : $p; } list($sql, $params, $types) = __cf_sql_expand($clean, $binds); $pdo = new \\PDO('sqlite::memory:'); $pdo->setAttribute(\\PDO::ATTR_ERRMODE, \\PDO::ERRMODE_EXCEPTION); if (preg_match_all('/\\b(?:from|join)\\s+([A-Za-z_][A-Za-z0-9_]*)/i', $sql, $m)) { foreach (array_unique($m[1]) as $name) { $src = $GLOBALS['variables'][strtolower($name)] ?? (${$name} ?? null); if (!__cf_is_query($src)) continue; $cols = $src['columns']; if (!$cols) continue; $defs = []; foreach ($cols as $c) { $defs[] = '\"' . str_replace('\"','\"\"', $c) . '\" TEXT'; } $pdo->exec('CREATE TABLE \"' . str_replace('\"','\"\"', $name) . '\" (' . implode(',', $defs) . ')'); $ph = implode(',', array_fill(0, count($cols), '?')); $ins = $pdo->prepare('INSERT INTO \"' . str_replace('\"','\"\"', $name) . '\" VALUES (' . $ph . ')'); foreach ($src['data'] as $row) { $vals = []; foreach ($cols as $c) { $vals[] = $row[strtolower($c)] ?? null; } $ins->execute($vals); } } } $stmt = $pdo->prepare($sql); foreach ($params as $i => $v) { $stmt->bindValue($i + 1, $v, $types[$i] ?? \\PDO::PARAM_STR); } $stmt->execute(); $rows = $stmt->fetchAll(\\PDO::FETCH_ASSOC); if ((int)$maxRows >= 0) $rows = array_slice($rows, 0, (int)$maxRows); $q = __cf_query_from_rows($rows); $meta = ['sql'=>$sql,'sqlparameters'=>$params,'recordcount'=>__cf_query_record_count($q),'columnlist'=>__cf_query_column_list($q),'executiontime'=>(microtime(true)-$t0)*1000,'cached'=>false,'generatedkey'=>'']; return [$q, $meta]; }", None);
    w.writeln("function __cf_query_execute($sql, $params = [], $options = []) { $opts = __cf_as_array($options); if (!is_array($opts)) $opts = []; $ds = __cf_map_get($opts, ['datasource', 'dataSource']); $max = __cf_map_get($opts, ['maxrows', 'maxRows'], -1); $dbtype = strtolower((string)__cf_map_get($opts, ['dbtype', 'dbType'], '')); $binds = []; foreach (array_values(__cf_as_array($params)) as $v) { $row = __cf_as_array($v); if (is_array($row) && (__cf_map_get($row, ['value']) !== null || array_key_exists('value', $row) || __cf_map_get($row, ['null']) !== null)) { $binds[] = ['v'=>__cf_map_get($row, ['value']),'t'=>__cf_map_get($row, ['cfsqltype', 'cfSqlType', 'sqltype', 'sqlType'], 'CF_SQL_VARCHAR'),'null'=>__cf_to_bool(__cf_map_get($row, ['null'], false)),'list'=>__cf_to_bool(__cf_map_get($row, ['list'], false)),'sep'=>__cf_map_get($row, ['separator', 'Separator'], ',')]; } else { $binds[] = ['v'=>$v,'t'=>'CF_SQL_VARCHAR','null'=>false,'list'=>false,'sep'=>',']; } } $sqlOut = (string)$sql; if (strpos($sqlOut, '?') === false && $binds && preg_match('/:\\w+/', $sqlOut)) { /* named :name params: replace in order of appearance */ $bi = 0; $sqlOut = preg_replace_callback('/:([A-Za-z_][A-Za-z0-9_]*)/', function($m) use (&$bi, &$binds) { $bi++; return '?'; }, $sqlOut); } $joined = preg_replace('/\\?/', '__CF_PARAM__', $sqlOut); if ($dbtype === 'query') { return __cf_qoq($joined, $binds, $max)[0]; } $qopts = []; foreach (['timeout','cachedWithin','cachedwithin','cachedAfter','cachedafter','cacheID','cacheId','cacheid'] as $k) { if (array_key_exists($k, $opts)) $qopts[$k] = $opts[$k]; } return __cf_sql_run(__cf_pdo($ds), $joined, $binds, $max, $qopts)[0]; }", None);
    w.writeln("function __cf_tx_isolation($pdo, $level) { $level = strtolower(str_replace([' ', '-'], ['_', '_'], (string)$level)); try { if ($level === 'read_uncommitted') $pdo->exec('SET TRANSACTION ISOLATION LEVEL READ UNCOMMITTED'); elseif ($level === 'read_committed') $pdo->exec('SET TRANSACTION ISOLATION LEVEL READ COMMITTED'); elseif ($level === 'repeatable_read') $pdo->exec('SET TRANSACTION ISOLATION LEVEL REPEATABLE READ'); elseif ($level === 'serializable') $pdo->exec('SET TRANSACTION ISOLATION LEVEL SERIALIZABLE'); } catch (\\Throwable $e) { /* driver may not support */ } }", None);
    w.writeln("function __cf_quote_proc_name($procedure, $driver = 'mysql') { $procedure = trim((string)$procedure); if ($procedure === '') throw new \\CfDatabaseException('cfstoredproc: empty procedure'); $parts = preg_split('/\\\\./', $procedure); $out = []; foreach ($parts as $p) { $p = trim($p, \" \\t`\\\"[]\"); if ($p === '') continue; if ($driver === 'mysql') $out[] = '`' . str_replace('`', '``', $p) . '`'; elseif ($driver === 'pgsql') $out[] = '\"' . str_replace('\"', '\"\"', $p) . '\"'; elseif ($driver === 'sqlsrv') $out[] = '[' . str_replace(']', ']]', $p) . ']'; else $out[] = $p; } return $out ? implode('.', $out) : $procedure; }", None);
    w.writeln("function __cf_sp_assign_out(&$outs, $var, $val) { $var = (string)$var; if ($var === '') return; $lk = strtolower($var); $outs[$lk] = $val; $GLOBALS['variables'][$lk] = $val; }", None);
    w.writeln("function __cf_sp_normalize_results($rawSets, $resultSpecs) { $specs = array_values((array)$resultSpecs); $named = []; $used = []; $seq = 0; foreach ($specs as $spec) { if (is_string($spec)) { $spec = ['name'=>$spec]; } $name = strtolower((string)($spec['name'] ?? ('resultset' . ($seq + 1)))); $rs = isset($spec['resultset']) && $spec['resultset'] !== null && $spec['resultset'] !== '' ? (int)$spec['resultset'] : null; if ($rs === null) { while (isset($used[$seq])) $seq++; $idx = $seq; $seq++; } else { $idx = max(0, $rs - 1); } $used[$idx] = true; $rows = $rawSets[$idx] ?? []; $max = isset($spec['maxrows']) ? (int)$spec['maxrows'] : -1; if ($max >= 0) $rows = array_slice($rows, 0, $max); $named[$name] = __cf_query_from_rows($rows); } if (!$specs) { foreach ($rawSets as $i => $rows) { $named['resultset' . ($i + 1)] = __cf_query_from_rows($rows); } } return $named; }", None);
    w.writeln("function __cf_sp_mysql_literal($v) { if ($v === null) return 'NULL'; if (is_bool($v)) return $v ? '1' : '0'; if (is_int($v) || (is_float($v) && !is_nan($v))) return (string)(0 + $v); return \"'\" . str_replace([\"\\\\\",\"'\"], [\"\\\\\\\\\",\"\\\\'\"], (string)$v) . \"'\"; }", None);
    w.writeln("function __cf_storedproc($pdo, $procedure, $params = [], $resultSpecs = []) { $t0 = microtime(true); $driver = strtolower((string)$pdo->getAttribute(\\PDO::ATTR_DRIVER_NAME)); if ($driver === 'mariadb') $driver = 'mysql'; $params = array_values((array)$params); $procSql = __cf_quote_proc_name($procedure, $driver); $status = 0; $sql = ''; $rawSets = []; $outs = []; try { if ($driver === 'mysql') { $callArgs = []; $outMap = []; foreach ($params as $i => $p) { $dir = strtolower($p['dir'] ?? 'in'); $uv = '@__cf_sp_' . $i; if ($dir === 'out' || $dir === 'inout') { $init = null; if ($dir === 'inout' && empty($p['null'])) $init = $p['v'] ?? null; $pdo->exec('SET ' . $uv . ' = ' . __cf_sp_mysql_literal($init)); $callArgs[] = $uv; $outMap[$i] = ['uv'=>$uv,'var'=>$p['var'] ?? ('out' . $i)]; } else { $callArgs[] = '?'; } } $sql = 'CALL ' . $procSql . '(' . implode(',', $callArgs) . ')'; $stmt = $pdo->prepare($sql); $bi = 1; foreach ($params as $p) { $dir = strtolower($p['dir'] ?? 'in'); if ($dir === 'out' || $dir === 'inout') continue; $val = !empty($p['null']) ? null : ($p['v'] ?? null); $stmt->bindValue($bi++, $val, $val === null ? \\PDO::PARAM_NULL : __cf_pdo_param_type($p['t'] ?? 'CF_SQL_VARCHAR')); } $stmt->execute(); $rawSets = __cf_sp_drain_sets($stmt); try { $stmt->closeCursor(); } catch (\\Throwable $e) {} foreach ($outMap as $om) { $row = $pdo->query('SELECT ' . $om['uv'] . ' AS v')->fetch(\\PDO::FETCH_ASSOC); __cf_sp_assign_out($outs, $om['var'], $row['v'] ?? null); } } elseif ($driver === 'pgsql') { /* PG CALL: OUT/INOUT come back as a result row, not PARAM_INPUT_OUTPUT. */ $placeholders = array_fill(0, count($params), '?'); $sql = 'CALL ' . $procSql . '(' . implode(',', $placeholders) . ')'; $stmt = $pdo->prepare($sql); $hasOut = false; foreach ($params as $i => $p) { $dir = strtolower($p['dir'] ?? 'in'); if ($dir === 'out' || $dir === 'inout') $hasOut = true; $val = !empty($p['null']) ? null : ($p['v'] ?? null); if ($dir === 'out') $val = null; $stmt->bindValue($i + 1, $val, $val === null ? \\PDO::PARAM_NULL : __cf_pdo_param_type($p['t'] ?? 'CF_SQL_VARCHAR')); } $stmt->execute(); $rawSets = __cf_sp_drain_sets($stmt); if ($hasOut) { $outIdx = null; $outRow = null; foreach ($rawSets as $i => $rows) { if ($rows) { $outIdx = $i; $outRow = $rows[0]; break; } } if (is_array($outRow)) { $vals = array_values($outRow); $oi = 0; foreach ($params as $i => $p) { $dir = strtolower($p['dir'] ?? 'in'); if ($dir !== 'out' && $dir !== 'inout') continue; $var = $p['var'] ?? ('out' . $i); $val = null; $key = $p['dbvarname'] ?? null; if ($key !== null) { foreach ($outRow as $ck => $cv) { if (strcasecmp((string)$ck, ltrim((string)$key, ':@')) === 0) { $val = $cv; break; } } } if ($val === null && array_key_exists($oi, $vals)) $val = $vals[$oi]; $oi++; __cf_sp_assign_out($outs, $var, $val); } if ($outIdx !== null) { array_splice($rawSets, $outIdx, 1); } } } } else { /* sqlsrv and others: ODBC escape {CALL ...} + INPUT_OUTPUT when supported */ $placeholders = array_fill(0, count($params), '?'); $sql = '{CALL ' . $procSql . '(' . implode(',', $placeholders) . ')}'; $stmt = $pdo->prepare($sql); $outRefs = []; foreach ($params as $i => $p) { $dir = strtolower($p['dir'] ?? 'in'); $val = !empty($p['null']) ? null : ($p['v'] ?? null); if ($dir === 'out' || $dir === 'inout') { $var = $p['var'] ?? ('out' . $i); $len = isset($p['maxlength']) && (int)$p['maxlength'] > 0 ? (int)$p['maxlength'] : 4000; $GLOBALS['variables'][strtolower((string)$var)] = $val; $outRefs[$i] =& $GLOBALS['variables'][strtolower((string)$var)]; $stmt->bindParam($i + 1, $outRefs[$i], __cf_pdo_param_type($p['t'] ?? 'CF_SQL_VARCHAR') | \\PDO::PARAM_INPUT_OUTPUT, $len); } else { $stmt->bindValue($i + 1, $val, $val === null ? \\PDO::PARAM_NULL : __cf_pdo_param_type($p['t'] ?? 'CF_SQL_VARCHAR')); } } $stmt->execute(); $rawSets = __cf_sp_drain_sets($stmt); foreach ($params as $i => $p) { $dir = strtolower($p['dir'] ?? 'in'); if ($dir !== 'out' && $dir !== 'inout') continue; $var = $p['var'] ?? ('out' . $i); __cf_sp_assign_out($outs, $var, $GLOBALS['variables'][strtolower((string)$var)] ?? null); } } } catch (\\PDOException $e) { $status = (int)($e->errorInfo[1] ?? 1); throw $e; } $named = __cf_sp_normalize_results($rawSets, $resultSpecs); $meta = ['sql'=>$sql,'executiontime'=>(microtime(true)-$t0)*1000,'cached'=>false,'statuscode'=>$status,'recordcount'=>0]; return ['results'=>$named,'result'=>$meta,'outs'=>$outs]; }", None);
    w.writeln("function __cf_dbinfo($pdo, $type, $table = null, $pattern = null, $dbname = null) { $type = strtolower((string)$type); $driver = $pdo->getAttribute(\\PDO::ATTR_DRIVER_NAME); if ($type === 'version') { return __cf_query_from_rows([['database_productname'=>$driver,'database_version'=>(string)$pdo->getAttribute(\\PDO::ATTR_SERVER_VERSION),'driver_name'=>'pdo_'.$driver,'driver_version'=>(string)$pdo->getAttribute(\\PDO::ATTR_CLIENT_VERSION)]]); } if ($driver === 'sqlite') { if ($type === 'tables') { $rows = $pdo->query(\"SELECT name AS table_name, type AS table_type FROM sqlite_master WHERE type IN ('table','view') ORDER BY name\")->fetchAll(\\PDO::FETCH_ASSOC); return __cf_query_from_rows($rows); } if ($type === 'columns' && $table) { $rows = $pdo->query('PRAGMA table_info(' . $pdo->quote($table) . ')')->fetchAll(\\PDO::FETCH_ASSOC); $out = []; foreach ($rows as $r) { $out[] = ['column_name'=>$r['name'],'type_name'=>$r['type'],'is_nullable'=>$r['notnull'] ? 'NO' : 'YES','is_primarykey'=>$r['pk'] ? 'YES' : 'NO']; } return __cf_query_from_rows($out); } if ($type === 'index' && $table) { $rows = $pdo->query('PRAGMA index_list(' . $pdo->quote($table) . ')')->fetchAll(\\PDO::FETCH_ASSOC); return __cf_query_from_rows($rows); } } try { if ($type === 'tables') { $rows = $pdo->query('SELECT table_name, table_type FROM information_schema.tables')->fetchAll(\\PDO::FETCH_ASSOC); return __cf_query_from_rows($rows); } if ($type === 'columns' && $table) { $stmt = $pdo->prepare('SELECT column_name, data_type AS type_name, is_nullable FROM information_schema.columns WHERE table_name = ?'); $stmt->execute([$table]); return __cf_query_from_rows($stmt->fetchAll(\\PDO::FETCH_ASSOC)); } } catch (\\Throwable $e) {} return __cf_query_from_rows([]); }", None);
    w.writeln("function __cf_form_insert($pdo, $table, $formFields = null) { $src = $_POST; if (isset($GLOBALS['form']) && (is_array($GLOBALS['form']) || $GLOBALS['form'] instanceof \\ArrayObject)) { foreach ($GLOBALS['form'] as $k=>$v) { $src[$k]=$v; } } $fields = $formFields ? __cf_list_items($formFields) : array_keys($src); $cols = []; $vals = []; $ph = []; foreach ($fields as $f) { $f = trim((string)$f); if ($f === '' || !array_key_exists($f, $src) && !array_key_exists(strtolower($f), $src)) continue; $cols[] = $f; $ph[] = '?'; $vals[] = $src[$f] ?? $src[strtolower($f)] ?? null; } if (!$cols) throw new \\CfDatabaseException('cfinsert: no form fields'); $sql = 'INSERT INTO ' . $table . ' (' . implode(',', $cols) . ') VALUES (' . implode(',', $ph) . ')'; $stmt = $pdo->prepare($sql); $stmt->execute($vals); return true; }", None);
    w.writeln("function __cf_form_update($pdo, $table, $formFields = null) { $src = $_POST; if (isset($GLOBALS['form']) && (is_array($GLOBALS['form']) || $GLOBALS['form'] instanceof \\ArrayObject)) { foreach ($GLOBALS['form'] as $k=>$v) { $src[$k]=$v; } } $fields = $formFields ? __cf_list_items($formFields) : array_keys($src); if (count($fields) < 2) throw new \\CfDatabaseException('cfupdate: need key + fields'); $key = trim((string)$fields[0]); $sets = []; $vals = []; for ($i = 1; $i < count($fields); $i++) { $f = trim((string)$fields[$i]); if ($f === '') continue; $sets[] = $f . ' = ?'; $vals[] = $src[$f] ?? $src[strtolower($f)] ?? null; } $vals[] = $src[$key] ?? $src[strtolower($key)] ?? null; $sql = 'UPDATE ' . $table . ' SET ' . implode(', ', $sets) . ' WHERE ' . $key . ' = ?'; $stmt = $pdo->prepare($sql); $stmt->execute($vals); return true; }", None);
    // Application.cfc discovery + settings + request lifecycle (inside function_exists guard)
    w.writeln("function __cf_prop_get($obj, $name) { if (!is_object($obj)) return null; $want = strtolower((string)$name); foreach (get_object_vars($obj) as $k => $v) { if (strcasecmp((string)$k, $want) === 0) return $v; } return null; }", None);
    // CF webroot walk: start at template dir, walk parents, stop at web root (inclusive).
    w.writeln("function __cf_norm_path($p) { $p = str_replace('\\\\', '/', (string)$p); $r = realpath($p); return $r !== false ? str_replace('\\\\', '/', $r) : rtrim($p, '/'); }", None);
    w.writeln("function __cf_find_application($startDir, $webRoot = null) { $dir = __cf_norm_path($startDir); $root = $webRoot !== null && $webRoot !== '' ? __cf_norm_path($webRoot) : null; for ($i = 0; $i < 64; $i++) { foreach (['Application.php', 'application.php'] as $f) { $cand = $dir . DIRECTORY_SEPARATOR . $f; if (is_file($cand)) return $cand; } if ($root !== null) { if (strcasecmp($dir, $root) === 0) break; $prefix = $root . '/'; if ($root !== '' && stripos($dir . '/', $prefix) !== 0 && strcasecmp($dir, $root) !== 0) break; } $parent = dirname($dir); if ($parent === $dir) break; $dir = __cf_norm_path($parent); } return null; }", None);
    w.writeln("function __cf_normalize_app_dsn($cfg) { $cfg = __cf_as_array($cfg); if (!is_array($cfg)) return []; $out = []; foreach ($cfg as $k => $v) { $out[$k] = $v; } $driver = __cf_cfg_get($out, ['driver', 'type', 'dbtype', 'class']); if ($driver !== null) { try { $out['driver'] = __cf_normalize_driver($driver); } catch (\\Throwable $e) { /* leave raw; __cf_dsn may still accept */ } } return $out; }", None);
    w.writeln("function __cf_app_settings_bag() { if (!isset($GLOBALS['__cf_app_settings']) || !is_array($GLOBALS['__cf_app_settings'])) { $GLOBALS['__cf_app_settings'] = ['name'=>'','sessionManagement'=>false,'sessionTimeout'=>null,'applicationTimeout'=>null,'datasource'=>null,'datasources'=>[]]; } return $GLOBALS['__cf_app_settings']; }", None);
    w.writeln("function __cf_app_bind_scope($appName) { $appName = (string)($appName !== null && $appName !== '' ? $appName : 'default'); $GLOBALS['__cf_app_name'] = $appName; if (!isset($GLOBALS['__cf_app_scopes']) || !is_array($GLOBALS['__cf_app_scopes'])) $GLOBALS['__cf_app_scopes'] = []; if (!isset($GLOBALS['__cf_app_scopes'][$appName]) || !is_array($GLOBALS['__cf_app_scopes'][$appName])) $GLOBALS['__cf_app_scopes'][$appName] = []; $GLOBALS['application'] = &$GLOBALS['__cf_app_scopes'][$appName]; }", None);
    w.writeln("function __cf_application_configure($opts) { $opts = __cf_as_array($opts); if (!is_array($opts)) $opts = []; $bag = __cf_app_settings_bag(); foreach ($opts as $k => $v) { $lk = strtolower((string)$k); if ($lk === 'name' || $lk === 'applicationname') { $bag['name'] = (string)$v; } elseif ($lk === 'sessionmanagement') { $bag['sessionManagement'] = __cf_to_bool($v); } elseif ($lk === 'sessiontimeout') { $bag['sessionTimeout'] = $v; } elseif ($lk === 'applicationtimeout') { $bag['applicationTimeout'] = $v; } elseif ($lk === 'datasource') { $bag['datasource'] = $v; } elseif ($lk === 'datasources') { $bag['datasources'] = $v; } elseif ($lk === 'clientmanagement') { $bag['clientManagement'] = __cf_to_bool($v); } elseif ($lk === 'setclientcookies') { $bag['setClientCookies'] = __cf_to_bool($v); } elseif ($lk === 'setdomaincookies') { $bag['setDomainCookies'] = __cf_to_bool($v); } elseif ($lk === 'scriptprotect') { $bag['scriptProtect'] = $v; } elseif ($lk === 'loginstorage') { $bag['loginStorage'] = $v; } elseif ($lk === 'mappings') { $bag['mappings'] = $v; } elseif ($lk === 'customtagpaths') { $bag['customTagPaths'] = $v; } else { $bag[(string)$k] = $v; } } $GLOBALS['__cf_app_settings'] = $bag; $name = (string)($bag['name'] ?? ''); if ($name !== '') { if (!defined('APP_NAME')) define('APP_NAME', $name); } __cf_app_bind_scope($name !== '' ? $name : ($GLOBALS['__cf_app_name'] ?? 'default')); if (!empty($bag['sessionManagement'])) { if (session_status() !== \\PHP_SESSION_ACTIVE) session_start(); $GLOBALS['session'] = &$_SESSION; } if (isset($bag['sessionTimeout']) && $bag['sessionTimeout'] !== null && !defined('SESSION_TIMEOUT')) define('SESSION_TIMEOUT', $bag['sessionTimeout']); if (isset($bag['applicationTimeout']) && $bag['applicationTimeout'] !== null && !defined('APP_TIMEOUT')) define('APP_TIMEOUT', $bag['applicationTimeout']); $dss = $bag['datasources'] ?? null; if ($dss !== null) { $map = __cf_as_array($dss); if (is_array($map)) { foreach ($map as $dsnName => $cfg) { $GLOBALS['__cf_datasources'][(string)$dsnName] = __cf_normalize_app_dsn($cfg); } $GLOBALS['__cf_app_defined_datasources'] = true; } } $ds = $bag['datasource'] ?? null; if ($ds !== null) { if (is_string($ds) || is_numeric($ds)) { $GLOBALS['__cf_default_datasource'] = (string)$ds; } else { $cfg = __cf_as_array($ds); $n = __cf_map_get($cfg, ['name', 'datasource'], null); if ($n !== null) { $GLOBALS['__cf_default_datasource'] = (string)$n; $GLOBALS['__cf_datasources'][(string)$n] = array_merge($GLOBALS['__cf_datasources'][(string)$n] ?? [], __cf_normalize_app_dsn($cfg)); $GLOBALS['__cf_app_defined_datasources'] = true; } } } return $bag; }", None);
    w.writeln("function __cf_app_apply_settings($app) { $opts = []; $name = __cf_prop_get($app, 'name'); if ($name !== null) $opts['name'] = $name; $sm = __cf_prop_get($app, 'sessionManagement'); if ($sm === null) $sm = __cf_prop_get($app, 'sessionmanagement'); if ($sm !== null) $opts['sessionManagement'] = $sm; $st = __cf_prop_get($app, 'sessionTimeout'); if ($st === null) $st = __cf_prop_get($app, 'sessiontimeout'); if ($st !== null) $opts['sessionTimeout'] = $st; $at = __cf_prop_get($app, 'applicationTimeout'); if ($at === null) $at = __cf_prop_get($app, 'applicationtimeout'); if ($at !== null) $opts['applicationTimeout'] = $at; $dss = __cf_prop_get($app, 'datasources'); if ($dss !== null) $opts['datasources'] = $dss; $ds = __cf_prop_get($app, 'datasource'); if ($ds !== null) $opts['datasource'] = $ds; foreach (['clientManagement','setClientCookies','setDomainCookies','scriptProtect','loginStorage','mappings','customTagPaths'] as $k) { $v = __cf_prop_get($app, $k); if ($v !== null) $opts[$k] = $v; } return __cf_application_configure($opts); }", None);
    w.writeln("function __cf_get_application_settings() { $bag = __cf_app_settings_bag(); $out = []; foreach ($bag as $k => $v) { $out[$k] = $v; } if (!empty($GLOBALS['__cf_default_datasource']) && empty($out['datasource'])) $out['datasource'] = $GLOBALS['__cf_default_datasource']; if (!empty($GLOBALS['__cf_datasources'])) $out['datasources'] = $GLOBALS['__cf_datasources']; return new \\CfStruct($out); }", None);
    w.writeln("function __cf_app_boot($appRoot = null, $startDir = null) { if (!empty($GLOBALS['__cf_app_booted'])) return $GLOBALS['__cf_application'] ?? null; $root = $appRoot ?: ($GLOBALS['__cf_app_root'] ?? (defined('__CF_APP_ROOT__') ? __CF_APP_ROOT__ : __DIR__)); $GLOBALS['__cf_app_root'] = $root; if (empty($GLOBALS['__cf_web_root'])) { $GLOBALS['__cf_web_root'] = defined('__CF_WEB_ROOT__') ? __CF_WEB_ROOT__ : $root; } $web = $GLOBALS['__cf_web_root']; $start = $startDir ?: $root; $path = __cf_find_application($start, $web); if ($path === null && strcasecmp(__cf_norm_path($start), __cf_norm_path($root)) !== 0) { $path = __cf_find_application($root, $web); } $app = null; if ($path) { require_once $path; $GLOBALS['__cf_application_path'] = $path; $cls = 'Application'; if (!class_exists($cls, false)) { $base = pathinfo($path, PATHINFO_FILENAME); foreach (get_declared_classes() as $c) { if (strcasecmp($c, $base) === 0) { $cls = $c; break; } } } if (class_exists($cls, false)) { $app = new $cls(); $GLOBALS['__cf_application'] = $app; __cf_app_apply_settings($app); } } else { __cf_app_bind_scope($GLOBALS['__cf_app_name'] ?? 'default'); } $GLOBALS['__cf_app_booted'] = true; return $app; }", None);
    w.writeln("function __cf_app_is_falsey($v) { return $v === false || $v === 0 || $v === 0.0 || $v === '0' || (is_string($v) && strcasecmp($v, 'false') === 0) || (is_string($v) && strcasecmp($v, 'no') === 0); }", None);
    w.writeln("function __cf_app_start_flag_path($appRoot, $appName) { $safe = preg_replace('/[^A-Za-z0-9_\\-]+/', '_', (string)$appName); $dir = rtrim((string)$appRoot, \"/\\\\\") . DIRECTORY_SEPARATOR . '.cf2php'; if (!is_dir($dir)) { @mkdir($dir, 0777, true); } return $dir . DIRECTORY_SEPARATOR . 'appstart_' . $safe . '.flag'; }", None);
    w.writeln("function __cf_app_has_started($appRoot, $appName) { if (!empty($GLOBALS['application']['__cf_onApplicationStart'])) return true; $flag = __cf_app_start_flag_path($appRoot, $appName); return is_file($flag); }", None);
    w.writeln("function __cf_app_mark_started($appRoot, $appName) { $GLOBALS['application']['__cf_onApplicationStart'] = true; @file_put_contents(__cf_app_start_flag_path($appRoot, $appName), (string)time()); }", None);
    w.writeln("function __cf_app_include_target($app, $appRoot, $target, $targetPath) { if (!is_file($targetPath)) { if ($app && method_exists($app, 'onMissingTemplate')) { $app->onMissingTemplate($target); return; } throw new \\CfMissingIncludeException('Missing template: ' . $target); } require $targetPath; }", None);
    w.writeln("function __cf_app_run($appRoot, $target) { $target = ltrim(str_replace('\\\\', '/', (string)$target), '/'); $targetPath = rtrim($appRoot, \"/\\\\\") . DIRECTORY_SEPARATOR . str_replace('/', DIRECTORY_SEPARATOR, $target); $startDir = is_file($targetPath) ? dirname($targetPath) : (is_dir(dirname($targetPath)) ? dirname($targetPath) : $appRoot); $GLOBALS['__cf_web_root'] = $GLOBALS['__cf_web_root'] ?? $appRoot; $app = __cf_app_boot($appRoot, $startDir); $appName = (string)($GLOBALS['__cf_app_name'] ?? 'default'); try { if ($app && method_exists($app, 'onApplicationStart') && !__cf_app_has_started($appRoot, $appName)) { $__ok = $app->onApplicationStart(); if (__cf_app_is_falsey($__ok)) return; __cf_app_mark_started($appRoot, $appName); } if ($app && method_exists($app, 'onSessionStart')) { if (session_status() !== \\PHP_SESSION_ACTIVE) session_start(); if (empty($_SESSION['__cf_onSessionStart'])) { $_SESSION['__cf_onSessionStart'] = true; $app->onSessionStart(); } } if ($app && method_exists($app, 'onRequestStart')) { $__r = $app->onRequestStart($target); if (__cf_app_is_falsey($__r)) return; } if ($app && method_exists($app, 'onRequest')) { $app->onRequest($target); } else { __cf_app_include_target($app, $appRoot, $target, $targetPath); } if ($app && method_exists($app, 'onRequestEnd')) { $app->onRequestEnd($target); } } catch (\\Throwable $e) { if ($app && method_exists($app, 'onError')) { $app->onError(__cf_catch_wrap($e), $target); return; } throw $e; } }", None);
    w.dedent();
    w.writeln("}", None);
    w.writeln("if (!isset($GLOBALS['variables']) || !is_array($GLOBALS['variables'])) { $GLOBALS['variables'] = []; }", None);
    w.writeln("$variables = &$GLOBALS['variables'];", None);
    w.writeln("if (!isset($GLOBALS['application']) || !is_array($GLOBALS['application'])) { $GLOBALS['application'] = []; }", None);
    w.writeln("$application = &$GLOBALS['application'];", None);
    w.writeln("if (!isset($GLOBALS['request']) || !is_array($GLOBALS['request'])) { $GLOBALS['request'] = []; }", None);
    w.writeln("$request = &$GLOBALS['request'];", None);
    w.writeln("if (!isset($GLOBALS['__cf_datasources']) || !is_array($GLOBALS['__cf_datasources'])) { $GLOBALS['__cf_datasources'] = []; }", None);
    w.writeln("if (!isset($GLOBALS['__cf_pdo_cache']) || !is_array($GLOBALS['__cf_pdo_cache'])) { $GLOBALS['__cf_pdo_cache'] = []; }", None);
}

fn emit_template_node(node: &TemplateNode, w: &mut PhpWriter, file: &str, diag: &mut DiagnosticCollector) {
    match node {
        TemplateNode::HtmlLiteral { text, loc } => {
            let escaped = text.replace('\\', "\\\\").replace('"', "\\\"").replace('$', "\\$");
            w.writeln(&format!("echo \"{}\";", escaped), Some(loc));
        }
        TemplateNode::CfTag { stmt, .. } => {
            tag_gen::emit_statement(stmt, w, file, diag);
        }
        TemplateNode::ScriptBlock { stmts, .. } => {
            for s in stmts {
                script_gen::emit_statement(s, w, file, diag);
            }
        }
    }
}

#[cfg(test)]
mod pdo_codegen_tests {
    use super::*;
    use crate::diagnostics::DiagnosticCollector;
    use std::process::Command;

    fn gen(src: &str) -> String {
        let mut diag = DiagnosticCollector::new();
        let doc = crate::parser::parse(src, "t.cfm", &mut diag).expect("parse");
        let (php, _) = generate(&doc, "t.cfm", &crate::cli::Options::default(), &mut diag);
        php
    }

    #[test]
    fn cfquery_uses_cf_pdo_with_datasource() {
        let php = gen(
            r#"<cfquery name="q" datasource="mydb">SELECT 1</cfquery>"#,
        );
        assert!(
            php.contains("__cf_pdo(") && php.contains("mydb"),
            "expected __cf_pdo with datasource, got:\n{php}"
        );
        assert!(
            php.contains("__cf_sql_run("),
            "expected __cf_sql_run helper"
        );
    }

    #[test]
    fn cfquery_without_datasource_passes_null() {
        let php = gen(r#"<cfquery name="q">SELECT 1</cfquery>"#);
        assert!(php.contains("__cf_pdo(null)"));
    }

    #[test]
    fn cfquery_emits_timeout_and_cache_opts() {
        let php = gen(
            r#"<cfquery name="q" datasource="demo" timeout="30" cachedwithin="60">SELECT 1 AS n</cfquery>"#,
        );
        assert!(
            php.contains("'timeout'=>") && php.contains("'cachedWithin'=>"),
            "expected cfquery opts for timeout/cache:\n{php}"
        );
        assert!(
            php.contains("function __cf_query_cache_get")
                && php.contains("function __cf_sp_drain_sets"),
            "expected cache + drain helpers in prelude:\n{php}"
        );
    }

    #[test]
    fn transaction_uses_cf_pdo() {
        let php = gen(r#"<cftransaction action="begin"></cftransaction>"#);
        assert!(php.contains("__cf_pdo(null)"));
        assert!(php.contains("$__pdo->beginTransaction()"));
    }

    #[test]
    fn cfstoredproc_emits_structured_descriptors() {
        let php = gen(
            r#"<cfstoredproc procedure="sp_demo" datasource="ds" returncode="yes" result="procMeta">
              <cfprocparam type="in" cfsqltype="cf_sql_integer" value="1">
              <cfprocparam type="out" cfsqltype="cf_sql_varchar" variable="outName" maxlength="50">
              <cfprocresult name="rs" resultset="1" maxrows="10">
            </cfstoredproc>"#,
        );
        assert!(php.contains("__cf_storedproc("), "missing helper call:\n{php}");
        assert!(
            php.contains("'resultset'=>1") && php.contains("'maxrows'=>"),
            "expected structured result descriptor:\n{php}"
        );
        assert!(
            php.contains("'maxlength'=>") && php.contains("'dir'=>'out'"),
            "expected param maxlength/dir:\n{php}"
        );
        assert!(
            php.contains("$procmeta = $__cf_proc['result']"),
            "expected result meta assignment:\n{php}"
        );
    }

    #[test]
    fn php_dsn_runtime_matches_rust() {
        let php = gen("<cfset x = 1>");
        let script = format!(
            r#"{php}
$checks = [
  ['mysql', ['driver'=>'mysql','host'=>'db.local','port'=>'3307','database'=>'app'], 'mysql:host=db.local;port=3307;dbname=app;charset=utf8mb4'],
  ['pgsql', ['type'=>'postgresql','host'=>'127.0.0.1','database'=>'cf'], 'pgsql:host=127.0.0.1;port=5432;dbname=cf'],
  ['sqlsrv', ['driver'=>'mssql','server'=>'sql','database'=>'erp'], 'sqlsrv:Server=sql,1433;Database=erp'],
  ['sqlite', ['driver'=>'sqlite','path'=>'/tmp/a.db'], 'sqlite:/tmp/a.db'],
  ['memory', ['driver'=>'sqlite3','path'=>':memory:'], 'sqlite::memory:'],
  ['override', ['driver'=>'mysql','dsn'=>'pgsql:host=x;dbname=y'], 'pgsql:host=x;dbname=y'],
];
foreach ($checks as [$label, $cfg, $want]) {{
  $got = __cf_dsn($cfg);
  if ($got !== $want) {{ fwrite(STDERR, "$label: got [$got] want [$want]\n"); exit(1); }}
}}
echo "ok\n";
"#
        );
        let dir = std::env::temp_dir().join("cf2php_pdo_dsn_smoke");
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("dsn_smoke.php");
        std::fs::write(&path, script).expect("write smoke");
        let out = Command::new("php")
            .arg(&path)
            .output()
            .expect("php available for DSN smoke");
        assert!(
            out.status.success(),
            "php smoke failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    #[test]
    fn script_storedproc_lowers_params() {
        let php = gen(
            r#"<cfscript>
              storedproc procedure="sp_echo_out" datasource="demo" {
                procparam type="in" cfsqltype="cf_sql_varchar" value="SKU-MUG";
                procparam type="out" cfsqltype="cf_sql_varchar" variable="scriptName";
              }
            </cfscript>"#,
        );
        assert!(
            php.contains("'dir'=>'in'") && php.contains("'dir'=>'out'") && php.contains("scriptname"),
            "expected script proc params in emit:\n{php}"
        );
    }

    #[test]
    fn application_cfc_emits_class_and_boot_helpers() {
        let mut diag = DiagnosticCollector::new();
        let src = r#"
        component {
          this.name = "DemoApp";
          this.datasources = { demo = { driver = "MySQL5", host = "127.0.0.1", database = "test", username = "root", password = "" } };
          this.datasource = "demo";
        }
        "#;
        let doc = crate::parser::parse(src, "Application.cfc", &mut diag).expect("parse");
        let (php, _) = generate(&doc, "Application.cfc", &crate::cli::Options::default(), &mut diag);
        assert!(php.contains("class Application"), "expected Application class:\n{php}");
        assert!(php.contains("$this->datasources"), "expected this.datasources:\n{php}");
        assert!(php.contains("function __cf_app_boot"), "expected __cf_app_boot helper:\n{php}");
        assert!(php.contains("function __cf_app_run"), "expected __cf_app_run helper:\n{php}");
    }

    #[test]
    fn template_calls_app_boot() {
        let php = gen("<cfset x = 1>");
        assert!(
            php.contains("__cf_app_boot("),
            "templates should boot Application.cfc settings:\n{php}"
        );
    }

    #[test]
    fn get_application_settings_maps() {
        let php = gen("<cfset s = getApplicationSettings()>");
        assert!(
            php.contains("__cf_get_application_settings()"),
            "expected getApplicationSettings mapping:\n{php}"
        );
    }

    #[test]
    fn cfapplication_uses_shared_configure() {
        let php = gen(r#"<cfapplication name="TagApp" sessionmanagement="true">"#);
        assert!(
            php.contains("__cf_application_configure(") && php.contains("'name'=>'TagApp'"),
            "expected cfapplication → __cf_application_configure:\n{php}"
        );
    }

    #[test]
    fn application_cfc_emits_lifecycle_methods() {
        let mut diag = DiagnosticCollector::new();
        let src = r#"
        component {
          this.name = "Life";
          function onApplicationStart() { return true; }
          function onRequestStart(target) { return true; }
          function onRequest(target) { include template=target; }
          function onRequestEnd(target) { }
          function onError(exception, eventName) { }
          function onMissingTemplate(target) { }
        }
        "#;
        let doc = crate::parser::parse(src, "Application.cfc", &mut diag).expect("parse");
        let (php, _) = generate(&doc, "Application.cfc", &crate::cli::Options::default(), &mut diag);
        for m in [
            "onApplicationStart",
            "onRequestStart",
            "onRequest",
            "onRequestEnd",
            "onError",
            "onMissingTemplate",
        ] {
            assert!(
                php.contains(&format!("function {m}")),
                "expected lifecycle method {m}:\n{php}"
            );
        }
        assert!(
            php.contains("function __cf_app_run")
                && php.contains("__cf_app_has_started")
                && php.contains("onMissingTemplate"),
            "expected lifecycle runtime helpers:\n{php}"
        );
    }

    #[test]
    fn application_lifecycle_php_smoke() {
        if std::process::Command::new("php")
            .arg("-v")
            .output()
            .map(|o| !o.status.success())
            .unwrap_or(true)
        {
            eprintln!("skip: php not available");
            return;
        }
        let app_root = std::env::temp_dir().join(format!(
            "cf2php_lifecycle_smoke_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&app_root);
        std::fs::create_dir_all(&app_root).expect("tmpdir");
        let app_php = app_root.join("Application.php");
        // Minimal hand-written Application + runtime from a transpiled stub.
        let mut diag = DiagnosticCollector::new();
        let src = r#"
        component {
          this.name = "SmokeLife";
          function onApplicationStart() { application.booted = true; return true; }
          function onRequestStart(target) {
            if (findNoCase("abort.", target)) { writeOutput("aborted"); return false; }
            return true;
          }
          function onRequestEnd(target) { writeOutput("|end"); }
          function onError(exception, eventName) { writeOutput("err:" & exception.message); }
          function onMissingTemplate(target) { writeOutput("missing:" & target); }
        }
        "#;
        let doc = crate::parser::parse(src, "Application.cfc", &mut diag).expect("parse");
        let (php, _) = generate(&doc, "Application.cfc", &crate::cli::Options::default(), &mut diag);
        std::fs::write(&app_php, &php).expect("write Application.php");
        std::fs::write(
            app_root.join("ok.php"),
            "<?php echo 'ok';\n",
        )
        .unwrap();
        std::fs::write(
            app_root.join("boom.php"),
            "<?php throw new RuntimeException('boom');\n",
        )
        .unwrap();
        let launcher = app_root.join("run.php");
        let root = app_root.display().to_string().replace('\\', "\\\\").replace('\'', "\\'");
        std::fs::write(
            &launcher,
            format!(
                r#"<?php
$GLOBALS['__cf_app_root'] = '{root}';
require '{root}/Application.php';
ob_start();
__cf_app_run('{root}', 'ok.php');
$a = ob_get_clean();
ob_start();
__cf_app_run('{root}', 'abort.php');
$b = ob_get_clean();
ob_start();
__cf_app_run('{root}', 'boom.php');
$c = ob_get_clean();
ob_start();
__cf_app_run('{root}', 'nope.php');
$d = ob_get_clean();
echo "A=$a\nB=$b\nC=$c\nD=$d\n";
if (strpos($a, 'ok') === false || strpos($a, '|end') === false) {{ fwrite(STDERR, "ok path failed: $a\n"); exit(1); }}
if (strpos($b, 'aborted') === false || strpos($b, '|end') !== false) {{ fwrite(STDERR, "abort path failed: $b\n"); exit(1); }}
if (strpos($c, 'err:boom') === false) {{ fwrite(STDERR, "error path failed: $c\n"); exit(1); }}
if (strpos($d, 'missing:nope.php') === false) {{ fwrite(STDERR, "missing path failed: $d\n"); exit(1); }}
echo "lifecycle smoke ok\n";
"#
            ),
        )
        .unwrap();
        let out = std::process::Command::new("php")
            .arg(&launcher)
            .output()
            .expect("run php");
        assert!(
            out.status.success(),
            "lifecycle php smoke failed: {}\n{}",
            String::from_utf8_lossy(&out.stderr),
            String::from_utf8_lossy(&out.stdout)
        );
    }
}
