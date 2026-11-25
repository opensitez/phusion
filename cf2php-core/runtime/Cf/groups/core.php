<?php
/**
 * Cf runtime group: core
 * Keepable PHP helpers for converted apps (not CF-looking shims).
 */
namespace Cf;

/** Scalar / collection coercions and CF-style comparisons. */
final class Value
{
    public static function toArray($a)
    {
        if ($a instanceof \ArrayObject) {
            return $a->getArrayCopy();
        }
        if (\is_array($a)) {
            return $a;
        }
        if ($a instanceof \Traversable) {
            return \iterator_to_array($a);
        }
        return $a;
    }

    /** Case-insensitive map lookup (first matching key wins). */
    public static function mapGet($m, $keys, $default = null)
    {
        $m = self::toArray($m);
        if (!\is_array($m)) {
            return $default;
        }
        foreach ((array) $keys as $k) {
            foreach ($m as $ck => $cv) {
                if (\is_string($ck) && \strcasecmp($ck, (string) $k) === 0) {
                    return $cv;
                }
            }
        }
        return $default;
    }

    public static function string($v): string
    {
        if (\is_bool($v)) {
            return $v ? 'true' : 'false';
        }
        if ($v === null) {
            return '';
        }
        if (\is_object($v) && \method_exists($v, '__toString')) {
            return (string) $v;
        }
        return \strval($v);
    }

    public static function equals($a, $b): bool
    {
        if (\is_string($a) && \is_string($b)) {
            return \strcasecmp($a, $b) === 0;
        }
        return $a == $b;
    }

    public static function notEquals($a, $b): bool
    {
        return !self::equals($a, $b);
    }

    /** Strict CF boolean (used in conditions); rejects structs/arrays. */
    public static function asBool($v): bool
    {
        if (\is_array($v) || $v instanceof \ArrayObject || $v instanceof \stdClass) {
            throw new ExpressionException('Complex object types cannot be converted to a boolean');
        }
        if (\is_bool($v)) {
            return $v;
        }
        if ($v === null) {
            return false;
        }
        if (\is_int($v) || \is_float($v)) {
            return ((float) $v) != 0.0;
        }
        if (\is_string($v)) {
            if ($v === '') {
                throw new ExpressionException('Empty string cannot be converted to a boolean');
            }
            $l = \strtolower(\trim($v));
            if ($l === 'false' || $l === 'no') {
                return false;
            }
            if ($l === 'true' || $l === 'yes') {
                return true;
            }
            if (\is_numeric($v)) {
                return ((float) $v) != 0.0;
            }
            return true;
        }
        return (bool) $v;
    }

    /** Permissive flag coercion ("yes"/"no"/"0"). */
    public static function toBool($v): bool
    {
        if (\is_bool($v)) {
            return $v;
        }
        if (\is_numeric($v)) {
            return ((float) $v) != 0.0;
        }
        if (\is_string($v)) {
            $l = \strtolower(\trim($v));
            if (\in_array($l, ['false', 'no', '0', ''], true)) {
                return false;
            }
            if (\in_array($l, ['true', 'yes', '1'], true)) {
                return true;
            }
        }
        return (bool) $v;
    }

    public static function number($v)
    {
        if (\is_int($v) || \is_float($v)) {
            return $v + 0;
        }
        if (\is_bool($v)) {
            return $v ? 1 : 0;
        }
        if (\is_string($v) && \is_numeric(\trim($v))) {
            return 0 + \trim($v);
        }
        throw new ExpressionException('value is not numeric');
    }
}

