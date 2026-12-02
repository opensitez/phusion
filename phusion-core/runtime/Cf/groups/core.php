<?php
/**
 * Cf runtime group: core
 * Keepable PHP helpers for converted apps (not CF-looking shims).
 */
namespace Cf;

/** Shared CF collection storage with native PHP keys and values. */
class ArrayValue implements \ArrayAccess, \IteratorAggregate, \Countable, \JsonSerializable
{
    public function __construct(private array $items = [], private bool $propertyAccess = false) {}

    public function getArrayCopy(): array
    {
        return $this->items;
    }

    public function exchangeArray(array $items): array
    {
        $previous = $this->items;
        $this->items = $items;
        return $previous;
    }

    public function append(mixed $value): void
    {
        $this->items[] = $value;
    }

    public function offsetExists(mixed $key): bool
    {
        return $key !== null && \array_key_exists($key, $this->items);
    }

    public function &offsetGet(mixed $key): mixed
    {
        if ($key !== null && \array_key_exists($key, $this->items)) {
            return $this->items[$key];
        }
        $missing = null;
        return $missing;
    }

    public function offsetSet(mixed $key, mixed $value): void
    {
        if ($key === null) {
            $this->append($value);
        } else {
            $this->items[$key] = $value;
        }
    }

    public function offsetUnset(mixed $key): void
    {
        unset($this->items[$key]);
    }

    public function getIterator(): \Iterator
    {
        return new \ArrayIterator($this->items);
    }

    public function count(): int
    {
        return \count($this->items);
    }

    public function jsonSerialize(): array
    {
        return $this->items;
    }

    public function &__get(string $name): mixed
    {
        if ($this->propertyAccess) {
            return $this->offsetGet($name);
        }
        $missing = null;
        return $missing;
    }

    public function __set(string $name, mixed $value): void
    {
        if ($this->propertyAccess) {
            $this->offsetSet($name, $value);
        }
    }

    public function __isset(string $name): bool
    {
        return $this->propertyAccess && $this->offsetExists($name) && $this->offsetGet($name) !== null;
    }

    public function __unset(string $name): void
    {
        if ($this->propertyAccess) {
            $this->offsetUnset($name);
        }
    }
}

/** Recover the CF filename stem from a generated PHP class name. */
function logical_component_class(string $class): string
{
    $last = \strrpos($class, '\\');
    $leafOffset = $last === false ? 0 : $last + 1;
    if (\strncasecmp(\substr($class, $leafOffset), 'Cf_', 3) === 0) {
        return \substr($class, 0, $leafOffset) . \substr($class, $leafOffset + 3);
    }
    return $class;
}

