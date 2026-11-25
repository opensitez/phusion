pub mod expr_gen;
pub mod fn_map;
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
    w.writeln("function __cf_as_array($a) { return $a instanceof \\ArrayObject ? $a->getArrayCopy() : $a; }", None);
    w.writeln("function __cf_is_list($a) { $a = __cf_as_array($a); return is_array($a) && array_is_list($a); }", None);
    w.writeln("function __cf_idx($a, $i) { if (__cf_is_list($a) && (is_int($i) || is_float($i) || (is_string($i) && preg_match('/^[+-]?\\d+$/', trim($i))))) { $n = (int)$i; if ($n < 1) throw new CfExpressionException('Array index less than 1 is not valid'); return $n - 1; } if (is_string($i)) return strtolower($i); return $i; }", None);
    w.writeln("function __cf_aget($a, $i) { $k = __cf_idx($a, $i); if (__cf_is_list($a)) { $arr = __cf_as_array($a); if (!array_key_exists($k, $arr)) throw new CfExpressionException('Array index out of range'); return $a instanceof \\ArrayObject ? $a[$k] : $arr[$k]; } if ($a instanceof \\ArrayObject || is_array($a)) return $a[$k] ?? null; return $a[$k]; }", None);
    w.writeln("function __cf_str($v) { if (is_bool($v)) return $v ? 'true' : 'false'; if ($v === null) return ''; if (is_object($v) && method_exists($v, '__toString')) return (string)$v; return strval($v); }", None);
    w.writeln("function __cf_eq($a, $b) { if (is_string($a) && is_string($b)) return strcasecmp($a, $b) === 0; return $a == $b; }", None);
    w.writeln("function __cf_neq($a, $b) { return !__cf_eq($a, $b); }", None);
    w.writeln("function __cf_bool($v) { if (is_array($v) || $v instanceof \\ArrayObject || $v instanceof \\stdClass) { throw new \\CfExpressionException('Complex object types cannot be converted to a boolean'); } if (is_bool($v)) return $v; if ($v === null) return false; if (is_int($v) || is_float($v)) return ((float)$v) != 0.0; if (is_string($v)) { if ($v === '') { throw new \\CfExpressionException('Empty string cannot be converted to a boolean'); } $l = strtolower(trim($v)); if ($l === 'false' || $l === 'no') return false; if ($l === 'true' || $l === 'yes') return true; if (is_numeric($v)) return ((float)$v) != 0.0; return true; } return (bool)$v; }", None);
    w.writeln("function __cf_list_items($list, $delims = ',') { if ($list === null || $list === '') return []; $delims = (string)$delims; if ($delims === '') $delims = ','; $chars = preg_split('//u', $delims, -1, PREG_SPLIT_NO_EMPTY); if (count($chars) <= 1) { $parts = explode($delims, (string)$list); } else { $class = ''; foreach ($chars as $c) { $class .= preg_quote($c, '/'); } $parts = preg_split('/[' . $class . ']/', (string)$list); } return array_values(array_filter($parts, function($p) { return $p !== ''; })); }", None);
    w.writeln("function __cf_for_in($c) { if ($c instanceof \\ArrayObject) { $a = $c->getArrayCopy(); return array_is_list($a) ? $a : array_keys($a); } if (is_array($c) && !array_is_list($c)) return array_keys($c); return $c; }", None);
    w.writeln("function __cf_dt($d) { if ($d instanceof \\DateTimeInterface) return \\DateTime::createFromInterface($d); return new \\DateTime($d); }", None);
    w.writeln("function __cf_struct_delete(&$s, $k) { $k = is_string($k) ? strtolower($k) : $k; foreach ($s as $sk => $_) { if (is_string($sk) && strcasecmp($sk, (string)$k) === 0) { $k = $sk; break; } } if (!array_key_exists($k, $s)) return false; unset($s[$k]); return true; }", None);
    w.writeln("function __cf_date_add($unit, $n, $date) { $d = __cf_dt($date); $u = strtolower($unit); if ($u === 'm' || $u === 'm' || $u === 'month' || $u === 'months') { $day = (int)$d->format('d'); $d->modify('first day of this month')->modify((int)$n . ' month'); $last = (int)$d->format('t'); $d->setDate((int)$d->format('Y'), (int)$d->format('m'), min($day, $last)); return $d; } $map = ['yyyy'=>'year','yy'=>'year','y'=>'year','q'=>'month','d'=>'day','w'=>'week','h'=>'hour','n'=>'minute','s'=>'second']; $part = $map[$u] ?? $u; if ($u === 'q' || $u === 'quarter') { $n = ((int)$n) * 3; $part = 'month'; } $d->modify(((int)$n) . ' ' . $part); return $d; }", None);
    w.writeln("function __cf_date_diff($unit, $d1, $d2) { $a = __cf_dt($d1); $b = __cf_dt($d2); $diff = $a->diff($b); $sign = ($diff->invert ? -1 : 1); $u = strtolower($unit); if ($u === 'd' || $u === 'd' || $u === 'day' || $u === 'days') return $sign * (int)$diff->days; if ($u === 'yyyy' || $u === 'yy' || $u === 'y') return $sign * (int)$diff->y; if ($u === 'm' || $u === 'month') return $sign * ((int)$diff->y * 12 + (int)$diff->m); if ($u === 'h' || $u === 'hour') return $sign * ((int)$diff->days * 24 + (int)$diff->h); if ($u === 'n' || $u === 'minute') return $sign * (((int)$diff->days * 24 + (int)$diff->h) * 60 + (int)$diff->i); if ($u === 's' || $u === 'second') return $sign * ((((int)$diff->days * 24 + (int)$diff->h) * 60 + (int)$diff->i) * 60 + (int)$diff->s); return $sign * (int)$diff->days; }", None);
    w.writeln("function __cf_date_format($date, $mask = 'dd-mmm-yy') { $d = __cf_dt($date); $m = $mask; $map = ['yyyy'=>'Y','yy'=>'y','mm'=>'m','dd'=>'d','HH'=>'H','hh'=>'h','nn'=>'i','ss'=>'s','mmm'=>'M']; $php = ''; $i = 0; $ml = strlen($m); while ($i < $ml) { $matched = false; foreach ($map as $cf => $phpTok) { $len = strlen($cf); if (substr($m, $i, $len) === $cf) { $php .= $phpTok; $i += $len; $matched = true; break; } } if (!$matched) { $php .= '\\\\' . $m[$i]; $i++; } } return $d->format($php); }", None);
    w.writeln("if (!class_exists('CfException', false)) { class CfException extends \\RuntimeException { public $cfType; public $cfMessage; public $cfDetail; public $cfErrorCode; public $cfExtendedInfo; public function __construct($type, $message = '', $detail = '', $errorCode = '', $extendedInfo = '') { $this->cfType = (string)$type; $this->cfMessage = (string)$message; $this->cfDetail = (string)$detail; $this->cfErrorCode = (string)$errorCode; $this->cfExtendedInfo = (string)$extendedInfo; parent::__construct($this->cfMessage !== '' ? $this->cfMessage : $this->cfType); } } }", None);
    w.writeln("if (!class_exists('CfApplicationException', false)) { class CfApplicationException extends CfException { public function __construct($m = '', $d = '') { parent::__construct('Application', $m, $d); } } }", None);
    w.writeln("if (!class_exists('CfDatabaseException', false)) { class CfDatabaseException extends CfException { public function __construct($m = '', $d = '') { parent::__construct('Database', $m, $d); } } }", None);
    w.writeln("if (!class_exists('CfExpressionException', false)) { class CfExpressionException extends CfException { public function __construct($m = '', $d = '') { parent::__construct('Expression', $m, $d); } } }", None);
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
    w.writeln("function __cf_array_delete($arr, $val, $nocase = false) { $data = __cf_as_array($arr); foreach ($data as $i => $v) { $match = $nocase ? (strcasecmp((string)$v,(string)$val)===0) : ($v == $val); if ($match) { if ($arr instanceof \\ArrayObject) { $data = __cf_as_array($arr); array_splice($data, $i, 1); $arr->exchangeArray(array_values($data)); } else { array_splice($arr, $i, 1); } return true; } } return false; }", None);
    w.writeln("function __cf_array_resize($arr, $size) { $size = (int)$size; if ($arr instanceof \\ArrayObject) { $data = __cf_as_array($arr); if ($size < count($data)) { $data = array_slice($data, 0, $size); } else { while (count($data) < $size) { $data[] = null; } } $arr->exchangeArray($data); } else { $n = count($arr); if ($size < $n) { array_splice($arr, $size); } else { while (count($arr) < $size) { $arr[] = null; } } } return true; }", None);
    w.writeln("function __cf_array_set($arr, $from, $to, $val) { $from = (int)$from; $to = (int)$to; for ($i = $from; $i <= $to; $i++) { $arr[$i - 1] = $val; } return true; }", None);
    w.writeln("function __cf_array_swap($arr, $i, $j) { $i=((int)$i)-1; $j=((int)$j)-1; $t=$arr[$i]; $arr[$i]=$arr[$j]; $arr[$j]=$t; return true; }", None);
    w.writeln("function __cf_array_each($arr, $cb) { $i = 1; $n = (new \\ReflectionFunction($cb))->getNumberOfParameters(); foreach ($arr as $v) { if ($n >= 3) { $cb($v, $i, $arr); } elseif ($n === 2) { $cb($v, $i); } else { $cb($v); } $i++; } return true; }", None);
    w.writeln("function __cf_array_contains_nocase($arr, $val) { foreach ($arr as $v) { if (strcasecmp((string)$v, (string)$val) === 0) return true; } return false; }", None);
    w.dedent();
    w.writeln("}", None);
    w.writeln("if (!isset($GLOBALS['variables']) || !is_array($GLOBALS['variables'])) { $GLOBALS['variables'] = []; }", None);
    w.writeln("$variables = &$GLOBALS['variables'];", None);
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