if (!\class_exists(__NAMESPACE__ . '\\Exception', false)) {
    class Exception extends \RuntimeException
    {
        public $cfType;
        public $cfMessage;
        public $cfDetail;
        public $cfErrorCode;
        public $cfExtendedInfo;

        public function __construct($type, $message = '', $detail = '', $errorCode = '', $extendedInfo = '')
        {
            $this->cfType = (string) $type;
            $this->cfMessage = (string) $message;
            $this->cfDetail = (string) $detail;
            $this->cfErrorCode = (string) $errorCode;
            $this->cfExtendedInfo = (string) $extendedInfo;
            parent::__construct($this->cfMessage !== '' ? $this->cfMessage : $this->cfType);
        }

        public static function isType(\Throwable $e, string $type): bool
        {
            $t = $e instanceof self ? $e->cfType : \get_class($e);
            return \strcasecmp($t, $type) === 0
                || \strncasecmp($t, $type . '.', \strlen($type) + 1) === 0;
        }

        /** Normalize any throwable to a CF-like catch struct. */
        public static function info(\Throwable $e): array
        {
            if ($e instanceof self) {
                return [
                    'message' => $e->cfMessage,
                    'detail' => $e->cfDetail,
                    'type' => $e->cfType,
                    'errorcode' => $e->cfErrorCode,
                    'extendedinfo' => $e->cfExtendedInfo,
                ];
            }
            return [
                'message' => $e->getMessage(),
                'detail' => '',
                'type' => \get_class($e),
                'errorcode' => '',
                'extendedinfo' => '',
            ];
        }
    }
}
if (!\class_exists(__NAMESPACE__ . '\\ApplicationException', false)) {
    class ApplicationException extends Exception
    {
        public function __construct($m = '', $d = '')
        {
            parent::__construct('Application', $m, $d);
        }
    }
}
if (!\class_exists(__NAMESPACE__ . '\\DatabaseException', false)) {
    class DatabaseException extends Exception
    {
        public function __construct($m = '', $d = '')
        {
            parent::__construct('Database', $m, $d);
        }
    }
}
if (!\class_exists(__NAMESPACE__ . '\\ExpressionException', false)) {
    class ExpressionException extends Exception
    {
        public function __construct($m = '', $d = '')
        {
            parent::__construct('Expression', $m, $d);
        }
    }
}
if (!\class_exists(__NAMESPACE__ . '\\MissingIncludeException', false)) {
    class MissingIncludeException extends Exception
    {
        public function __construct($m = '', $d = '')
        {
            parent::__construct('MissingInclude', $m, $d);
        }
    }
}

function list_items($list, $delims = ',')
{
    if ($list === null || $list === '') {
        return [];
    }
    $delims = (string) $delims;
    if ($delims === '') {
        $delims = ',';
    }
    $chars = \preg_split('//u', $delims, -1, PREG_SPLIT_NO_EMPTY);
    if (\count($chars) <= 1) {
        $parts = \explode($delims, (string) $list);
    } else {
        $class = '';
        foreach ($chars as $c) {
            $class .= \preg_quote($c, '/');
        }
        $parts = \preg_split('/[' . $class . ']/', (string) $list);
    }
    return \array_values(\array_filter($parts, function ($p) {
        return $p !== '';
    }));
}

function number_format($n, $mask = '0.00')
{
    $mask = (string) $mask;
    if (\preg_match('/\.(0+|9+)/', $mask, $m)) {
        return \number_format((float) $n, \strlen($m[1]), '.', '');
    }
    return \number_format((float) $n, 0, '.', '');
}

function precision_evaluate($expr)
{
    $expr = \trim((string) $expr);
    if ($expr === '' || !\preg_match('/^[0-9.+\-*\/()\s]+$/', $expr)) {
        throw new ExpressionException('Invalid precisionEvaluate expression');
    }
    $r = 0 + eval('return (' . $expr . ');');
    return 0 + \round($r, 12);
}

function is_valid($type, $value)
{
    $type = \strtolower((string) $type);
    $value = (string) $value;
    switch ($type) {
        case 'email':
            return filter_var($value, FILTER_VALIDATE_EMAIL) !== false;
        case 'integer':
        case 'int':
            return (bool) \preg_match('/^[+-]?\d+$/', $value);
        case 'url':
            return filter_var($value, FILTER_VALIDATE_URL) !== false;
        case 'uuid':
            return (bool) \preg_match('/^[0-9A-Fa-f]{8}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{12}$/', $value);
        default:
            return false;
    }
}

function write_output($v)
{
    echo Value::string($v);
    return '';
}