/** Scalar / collection coercions and CF-style comparisons. */
final class Value
{
    public static function toArray($a)
    {
        if ($a instanceof Struct) {
            return $a->getArrayCopy();
        }
        if ($a instanceof ArrayValue) {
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
        if ($v instanceof \DateTimeInterface) {
            return "{ts '" . $v->format('Y-m-d H:i:s') . "'}";
        }
        if (\is_object($v) && \method_exists($v, '__toString')) {
            return (string) $v;
        }
        return \strval($v);
    }

    public static function equals($a, $b): bool
    {
        return self::compare($a, $b) === 0;
    }

    public static function compare($a, $b): int
    {
        if ($a instanceof QueryColumn) {
            $a = $a->currentValue();
        }
        if ($b instanceof QueryColumn) {
            $b = $b->currentValue();
        }
        $aNumber = self::comparisonNumber($a);
        $bNumber = self::comparisonNumber($b);
        if ($aNumber !== null && $bNumber !== null) {
            return $aNumber <=> $bNumber;
        }
        if ((\is_scalar($a) || $a === null) && (\is_scalar($b) || $b === null)) {
            $left = $aNumber ?? self::string($a);
            $right = $bNumber ?? self::string($b);
            return \strcasecmp((string) $left, (string) $right);
        }
        return $a <=> $b;
    }

    private static function comparisonNumber($value): int|float|null
    {
        if (\is_numeric($value)) {
            return $value + 0;
        }
        if (\is_bool($value)) {
            return (int) $value;
        }
        if (\is_string($value)) {
            return match (\strtolower(\trim($value))) {
                'true', 'yes' => 1,
                'false', 'no' => 0,
                default => null,
            };
        }
        return null;
    }

    public static function contains($text, $substring): bool
    {
        return \stripos(self::string($text), self::string($substring)) !== false;
    }

    public static function switchListMatches($subject, $case, $delimiters): bool
    {
        $subject = self::string($subject);
        $case = self::string($case);
        if ($case === '') {
            return $subject === '';
        }
        foreach (list_items($case, self::string($delimiters)) as $entry) {
            if (\strcasecmp($subject, $entry) === 0) {
                return true;
            }
        }
        return false;
    }

    public static function notEquals($a, $b): bool
    {
        return !self::equals($a, $b);
    }

    /** Strict CF boolean (used in conditions); rejects structs/arrays. */
    public static function asBool($v): bool
    {
        if ($v instanceof QueryColumn) {
            return self::asBool($v->currentValue());
        }
        if (\is_array($v) || \is_object($v)) {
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
            throw new ExpressionException('String cannot be converted to a boolean: ' . $v);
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

    /** Strict boolean for typed CF arguments — rejects unrecognized text. */
    public static function requireBool($v): bool
    {
        if (\is_bool($v)) {
            return $v;
        }
        if (\is_int($v) || \is_float($v)) {
            if ((float) $v == 0.0) {
                return false;
            }
            if ((float) $v == 1.0) {
                return true;
            }
            throw new ExpressionException('Value cannot be converted to a boolean');
        }
        if (\is_string($v)) {
            $l = \strtolower(\trim($v));
            if (\in_array($l, ['false', 'no', '0'], true)) {
                return false;
            }
            if (\in_array($l, ['true', 'yes', '1'], true)) {
                return true;
            }
            throw new ExpressionException('Value cannot be converted to a boolean');
        }
        throw new ExpressionException('Value cannot be converted to a boolean');
    }

    /** CF binary → PHP string of raw bytes (collection of bytes also accepted). */
    public static function asBinary($v)
    {
        if ($v instanceof Binary) {
            return $v;
        }
        if (\is_string($v)) {
            return $v;
        }
        if ($v instanceof ArrayValue || \is_array($v)) {
            $out = '';
            foreach (self::toArray($v) as $b) {
                $out .= \is_int($b) ? \chr($b & 0xff) : (string) $b;
            }
            return $out;
        }
        throw new ExpressionException('Value is not binary');
    }

    public static function isList($v): bool
    {
        if (\is_object($v) && \is_a($v, __NAMESPACE__ . '\\Struct', false)) {
            return false;
        }
        if (\function_exists(__NAMESPACE__.'\\is_query') && is_query($v)) {
            return false;
        }
        $a = self::toArray($v);
        return \is_array($a) && \array_is_list($a);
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
        /** Additional custom fields (e.g. cfthrow errorCode structs) surfaced by info(). */
        public $cfExtra = [];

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

        /** Build an Exception from a struct / array (case-insensitive standard keys; others kept as extras). */
        public static function from($v): self
        {
            if ($v instanceof \Throwable) {
                if ($v instanceof self) {
                    return $v;
                }
                return new self(\get_class($v), $v->getMessage());
            }
            $data = Value::toArray($v);
            if (!\is_array($data)) {
                return new self('Application', (string) $v);
            }
            $std = ['type' => '', 'message' => '', 'detail' => '', 'errorcode' => '', 'extendedinfo' => ''];
            $extra = [];
            foreach ($data as $k => $val) {
                $lk = \strtolower((string) $k);
                if (\array_key_exists($lk, $std)) {
                    $std[$lk] = \is_scalar($val) || $val === null ? (string) $val : $val;
                } else {
                    $extra[$k] = $val;
                }
            }
            $e = new self($std['type'] !== '' ? $std['type'] : 'Application', $std['message'], $std['detail'], $std['errorcode'], $std['extendedinfo']);
            $e->cfExtra = $extra;
            return $e;
        }

        /** Normalize any throwable to a CF-like catch struct. */
        public static function info(\Throwable $e): array
        {
            $context = new ArrayValue();
            foreach ([['file' => $e->getFile(), 'line' => $e->getLine()], ...$e->getTrace()] as $frame) {
                if (isset($frame['file'], $frame['line'])) {
                    $context->append(new Struct(['template' => $frame['file'], 'line' => $frame['line']]));
                }
            }
            $trace = ['stacktrace' => $e->getTraceAsString(), 'tagcontext' => $context];
            if ($e instanceof self) {
                return $e->cfExtra + [
                    'message' => $e->cfMessage,
                    'detail' => $e->cfDetail,
                    'type' => $e->cfType,
                    'errorcode' => $e->cfErrorCode,
                    'extendedinfo' => $e->cfExtendedInfo,
                ] + $trace;
            }
            return [
                'message' => $e->getMessage(),
                'detail' => '',
                'type' => \get_class($e),
                'errorcode' => '',
                'extendedinfo' => '',
            ] + $trace;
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

/**
 * Shared case-insensitive attribute helpers for tag/runtime classes.
 * Prefer this over per-group traits.
 */
if (!\trait_exists(__NAMESPACE__ . '\\Attrs', false)) {
    trait Attrs
    {
        /** @param array<string|int,mixed> $attrs */
        private static function atr(array $attrs, string $key, $default = null)
        {
            foreach ($attrs as $k => $v) {
                if (\strcasecmp((string) $k, $key) === 0) {
                    return $v;
                }
            }
            return $default;
        }

        private static function truthy($v, bool $default = false): bool
        {
            if ($v === null || $v === '') {
                return $default;
            }
            if (\is_bool($v)) {
                return $v;
            }
            return \in_array(\strtolower(\trim((string) $v)), ['1', 'true', 'yes', 'on', 'y'], true);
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

/** CF binary value (raw byte string wrapper so isBinary / binary args can be told apart from text). */
if (!\class_exists(__NAMESPACE__ . '\\Binary', false)) {
    final class Binary implements \Stringable
    {
        public string $bytes;

        public function __construct(string $bytes)
        {
            $this->bytes = $bytes;
        }

        public function __toString(): string
        {
            return $this->bytes;
        }
    }
}

function binary_decode($data, $encoding)
{
    $enc = \strtolower(\trim((string) $encoding));
    $str = (string) $data;
    if ($enc === 'hex') {
        if ((\strlen($str) % 2) !== 0 || ($str !== '' && !\ctype_xdigit($str))) {
            throw new ExpressionException('Input string is not a valid hexadecimal string');
        }
        return new Binary((string) \hex2bin($str));
    }
    if ($enc === 'base64') {
        $out = \base64_decode($str, true);
        if ($out === false) {
            throw new ExpressionException('Input string is not a valid base-64 string');
        }
        return new Binary($out);
    }
    if ($enc === 'uu') {
        $out = \convert_uudecode($str);
        if ($out === false) {
            throw new ExpressionException('Input string is not a valid UU-encoded string');
        }
        return new Binary($out);
    }
    throw new ExpressionException('Unsupported binary encoding: ' . $encoding);
}

function binary_encode($data, $encoding)
{
    $enc = \strtolower(\trim((string) $encoding));
    $bytes = $data instanceof Binary ? $data->bytes : (string) $data;
    if ($enc === 'hex') {
        return \strtoupper(\bin2hex($bytes));
    }
    if ($enc === 'base64') {
        return \base64_encode($bytes);
    }
    if ($enc === 'uu') {
        return \convert_uuencode($bytes);
    }
    throw new ExpressionException('Unsupported binary encoding: ' . $encoding);
}

/** charsetEncode(binary, encoding): bytes in $encoding → text (UTF-8). */
function charset_encode($bin, $encoding)
{
    $bytes = $bin instanceof Binary ? $bin->bytes : (string) $bin;
    return \mb_convert_encoding($bytes, 'UTF-8', (string) $encoding);
}

/** charsetDecode(string, encoding): text → binary bytes in $encoding. */
function charset_decode($str, $encoding)
{
    return new Binary(\mb_convert_encoding((string) $str, (string) $encoding, 'UTF-8'));
}

function js_string_format($s)
{
    return \strtr((string) $s, [
        '\\' => '\\\\',
        "'" => "\\'",
        '"' => '\\"',
        "\n" => '\\n',
        "\r" => '\\r',
        "\t" => '\\t',
        "\f" => '\\f',
        "\x08" => '\\b',
    ]);
}

function list_items($list, $delims = ',', bool $includeEmptyFields = false)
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
        $parts = \preg_split('/[' . $class . ']/u', (string) $list);
    }
    if ($includeEmptyFields) {
        return $parts;
    }
    return \array_values(\array_filter($parts, function ($p) {
        return $p !== '';
    }));
}

function list_to_array($list, $delimiter = ',', $includeEmptyFields = false, $multiCharacterDelimiter = false): ArrayValue
{
    $list = Value::string($list);
    $delimiter = Value::string($delimiter ?? ',');
    $keepEmpty = to_bool($includeEmptyFields);
    if ($list === '') {
        return new ArrayValue($keepEmpty ? [''] : []);
    }
    if ($delimiter === '') {
        $parts = \preg_split('//u', $list, -1, $keepEmpty ? 0 : PREG_SPLIT_NO_EMPTY);
        return new ArrayValue($parts);
    }
    if (!to_bool($multiCharacterDelimiter)) {
        return new ArrayValue(list_items($list, $delimiter, $keepEmpty));
    }
    $parts = \explode($delimiter, $list);
    return new ArrayValue($keepEmpty ? $parts : \array_values(\array_filter($parts, static fn($part) => $part !== '')));
}

/** CF listFirst; empty segments skipped (getDirectoryFromPath trailing `/`). */
function list_first($list, $delim = ',')
{
    $parts = list_items($list, $delim);
    return $parts[0] ?? '';
}

/** CF listLast; empty segments skipped (getDirectoryFromPath trailing `/`). */
function list_last($list, $delim = ',')
{
    $parts = list_items($list, $delim);
    if ($parts === []) {
        return '';
    }
    return $parts[\count($parts) - 1];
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
    if ($type === 'xml') {
        if ($value instanceof \DOMNode) {
            return true;
        }
        if (!\is_string($value) || \trim($value) === '') {
            return false;
        }
        try {
            dom_load_xml($value);
            return true;
        } catch (ExpressionException | \ValueError $e) {
            return false;
        }
    }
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
            return (bool) \preg_match('/\A[\da-f]{8}-[\da-f]{4}-[\da-f]{4}-[\da-f]{16}\z/i', $value);
        case 'guid':
            return (bool) \preg_match('/\A[\da-f]{8}-[\da-f]{4}-[\da-f]{4}-[\da-f]{4}-[\da-f]{12}\z/i', $value);
        case 'variablename':
            return (bool) \preg_match('/^[A-Za-z_][A-Za-z0-9_]*$/', $value);
        case 'regex':
        case 'regular_expression':
            return @\preg_match('/' . $value . '/', '') !== false;
        default:
            return false;
    }
}

/** True when $v looks like a CF UUID / GUID string. */
function is_uuid($v): bool
{
    return \is_string($v) || \is_numeric($v) ? is_valid('uuid', (string) $v) : false;
}

function is_guid($v): bool
{
    return \is_string($v) || \is_numeric($v) ? is_valid('guid', (string) $v) : false;
}

function is_variable_name($v): bool
{
    return \is_string($v) ? is_valid('variablename', $v) : false;
}

/** @deprecated emit uses `echo Value::string(...)` directly */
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
function refind($pat, $str, $start = 1, $nocase = false, $subexpressions = false, $scope = 'one')
{
    $flags = ($nocase ? 'i' : '') . 'u';
    $text = (string) $str;
    $start = \max(0, ((int) $start) - 1);
    $length = len($text);
    $offset = $start === 0 ? 0 : \strlen(java_string_substring($text, 0, \min($length, $start)));
    $regex = cf_regex((string) $pat, $flags);
    $matchFlags = PREG_OFFSET_CAPTURE | PREG_UNMATCHED_AS_NULL;
    $all = \strcasecmp((string) $scope, 'all') === 0;
    $matches = [];
    if ($start <= $length) {
        if ($all) {
            \preg_match_all($regex, $text, $matches, $matchFlags | PREG_SET_ORDER, $offset);
        } elseif (\preg_match($regex, $text, $match, $matchFlags, $offset)) {
            $matches = [$match];
        }
    }
    $capture = to_bool($subexpressions);
    $results = [];
    foreach ($matches as $match) {
        if (!$capture) {
            $results[] = len(\substr($text, 0, $match[0][1])) + 1;
            continue;
        }
        $positions = $lengths = $values = [];
        foreach ($match as $key => [$value, $byte]) {
            if (!\is_int($key)) {
                continue;
            }
            $positions[] = $byte < 0 ? 0 : len(\substr($text, 0, $byte)) + 1;
            $lengths[] = len($value);
            $values[] = $value;
        }
        $results[] = new Struct(['pos' => new ArrayValue($positions), 'len' => new ArrayValue($lengths), 'match' => new ArrayValue($values)]);
    }
    if ($all) {
        return new ArrayValue($results);
    }
    return $results[0] ?? ($capture ? new Struct([
        'pos' => new ArrayValue([0]), 'len' => new ArrayValue([0]), 'match' => new ArrayValue(['']),
    ]) : 0);
}
function rereplace($str, $pat, $repl, $scope = 'all', $nocase = false)
{
    $flags = ($nocase ? 'i' : '') . 'u';
    $limit = (\strtolower((string) $scope) === 'one') ? 1 : -1;
    if (\is_object($str) || \is_array($str)) {
        $str = Value::string($str);
    }
    return \preg_replace(cf_regex((string) $pat, $flags), (string) $repl, (string) $str, $limit);
}
function rematch($pat, $str, $nocase = false)
{
    $flags = ($nocase ? 'i' : '') . 'u';
    if (!preg_match_all(cf_regex((string) $pat, $flags), (string) $str, $m)) {
        return [];
    }
    return \array_values($m[0]);
}
function cf_regex(string $expression, string $flags): string
{
    foreach (['~', '#', '/', '%', '!', "\x1f"] as $delimiter) {
        if (!\str_contains($expression, $delimiter)) {
            return $delimiter . $expression . $delimiter . $flags;
        }
    }
    return '~' . \preg_replace('/(?<!\\\\)((?:\\\\\\\\)*)~/', '$1\\~', $expression) . '~' . $flags;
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
function list_find($list, $item, $delim = ',', $nocase = false, $includeEmptyFields = false): int
{
    $list = Value::string($list);
    $item = Value::string($item);
    // An explicitly empty delimiter treats the entire input as one item.
    $parts = $delim === '' && $list !== ''
        ? [$list]
        : list_items($list, $delim ?? ',', to_bool($includeEmptyFields));
    $lowercase = \function_exists('mb_strtolower') ? '\\mb_strtolower' : '\\strtolower';
    if ($nocase) {
        $item = $lowercase($item);
    }
    foreach ($parts as $i => $p) {
        if (($nocase ? $lowercase($p) : $p) === $item) {
            return $i + 1;
        }
    }
    return 0;
}
function list_append($list, $value, $delimiter = ',', $includeEmptyFields = false): string
{
    $list = Value::string($list);
    $delimiter = Value::string($delimiter ?? ',');
    if ($delimiter === '') {
        return $list;
    }
    $value = Value::string($value);
    if ($list === '') {
        return $value;
    }
    // Lucee preserves separators in both inputs, regardless of includeEmptyFields.
    return $list . \mb_substr($delimiter, 0, 1, 'UTF-8') . $value;
}

function list_prepend($list, $item, $delim = ',')
{
    $list = (string) $list;
    return ($list === '') ? (string) $item : ((string) $item . (string) $delim . $list);
}

function list_delete_at($list, $position, $delimiters = ',', $includeEmptyFields = false): string
{
    $list = Value::string($list);
    $delimiters = Value::string($delimiters ?? ',');
    $flags = PREG_SPLIT_OFFSET_CAPTURE;
    if (!to_bool($includeEmptyFields)) {
        $flags |= PREG_SPLIT_NO_EMPTY;
    }
    $items = \preg_split('/[' . \preg_quote($delimiters === '' ? ',' : $delimiters, '/') . ']/u', $list, -1, $flags);
    $index = (int) $position - 1;
    if (!isset($items[$index])) {
        throw new ExpressionException('Invalid list index');
    }
    [$value, $start] = $items[$index];
    if ($value === '') {
        return $list;
    }
    if (isset($items[$index + 1])) {
        return \substr_replace($list, '', $start, $items[$index + 1][1] - $start);
    }
    if (isset($items[$index - 1])) {
        [$previous, $offset] = $items[$index - 1];
        return \substr($list, 0, $offset + \strlen($previous));
    }
    return '';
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
    if (isset($GLOBALS['form']) && (\is_array($GLOBALS['form']) || $GLOBALS['form'] instanceof ArrayValue)) {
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
    if (isset($GLOBALS['form']) && (\is_array($GLOBALS['form']) || $GLOBALS['form'] instanceof ArrayValue)) {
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
    if (\function_exists(__NAMESPACE__ . '\\is_query') && is_query($c)) {
        return query_iterate_rows($c);
    }
    if ($c instanceof Struct) {
        return \array_keys($c->getArrayCopy());
    }
    if ($c instanceof ArrayValue) {
        $a = $c->getArrayCopy();
        return \array_is_list($a) ? $a : \array_keys($a);
    }
    if (\is_array($c) && !\array_is_list($c)) {
        return \array_keys($c);
    }
    // CF `cfloop collection="#component#"` — public method / injected callable names.
    if (\is_object($c) && !($c instanceof \Traversable) && !($c instanceof ArrayValue)) {
        $keys = [];
        foreach (\get_class_methods($c) as $m) {
            if (\str_starts_with($m, '__')) {
                continue;
            }
            $keys[] = $m;
        }
        foreach (\get_object_vars($c) as $k => $v) {
            if (\is_callable($v) && !\in_array((string) $k, $keys, true)) {
                $keys[] = (string) $k;
            }
        }
        return $keys;
    }
    return $c;
}

/** Lowercase keys for `argumentCollection` named unpack (`MESSAGE` → `message`). */
function arg_collection($bag): array
{
    $src = as_array($bag);
    $positional = [];
    $named = [];
    foreach ($src as $k => $v) {
        if (\is_int($k)) {
            $positional[] = $v;
        } else {
            $named[$k === '$' ? '__dollar' : \strtolower($k)] = $v;
        }
    }
    return $positional + $named;
}

/**
 * @deprecated Prefer nullable PHP formals (`?T $x = null`). Kept for older generated code.
 * Sentinel for "parameter omitted" on PHP formals (optional CF args).
 */
final class ArgOmit
{
    public function __construct()
    {
    }
}

function arg_is_omit($v): bool
{
    return $v instanceof ArgOmit;
}

/**
 * Build CF `arguments` from declared PHP formals + `...$rest` extras.
 * Omitted formals (ArgOmit) stay out of the bag until defaults run.
 *
 * @param array<string,mixed> $formals name → value (may be ArgOmit)
 * @param array<int|string,mixed> $rest
 */
function args_finish(array $formals, array $rest = []): ArrayValue
{
    $bag = [];
    $declared = [];
    foreach ($formals as $k => $v) {
        $lk = \strtolower((string) $k);
        $declared[] = $lk;
        if (!arg_is_omit($v)) {
            $bag[$lk] = $v;
        }
    }
    $nDecl = \count($declared);
    $isList = $rest === [] || \array_keys($rest) === \range(0, \count($rest) - 1);
    if ($isList) {
        foreach ($rest as $i => $v) {
            $bag[(string) ($nDecl + (int) $i + 1)] = $v;
        }
    } else {
        foreach ($rest as $k => $v) {
            if (\is_int($k) || (\is_string($k) && \ctype_digit((string) $k))) {
                $bag[(string) ($nDecl + (int) $k + 1)] = $v;
            } else {
                $bag[\strtolower((string) $k)] = $v;
            }
        }
    }
    return new ArrayValue($bag);
}

/**
 * Build CF `arguments` from a UDF `...$varargs` capture (legacy / fully-variadic).
 * Storage is name → value (and `"1"`,`"2"`,… for nameless extras). `arg_at` handles positions.
 *
 * @param list<string> $declared
 * @param array<int|string,mixed> $varargs
 */
function args_bind(array $declared, array $varargs): ArrayValue
{
    $bag = [];
    $isList = $varargs === [] || \array_keys($varargs) === \range(0, \count($varargs) - 1);
    if ($isList) {
        foreach ($varargs as $i => $v) {
            if (isset($declared[$i])) {
                $bag[$declared[$i]] = $v;
            } else {
                $bag[(string) ($i + 1)] = $v;
            }
        }
    } else {
        $seen = [];
        foreach ($varargs as $k => $v) {
            if (\is_int($k) || (\is_string($k) && \ctype_digit((string) $k))) {
                $i = (int) $k;
                if (isset($declared[$i])) {
                    $bag[$declared[$i]] = $v;
                    $seen[$declared[$i]] = true;
                } else {
                    $bag[(string) ($i + 1)] = $v;
                }
            } else {
                $lk = \strtolower((string) $k);
                $bag[$lk] = $v;
                $seen[$lk] = true;
            }
        }
    }
    return new ArrayValue($bag);
}

/** Whether a named slot exists in an args_bind bag (null counts as present). */
function arg_has($arguments, string $name): bool
{
    $name = \strtolower($name);
    $args = as_array($arguments);
    foreach ($args as $k => $_) {
        if (\is_string($k) && \strcasecmp($k, $name) === 0) {
            return true;
        }
    }
    return \array_key_exists($name, $args);
}

/** CF 1-based `arguments[n]` or named `arguments[key]` against an args_bind bag. */
function arg_at($arguments, $n)
{
    // Named / dynamic string key (not a pure digit index).
    if (\is_string($n) && $n !== '' && !\preg_match('/^[+-]?\d+$/', \trim($n))) {
        $want = \strtolower($n);
        $args = as_array($arguments);
        foreach ($args as $k => $v) {
            if (\is_string($k) && \strcasecmp($k, $want) === 0) {
                return $v;
            }
        }
        return null;
    }
    $n = (int) $n;
    if ($n < 1) {
        throw new ExpressionException('Array index less than 1 is not valid');
    }
    $args = as_array($arguments);
    $i = 0;
    foreach ($args as $v) {
        $i++;
        if ($i === $n) {
            return $v;
        }
    }
    throw new ExpressionException('Array index out of range');
}

/** cfparam / argument type validation. */
function param_assert_type($value, string $type): void
{
    $t = \strtolower(\trim($type));
    if ($t === '' || $t === 'any') {
        return;
    }
    $ok = true;
    switch ($t) {
        case 'string':
            $ok = $value === null || \is_string($value) || \is_numeric($value) || \is_bool($value);
            break;
        case 'boolean':
        case 'bool':
            $ok = \is_bool($value)
                || (\is_string($value) && \preg_match('/^(true|false|yes|no|0|1)$/i', \trim($value)))
                || $value === 0 || $value === 1 || $value === '0' || $value === '1';
            break;
        case 'numeric':
        case 'number':
        case 'float':
        case 'double':
            $ok = \is_numeric($value);
            break;
        case 'integer':
        case 'int':
            $ok = \is_numeric($value) && (float) $value == (int) (float) $value;
            break;
        case 'array':
            $ok = ($value instanceof ArrayValue && \array_is_list($value->getArrayCopy()))
                || (\is_array($value) && \array_is_list($value));
            break;
        case 'struct':
            $ok = \function_exists(__NAMESPACE__.'\\is_structish') && is_structish($value);
            break;
        case 'query':
            $ok = \function_exists(__NAMESPACE__.'\\is_query') && is_query($value);
            break;
        case 'date':
        case 'time':
            $ok = \function_exists(__NAMESPACE__.'\\is_date') && is_date($value);
            break;
        case 'binary':
            try {
                Value::asBinary($value);
                $ok = true;
            } catch (\Throwable $e) {
                $ok = false;
            }
            break;
        case 'function':
            $ok = \is_callable($value);
            break;
        case 'xml':
            $ok = \function_exists(__NAMESPACE__.'\\is_xml') && is_xml($value);
            if (!$ok && (\is_string($value) || \is_numeric($value))) {
                // XML text is acceptable; coerce happens in coerce_param_value.
                try {
                    if (\function_exists(__NAMESPACE__.'\\dom_load_xml')) {
                        dom_load_xml((string) $value);
                        $ok = true;
                    }
                } catch (\Throwable $e) {
                    $ok = false;
                }
            }
            break;
        case 'uuid':
            $ok = is_uuid($value);
            break;
        case 'guid':
            $ok = is_guid($value);
            break;
        case 'variablename':
            $ok = is_variable_name($value);
            break;
        default:
            // Component / interface type name (possibly dotted: components.Greeter).
            if (\function_exists(__NAMESPACE__.'\\is_instance_of')) {
                $ok = is_instance_of($value, $type);
            } else {
                $ok = true;
            }
            break;
    }
    if (!$ok) {
        throw new ExpressionException("Value is not of type {$type}");
    }
}

/**
 * Coerce a CF-typed argument to the value the callee expects.
 * Used at call boundaries (\\Cf\\apply) and safe to re-run in prologues.
 *
 * @param mixed $value
 * @return mixed
 */
function coerce_param_value($value, string $type)
{
    $t = \strtolower(\trim($type));
    if ($t === '' || $t === 'any' || $value === null) {
        return $value;
    }
    switch ($t) {
        case 'boolean':
        case 'bool':
            return Value::requireBool($value);
        case 'numeric':
        case 'number':
        case 'float':
        case 'double':
            return (float) Value::number($value);
        case 'integer':
        case 'int':
            return (int) Value::number($value);
        case 'string':
            return \is_string($value) ? $value : Value::string($value);
        case 'binary':
            return Value::asBinary($value);
        case 'xml':
            // Native PHP DOM; string XML is parsed first.
            if (\function_exists(__NAMESPACE__.'\\as_dom')) {
                return as_dom($value);
            }
            param_assert_type($value, $t);
            return $value;
        case 'date':
        case 'time':
            // Native DateTime — CF date strings / ODBC literals coerced here.
            if (\function_exists(__NAMESPACE__.'\\dt')) {
                return dt($value);
            }
            param_assert_type($value, $t);
            return $value;
        case 'uuid':
        case 'guid':
        case 'variablename':
            $s = \is_string($value) ? $value : Value::string($value);
            param_assert_type($s, $t);
            return $s;
        case 'array':
        case 'struct':
        case 'query':
        case 'function':
            param_assert_type($value, $t);
            return $value;
        default:
            param_assert_type($value, $type);
            return $value;
    }
}

/** Lookup an arguments lvalue by numeric position or case-insensitive name. */
function arg_name_at($arguments, $n): string
{
    if (\is_string($n) && !\preg_match('/^[+-]?\d+$/', \trim($n))) {
        return \strtolower($n);
    }
    $n = (int) $n;
    if ($n < 1) {
        throw new ExpressionException('Array index less than 1 is not valid');
    }
    $i = 0;
    foreach (as_array($arguments) as $k => $_) {
        $i++;
        if ($i === $n) {
            return \is_string($k) ? $k : (string) $k;
        }
    }
    throw new ExpressionException('Array index out of range');
}

/** CF function returnType coercion / validation. */
function coerce_return($result, string $type)
{
    $t = \strtolower(\trim($type));
    if ($t === '' || $t === 'any' || $t === 'void') {
        return $result;
    }
    return coerce_param_value($result, $t);
}

/** Positional args → the `missingMethodArguments` struct (keys 1..n, or names). */
function missing_method_args(array $args): Struct
{
    $bag = new Struct();
    foreach ($args as $k => $v) {
        $bag[\is_int($k) ? $k + 1 : \strtolower((string) $k)] = $v;
    }
    return $bag;
}

/**
 * Coerce CF-ish values to match a callable's PHP parameter types (bool, int|float, …)
 * so signatures can stay native while callers still pass "yes" / "4".
 *
 * @param callable $callable
 * @param array<int|string,mixed> $args
 * @return array<int|string,mixed>
 */
function coerce_callable_args(callable $callable, array $args): array
{
    try {
        if (\is_array($callable) && \count($callable) >= 2) {
            $rm = new \ReflectionMethod($callable[0], (string) $callable[1]);
        } elseif ($callable instanceof \Closure) {
            $rm = new \ReflectionFunction($callable);
        } elseif (\is_string($callable) && \function_exists($callable)) {
            $rm = new \ReflectionFunction($callable);
        } else {
            return $args;
        }
    } catch (\ReflectionException $e) {
        return $args;
    }

    $params = $rm->getParameters();
    if ($params === []) {
        return $args;
    }

    $isList = $args === [] || \array_keys($args) === \range(0, \count($args) - 1);
    $out = $args;

    // CF argument name `$` → PHP formal `__dollar` (not a legal PHP variable name).
    if (!$isList && \array_key_exists('$', $out) && !\array_key_exists('__dollar', $out)) {
        $out['__dollar'] = $out['$'];
        unset($out['$']);
    }

    // CF invoke(argumentCollection={prop: v}) often uses the bean property name
    // (e.g. query) while the method formal differs (e.g. $rs). Remap unmatched
    // named values positionally onto remaining formals. Leftover named keys stay
    // for `...$arguments` so CF `arguments.event` still works when only `$` was declared.
    if (!$isList) {
        $matched = [];
        $unmatchedPos = [];
        $unmatchedNamed = [];
        $hasVariadic = false;
        foreach ($params as $p) {
            if ($p->isVariadic()) {
                $hasVariadic = true;
                break;
            }
        }
        foreach ($out as $k => $v) {
            $found = false;
            if (\is_string($k)) {
                foreach ($params as $p) {
                    if ($p->isVariadic()) {
                        continue;
                    }
                    if (\strcasecmp($k, $p->getName()) === 0) {
                        $matched[$p->getName()] = $v;
                        $found = true;
                        break;
                    }
                }
            }
            if (!$found) {
                if (\is_string($k)) {
                    $unmatchedNamed[\strtolower($k)] = $v;
                    $unmatchedPos[] = $v;
                } else {
                    $unmatchedPos[] = $v;
                }
            }
        }
        if ($unmatchedPos !== [] || $unmatchedNamed !== []) {
            $ui = 0;
            foreach ($params as $p) {
                if ($p->isVariadic()) {
                    break;
                }
                $n = $p->getName();
                $has = false;
                foreach ($matched as $mk => $_) {
                    if (\strcasecmp((string) $mk, $n) === 0) {
                        $has = true;
                        break;
                    }
                }
                if (!$has && \array_key_exists($ui, $unmatchedPos)) {
                    $matched[$n] = $unmatchedPos[$ui];
                    $ui++;
                }
            }
            if ($hasVariadic) {
                foreach ($unmatchedNamed as $nk => $nv) {
                    if (!\array_key_exists($nk, $matched)) {
                        $matched[$nk] = $nv;
                    }
                }
            }
            $isList = false;
        }
        $out = $matched;
    }

    foreach ($params as $i => $p) {
        if ($p->isVariadic()) {
            break;
        }
        $name = \strtolower($p->getName());
        $key = null;
        if ($isList) {
            if (!\array_key_exists($i, $out)) {
                continue;
            }
            $key = $i;
        } else {
            foreach ($out as $k => $_) {
                if (\is_string($k) && \strcasecmp($k, $name) === 0) {
                    $key = $k;
                    break;
                }
            }
            if ($key === null) {
                continue;
            }
        }
        $out[$key] = coerce_arg_to_param($out[$key], $p);
    }
    return $out;
}

/** @param mixed $value @return mixed */
function coerce_arg_to_param($value, \ReflectionParameter $p)
{
    if ($value === null) {
        return null;
    }

    // Prefer CF type from MetaAttr when present (uuid/xml/date/…); else PHP hint.
    $cfType = null;
    if (\class_exists(__NAMESPACE__ . '\\MetaAttr', false)) {
        foreach ($p->getAttributes(MetaAttr::class) as $attr) {
            /** @var MetaAttr $m */
            $m = $attr->newInstance();
            if ($m->returnType) {
                $cfType = \strtolower((string) $m->returnType);
                break;
            }
        }
    }

    $phpNames = [];
    $t = $p->getType();
    if ($t instanceof \ReflectionUnionType) {
        foreach ($t->getTypes() as $inner) {
            if ($inner instanceof \ReflectionNamedType) {
                $phpNames[] = \strtolower($inner->getName());
            }
        }
    } elseif ($t instanceof \ReflectionNamedType) {
        $phpNames[] = \strtolower($t->getName());
    }

    if ($cfType) {
        return coerce_param_value($value, $cfType);
    }

    if (\in_array('bool', $phpNames, true)) {
        return Value::requireBool($value);
    }
    if (\in_array('int', $phpNames, true) && !\in_array('float', $phpNames, true)) {
        return (int) Value::number($value);
    }
    if (\in_array('float', $phpNames, true)) {
        return (float) Value::number($value);
    }
    if (\in_array('string', $phpNames, true) && !\is_string($value) && !\is_object($value)) {
        return Value::string($value);
    }
    // Class-typed formals: \\DOMNode, \\Cf\\Binary, …
    foreach ($phpNames as $n) {
        if ($n === 'callable') {
            param_assert_type($value, 'function');
            return $value;
        }
        if ($n === 'domnode' || \str_ends_with($n, '\\domnode') || $n === 'domdocument') {
            return coerce_param_value($value, 'xml');
        }
        if ($n === 'datetimeinterface' || $n === 'datetime' || $n === 'datetimeimmutable'
            || \str_ends_with($n, '\\datetimeinterface') || \str_ends_with($n, '\\datetime')) {
            return coerce_param_value($value, 'date');
        }
        if (\str_ends_with($n, '\\binary') || $n === 'binary') {
            return coerce_param_value($value, 'binary');
        }
        if (\str_ends_with($n, '\\query') || $n === 'query') {
            param_assert_type($value, 'query');
            return $value;
        }
    }
    return $value;
}

/**
 * Call a PHP callable after CF→PHP argument coercion.
 * String names resolve as: including CFC `$this->method` (CF include scope) → global function.
 *
 * @param callable|string $callable
 * @param array<int|string,mixed> $args
 * @return mixed
 */
function apply(callable|string $callable, array $args = [])
{
    if (\is_string($callable)) {
        $name = $callable;
        foreach (\debug_backtrace(\DEBUG_BACKTRACE_PROVIDE_OBJECT | \DEBUG_BACKTRACE_IGNORE_ARGS, 12) as $frame) {
            $obj = $frame['object'] ?? null;
            if (!\is_object($obj)) {
                continue;
            }
            foreach ([$name, \strtolower($name)] as $m) {
                if (\method_exists($obj, $m)) {
                    return invoke_method($obj, $m, $args);
                }
            }
        }
        $fn = \strtolower($name);
        if ($fn === 'setencoding') {
            return null; // CF charset tagging — no-op under PHP
        }
        if (\function_exists($name)) {
            $callable = $name;
        } elseif (\function_exists(__NAMESPACE__ . '\\' . $name)) {
            $callable = __NAMESPACE__ . '\\' . $name;
        } elseif (\function_exists(__NAMESPACE__ . '\\' . $fn)) {
            $callable = __NAMESPACE__ . '\\' . $fn;
        } else {
            throw new ExpressionException('Unknown function or method: ' . $name);
        }
    }
    $args = coerce_callable_args($callable, $args);
    return $callable(...$args);
}

/** cfinvoke / invoke(obj, "method", args): dynamic component method call. */
function invoke_method($comp, $name, $args = [])
{
    if (\is_string($comp)) {
        $comp = create_object('component', $comp);
    }
    if (!\is_object($comp)) {
        throw new ExpressionException('invoke: component is not an object');
    }
    $fn = Access::property($comp, (string) $name);
    if (!\is_callable($fn)) {
        throw new ExpressionException('Method ' . $name . ' not found in component');
    }
    $bag = \is_array($args) ? $args : arg_collection($args);
    return apply($fn, $bag);
}

/** CF invoke(callable|name, argumentCollection?) / invoke(component, "method" [, args]). */
function invoke($fn, $args = null, $extra = null)
{
    if (\is_object($fn) && !($fn instanceof \Closure) && \is_string($args)) {
        return invoke_method($fn, $args, $extra === null ? [] : arg_collection($extra));
    }

    if (\is_string($fn) && \is_string($args) && !\function_exists($fn)) {
        return invoke_method($fn, $args, $extra === null ? [] : arg_collection($extra));
    }
    if (\is_string($fn) && \function_exists($fn)) {
        $callable = $fn;
    } elseif (\is_callable($fn)) {
        $callable = $fn;
    } else {
        throw new ExpressionException('invoke: not a function');
    }
    if ($args === null) {
        return $callable();
    }
    $bag = arg_collection($args);
    if ($bag !== [] && \array_keys($bag) !== \range(0, \count($bag) - 1)) {
        return $callable(...$bag);
    }
    return $callable(...\array_values($bag));
}

/* ─── Random (CF rand / randomize / randRange) ───────────────────────────── */

/**
 * Seed the CF PRNG. Returns the seed (CF randomize return value).
 * Algorithm names (SHA1PRNG, …) are accepted and ignored — one stream is enough
 * for suite semantics.
 */
function cf_randomize($seed, $algorithm = null)
{
    $seed = (int) $seed;
    $GLOBALS['__cf_rand_algo'] = $algorithm === null ? null : (string) $algorithm;
    \mt_srand($seed);
    return $seed;
}

/** CF `rand()` / `rand(algorithm)` → float in [0, 1). */
function cf_rand($algorithm = null): float
{
    if ($algorithm !== null) {
        $GLOBALS['__cf_rand_algo'] = (string) $algorithm;
    }
    // Exclusive of 1.0.
    return \mt_rand() / (\mt_getrandmax() + 1.0);
}

/** CF `randRange(lo, hi)` — inclusive integers; swaps reversed bounds. */
function cf_rand_range($lo, $hi, $algorithm = null): int
{
    if ($algorithm !== null) {
        $GLOBALS['__cf_rand_algo'] = (string) $algorithm;
    }
    $a = (int) $lo;
    $b = (int) $hi;
    if ($a > $b) {
        $t = $a;
        $a = $b;
        $b = $t;
    }
    return \mt_rand($a, $b);
}

/* ─── Bitwise (coerce numeric text; CF bitSHLN / bitSHRN aliases) ─────────── */

function bit_and($a, $b): int
{
    return ((int) $a) & ((int) $b);
}

function bit_or($a, $b): int
{
    return ((int) $a) | ((int) $b);
}

function bit_xor($a, $b): int
{
    return ((int) $a) ^ ((int) $b);
}

function bit_not($a): int
{
    return ~((int) $a);
}

function bit_shl($n, $count): int
{
    return ((int) $n) << ((int) $count);
}

function bit_shr($n, $count): int
{
    return ((int) $n) >> ((int) $count);
}

/* ─── File / path helpers (custom-tag tests, general I/O) ─────────────────── */

function get_temp_directory(): string
{
    $d = \rtrim(\sys_get_temp_dir(), '/\\') . DIRECTORY_SEPARATOR;
    return $d;
}

function file_write($path, $data, $charset = null): bool
{
    if ($path instanceof FileStream) {
        return file_stream_write($path, $data);
    }
    $path = (string) $path;
    $dir = \dirname($path);
    if ($dir !== '' && $dir !== '.' && !\is_dir($dir)) {
        @\mkdir($dir, 0777, true);
    }
    $bytes = file_to_bytes($data, $charset);
    return \file_put_contents($path, $bytes) !== false;
}

function file_append($path, $data, $charset = null): bool
{
    $path = (string) $path;
    $dir = \dirname($path);
    if ($dir !== '' && $dir !== '.' && !\is_dir($dir)) {
        @\mkdir($dir, 0777, true);
    }
    $bytes = file_to_bytes($data, $charset);
    return \file_put_contents($path, $bytes, FILE_APPEND) !== false;
}

function file_read($path, $charset = null): string|Binary
{
    if ($path instanceof FileStream) {
        return file_stream_read($path, $charset);
    }
    $raw = \file_get_contents(raw_resource_path((string) $path));
    if ($raw === false) {
        throw new ExpressionException('Unable to read file: ' . $path);
    }
    if ($charset !== null && $charset !== '' && !\preg_match('/^utf-?8$/i', (string) $charset)) {
        $converted = @\mb_convert_encoding($raw, 'UTF-8', (string) $charset);
        return $converted === false ? $raw : $converted;
    }
    return $raw;
}

function file_read_binary($path): string
{
    $raw = \file_get_contents(raw_resource_path((string) $path));
    if ($raw === false) {
        throw new ExpressionException('Unable to read binary file: ' . $path);
    }
    return $raw;
}

/** CF XML resources keep their source bytes alongside the executable template. */
function raw_resource_path(string $path): string
{
    if (!\preg_match('/\.xml\.(?:php|cfm)$/i', $path)) {
        return $path;
    }
    $root = \defined('PHUSION_APP') ? PHUSION_APP : ($GLOBALS['app_root'] ?? \getcwd());
    $prefix = \rtrim(\realpath($root) ?: $root, '/\\') . DIRECTORY_SEPARATOR;
    $compiled = \realpath((string) \preg_replace('/\.cfm$/i', '.php', $path));
    if ($compiled !== false && \str_starts_with($compiled, $prefix)) {
        $original = $prefix . '.phusion/raw/' . \substr($compiled, \strlen($prefix));
        if (\is_file($original)) {
            return $original;
        }
    }
    return $path;
}

function file_exists_cf($path): bool
{
    return \file_exists(physical_cf_path((string) $path));
}

function physical_cf_path(string $path): string
{
    if (\file_exists($path)) {
        return $path;
    }
    // Transpiled apps: CF logical *.cfc/*.cfm may exist only as *.php on disk.
    if (\preg_match('/\.cfc$/i', $path)) {
        $component = \substr($path, 0, -4) . '.class.php';
        if (\is_file($component)) {
            return $component;
        }
    }
    $php = (string) \preg_replace('/\.(cfm|cfc)$/i', '.php', $path);
    return \file_exists($php) ? $php : $path;
}

function file_delete($path): bool
{
    $path = (string) $path;
    if (\is_file($path)) {
        return @\unlink($path);
    }
    return false;
}

function file_copy($source, $destination): bool
{
    $source = (string) $source;
    $destination = (string) $destination;
    $dir = \dirname($destination);
    if ($dir !== '' && $dir !== '.' && !\is_dir($dir)) {
        @\mkdir($dir, 0777, true);
    }
    return @\copy($source, $destination);
}

function file_move($source, $destination): bool
{
    $source = (string) $source;
    $destination = (string) $destination;
    $dir = \dirname($destination);
    if ($dir !== '' && $dir !== '.' && !\is_dir($dir)) {
        @\mkdir($dir, 0777, true);
    }
    return @\rename($source, $destination);
}

/** CF fileInfo / getFileInfo — struct with name, size, path, type, lastmodified, … */
function file_info($path)
{
    $path = (string) $path;
    $physical = physical_cf_path($path);
    if (!\file_exists($physical)) {
        throw new ExpressionException('File not found: ' . $path);
    }
    $isDir = \is_dir($physical);
    $mtime = @\filemtime($physical);
    $info = new Struct([
        'name' => \basename($path),
        'size' => $isDir ? 0 : (int) @\filesize($physical),
        'path' => $path,
        'type' => $isDir ? 'directory' : 'file',
        'lastmodified' => $mtime ? \date('Y-m-d H:i:s', $mtime) : '',
        'canread' => \is_readable($physical),
        'canwrite' => \is_writable($physical),
        'isdirectory' => $isDir,
        'isfile' => \is_file($physical),
        'ishidden' => \basename($path) !== '' && \basename($path)[0] === '.',
    ]);
    return $info;
}

function directory_exists($path): bool
{
    return \is_dir((string) $path);
}

function directory_create($path, $createPath = true): bool
{
    $path = (string) $path;
    if ($path === '' || \is_dir($path)) {
        return true;
    }
    return @\mkdir($path, 0777, to_bool($createPath));
}

function directory_delete($path, $recurse = false): bool
{
    $path = (string) $path;
    if (!\is_dir($path)) {
        return false;
    }
    if (to_bool($recurse)) {
        $items = @\scandir($path) ?: [];
        foreach ($items as $item) {
            if ($item === '.' || $item === '..') {
                continue;
            }
            $full = $path . DIRECTORY_SEPARATOR . $item;
            if (\is_dir($full)) {
                directory_delete($full, true);
            } else {
                @\unlink($full);
            }
        }
    }
    return @\rmdir($path);
}

function directory_rename($old, $new): bool
{
    return @\rename((string) $old, (string) $new);
}

function directory_copy($source, $destination, $recurse = true): bool
{
    $src = \rtrim((string) $source, '/\\');
    $dst = \rtrim((string) $destination, '/\\');
    if (!\is_dir($src)) {
        return false;
    }
    if (!\is_dir($dst)) {
        directory_create($dst, true);
    }
    $items = @\scandir($src) ?: [];
    foreach ($items as $item) {
        if ($item === '.' || $item === '..') {
            continue;
        }
        $from = $src . DIRECTORY_SEPARATOR . $item;
        $to = $dst . DIRECTORY_SEPARATOR . $item;
        if (\is_dir($from)) {
            if (to_bool($recurse)) {
                directory_copy($from, $to, true);
            }
        } else {
            @\copy($from, $to);
        }
    }
    return true;
}

function file_set_access_mode($path, $mode): bool
{
    $mode = \is_string($mode) ? \octdec($mode) : (int) $mode;
    return @\chmod((string) $path, $mode);
}

function file_set_attribute($path, $attribute): bool
{
    // Adobe: readonly|hidden|normal — best-effort on Unix
    $a = \strtolower((string) $attribute);
    $path = (string) $path;
    if ($a === 'readonly') {
        return @\chmod($path, 0444);
    }
    if ($a === 'normal') {
        return @\chmod($path, 0644);
    }
    return true; // hidden/system N/A on Unix
}

function file_set_last_modified($path, $date): bool
{
    $ts = $date instanceof \DateTimeInterface ? $date->getTimestamp() : (\is_numeric($date) ? (int) $date : \strtotime((string) $date));
    if ($ts === false) {
        return false;
    }
    return @\touch((string) $path, $ts);
}

function get_local_host_ip(): string
{
    $host = \gethostname() ?: 'localhost';
    $ip = \gethostbyname($host);
    return \is_string($ip) && $ip !== '' ? $ip : '127.0.0.1';
}

function get_context_root(): string
{
    // CF getPageContext().getRequest().getContextPath():
    // - servlet subpath when present (CONTEXT_PREFIX)
    // - "" at host/app root (NOT "/" — FW1 does replace(SCRIPT_NAME, getContextRoot(), '')
    //   and len("/") is truthy, which would strip every slash from the script path)
    // Never SCRIPT_NAME — that prepended "/.../index.php" onto settings.ini `context`.
    $prefix = $_SERVER['CONTEXT_PREFIX'] ?? null;
    if (\is_string($prefix) && $prefix !== '' && $prefix !== '/') {
        return $prefix;
    }
    return '';
}

/** Adobe serialize() — PHP serialize (not WDDX). */
function cf_serialize($v): string
{
    if (\function_exists(__NAMESPACE__ . '\\to_script_normalize')) {
        $v = to_script_normalize($v);
    }
    return \serialize($v);
}

function cf_deserialize($data)
{
    $data = (string) $data;
    if ($data === '') {
        return null;
    }
    // JSON convenience
    if (($data[0] ?? '') === '{' || ($data[0] ?? '') === '[') {
        $j = \json_decode($data, true);
        if (\json_last_error() === \JSON_ERROR_NONE) {
            return $j;
        }
    }
    $v = @\unserialize($data, ['allowed_classes' => true]);
    return $v === false && $data !== \serialize(false) ? null : $v;
}

function to_json($v): string
{
    return serialize_json($v);
}

function object_save($object, $filepath): bool
{
    return @\file_put_contents((string) $filepath, \serialize($object)) !== false;
}

function object_load($filepath)
{
    $raw = @\file_get_contents((string) $filepath);
    if ($raw === false) {
        throw new ExpressionException('objectLoad: cannot read file');
    }
    return \unserialize($raw, ['allowed_classes' => true]);
}

function object_equals($a, $b): bool
{
    if (\function_exists(__NAMESPACE__ . '\\struct_equals') && is_structish($a) && is_structish($b)) {
        return struct_equals($a, $b);
    }
    return equals($a, $b);
}

function as_type($value, $type)
{
    $t = \strtolower((string) $type);
    return match ($t) {
        'string', 'varchar' => Value::string($value),
        'numeric', 'number', 'float', 'double' => to_numeric($value),
        'integer', 'int' => (int) to_numeric($value),
        'boolean', 'bool' => to_bool($value),
        'array' => as_array($value),
        'struct' => is_structish($value) ? $value : new Struct(as_array($value)),
        'binary' => $value instanceof Binary ? $value : new Binary((string) $value),
        'date', 'datetime', 'timestamp' => $value instanceof \DateTimeInterface ? $value : new \DateTime(Value::string($value)),
        default => $value,
    };
}

function is_timespan($v): bool
{
    // createTimeSpan often stored as seconds float/int or DateInterval
    if ($v instanceof \DateInterval) {
        return true;
    }
    if (\is_int($v) || \is_float($v)) {
        return true;
    }
    if (\is_array($v) || $v instanceof Struct) {
        $a = as_array($v);
        return isset($a['days'], $a['hours']) || isset($a['span']);
    }
    return false;
}

function is_xml_root($v): bool
{
    if ($v instanceof \DOMDocument) {
        return $v->documentElement !== null;
    }
    if ($v instanceof \DOMElement) {
        $doc = $v->ownerDocument;
        return $doc && $doc->documentElement === $v;
    }
    return false;
}

function rethrow($e = null): void
{
    if ($e instanceof \Throwable) {
        throw $e;
    }
    if (isset($GLOBALS['cfcatch']) && $GLOBALS['cfcatch'] instanceof \Throwable) {
        throw $GLOBALS['cfcatch'];
    }
    throw new Exception('Application', 'rethrow: no active exception');
}

function session_start_session(): bool
{
    if (\session_status() === \PHP_SESSION_ACTIVE) {
        return true;
    }
    return @\session_start();
}

function get_profile_string($iniPath, $section, $entry): string
{
    $all = @\parse_ini_file((string) $iniPath, true, INI_SCANNER_RAW);
    if (!\is_array($all)) {
        return '';
    }
    $sec = (string) $section;
    $ent = (string) $entry;
    foreach ($all as $sk => $vals) {
        if (\strcasecmp((string) $sk, $sec) === 0 && \is_array($vals)) {
            foreach ($vals as $ek => $v) {
                if (\strcasecmp((string) $ek, $ent) === 0) {
                    return (string) $v;
                }
            }
        }
    }
    return '';
}

function set_profile_string($iniPath, $section, $entry, $value): bool
{
    $path = (string) $iniPath;
    $all = \is_file($path) ? (@\parse_ini_file($path, true, INI_SCANNER_RAW) ?: []) : [];
    $sec = (string) $section;
    $found = null;
    foreach (\array_keys($all) as $sk) {
        if (\strcasecmp((string) $sk, $sec) === 0) {
            $found = $sk;
            break;
        }
    }
    if ($found === null) {
        $found = $sec;
        $all[$found] = [];
    }
    $all[$found][(string) $entry] = (string) $value;
    $out = '';
    foreach ($all as $sk => $vals) {
        $out .= '[' . $sk . "]\n";
        if (\is_array($vals)) {
            foreach ($vals as $ek => $v) {
                $out .= $ek . '=' . $v . "\n";
            }
        }
        $out .= "\n";
    }
    return @\file_put_contents($path, $out) !== false;
}

function get_profile_sections($iniPath): Struct
{
    $all = @\parse_ini_file((string) $iniPath, true, INI_SCANNER_RAW);
    $out = [];
    if (\is_array($all)) {
        foreach ($all as $sk => $vals) {
            $keys = \is_array($vals) ? \array_keys($vals) : [];
            $out[$sk] = \implode(',', $keys);
        }
    }
    return new Struct($out);
}

function get_vfs_metadata($path = null): Struct
{
    // No real VFS — report local temp/app roots
    return new Struct([
        'memory' => false,
        'path' => (string) ($path ?? (\sys_get_temp_dir())),
        'appRoot' => (string) ($GLOBALS['app_root'] ?? ''),
    ]);
}

function get_builtin_function($name)
{
    $n = \strtolower((string) $name);
    // Return a callable name in Cf namespace when present
    $fn = __NAMESPACE__ . '\\' . $n;
    if (\function_exists($fn)) {
        return $fn;
    }
    $alt = __NAMESPACE__ . '\\' . \preg_replace('/([a-z])([A-Z])/', '$1_$2', (string) $name);
    $alt = \strtolower($alt ?? '');
    if ($alt && \function_exists($alt)) {
        return $alt;
    }
    return null;
}

function get_function_called_by(): string
{
    $bt = \debug_backtrace(\DEBUG_BACKTRACE_IGNORE_ARGS, 3);
    return (string) ($bt[2]['function'] ?? '');
}

function rand_range($min, $max): int
{
    return \random_int((int) $min, (int) $max);
}

function application_start(): bool
{
    if (\class_exists(__NAMESPACE__ . '\\Kernel', false) && \method_exists(Kernel::class, 'fireApplicationStart')) {
        Kernel::fireApplicationStart();
        return true;
    }
    return true;
}

function application_stop(): bool
{
    if (\session_status() === \PHP_SESSION_ACTIVE) {
        @\session_write_close();
    }
    return true;
}

function array_new_next()
{
    return new ArrayValue([]);
}

/**
 * directoryList(path [, recurse [, listInfo [, filter [, sort]]]])
 * listInfo: "name" | "path" | "query"
 */
function directory_list($path, $recurse = false, $listInfo = 'path', $filter = '', $sort = 'name')
{
    $path = \rtrim((string) $path, '/\\');
    $recurse = to_bool($recurse);
    $listInfo = \strtolower((string) $listInfo);
    $filter = (string) $filter;
    $entries = [];
    $pattern = null;
    $components = $filter === '' || \preg_match('/\.cfc(?:\||$)/i', $filter);
    if ($filter !== '') {
        $alternatives = \array_map(
            static fn(string $glob): string => \str_replace(['\\*', '\\?'], ['.*', '.'], \preg_quote($glob, '/')),
            \explode('|', $filter)
        );
        $pattern = '/^(?:' . \implode('|', $alternatives) . ')$/i';
    }
    directory_list_collect($path, $recurse, $pattern, $components, $entries);
    $sortKey = \strtolower((string) $sort);
    \usort($entries, static function ($a, $b) use ($sortKey) {
        $ka = $a[$sortKey] ?? $a['name'];
        $kb = $b[$sortKey] ?? $b['name'];
        return \strcasecmp((string) $ka, (string) $kb);
    });
    if ($listInfo === 'name') {
        return new ArrayValue(\array_map(static function ($e) { return $e['name']; }, $entries));
    }
    if ($listInfo === 'path' || $listInfo === 'array') {
        return new ArrayValue(\array_map(static function ($e) { return $e['path']; }, $entries));
    }
    // query
    if (!\function_exists(__NAMESPACE__.'\\query_new')) {
        return new ArrayValue($entries);
    }
    $rows = [];
    foreach ($entries as $e) {
        $rows[] = [
            'name' => $e['name'],
            'size' => $e['size'],
            'type' => $e['type'],
            'directory' => $e['directory'],
            'datelastmodified' => $e['datelastmodified'],
        ];
    }
    return query_new('name,size,type,directory,datelastmodified', 'varchar,bigint,varchar,varchar,varchar', $rows);
}

function directory_list_collect(string $dir, bool $recurse, ?string $pattern, bool $components, array &$out): void
{
    $items = @\scandir($dir);
    if ($items === false) {
        return;
    }
    foreach ($items as $item) {
        if ($item === '.' || $item === '..') {
            continue;
        }
        $full = $dir . DIRECTORY_SEPARATOR . $item;
        $isDir = \is_dir($full);
        $name = $item;
        if ($components && !$isDir && \str_ends_with(\strtolower($item), '.php')) {
            // Component filters operate on CF names. Page and hand-written PHP
            // files have no component header, including pages with the same name.
            $logical = compiled_component_name($full);
            if ($logical !== null && !\is_file($dir . DIRECTORY_SEPARATOR . $logical)
                && ($pattern === null || \preg_match($pattern, $logical))) {
                $name = $logical;
            }
        }
        if ($isDir && $recurse) {
            directory_list_collect($full, true, $pattern, $components, $out);
        }
        if ($pattern !== null && !\preg_match($pattern, $name)) {
            continue;
        }
        $mtime = @\filemtime($full);
        $out[] = [
            'name' => $name,
            'path' => $dir . DIRECTORY_SEPARATOR . $name,
            'directory' => $dir,
            'size' => $isDir ? 0 : (int) @\filesize($full),
            'type' => $isDir ? 'Dir' : 'File',
            'datelastmodified' => $mtime ? \date('Y-m-d H:i:s', $mtime) : '',
        ];
    }
}

function compiled_component_name(string $path): ?string
{
    $prefix = "<?php\n\n// Phusion component: ";
    $header = @\file_get_contents($path, false, null, 0, 2048);
    if ($header === false || !\str_starts_with($header, $prefix)) {
        return null;
    }
    $end = \strpos($header, "\n", \strlen($prefix));
    if ($end === false) {
        return null;
    }
    $name = \json_decode(\substr($header, \strlen($prefix), $end - \strlen($prefix)));
    return \is_string($name) && \basename($name) === $name && \str_ends_with(\strtolower($name), '.cfc')
        ? $name
        : null;
}

/**
 * CF getBaseTemplatePath() — absolute path of the request's entry template
 * (the originally invoked script), not the current include.
 */
function get_base_template_path(): string
{
    $sf = $_SERVER['SCRIPT_FILENAME'] ?? '';
    if (\is_string($sf) && $sf !== '' && \is_file($sf)) {
        return $sf;
    }
    $sn = $_SERVER['SCRIPT_NAME'] ?? '';
    if (\is_string($sn) && $sn !== '') {
        $root = Config::appRoot() ?: (\defined('PHUSION_APP') ? PHUSION_APP : '');
        if ($root !== '') {
            $cand = \rtrim((string) $root, '/\\') . '/' . \ltrim(\basename($sn), '/');
            if (\is_file($cand)) {
                return $cand;
            }
        }
        // Fall back to a path-shaped SCRIPT_NAME so getFileFromPath still works.
        return $sn;
    }
    return (string) (\defined('PHUSION_APP') ? PHUSION_APP . '/index.php' : (__FILE__));
}

function get_file_from_path($path): string
{
    return \basename((string) $path);
}

function get_directory_from_path($path): string
{
    $path = (string) $path;
    $forward = \strrpos($path, '/');
    $backward = \strrpos($path, '\\');
    $separator = \max($forward === false ? -1 : $forward, $backward === false ? -1 : $backward);
    return $separator < 0 ? DIRECTORY_SEPARATOR : \substr($path, 0, $separator + 1);
}

function file_to_bytes($data, $charset = null): string
{
    $data = Value::string($data);
    if ($charset !== null && $charset !== '' && !\preg_match('/^utf-?8$/i', (string) $charset)) {
        $converted = @\mb_convert_encoding($data, (string) $charset, 'UTF-8');
        if ($converted !== false) {
            return $converted;
        }
    }
    return $data;
}

function expand_path($path): string
{
    $path = (string) $path;
    if ($path === '') {
        return $path;
    }
    // CF logical mappings (/mura, /plugins, …) win over raw absolute interpretation.
    if ($mapped = mapping_resolve($path)) {
        return $mapped;
    }
    if ($path === '/' || $path === '\\') {
        $root = ($_SERVER['DOCUMENT_ROOT'] ?? '') ?: ($GLOBALS['web_root'] ?? $GLOBALS['app_root'] ?? \getcwd());
        return \rtrim((string) $root, '/\\') . DIRECTORY_SEPARATOR;
    }
    // Windows drive-absolute.
    if (\strlen($path) > 2 && $path[1] === ':' && ($path[2] === '/' || $path[2] === '\\')) {
        return $path;
    }
    // Absolute CF web paths resolve from the server's document root.
    if ($path[0] === '/' || $path[0] === '\\') {
        $documentRoot = $_SERVER['DOCUMENT_ROOT'] ?? '';
        if ($documentRoot !== '' && !file_exists_cf($path) && !\is_dir(\dirname($path))) {
            $webPath = \rtrim($documentRoot, '/\\') . DIRECTORY_SEPARATOR . \ltrim($path, '/\\');
            if (file_exists_cf($webPath) || \is_dir(\dirname($webPath))) {
                return $webPath;
            }
        }
        if (!file_exists_cf($path) && !\is_dir(\dirname($path))) {
            $appRoot = $GLOBALS['app_root'] ?? '';
            if ($appRoot !== '') {
                $appPath = \rtrim($appRoot, '/\\') . DIRECTORY_SEPARATOR . \ltrim($path, '/\\');
                if (file_exists_cf($appPath)) {
                    return $appPath;
                }
            }
        }
        return $path;
    }
    $root = $GLOBALS['app_root'] ?? (\defined('__CF_APP_ROOT__') ? __CF_APP_ROOT__ : \getcwd());
    return \rtrim((string) $root, '/\\') . DIRECTORY_SEPARATOR . \ltrim($path, '/\\');
}

/**
 * Look up `this.mappings` entry for a logical CF path (/mura, /plugins, …).
 * @return array{0:string,1:string}|null [physicalPrefix, remainder]
 */
function mapping_lookup($path): ?array
{
    if (!\class_exists(__NAMESPACE__ . '\\Config', false)) {
        return null;
    }
    $path = \str_replace('\\', '/', (string) $path);
    $maps = Config::get('mappings');
    if (!\is_array($maps) && !($maps instanceof \Traversable)) {
        return null;
    }
    $best = null;
    $bestLen = -1;
    foreach ($maps as $logical => $physical) {
        $log = \str_replace('\\', '/', (string) $logical);
        if ($log === '') {
            continue;
        }
        if ($log[0] !== '/') {
            $log = '/' . $log;
        }
        $log = \rtrim($log, '/');
        $cand = $path;
        if ($cand === '' || $cand[0] !== '/') {
            $cand = '/' . \ltrim($cand, '/');
        }
        if (\strcasecmp($cand, $log) === 0 || \strncasecmp($cand, $log . '/', \strlen($log) + 1) === 0) {
            $len = \strlen($log);
            if ($len > $bestLen) {
                $bestLen = $len;
                $rest = \substr($cand, $len);
                $best = [(string) $physical, \ltrim((string) $rest, '/')];
            }
        }
    }
    return $best;
}

/** Resolve a CF mapping path to a filesystem path, or null. */
function mapping_resolve($path): ?string
{
    $hit = mapping_lookup($path);
    if ($hit === null) {
        return null;
    }
    [$physical, $rest] = $hit;
    $physical = (string) $physical;
    if ($physical !== '' && $physical[0] !== '/' && !(\strlen($physical) > 2 && $physical[1] === ':')) {
        $root = $GLOBALS['app_root'] ?? (\defined('__CF_APP_ROOT__') ? __CF_APP_ROOT__ : \getcwd());
        $physical = \rtrim((string) $root, '/\\') . DIRECTORY_SEPARATOR . \ltrim($physical, '/\\');
    }
    if ($rest === '') {
        return $physical;
    }
    return \rtrim($physical, '/\\') . DIRECTORY_SEPARATOR . \str_replace('/', DIRECTORY_SEPARATOR, $rest);
}

/** CGI path vars with legacy `.cfm` / `.cfc` normalized to `.php`. */
function cgi_path(string $serverKey)
{
    $v = $_SERVER[$serverKey] ?? '';
    if (!\is_string($v) || $v === '') {
        return $v;
    }
    return normalize_cf_ext_in_path($v);
}

function normalize_cf_ext_in_path(string $v): string
{
    return (string) \preg_replace('/\.(cfm|cfc)(?=\/|\?|#|$)/i', '.php', $v);
}

/**
 * Whether the current request is HTTPS — mirrors Masa `getRequestProtocol` legacy
 * fallbacks plus common proxy headers PHP exposes as `HTTP_*`.
 */
function request_is_secure(): bool
{
    $https = $_SERVER['HTTPS'] ?? null;
    if (\is_string($https) && $https !== '' && \strcasecmp($https, 'off') !== 0) {
        return true;
    }
    if (\is_bool($https) && $https) {
        return true;
    }

    $portSecure = $_SERVER['SERVER_PORT_SECURE'] ?? null;
    if ($portSecure === true || $portSecure === 1 || $portSecure === '1') {
        return true;
    }
    if (\is_string($portSecure) && $portSecure !== ''
        && \filter_var($portSecure, FILTER_VALIDATE_BOOLEAN)) {
        return true;
    }

    $port = $_SERVER['SERVER_PORT'] ?? null;
    if ((string) $port === '443') {
        return true;
    }

    $xfp = $_SERVER['HTTP_X_FORWARDED_PROTO'] ?? $_SERVER['X_FORWARDED_PROTO'] ?? '';
    if (\is_string($xfp) && \strcasecmp(\trim(\explode(',', $xfp)[0]), 'https') === 0) {
        return true;
    }

    $feh = $_SERVER['HTTP_FRONT_END_HTTPS'] ?? '';
    if ($feh !== '' && $feh !== null && \filter_var($feh, FILTER_VALIDATE_BOOLEAN)) {
        return true;
    }

    return false;
}

/** Fill CF-style `cgi.HTTPS` / `cgi.SERVER_PORT_SECURE` from {@see request_is_secure()}. */
function normalize_cgi_secure_vars(): void
{
    if (request_is_secure()) {
        $https = $_SERVER['HTTPS'] ?? '';
        if (!\is_string($https) || $https === '' || \strcasecmp($https, 'off') === 0) {
            $_SERVER['HTTPS'] = 'on';
        }
        $_SERVER['SERVER_PORT_SECURE'] = '1';
    } else {
        $_SERVER['SERVER_PORT_SECURE'] = '0';
    }
}

/** Mutate $_SERVER so SCRIPT_NAME / PATH_INFO / REQUEST_URI speak `.php`. */
function normalize_request_cf_extensions(): void
{
    // CF cgi.* keys are always defined (empty string when absent).
    foreach ([
        'PATH_INFO', 'QUERY_STRING', 'HTTP_USER_AGENT', 'HTTP_REFERER',
        'HTTP_HOST', 'HTTP_COOKIE', 'REMOTE_ADDR', 'REMOTE_HOST',
        'SERVER_NAME', 'SERVER_PORT', 'REQUEST_METHOD', 'CONTENT_TYPE',
    ] as $k) {
        if (!isset($_SERVER[$k])) {
            $_SERVER[$k] = '';
        }
    }
    foreach (['SCRIPT_NAME', 'PHP_SELF', 'PATH_INFO', 'REQUEST_URI', 'DOCUMENT_URI'] as $k) {
        if (isset($_SERVER[$k]) && \is_string($_SERVER[$k])) {
            $_SERVER[$k] = normalize_cf_ext_in_path($_SERVER[$k]);
        }
    }
    // CF form/url/cookie scopes are case-insensitive; transpile emits lowercase
    // keys (setupSubmitButton → setupsubmitbutton). Normalize once per request.
    normalize_superglobal_key_case();
    normalize_cgi_secure_vars();
}

/** Lowercase string keys in $_GET / $_POST / $_COOKIE (CF scope semantics). */
function normalize_superglobal_key_case(): void
{
    foreach (['_GET', '_POST', '_COOKIE'] as $g) {
        if (!isset($GLOBALS[$g]) || !\is_array($GLOBALS[$g])) {
            continue;
        }
        $src = $GLOBALS[$g];
        $out = [];
        foreach ($src as $k => $v) {
            $nk = \is_string($k) ? \strtolower($k) : $k;
            // First wins if duplicates differ only by case (rare).
            if (!\array_key_exists($nk, $out)) {
                $out[$nk] = $v;
            }
            // PHP looks up its session cookie by exact name, including CFAPP_ names set after boot.
            if ($g === '_COOKIE' && \is_string($k)
                && ($k === \session_name() || \str_starts_with($k, 'CFAPP_'))) {
                $out[$k] = $v;
            }
        }
        $GLOBALS[$g] = $out;
    }
    // Keep the real superglobals in sync (PHP may copy-on-write $GLOBALS).
    $_GET = $GLOBALS['_GET'];
    $_POST = $GLOBALS['_POST'];
    $_COOKIE = $GLOBALS['_COOKIE'];
}

/** CF `server.coldfusion` product struct (enough for Masa productname checks). */
function server_coldfusion(): array
{
    $root = \getcwd();
    if (\class_exists(__NAMESPACE__ . '\\Config', false)) {
        $root = Config::appRoot() ?: (\defined('__CF_APP_ROOT__') ? __CF_APP_ROOT__ : $root);
    } elseif (\defined('__CF_APP_ROOT__')) {
        $root = __CF_APP_ROOT__;
    }
    // productversion must listFirst() >= 9 — Masa aborts on older Adobe CF.
    // productname stays Lucee so Masa takes the Lucee/backport code paths.
    return [
        'productname' => 'Lucee',
        'productversion' => '2021,0,0,0',
        'installationdir' => '',
        'rootdir' => $root,
        'supportedlocales' => 'en_US',
        'appserver' => 'php',
    ];
}

function server_lucee(): array
{
    $cf = server_coldfusion();
    $cf['productname'] = 'Lucee';
    return $cf;
}

function yes_no_format($value): string
{
    return to_bool($value) ? 'Yes' : 'No';
}

function true_false_format($value): string
{
    return to_bool($value) ? 'true' : 'false';
}

/**
 * CF unscoped variable read inside a function: local → arguments → variables.
 * Page-level code should keep using bare `$name`.
 */
function var_get(string $name, $local = null, $arguments = null)
{
    $n = \strtolower($name);
    if (\is_array($local) || $local instanceof ArrayValue) {
        foreach ($local as $k => $v) {
            if (\is_string($k) && \strcasecmp($k, $n) === 0) {
                return $v;
            }
        }
    }
    if ($arguments !== null && arg_has($arguments, $n)) {
        return $arguments[$n] ?? $arguments[\strtolower($n)] ?? null;
    }
    if (isset($GLOBALS['variables']) && \is_array($GLOBALS['variables'])) {
        foreach ($GLOBALS['variables'] as $k => $v) {
            if (\is_string($k) && \strcasecmp($k, $n) === 0) {
                return $v;
            }
        }
    }
    return null;
}

/** CF `chr(n)` — Unicode code point as UTF-8 (not Latin-1 `chr`). */
function chr_cf($n): string
{
    $n = (int) $n;
    if (\function_exists('mb_chr')) {
        $s = \mb_chr($n, 'UTF-8');
        return $s === false ? '' : $s;
    }
    if ($n <= 0x7F) {
        return \chr($n);
    }
    return \html_entity_decode('&#' . $n . ';', ENT_QUOTES | ENT_XML1, 'UTF-8');
}

/** Prepare CF values for json_encode (lists → arrays, structs → objects). */
function json_ready($v, $queryFormat = null, bool $preserveQueryColumnCase = false)
{
    if (\function_exists(__NAMESPACE__.'\\is_query') && is_query($v)) {
        return query_json_shape($v, $queryFormat, $preserveQueryColumnCase);
    }
    $isStruct = $v instanceof Struct;
    if ($isStruct || $v instanceof ArrayValue) {
        $v = $v->getArrayCopy();
    }
    if (\is_array($v)) {
        $out = [];
        foreach ($v as $k => $sv) {
            $out[$k] = json_ready($sv, $queryFormat, $preserveQueryColumnCase);
        }
        return !$isStruct && \array_is_list($v) ? $out : (object) $out;
    }
    if ($v instanceof \DateTimeInterface) {
        return $v->format('Y-m-d\\TH:i:s.vO');
    }
    return $v;
}

/**
 * CF SerializeJSON(data [, queryFormat]).
 * queryFormat: true|"column", false|"row", or "struct". Default from
 * this.serialization.serializeQueryAs (else "row").
 */
function serialize_json($v, $queryFormat = null): string
{
    $settings = \class_exists(__NAMESPACE__.'\\Config', false)
        ? as_array(Config::get('serialization'))
        : null;
    $settings = \is_array($settings) ? \array_change_key_case($settings, CASE_LOWER) : [];
    $ready = json_ready(
        $v,
        $queryFormat ?? $settings['serializequeryas'] ?? null,
        to_bool($settings['preservecaseforquerycolumn'] ?? false),
    );
    $json = \json_encode($ready, JSON_UNESCAPED_UNICODE | JSON_INVALID_UTF8_SUBSTITUTE);
    return $json === false ? 'null' : $json;
}

/** cfabort / abort() — fires Application.onAbort then exits. */
function cf_abort($statusCode = null, $reason = 'abort'): void
{
    if (\class_exists(__NAMESPACE__.'\\Kernel', false)) {
        $app = Kernel::hooks();
        if ($app && \method_exists($app, 'onAbort')) {
            try {
                $app->onAbort($reason);
            } catch (\Throwable $e) { /* ignore abort-hook errors */ }
        }
    }
    if ($statusCode !== null && $statusCode !== '') {
        if (!\headers_sent()) {
            \http_response_code((int) $statusCode);
        }
    }
    exit();
}

/**
 * Apply this.scriptProtect to url/form/cgi (and cookie when listed).
 * Values: true/"all", false, or "form,url,cgi".
 */
function script_protect_apply($setting): void
{
    if ($setting === null || $setting === false || $setting === '' || $setting === 0) {
        return;
    }
    $scopes = [];
    if ($setting === true || $setting === 1
        || (\is_string($setting) && \strcasecmp($setting, 'all') === 0)
        || (\is_string($setting) && \strcasecmp($setting, 'true') === 0)
        || (\is_string($setting) && \strcasecmp($setting, 'yes') === 0)) {
        $scopes = ['form', 'url', 'cgi', 'cookie'];
    } elseif (\is_string($setting)) {
        foreach (\preg_split('/\s*,\s*/', $setting) ?: [] as $p) {
            $p = \strtolower(\trim($p));
            if ($p !== '') {
                $scopes[] = $p;
            }
        }
    } elseif (\is_array($setting) || $setting instanceof \ArrayAccess) {
        foreach (as_array($setting) as $p) {
            $scopes[] = \strtolower(\trim((string) $p));
        }
    }
    foreach ($scopes as $scope) {
        if ($scope === 'url' || $scope === 'get') {
            script_protect_scrub_array($_GET);
        } elseif ($scope === 'form' || $scope === 'post') {
            script_protect_scrub_array($_POST);
        } elseif ($scope === 'cookie') {
            script_protect_scrub_array($_COOKIE);
        } elseif ($scope === 'cgi') {
            // Only scrub common request-derived CGI fields (not SERVER_SOFTWARE etc.).
            foreach (['QUERY_STRING', 'HTTP_REFERER', 'HTTP_USER_AGENT', 'PATH_INFO', 'REQUEST_URI'] as $k) {
                if (isset($_SERVER[$k]) && \is_string($_SERVER[$k])) {
                    $_SERVER[$k] = script_protect_scrub_string($_SERVER[$k]);
                }
            }
        }
    }
}

function script_protect_scrub_array(array &$bag): void
{
    foreach ($bag as $k => $v) {
        if (\is_array($v)) {
            script_protect_scrub_array($bag[$k]);
        } elseif (\is_string($v)) {
            $bag[$k] = script_protect_scrub_string($v);
        }
    }
}

function script_protect_scrub_string(string $s): string
{
    // CF-ish: strip script/object/embed/applet tags and javascript: URLs.
    $s = \preg_replace('#<\s*(script|object|embed|applet|iframe)[^>]*>.*?<\s*/\s*\1\s*>#is', '', $s) ?? $s;
    $s = \preg_replace('#<\s*(script|object|embed|applet|iframe)[^>]*/?\s*>#is', '', $s) ?? $s;
    $s = \preg_replace('#javascript\s*:#i', '', $s) ?? $s;
    $s = \preg_replace('#\bon\w+\s*=#i', '', $s) ?? $s;
    return $s;
}

function json_hydrate($v)
{
    if ($v instanceof \stdClass) {
        $cls = __NAMESPACE__.'\\Struct';
        $s = \class_exists($cls, false) ? new $cls([]) : new ArrayValue([]);
        foreach ((array) $v as $k => $sv) {
            $s[$k] = json_hydrate($sv);
        }
        return $s;
    }
    if (\is_array($v)) {
        return new ArrayValue(\array_map(__NAMESPACE__.'\\json_hydrate', $v));
    }
    return $v;
}

function deserialize_json($s)
{
    // Decode as objects so `{}` stays distinct from `[]`.
    $v = \json_decode((string) $s, false, 512, JSON_BIGINT_AS_STRING);
    return json_hydrate($v);
}

/** Collect `<cfhtmlhead>` fragments for the layout to flush into `<head>`. */
function html_head_append($html): void
{
    if (!isset($GLOBALS['__cf_htmlhead']) || !\is_array($GLOBALS['__cf_htmlhead'])) {
        $GLOBALS['__cf_htmlhead'] = [];
    }
    $GLOBALS['__cf_htmlhead'][] = (string) $html;
}

/** Collect `<cfhtmlbody>` fragments (`position` = start|end). */
function html_body_append($html, string $position = 'end'): void
{
    $key = \strtolower($position) === 'start' ? '__cf_htmlbody_start' : '__cf_htmlbody_end';
    if (!isset($GLOBALS[$key]) || !\is_array($GLOBALS[$key])) {
        $GLOBALS[$key] = [];
    }
    $GLOBALS[$key][] = (string) $html;
}

/** Emit collected htmlhead/htmlbody fragments (call from layout if needed). */
function html_fragments_flush(string $which = 'head'): string
{
    $map = [
        'head' => '__cf_htmlhead',
        'bodystart' => '__cf_htmlbody_start',
        'bodyend' => '__cf_htmlbody_end',
    ];
    $key = $map[\strtolower($which)] ?? '__cf_htmlhead';
    $parts = $GLOBALS[$key] ?? [];
    $GLOBALS[$key] = [];
    return \is_array($parts) ? \implode('', $parts) : '';
}

/**
 * `<cfexecute>` — run a process and return stdout.
 * `$timeout` is seconds (0 = no limit). Prefer escaped args from the caller.
 */
function shell_execute($name, $arguments = '', int $timeout = 0): string
{
    $cmd = \trim((string) $name);
    $args = \trim((string) $arguments);
    if ($args !== '') {
        $cmd .= ' ' . $args;
    }
    if ($cmd === '') {
        return '';
    }
    if ($timeout > 0 && \function_exists('proc_open')) {
        $des = [1 => ['pipe', 'w'], 2 => ['pipe', 'w']];
        $proc = @\proc_open($cmd, $des, $pipes, null, null, ['bypass_shell' => false]);
        if (!\is_resource($proc)) {
            return '';
        }
        \stream_set_blocking($pipes[1], false);
        \stream_set_blocking($pipes[2], false);
        $out = '';
        $deadline = \microtime(true) + $timeout;
        while (true) {
            $status = \proc_get_status($proc);
            $out .= \stream_get_contents($pipes[1]) ?: '';
            \stream_get_contents($pipes[2]);
            if (!$status['running']) {
                break;
            }
            if (\microtime(true) >= $deadline) {
                \proc_terminate($proc);
                break;
            }
            \usleep(10000);
        }
        $out .= \stream_get_contents($pipes[1]) ?: '';
        foreach ($pipes as $p) {
            \fclose($p);
        }
        \proc_close($proc);
        return $out;
    }
    $out = @\shell_exec($cmd);
    return $out === null ? '' : (string) $out;
}

/** Minimal WDDX-ish serialize (JSON payload inside a WDDX packet). */
function wddx_serialize($v): string
{
    $json = serialize_json($v);
    $esc = \htmlspecialchars($json, ENT_XML1 | ENT_QUOTES, 'UTF-8');
    return '<?xml version="1.0"?><wddxPacket version="1.0"><header/><data><string>'
        . $esc
        . '</string></data></wddxPacket>';
}

/** Deserialize our WDDX packets (or raw JSON fallback). */
function wddx_deserialize($s)
{
    $s = (string) $s;
    if (\preg_match('/<string>(.*?)<\\/string>/s', $s, $m)) {
        $inner = \html_entity_decode($m[1], ENT_XML1 | ENT_QUOTES, 'UTF-8');
        return deserialize_json($inner);
    }
    return deserialize_json($s);
}

/**
 * CF isDefined(variableName) — scopes, locals (via get_defined_vars), and CFC methods
 * (`isDefined("onApplicationStart")` inside Application includes).
 *
 * @param array<string,mixed>|null $locals Caller locals from get_defined_vars()
 */
function is_defined($variable, ?array $locals = null, ?array $argumentsScope = null): bool
{
    $variable = \trim((string) $variable);
    if ($variable === '') {
        return false;
    }

    $lookup_local = static function (string $name, ?array $locals) {
        if ($locals === null) {
            return null;
        }
        if (\array_key_exists($name, $locals)) {
            return $locals[$name];
        }
        $lower = \strtolower($name);
        foreach ($locals as $k => $v) {
            if (\strtolower((string) $k) === $lower) {
                return $v;
            }
        }
        return null;
    };
    $has_local = static function (string $name, ?array $locals): bool {
        if ($locals === null) {
            return false;
        }
        if (\array_key_exists($name, $locals)) {
            return true;
        }
        $lower = \strtolower($name);
        foreach ($locals as $k => $_) {
            if (\strtolower((string) $k) === $lower) {
                return true;
            }
        }
        return false;
    };
    $walk = static function ($cur, array $parts): bool {
        foreach ($parts as $seg) {
            $k = \strtolower((string) $seg);
            if (\is_object($cur) && \method_exists($cur, $seg)) {
                return true;
            }
            if (\is_array($cur) || $cur instanceof \ArrayAccess) {
                if (\is_array($cur)) {
                    if (\array_key_exists($k, $cur)) {
                        $cur = $cur[$k];
                        continue;
                    }
                    if (\array_key_exists($seg, $cur)) {
                        $cur = $cur[$seg];
                        continue;
                    }
                    $found = false;
                    foreach ($cur as $ck => $cv) {
                        if (\strtolower((string) $ck) === $k) {
                            $cur = $cv;
                            $found = true;
                            break;
                        }
                    }
                    if ($found) {
                        continue;
                    }
                    return false;
                }
                if (!isset($cur[$k]) && !isset($cur[$seg])) {
                    return false;
                }
                $cur = $cur[$k] ?? $cur[$seg] ?? null;
                continue;
            }
            if (\is_object($cur)) {
                if (\property_exists($cur, $seg) || isset($cur->{$seg})) {
                    $cur = $cur->{$seg};
                    continue;
                }
                return false;
            }
            return false;
        }
        return true;
    };

    if (\str_contains($variable, '.')) {
        $parts = \explode('.', $variable);
        $root = \strtolower((string) \array_shift($parts));
        // Declared CF locals are ordinary PHP variables in generated methods.
        if ($root === 'local' && $has_local($parts[0], $locals)) {
            $name = \array_shift($parts);
            return $walk($lookup_local($name, $locals), $parts);
        }
        if ($root === 'cgi' || $root === 'server') {
            $key = \strtoupper(\implode('_', $parts));
            return $key !== '' && \array_key_exists($key, $_SERVER);
        }
        $bag = match ($root) {
            'application' => ApplicationScope::bag(),
            'request' => Request::bag(),
            'session' => ($_SESSION ?? []),
            'url' => $_GET,
            'form' => $_POST,
            'cookie' => $_COOKIE,
            'arguments' => $argumentsScope ?? $lookup_local('arguments', $locals) ?? [],
            'local' => $lookup_local('local', $locals) ?? [],
            'variables' => null,
            'this' => $lookup_local('this', $locals),
            default => $lookup_local($root, $locals),
        };
        if ($root === 'this' || $root === 'variables') {
            $obj = $bag;
            if ($obj === null) {
                foreach (\debug_backtrace(\DEBUG_BACKTRACE_PROVIDE_OBJECT | \DEBUG_BACKTRACE_IGNORE_ARGS, 12) as $frame) {
                    if (isset($frame['object']) && \is_object($frame['object'])) {
                        $obj = $frame['object'];
                        break;
                    }
                }
            }
            if ($obj === null) {
                return false;
            }
            return $walk($obj, $parts);
        }
        if ($bag === null && $root !== 'application' && $root !== 'request' && $root !== 'session'
            && $root !== 'url' && $root !== 'form' && $root !== 'cookie'
            && $root !== 'arguments' && $root !== 'local') {
            return false;
        }
        if ($bag === null) {
            $bag = [];
        }
        return $walk($bag, $parts);
    }

    $n = \strtolower($variable);
    if ($n === '$') {
        $n = '__dollar';
    }
    // CF scope names are always "defined" (URL/form/cgi/… exist even when empty).
    if (\in_array($n, ['url', 'form', 'cgi', 'cookie', 'request', 'session', 'application', 'server', 'client', 'arguments', 'local', 'variables', 'this', 'attributes'], true)) {
        return true;
    }
    if ($has_local($variable, $locals) || $has_local($n, $locals)) {
        return true;
    }
    $thisObj = $lookup_local('this', $locals);
    if (\is_object($thisObj) && (\method_exists($thisObj, $n) || \method_exists($thisObj, $variable))) {
        return true;
    }
    foreach (\debug_backtrace(\DEBUG_BACKTRACE_PROVIDE_OBJECT | \DEBUG_BACKTRACE_IGNORE_ARGS, 12) as $frame) {
        $obj = $frame['object'] ?? null;
        if (\is_object($obj) && (\method_exists($obj, $n) || \method_exists($obj, $variable))) {
            return true;
        }
    }
    return \function_exists($variable)
        || \function_exists($n)
        || \function_exists(__NAMESPACE__ . '\\' . $n)
        || \defined($variable);
}

/** Polymorphic Len() — string / array / struct / query / collection. */
function len($v): int
{
    if ($v === null) {
        return 0;
    }
    if (\is_string($v)) {
        if (\preg_match('/[\x80-\xFF]/', $v) === 0) {
            return \strlen($v);
        }
        // CF string indexes count UTF-16 units, including both halves of a surrogate pair.
        $pairs = \preg_match_all('/[\x{10000}-\x{10FFFF}]/u', $v);
        if ($pairs === false) {
            return \strlen($v);
        }
        return $pairs + (\function_exists('mb_strlen') ? \mb_strlen($v, 'UTF-8') : \preg_match_all('/./us', $v));
    }
    if (\function_exists(__NAMESPACE__.'\\is_query') && is_query($v)) {
        return query_record_count($v);
    }
    if (\is_array($v)) {
        return \count($v);
    }
    if ($v instanceof ArrayValue) {
        return $v->count();
    }
    if (\is_object($v) && \method_exists($v, 'recordCount')) {
        return (int) $v->recordCount();
    }
    if (\is_object($v) && isset($v->recordcount)) {
        return (int) $v->recordcount;
    }
    if (\is_object($v) && $v instanceof \Countable) {
        return \count($v);
    }
    return \strlen(Value::string($v));
}

function java_string_starts_with(string $text, string $prefix, int $offset = 0): bool
{
    if ($offset < 0) {
        return false;
    }
    if ($offset === 0) {
        return \str_starts_with($text, $prefix);
    }
    // Java string offsets count UTF-16 code units.
    $text = \mb_convert_encoding($text, 'UTF-16LE', 'UTF-8');
    return $offset <= \intdiv(\strlen($text), 2)
        && \str_starts_with(\substr($text, $offset * 2), \mb_convert_encoding($prefix, 'UTF-16LE', 'UTF-8'));
}

function java_string_substring(string $text, int $start, ?int $end = null): string
{
    $text = \mb_convert_encoding($text, 'UTF-16LE', 'UTF-8');
    $length = \intdiv(\strlen($text), 2);
    $end ??= $length;
    if ($start < 0 || $end < $start || $end > $length) {
        throw new ExpressionException('String index out of range');
    }
    return \mb_convert_encoding(\substr($text, $start * 2, ($end - $start) * 2), 'UTF-8', 'UTF-16LE');
}

function java_string_index(string $text, string $needle, ?int $start, bool $last): int
{
    $text = \mb_convert_encoding($text, 'UTF-16LE', 'UTF-8');
    $needle = \mb_convert_encoding($needle, 'UTF-16LE', 'UTF-8');
    $length = \intdiv(\strlen($text), 2);
    if ($last) {
        $start ??= $length;
        if ($start < 0) {
            return -1;
        }
        $text = \substr($text, 0, \min($length, $start) * 2 + \strlen($needle));
        while (($pos = \strrpos($text, $needle)) !== false) {
            if ($pos % 2 === 0) {
                return \intdiv($pos, 2);
            }
            $text = \substr($text, 0, $pos + \strlen($needle) - 1);
        }
    } else {
        $start = \max(0, $start ?? 0);
        if ($needle === '') {
            return \min($start, $length);
        }
        for ($offset = $start * 2; $offset < \strlen($text); $offset = $pos + 1) {
            $pos = \strpos($text, $needle, $offset);
            if ($pos === false) {
                break;
            }
            if ($pos % 2 === 0) {
                return \intdiv($pos, 2);
            }
        }
    }
    return -1;
}

function java_string_matches(string $text, string $pattern): bool
{
    $delimiter = "\x01";
    $regex = $delimiter . '\A(?:' . \str_replace($delimiter, '\\' . $delimiter, $pattern) . ')\z' . $delimiter . 'u';
    $result = @\preg_match($regex, $text);
    if ($result === false) {
        throw new ExpressionException('Invalid string match pattern');
    }
    return $result === 1;
}

/** Java String.split for a CF string's Java member call. */
function java_string_split(string $text, string $pattern, int $limit = 0): ArrayValue
{
    if ($pattern !== '' && \strpbrk($pattern, '\\.^$|?*+()[]{}') === false) {
        $parts = \explode($pattern, $text, $limit > 0 ? $limit : PHP_INT_MAX);
    } else {
        $delimiter = "\x01";
        $regex = $delimiter . \str_replace($delimiter, '\\' . $delimiter, $pattern) . $delimiter . 'u';
        if (@\preg_match_all($regex, $text, $matches, PREG_OFFSET_CAPTURE) === false) {
            throw new ExpressionException('Invalid string split pattern');
        }
        $parts = [];
        $start = 0;
        foreach ($matches[0] as [$match, $offset]) {
            if ($offset === 0 && $match === '') {
                continue;
            }
            if ($limit > 0 && \count($parts) === $limit - 1) {
                break;
            }
            $parts[] = \substr($text, $start, $offset - $start);
            $start = $offset + \strlen($match);
        }
        $parts[] = \substr($text, $start);
    }
    if ($limit === 0 && $text !== '') {
        while ($parts !== [] && $parts[\count($parts) - 1] === '') {
            \array_pop($parts);
        }
    }
    return new ArrayValue($parts);
}

function is_empty($v): bool
{
    if ($v === null || $v === false) {
        return true;
    }
    if (\is_string($v)) {
        return \trim($v) === '';
    }
    if (\is_array($v) || $v instanceof \Countable) {
        return \count($v) === 0;
    }
    if ($v instanceof ArrayValue) {
        return $v->count() === 0;
    }
    return false;
}

function is_json($v): bool
{
    if (!\is_string($v)) {
        return false;
    }
    $s = \trim($v);
    if ($s === '') {
        return false;
    }
    \json_decode($s);
    return \json_last_error() === \JSON_ERROR_NONE;
}

/** Adobe/Lucee `esapiEncode(encodeFor, string)`. */
function esapi_encode($type, $value): string
{
    $t = \strtolower((string) $type);
    $v = (string) ($value ?? '');
    return match ($t) {
        'html' => encode_for_html($v),
        'html_attr', 'htmlattribute', 'html_attribute' => encode_for_html_attribute($v),
        'js', 'javascript' => encode_for_javascript($v),
        'url' => \rawurlencode($v),
        'css' => \preg_replace('/[^a-zA-Z0-9_\-]/', '', $v) ?? '',
        'xml' => encode_for_html($v),
        default => encode_for_html($v),
    };
}

function encode_for_html($v): string
{
    return \htmlspecialchars(Value::string($v), ENT_QUOTES | ENT_SUBSTITUTE, 'UTF-8');
}

function encode_for_html_attribute($v): string
{
    return \htmlspecialchars(Value::string($v), ENT_QUOTES | ENT_HTML5 | ENT_SUBSTITUTE, 'UTF-8');
}

function encode_for_javascript($v): string
{
    return \str_replace(
        ['\\', "'", '"', "\n", "\r", '</'],
        ['\\\\', "\\'", '\\"', '\\n', '\\r', '<\\/'],
        Value::string($v)
    );
}

function encode_for_xml($v): string
{
    return \htmlspecialchars(Value::string($v), ENT_XML1 | ENT_QUOTES, 'UTF-8');
}

function encode_for_css($v): string
{
    $s = Value::string($v);
    $out = '';
    $len = \strlen($s);
    for ($i = 0; $i < $len; $i++) {
        $c = $s[$i];
        $o = \ord($c);
        if (($o >= 48 && $o <= 57) || ($o >= 65 && $o <= 90) || ($o >= 97 && $o <= 122) || $c === '-' || $c === '_') {
            $out .= $c;
        } else {
            $out .= '\\' . \dechex($o) . ' ';
        }
    }
    return $out;
}

function encode_for_xpath($v): string
{
    // Escape for use inside an XPath string literal
    return \str_replace(['\'', '"'], ['&apos;', '&quot;'], Value::string($v));
}

function encode_for_ldap($v): string
{
    $s = Value::string($v);
    return \str_replace(
        ['\\', '*', '(', ')', "\x00", '/'],
        ['\\5c', '\\2a', '\\28', '\\29', '\\00', '\\2f'],
        $s
    );
}

function encode_for_dn($v): string
{
    $s = Value::string($v);
    // RFC 4514 special chars
    if ($s !== '' && ($s[0] === ' ' || $s[0] === '#')) {
        $s = '\\' . $s;
    }
    return \str_replace(
        ['\\', ',', '+', '"', '<', '>', ';', '='],
        ['\\\\', '\\,', '\\+', '\\"', '\\<', '\\>', '\\;', '\\='],
        $s
    );
}

/**
 * CF Insert(substring, string, position) — insert before 1-based char index.
 * Position 0 = before first character (same as 1 for leading insert).
 */
function str_insert($substring, $string, $position): string
{
    $sub = Value::string($substring);
    $s = Value::string($string);
    $pos = (int) $position;
    if ($pos <= 0) {
        return $sub . $s;
    }
    $i = $pos - 1;
    if ($i >= \strlen($s)) {
        return $s . $sub;
    }
    return \substr($s, 0, $i) . $sub . \substr($s, $i);
}

function re_escape($str): string
{
    return \preg_quote(Value::string($str), '/');
}

function parse_number($v, $locale = null)
{
    // Locale arg accepted for Adobe parity; numeric parse is locale-light.
    unset($locale);
    return to_numeric($v);
}

function canonicalize($input, $restrict = true): string
{
    $s = Value::string($input);
    $prev = null;
    while ($prev !== $s) {
        $prev = $s;
        $s = \html_entity_decode($s, ENT_QUOTES | ENT_HTML5, 'UTF-8');
        $s = \rawurldecode($s);
    }
    if ($restrict) {
        $s = \preg_replace('/[\x00-\x08\x0B\x0C\x0E-\x1F]/', '', $s) ?? $s;
    }
    return $s;
}

function write_dump($var, $label = null): void
{
    $lab = $label === null || $label === '' ? '' : '<strong>' . encode_for_html($label) . '</strong>';
    $browser = \PHP_SAPI !== 'cli' && \PHP_SAPI !== 'phpdbg';
    if ($browser) {
        $values = $var instanceof Struct ? $var->getArrayCopy() : $var;
        $isFlatMap = \is_array($values) && !\array_is_list($values)
            && \array_filter($values, static fn ($value) => $value !== null && !\is_scalar($value)) === [];
        $isError = $isFlatMap && isset($values['message'], $values['type']);
        $heading = $lab !== '' ? $lab : ($isError ? 'Application error' : 'Variable dump');
        echo '<details open class="cf-dump" style="box-sizing:border-box;max-width:60rem;margin:1.5rem auto;padding:1rem 1.25rem;border:1px solid #cbd5e1;border-radius:.5rem;background:#f8fafc;color:#172033;font:14px/1.5 system-ui,sans-serif">';
        echo '<summary style="font-weight:600;cursor:pointer">' . $heading . '</summary>';
        if ($isFlatMap) {
            echo '<dl style="margin:.75rem 0 0">';
            foreach ($values as $key => $value) {
                echo '<dt style="font-weight:600;margin-top:.5rem">' . encode_for_html($key) . '</dt>';
                echo '<dd style="margin:0;white-space:pre-wrap;overflow-wrap:anywhere">'
                    . ($value === null ? '<em>null</em>' : encode_for_html($value)) . '</dd>';
            }
            echo '</dl></details>';
            return;
        }
        echo '<pre style="margin:.75rem 0 0;white-space:pre-wrap;overflow-wrap:anywhere">';
    } else {
        echo '<pre class="cf-dump">' . $lab;
    }
    \ob_start();
    try {
        \var_dump($var);
        $dump = \ob_get_contents();
    } finally {
        \ob_end_clean();
    }
    echo encode_for_html($dump);
    echo '</pre>';
    if ($browser) {
        echo '</details>';
    }
}

function get_tick_count(): int
{
    if (\function_exists('hrtime')) {
        return (int) (\hrtime(true) / 1_000_000);
    }
    return (int) (\microtime(true) * 1000);
}

function get_temp_file($dir = null, $prefix = 'cf'): string
{
    $d = $dir === null || $dir === '' ? \sys_get_temp_dir() : (string) $dir;
    $p = $prefix === null || $prefix === '' ? 'cf' : (string) $prefix;
    $path = \tempnam($d, $p);
    return $path === false ? '' : $path;
}

function get_http_request_data(): array
{
    $headers = [];
    foreach ($_SERVER as $k => $v) {
        if (\str_starts_with($k, 'HTTP_')) {
            $name = \str_replace(' ', '-', \ucwords(\strtolower(\str_replace('_', ' ', \substr($k, 5)))));
            $headers[$name] = $v;
        }
    }
    $content = \file_get_contents('php://input');
    return [
        'method' => $_SERVER['REQUEST_METHOD'] ?? 'GET',
        'protocol' => $_SERVER['SERVER_PROTOCOL'] ?? '',
        'content' => $content === false ? '' : $content,
        'headers' => $headers,
    ];
}

function location($url, bool $addToken = false): void
{
    $u = normalize_cf_ext_in_path(Value::string($url));
    if ($addToken && \session_status() === \PHP_SESSION_ACTIVE) {
        $sep = \str_contains($u, '?') ? '&' : '?';
        $u .= $sep . \session_name() . '=' . \session_id();
    }
    if (!\headers_sent()) {
        \header('Location: ' . $u);
    }
    exit;
}

/** Streaming file handle for fileOpen / fileReadLine / fileClose. */
final class FileStream
{
    /** @param resource $handle */
    public function __construct(
        public $handle,
        public readonly string $mode,
        public readonly string $charset,
        public readonly bool $seekable,
    ) {}
}

function file_open($path, $mode = 'read', $charset = null, $seekable = false): FileStream
{
    $m = \strtolower((string) ($mode ?? 'read'));
    $php = match ($m) {
        'read', 'readbinary' => 'rb',
        'write' => 'wb',
        'append' => 'ab',
        'readwrite' => 'c+b',
        default => throw new ExpressionException('fileOpen: invalid mode ' . $mode),
    };
    $charset = $charset === null || $charset === '' ? 'UTF-8' : (string) $charset;
    try {
        \mb_check_encoding('', $charset);
    } catch (\ValueError) {
        throw new ExpressionException('fileOpen: invalid charset ' . $charset);
    }
    $h = @\fopen((string) $path, $php);
    if ($h === false) {
        throw new ExpressionException('fileOpen: cannot open ' . $path);
    }
    return new FileStream($h, $m, $charset, to_bool($seekable));
}

/** @return resource */
function file_stream_handle(FileStream $f)
{
    if (!\is_resource($f->handle)) {
        throw new ExpressionException('File is closed');
    }
    return $f->handle;
}

function file_stream_read(FileStream $f, $size): string|Binary
{
    $handle = file_stream_handle($f);
    $length = $size === null ? null : (int) $size;
    if ($length !== null && $length < 0) {
        throw new ExpressionException('fileRead: buffer size must be nonnegative');
    }
    if (!\in_array($f->mode, ['read', 'readbinary', 'readwrite'], true)) {
        throw new ExpressionException('fileRead: file is not open for reading');
    }
    if ($length === 0) {
        return $f->mode === 'read' ? '' : new Binary('');
    }
    if (file_is_eof($f)) {
        throw new ExpressionException('End of file reached');
    }

    if ($f->mode === 'read' && !$f->seekable && $length !== null) {
        // Buffered text reads count characters. Complete a multibyte character
        // at the end of each chunk before counting it or decoding the result.
        $data = '';
        while ($length > 0 && !\feof($handle)) {
            $chunk = \fread($handle, \min($length, 8192));
            if ($chunk === false) {
                throw new ExpressionException('fileRead: read failed');
            }
            if ($chunk === '') {
                break;
            }
            for ($i = 0; $i < 3 && !\mb_check_encoding($chunk, $f->charset); ++$i) {
                $byte = \fgetc($handle);
                if ($byte === false) {
                    break;
                }
                $chunk .= $byte;
            }
            $length -= \mb_strlen($chunk, $f->charset);
            $data .= $chunk;
        }
    } else {
        $data = $length === null
            ? \stream_get_contents($handle)
            : \stream_get_contents($handle, $length);
        if ($data === false) {
            throw new ExpressionException('fileRead: read failed');
        }
    }

    return $f->mode === 'read' ? \mb_convert_encoding($data, 'UTF-8', $f->charset) : new Binary($data);
}

function file_stream_write(FileStream $f, $data): bool
{
    $handle = file_stream_handle($f);
    if (!\in_array($f->mode, ['write', 'append', 'readwrite'], true)) {
        throw new ExpressionException('fileWrite: file is not open for writing');
    }
    $bytes = $data instanceof Binary ? $data->bytes : file_to_bytes($data, $f->charset);
    $length = \strlen($bytes);
    for ($offset = 0; $offset < $length; $offset += $written) {
        $written = \fwrite($handle, \substr($bytes, $offset));
        if ($written === false || $written === 0) {
            throw new ExpressionException('fileWrite: write failed');
        }
    }
    return true;
}

function file_read_line(FileStream $f): string
{
    $handle = file_stream_handle($f);
    if ($f->mode !== 'read') {
        throw new ExpressionException('fileReadLine: file is not open for text reading');
    }
    $line = \fgets($handle);
    if ($line === false) {
        throw new ExpressionException('End of file reached');
    }
    $line = \mb_convert_encoding($line, 'UTF-8', $f->charset);
    return \preg_replace('/(?:\r\n|\r|\n)$/D', '', $line) ?? $line;
}

function file_write_line(FileStream $f, $data): void
{
    file_stream_write($f, (string) $data . PHP_EOL);
}

function file_seek(FileStream $f, $position): void
{
    $handle = file_stream_handle($f);
    if (!$f->seekable) {
        throw new ExpressionException('fileSeek requires fileOpen with seekable=true');
    }
    if ((int) $position < 0 || \fseek($handle, (int) $position) !== 0) {
        throw new ExpressionException('fileSeek: unable to seek to position ' . $position);
    }
}

function file_skip_bytes(FileStream $f, $count): void
{
    $handle = file_stream_handle($f);
    $remaining = (int) $count;
    while ($remaining > 0 && !file_is_eof($f)) {
        $bytes = \fread($handle, \min($remaining, 8192));
        if ($bytes === false) {
            throw new ExpressionException('fileSkipBytes: read failed');
        }
        if ($bytes === '') {
            break;
        }
        $remaining -= \strlen($bytes);
    }
}

function file_close(FileStream $f): void
{
    if (\is_resource($f->handle)) {
        \fclose($f->handle);
    }
}

function file_is_eof(FileStream $f): bool
{
    if (!\is_resource($f->handle) || \feof($f->handle)) {
        return true;
    }
    $stat = \fstat($f->handle);
    $position = \ftell($f->handle);
    return $stat !== false && $position !== false
        && ($stat['mode'] & 0170000) === 0100000
        && $position >= $stat['size'];
}

function list_insert_at($list, $pos, $value, $delim = ',')
{
    $a = list_items($list, $delim);
    $i = max(0, (int) $pos - 1);
    array_splice($a, $i, 0, [(string) $value]);
    return implode((string) $delim, $a);
}

function list_contains_nocase($list, $substr, $delim = ',')
{
    $needle = \strtolower((string) $substr);
    foreach (list_items($list, $delim) as $p) {
        if (\str_contains(\strtolower((string) $p), $needle)) {
            return true;
        }
    }
    return false;
}

function list_value_count($list, $value, $delim = ',')
{
    $want = (string) $value;
    $n = 0;
    foreach (list_items($list, $delim) as $p) {
        if ((string) $p === $want) {
            $n++;
        }
    }
    return $n;
}

function list_value_count_nocase($list, $value, $delim = ',')
{
    $want = \strtolower((string) $value);
    $n = 0;
    foreach (list_items($list, $delim) as $p) {
        if (\strtolower((string) $p) === $want) {
            $n++;
        }
    }
    return $n;
}

function list_compact($list, $delim = ',')
{
    return \implode((string) $delim, list_items($list, $delim));
}

function list_item_trim($list, $delim = ',')
{
    $a = \array_map(static fn($p) => \trim((string) $p), list_items($list, $delim));
    return \implode((string) $delim, $a);
}

function list_index_exists($list, $index, $delim = ',')
{
    $i = (int) $index;
    if ($i < 1) {
        return false;
    }
    return $i <= \count(list_items($list, $delim));
}

/** Rest of list from 1-based position (inclusive). */
function list_rest_at($list, $pos, $delim = ',')
{
    $a = list_items($list, $delim);
    $i = max(0, (int) $pos - 1);
    return \implode((string) $delim, \array_slice($a, $i));
}

function list_map($list, $cb, $delim = ',')
{
    $items = list_items($list, $delim);
    $mapped = array_map($items, $cb);
    $out = [];
    foreach (as_array($mapped) as $v) {
        $out[] = Value::string($v);
    }
    return \implode((string) $delim, $out);
}

function list_filter($list, $cb, $delim = ',')
{
    $items = list_items($list, $delim);
    $filtered = array_filter($items, $cb);
    $out = [];
    foreach (as_array($filtered) as $v) {
        $out[] = Value::string($v);
    }
    return \implode((string) $delim, $out);
}

function list_reduce($list, $cb, $init = null, $delim = ',')
{
    $items = list_items($list, $delim);
    if (\func_num_args() >= 3) {
        return array_reduce($items, $cb, $init);
    }
    return array_reduce($items, $cb);
}

function list_each($list, $cb, $delim = ',')
{
    return array_each(list_items($list, $delim), $cb);
}

function list_every($list, $cb, $delim = ',')
{
    return array_every(list_items($list, $delim), $cb);
}

function list_some($list, $cb, $delim = ',')
{
    return array_some(list_items($list, $delim), $cb);
}

function get_token($str, $index, $delims = ' ')
{
    $parts = preg_split('/[' . preg_quote((string) $delims, '/') . ']+/', (string) $str, -1, PREG_SPLIT_NO_EMPTY) ?: [];
    $i = (int) $index - 1;
    return $parts[$i] ?? '';
}

function ljustify($str, $length): string
{
    return str_pad(Value::string($str), (int) $length, ' ', STR_PAD_RIGHT);
}

function rjustify($str, $length): string
{
    return str_pad(Value::string($str), (int) $length, ' ', STR_PAD_LEFT);
}

function cjustify($str, $length): string
{
    return str_pad(Value::string($str), (int) $length, ' ', STR_PAD_BOTH);
}

function remove_chars($str, $start, $count): string
{
    $s = Value::string($str);
    $start = max(1, (int) $start);
    $count = max(0, (int) $count);
    return substr($s, 0, $start - 1) . substr($s, $start - 1 + $count);
}

/**
 * Delayed expression for DE() — IIF unwraps the chosen branch.
 */
final class DelayedEval
{
    /** @var string */
    public $expr;

    public function __construct(string $expr)
    {
        $this->expr = $expr;
    }

    public function run()
    {
        return $this->expr;
    }

    public function __toString(): string
    {
        return '"' . \str_replace('"', '""', $this->expr) . '"';
    }
}

/** DE(expression) — delay evaluation until IIF (or explicit run). */
function de($expr): DelayedEval
{
    if ($expr instanceof DelayedEval) {
        return $expr;
    }
    return new DelayedEval(Value::string($expr));
}

/**
 * Evaluate one or more CF expression strings (left→right; return last).
 * Prefer transpile-time fold for string literals; this is the dynamic fallback.
 */
function evaluate(...$exprs)
{
    if ($exprs === []) {
        return null;
    }
    $last = null;
    foreach ($exprs as $e) {
        if ($e instanceof DelayedEval) {
            $last = $e->run();
            continue;
        }
        if (\is_bool($e) || \is_int($e) || \is_float($e) || $e === null) {
            $last = $e;
            continue;
        }
        $last = evaluate_one(Value::string($e));
    }
    return $last;
}

/** Best-effort CF expression → PHP subset, then eval. */
function evaluate_one(string $expr)
{
    $expr = \trim($expr);
    if ($expr === '') {
        return '';
    }
    $php = cf_expr_string_to_php($expr);
    try {
        return eval('return (' . $php . ');');
    } catch (\Throwable $e) {
        throw new ExpressionException('evaluate: ' . $e->getMessage(), 0, $e);
    }
}

/**
 * Translate a small CF expression string into PHP (dynamic Evaluate fallback).
 * Not a full CF parser — literals are folded at transpile time instead.
 */
function cf_expr_string_to_php(string $expr): string
{
    $s = \trim($expr);
    // Strip wrapping quotes if the whole thing is a string literal
    if (\preg_match('/^([\'"])(.*)\\1$/s', $s, $m) && !\preg_match('/(?<!\\\\)' . $m[1] . '/', $m[2])) {
        return var_export($m[2], true);
    }
    // Replace CF operators (word boundaries) before touching identifiers
    $ops = [
        '/\bEQ\b/i' => '==',
        '/\bIS\b/i' => '==',
        '/\bNEQ\b/i' => '!=',
        '/\bLT\b/i' => '<',
        '/\bLTE\b/i' => '<=',
        '/\bLE\b/i' => '<=',
        '/\bGT\b/i' => '>',
        '/\bGTE\b/i' => '>=',
        '/\bGE\b/i' => '>=',
        '/\bAND\b/i' => '&&',
        '/\bOR\b/i' => '||',
        '/\bNOT\b/i' => '!',
        '/\bMOD\b/i' => '%',
        '/\bXOR\b/i' => 'xor',
        '/\bYES\b/i' => 'true',
        '/\bNO\b/i' => 'false',
        '/\bNULL\b/i' => 'null',
    ];
    // Protect string literals
    $strings = [];
    $s = \preg_replace_callback(
        '/([\'"])(?:\\\\.|(?!\\1).)*\\1/s',
        static function ($m) use (&$strings) {
            $k = '__CF_STR_' . \count($strings) . '__';
            $strings[$k] = $m[0];
            return $k;
        },
        $s
    ) ?? $s;
    foreach ($ops as $pat => $repl) {
        $s = \preg_replace($pat, $repl, $s) ?? $s;
    }
    // Dotted/bare identifiers → one get_variable call (cgi.SERVER_PORT, request.x, …)
    $s = \preg_replace_callback(
        '/\b([A-Za-z_][A-Za-z0-9_]*(?:\.[A-Za-z_][A-Za-z0-9_]*)*)\b/',
        static function ($m) {
            $id = $m[1];
            $upper = \strtoupper($id);
            if (\in_array($upper, ['TRUE', 'FALSE', 'NULL', 'AND', 'OR', 'XOR', 'MOD'], true)) {
                return $id;
            }
            if (\str_starts_with($id, '__CF_STR_')) {
                return $id;
            }
            if (\preg_match('/^__CF_STR_\d+__$/', $id)) {
                return $id;
            }
            return '\\Cf\\get_variable(' . \var_export($id, true) . ')';
        },
        $s
    ) ?? $s;
    foreach ($strings as $k => $v) {
        $s = \str_replace($k, $v, $s);
    }
    return $s;
}

function iif($cond, $trueVal, $falseVal)
{
    $value = Value::asBool($cond) ? $trueVal : $falseVal;
    return evaluate($value);
}

/**
 * CF setVariable / dynamic `<cfset "#scope#.#key#" = v>` (e.g. Portcullis).
 * Writes url/form/cookie/session/request/application/variables (keys lowercased).
 */
function set_variable($name, $value, ?\Closure $componentSlot = null, bool $append = false)
{
    $name = trim((string) $name);
    if ($name === '') {
        throw new ExpressionException('setVariable: empty name');
    }
    $parts = [];
    foreach (preg_split('/\./', $name) ?: [$name] as $p) {
        if ($p !== '') {
            $parts[] = $p;
        }
    }
    if (!$parts) {
        throw new ExpressionException('setVariable: empty name');
    }

    $root = strtolower((string) $parts[0]);
    $path = \array_slice($parts, 1);

    if ($componentSlot !== null && $path !== [] && ($root === 'variables' || $root === 'this')) {
        $slot =& $componentSlot(\array_shift($path), $root === 'variables');
        write_capture_value($slot, $path, $value, $append);
        return $value;
    }

    switch ($root) {
        case 'url':
            return set_variable_into($_GET, $path, $value, $append);
        case 'form':
            return set_variable_into($_POST, $path, $value, $append);
        case 'cookie':
            return set_variable_into($_COOKIE, $path, $value, $append);
        case 'session':
            if (session_status() === PHP_SESSION_NONE) {
                @session_start();
            }
            return set_variable_into($_SESSION, $path, $value, $append);
        case 'request':
            $bag = class_exists(__NAMESPACE__ . '\\Request', false) ? Request::bag() : ($GLOBALS['request'] ??= []);
            return set_variable_into($bag, $path, $value, $append);
        case 'application':
            $bag = class_exists(__NAMESPACE__ . '\\ApplicationScope', false)
                ? ApplicationScope::bag()
                : ($GLOBALS['application'] ??= []);
            return set_variable_into($bag, $path, $value, $append);
        case 'variables':
            if (!isset($GLOBALS['variables']) || !is_array($GLOBALS['variables'])) {
                $GLOBALS['variables'] = [];
            }
            return set_variable_into($GLOBALS['variables'], $path, $value, $append);
        default:
            if (!isset($GLOBALS['variables']) || !is_array($GLOBALS['variables'])) {
                $GLOBALS['variables'] = [];
            }
            return set_variable_into($GLOBALS['variables'], $parts, $value, $append);
    }
}

function component_slot_name(object $component, string $name, array $visible, bool $private): string
{
    $name = \strtolower($name);
    if ($private) {
        $name = $name === '$' ? '__dollar' : \str_replace('$', '_', $name);
    }
    $member = capture_property_name($name, $visible);
    foreach ((new \ReflectionObject($component))->getProperties() as $property) {
        if (!$property->isStatic() && \strcasecmp($property->getName(), $name) === 0) {
            $member = $property->getName();
            break;
        }
    }
    Access::setMemberVisibility($component, $member, !$private);
    return $member;
}

function template_variable_slots($scope): array
{
    $slots = [];
    foreach (as_array($scope) as $key => $value) {
        $name = \strtolower((string) $key);
        if (!\preg_match('/^[a-z_\$][a-z0-9_\$]*$/D', $name) || \str_starts_with($name, '__cf_')) {
            continue;
        }
        $slot = match ($name) {
            'this' => '__cf_this',
            '$' => '__dollar',
            default => \str_replace('$', '_', $name),
        };
        $slots[$slot] = $value;
    }
    return $slots;
}

/** Return the native local updated by a computed capture target, if any. @return array<string,mixed> */
function dynamic_template_result(
    $name, $value, array $vars, ?array $formals = null, ?array &$arguments = null, ?\Closure $componentSlot = null,
    bool $append = false
): array
{
    $parts = \array_values(\array_filter(\explode('.', \strtolower(\trim((string) $name))), 'strlen'));
    $root = \array_shift($parts);
    $scope = null;
    if ($parts !== [] && \in_array($root, ['url', 'form', 'cookie', 'session', 'request', 'application'], true)) {
        set_variable($name, $value, append: $append);
        return [];
    }
    if ($parts !== [] && (\in_array($root, ['variables', 'local'], true)
        || ($root === 'arguments' && $formals !== null) || ($root === 'this' && $componentSlot !== null))) {
        $scope = $root;
        $root = \array_shift($parts);
    }
    if ($root === null || !\preg_match('/^[a-z_\$][a-z0-9_\$]*$/D', $root) || $root === 'this') {
        throw new ExpressionException('Invalid template result name: ' . $name);
    }
    $slot = $root === '$' ? '__dollar' : \str_replace('$', '_', $root);
    if (($scope === 'arguments' && !\in_array($slot, $formals, true))
        || ($scope === null && !\array_key_exists($slot, $vars) && \array_key_exists($root, $arguments ?? []))) {
        $arguments ??= [];
        set_variable_into($arguments, [$root, ...$parts], $value, $append);
        return [];
    }
    if ($componentSlot !== null && (\in_array($scope, ['variables', 'this'], true)
        || ($scope === null && !\array_key_exists($slot, $vars)))) {
        $property =& $componentSlot($slot);
        write_capture_value($property, $parts, $value, $append);
        return [];
    }
    $target = $vars[$slot] ?? null;
    write_capture_value($target, $parts, $value, $append);
    return [$slot => $target];
}

function write_capture_value(&$slot, string|array $path, $value, bool $append = false): void
{
    if (\is_string($path)) {
        $path = \array_values(\array_filter(\explode('.', \trim($path)), 'strlen'));
    }
    if ($path === []) {
        $slot = $append ? Value::string($slot ?? '') . $value : $value;
        return;
    }
    $slot ??= new Struct([]);
    set_variable_into($slot, $path, $value, $append);
}

/** Locate the native spelling among properties visible to the calling component. */
function capture_property_name(string $name, array $properties): string
{
    foreach ($properties as $property => $_) {
        if (\strcasecmp($property, $name) === 0) {
            return $property;
        }
    }
    return $name;
}

/** Nested write into array/ArrayAccess; creates Struct/[] intermediates as needed. */
function set_variable_into(&$bag, array $path, $value, bool $append = false)
{
    if (!$path) {
        return $value;
    }
    $keys = [];
    foreach ($path as $seg) {
        $keys[] = is_string($seg) ? strtolower($seg) : $seg;
    }
    $last = array_pop($keys);
    $cur = $bag;
    $stack = [];
    foreach ($keys as $lk) {
        $stack[] = [$cur, $lk];
        if (!isset($cur[$lk]) || (!is_array($cur[$lk]) && !$cur[$lk] instanceof \ArrayAccess)) {
            $cur[$lk] = class_exists(__NAMESPACE__ . '\\Struct', false) ? new Struct([]) : [];
        }
        $cur = $cur[$lk];
    }
    $cur[$last] = $append ? Value::string($cur[$last] ?? '') . $value : $value;
    // Write back through ArrayAccess parents (no PHP refs into objects).
    for ($i = count($stack) - 1; $i >= 0; $i--) {
        [$parent, $lk] = $stack[$i];
        $parent[$lk] = $cur;
        $cur = $parent;
    }
    $bag = $cur;
    return $value;
}

function get_variable($name, array $locals = [])
{
    $name = \trim((string) $name);
    if ($name === '') {
        throw new ExpressionException('Variable is undefined');
    }
    $parts = \preg_split('/\./', $name) ?: [$name];
    $root = \strtolower((string) $parts[0]);

    if ($locals !== []) {
        $scopePrefix = \count($parts) > 1 && \in_array($root, ['local', 'variables'], true);
        $path = $scopePrefix ? \array_slice($parts, 1) : $parts;
        $first = \strtolower((string) $path[0]);
        $isExplicitScope = \count($parts) > 1 && \in_array(
            $root,
            ['application', 'request', 'session', 'url', 'form', 'cookie', 'cgi', 'server'],
            true
        );
        if (!$isExplicitScope && \array_key_exists($first, $locals)) {
            $value = $locals[$first];
            foreach (\array_slice($path, 1) as $key) {
                $value = Access::property($value, $key);
            }
            return $value;
        }
    }

    // CF scopes (evaluate("cgi.SERVER_PORT"), request.*, …)
    if (\count($parts) > 1) {
        if ($root === 'cgi' || $root === 'server') {
            $key = \strtoupper(\implode('_', \array_slice($parts, 1)));
            if ($key !== '' && \array_key_exists($key, $_SERVER)) {
                return $_SERVER[$key];
            }
            // CF cgi keys are always defined — missing → empty string
            if ($root === 'cgi') {
                return '';
            }
            throw new ExpressionException('Variable ' . $name . ' is undefined');
        }
        $bag = match ($root) {
            'application' => ApplicationScope::bag(),
            'request' => Request::bag(),
            'session' => ($_SESSION ?? []),
            'url' => $_GET,
            'form' => $_POST,
            'cookie' => $_COOKIE,
            'variables' => ($GLOBALS['variables'] ?? []),
            default => null,
        };
        if ($bag !== null) {
            $cur = $bag;
            foreach (\array_slice($parts, 1) as $seg) {
                if (\is_array($cur) || $cur instanceof \ArrayAccess) {
                    $found = false;
                    foreach ($cur as $k => $v) {
                        if ((string) $k === $seg || (\is_string($k) && \strcasecmp($k, $seg) === 0)) {
                            $cur = $v;
                            $found = true;
                            break;
                        }
                    }
                    if (!$found) {
                        throw new ExpressionException('Variable ' . $name . ' is undefined');
                    }
                } else {
                    throw new ExpressionException('Variable ' . $name . ' is undefined');
                }
            }
            return $cur;
        }
    }

    $cur = $GLOBALS['variables'] ?? [];
    foreach ($parts as $seg) {
        if (\is_array($cur) || $cur instanceof \ArrayAccess) {
            $found = false;
            foreach ($cur as $k => $v) {
                if ((string) $k === $seg || (\is_string($k) && \strcasecmp($k, $seg) === 0)) {
                    $cur = $v;
                    $found = true;
                    break;
                }
            }
            if (!$found) {
                throw new ExpressionException('Variable ' . $name . ' is undefined');
            }
        } else {
            throw new ExpressionException('Variable ' . $name . ' is undefined');
        }
    }
    return $cur;
}

function session_invalidate(): bool
{
    if (session_status() === PHP_SESSION_NONE) {
        @session_start();
    }
    if (\function_exists(__NAMESPACE__.'\\session_fire_end') && \class_exists(__NAMESPACE__.'\\Kernel', false)) {
        session_fire_end(Kernel::hooks());
    } else {
        $_SESSION = [];
    }
    if (ini_get('session.use_cookies')) {
        $p = session_get_cookie_params();
        setcookie(session_name(), '', [
            'expires' => time() - 42000,
            'path' => $p['path'],
            'domain' => $p['domain'],
            'secure' => (bool) $p['secure'],
            'httponly' => (bool) $p['httponly'],
            'samesite' => $p['samesite'] ?? 'Lax',
        ]);
    }
    return @session_destroy();
}

function session_rotate(): bool
{
    if (session_status() === PHP_SESSION_NONE) {
        @session_start();
    }
    return session_regenerate_id(true);
}

function to_numeric($v)
{
    if (is_numeric($v)) {
        return $v + 0;
    }
    $s = trim(Value::string($v));
    if ($s !== '' && is_numeric($s)) {
        return $s + 0;
    }
    return 0;
}

function is_boolean_cf($v): bool
{
    if (\is_bool($v) || \is_numeric($v)) {
        return true;
    }
    return \is_string($v)
        && \in_array(\strtolower($v), ['true', 'false', 'yes', 'no'], true);
}

function is_simple_value($value): bool
{
    return \is_scalar($value) || $value instanceof \DateTimeInterface;
}

function is_object_cf($value): bool
{
    return \is_object($value)
        && !($value instanceof \DateTimeInterface)
        && !($value instanceof ArrayValue)
        && !($value instanceof Struct)
        && !($value instanceof \Doctrine\Common\Collections\Collection);
}