function find($sub, $str, $start = 1)
{
    $p = \strpos((string) $str, (string) $sub, \max(0, ((int) $start) - 1));
    return ($p === false) ? 0 : $p + 1;
}
function find_nocase($sub, $str, $start = 1)
{
    $p = \stripos((string) $str, (string) $sub, \max(0, ((int) $start) - 1));
    return ($p === false) ? 0 : $p + 1;
}
function find_oneof($set, $str, $start = 1)
{
    $str = (string) $str;
    $set = (string) $set;
    $from = \max(0, ((int) $start) - 1);
    $len = \strlen($str);
    for ($i = $from; $i < $len; $i++) {
        if (\strpos($set, $str[$i]) !== false) {
            return $i + 1;
        }
    }
    return 0;
}
function replace($str, $sub, $repl, $scope = 'all')
{
    if (\strtolower((string) $scope) === 'one') {
        $p = \strpos((string) $str, (string) $sub);
        if ($p === false) {
            return (string) $str;
        }
        return substr_replace((string) $str, (string) $repl, $p, \strlen((string) $sub));
    }
    return \str_replace((string) $sub, (string) $repl, (string) $str);
}
function replace_nocase($str, $sub, $repl, $scope = 'all')
{
    if (\strtolower((string) $scope) === 'one') {
        $p = \stripos((string) $str, (string) $sub);
        if ($p === false) {
            return (string) $str;
        }
        return substr_replace((string) $str, (string) $repl, $p, \strlen((string) $sub));
    }
    return str_ireplace((string) $sub, (string) $repl, (string) $str);
}
function replace_list($str, $list1, $list2, $delim = ',')
{
    $a = list_items($list1, $delim);
    $b = list_items($list2, $delim);
    $n = \min(\count($a), \count($b));
    for ($i = 0; $i < $n; $i++) {
        $str = \str_replace($a[$i], $b[$i], (string) $str);
    }
    return (string) $str;
}
function refind($pat, $str, $start = 1, $nocase = false)
{
    $flags = ($nocase ? 'i' : '') . 'u';
    $offset = \max(0, ((int) $start) - 1);
    if (!\preg_match('/' . \str_replace('/', '\/', (string) $pat) . '/' . $flags, (string) $str, $m, PREG_OFFSET_CAPTURE, $offset)) {
        return 0;
    }
    return $m[0][1] + 1;
}
function rereplace($str, $pat, $repl, $scope = 'all', $nocase = false)
{
    $flags = ($nocase ? 'i' : '') . 'u';
    $limit = (\strtolower((string) $scope) === 'one') ? 1 : -1;
    return \preg_replace('/' . \str_replace('/', '\/', (string) $pat) . '/' . $flags, (string) $repl, (string) $str, $limit);
}
function rematch($pat, $str, $nocase = false)
{
    $flags = ($nocase ? 'i' : '') . 'u';
    if (!preg_match_all('/' . \str_replace('/', '\/', (string) $pat) . '/' . $flags, (string) $str, $m)) {
        return [];
    }
    return \array_values($m[0]);
}
function span_excluding($str, $set)
{
    $str = (string) $str;
    $set = (string) $set;
    $out = '';
    for ($i = 0, $n = \strlen($str); $i < $n; $i++) {
        if (\strpos($set, $str[$i]) !== false) {
            break;
        }
        $out .= $str[$i];
    }
    return $out;
}
function span_including($str, $set)
{
    $str = (string) $str;
    $set = (string) $set;
    $out = '';
    for ($i = 0, $n = \strlen($str); $i < $n; $i++) {
        if (\strpos($set, $str[$i]) === false) {
            break;
        }
        $out .= $str[$i];
    }
    return $out;
}
function list_contains($list, $substr, $delim = ',')
{
    $parts = list_items($list, $delim);
    foreach ($parts as $i => $p) {
        if (\strpos((string) $p, (string) $substr) !== false) {
            return $i + 1;
        }
    }
    return 0;
}
function list_find($list, $item, $delim = ',', $nocase = false)
{
    $parts = list_items($list, $delim);
    foreach ($parts as $i => $p) {
        if ($nocase ? \strcasecmp((string) $p, (string) $item) === 0 : (string) $p === (string) $item) {
            return $i + 1;
        }
    }
    return 0;
}
function list_prepend($list, $item, $delim = ',')
{
    $list = (string) $list;
    return ($list === '') ? (string) $item : ((string) $item . (string) $delim . $list);
}
function list_set_at($list, $pos, $value, $delim = ',')
{
    $a = list_items($list, $delim);
    $i = ((int) $pos) - 1;
    if ($i < 0 || $i >= \count($a)) {
        throw new ExpressionException('Invalid list index');
    }
    $a[$i] = $value;
    return \implode((string) $delim, $a);
}
function list_qualify($list, $qual, $delim = ',')
{
    $a = list_items($list, $delim);
    foreach ($a as &$p) {
        $p = (string) $qual . $p . (string) $qual;
    }
    return \implode((string) $delim, $a);
}
function list_sort($list, $sort = 'text', $order = 'asc', $delim = ',')
{
    $a = list_items($list, $delim);
    $sort = \strtolower((string) $sort);
    $desc = \strtolower((string) $order) === 'desc';
    if ($sort === 'numeric') {
        \usort($a, function ($x, $y) {
            return ((float) $x <=> (float) $y);
        });
    } elseif ($sort === 'textnocase') {
        \usort($a, function ($x, $y) {
            return \strcasecmp((string) $x, (string) $y);
        });
    } else {
        \usort($a, function ($x, $y) {
            return \strcmp((string) $x, (string) $y);
        });
    }
    if ($desc) {
        $a = array_reverse($a);
    }
    return \implode((string) $delim, $a);
}
function tx_isolation($pdo, $level)
{
    $level = \strtolower(\str_replace([' ', '-'], ['_', '_'], (string) $level));
    try {
        if ($level === 'read_uncommitted') {
            $pdo->exec('SET TRANSACTION ISOLATION LEVEL READ UNCOMMITTED');
        } elseif ($level === 'read_committed') {
            $pdo->exec('SET TRANSACTION ISOLATION LEVEL READ COMMITTED');
        } elseif ($level === 'repeatable_read') {
            $pdo->exec('SET TRANSACTION ISOLATION LEVEL REPEATABLE READ');
        } elseif ($level === 'serializable') {
            $pdo->exec('SET TRANSACTION ISOLATION LEVEL SERIALIZABLE');
        }
    } catch (\Throwable $e) { /* driver may not support */
    }
}
function form_insert($pdo, $table, $formFields = null)
{
    $src = $_POST;
    if (isset($GLOBALS['form']) && (\is_array($GLOBALS['form']) || $GLOBALS['form'] instanceof \ArrayObject)) {
        foreach ($GLOBALS['form'] as $k => $v) {
            $src[$k] = $v;
        }
    }
    $fields = $formFields ? list_items($formFields) : \array_keys($src);
    $cols = [];
    $vals = [];
    $ph = [];
    foreach ($fields as $f) {
        $f = \trim((string) $f);
        if ($f === '' || !\array_key_exists($f, $src) && !\array_key_exists(\strtolower($f), $src)) {
            continue;
        }
        $cols[] = $f;
        $ph[] = '?';
        $vals[] = $src[$f] ?? $src[\strtolower($f)] ?? null;
    }
    if (!$cols) {
        throw new DatabaseException('cfinsert: no form fields');
    }
    $sql = 'INSERT INTO ' . $table . ' (' . \implode(',', $cols) . ') VALUES (' . \implode(',', $ph) . ')';
    $stmt = $pdo->prepare($sql);
    $stmt->execute($vals);
    return true;
}
function form_update($pdo, $table, $formFields = null)
{
    $src = $_POST;
    if (isset($GLOBALS['form']) && (\is_array($GLOBALS['form']) || $GLOBALS['form'] instanceof \ArrayObject)) {
        foreach ($GLOBALS['form'] as $k => $v) {
            $src[$k] = $v;
        }
    }
    $fields = $formFields ? list_items($formFields) : \array_keys($src);
    if (\count($fields) < 2) {
        throw new DatabaseException('cfupdate: need key + fields');
    }
    $key = \trim((string) $fields[0]);
    $sets = [];
    $vals = [];
    for ($i = 1; $i < \count($fields); $i++) {
        $f = \trim((string) $fields[$i]);
        if ($f === '') {
            continue;
        }
        $sets[] = $f . ' = ?';
        $vals[] = $src[$f] ?? $src[\strtolower($f)] ?? null;
    }
    $vals[] = $src[$key] ?? $src[\strtolower($key)] ?? null;
    $sql = 'UPDATE ' . $table . ' SET ' . \implode(', ', $sets) . ' WHERE ' . $key . ' = ?';
    $stmt = $pdo->prepare($sql);
    $stmt->execute($vals);
    return true;
}

// Compat wrappers for other runtime groups still calling function form.
function as_array($a)
{
    return Value::toArray($a);
}
function map_get($m, $keys, $default = null)
{
    return Value::mapGet($m, $keys, $default);
}
function to_bool($v)
{
    return Value::toBool($v);
}
function as_bool($v)
{
    return Value::asBool($v);
}
function as_numeric($v)
{
    return Value::number($v);
}
function as_string($v)
{
    return Value::string($v);
}
function equals($a, $b)
{
    return Value::equals($a, $b);
}
function not_equals($a, $b)
{
    return Value::notEquals($a, $b);
}
function catch_match($e, $type)
{
    return Exception::isType($e, $type);
}
function catch_wrap($e)
{
    return Exception::info($e);
}
function for_in($c)
{
    if ($c instanceof \ArrayObject) {
        $a = $c->getArrayCopy();
        return \array_is_list($a) ? $a : \array_keys($a);
    }
    if (\is_array($c) && !\array_is_list($c)) {
        return \array_keys($c);
    }
    return $c;
}
