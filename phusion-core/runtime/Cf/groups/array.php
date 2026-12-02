<?php
/** Cf runtime group: array — source of truth; embedded into phusion. */
namespace Cf;

/** Build a mutable CF list from native PHP array storage. */
function array_value(array $items = []): ArrayValue
{
    return new ArrayValue($items);
}

/** An explicitly dimensioned CF array, stored with native PHP offsets. */
final class DimensionedArray extends ArrayValue
{
    public function __construct(private int $dimension)
    {
        parent::__construct([]);
    }

    public function getDimension(): int
    {
        return $this->dimension;
    }

    public function &offsetGet(mixed $key): mixed
    {
        $key = self::position($key);
        if (!parent::offsetExists($key)) {
            if ($this->dimension === 1) {
                throw new ExpressionException('Array index out of range');
            }
            $this->fillThrough($key);
        }
        return parent::offsetGet($key);
    }

    public function offsetSet(mixed $key, mixed $value): void
    {
        $key = $key === null ? $this->count() : self::position($key);
        $this->checkElement($value);
        $this->fillThrough($key - 1);
        parent::offsetSet($key, $value);
    }

    public function exchangeArray(array $array): array
    {
        $items = \array_values(as_array($array));
        foreach ($items as $key => $value) {
            if ($value === null && $this->dimension > 1) {
                $items[$key] = $this->emptyElement();
            } else {
                $this->checkElement($value);
            }
        }
        return parent::exchangeArray($items);
    }

    private static function position(mixed $key): int
    {
        if (!(\is_int($key) || (\is_string($key) && \preg_match('/^\d+$/D', $key))) || (int) $key < 0) {
            throw new ExpressionException('Invalid array index');
        }
        return (int) $key;
    }

    private function checkElement(mixed $value): void
    {
        if ($this->dimension > 1 && !array_has_dimension($value, $this->dimension - 1)) {
            throw new ExpressionException('Expected an array with ' . ($this->dimension - 1) . ' dimensions');
        }
    }

    private function fillThrough(int $key): void
    {
        for ($i = $this->count(); $i <= $key; ++$i) {
            parent::offsetSet($i, $this->emptyElement());
        }
    }

    private function emptyElement(): mixed
    {
        return $this->dimension === 1 ? null : new self($this->dimension - 1);
    }
}

function array_new($dimension = 1): ArrayValue
{
    if (!\is_numeric($dimension) || (int) $dimension > 3) {
        throw new ExpressionException('Array dimension must be between 1 and 3');
    }
    $dimension = (int) $dimension;
    return $dimension <= 1 ? array_value() : new DimensionedArray($dimension);
}

function array_has_dimension($array, $dimension): bool
{
    if ($array instanceof DimensionedArray) {
        return $array->getDimension() === (int) $dimension;
    }
    return (int) $dimension === 1 && is_list($array);
}

/** Length of CF array / binary (byte string). */
function array_len($arr)
{
    if ($arr === null || $arr === false || $arr === '') {
        return 0;
    }
    if ($arr instanceof Binary) {
        return \strlen($arr->bytes);
    }
    if (\is_string($arr)) {
        return \strlen($arr);
    }
    $a = as_array($arr);
    return \is_countable($a) ? \count($a) : 0;
}
function array_sort($arr, $sort = 'text', $order = 'asc') { $data = as_array($arr); $sort = \strtolower((string)$sort); $desc = \strtolower((string)$order) === 'desc'; if ($sort === 'numeric') { \usort($data, function($x,$y){ return ((float)$x <=> (float)$y); }); } elseif ($sort === 'textnocase') { \usort($data, function($x,$y){ return \strcasecmp((string)$x,(string)$y); }); } else { \usort($data, function($x,$y){ return \strcmp((string)$x,(string)$y); }); } if ($desc) $data = array_reverse($data); if ($arr instanceof ArrayValue) { $arr->exchangeArray($data); } else { foreach ($data as $i => $v) { $arr[$i] = $v; } \array_splice($arr, \count($data)); } return true; }
/** Positions are PHP 0-based (codegen folds CF 1-based literals / emits `pos - 1`). */
function array_slice($arr, $offset, $length = null) { $arr = as_array($arr); $offset = (int)$offset; $slice = ($length === null) ? \array_slice($arr, $offset) : \array_slice($arr, $offset, (int)$length); return new ArrayValue(\array_values($slice)); }
function array_append($arr, $val, $merge = false) { if ($merge && (\is_array($val) || $val instanceof ArrayValue)) { foreach ($val as $v) { $arr[] = $v; } } else { $arr[] = $val; } return true; }
function array_prepend($arr, $val) { $data = as_array($arr); array_unshift($data, $val); if ($arr instanceof ArrayValue) { $arr->exchangeArray($data); } else { for ($i = \count($data) - 1; $i >= 0; $i--) { $arr[$i] = $data[$i]; } } return true; }
function array_insert_at($arr, $pos, $val) { $data = as_array($arr); \array_splice($data, (int)$pos, 0, [$val]); if ($arr instanceof ArrayValue) { $arr->exchangeArray(\array_values($data)); } else { foreach (\array_values($data) as $i => $v) { $arr[$i] = $v; } } return true; }
function array_delete_at($arr, $pos) { $pos = (int)$pos; $data = as_array($arr); \array_splice($data, $pos, 1); if ($arr instanceof ArrayValue) { $arr->exchangeArray(\array_values($data)); } else { \array_splice($arr, $pos, 1); } return true; }
function array_delete($arr, $val, $nocase = false) { $data = as_array($arr); foreach ($data as $i => $v) { $match = $nocase ? (\strcasecmp((string)$v,(string)$val)===0) : ($v == $val); if ($match) { \array_splice($data, $i, 1); if ($arr instanceof ArrayValue) { $arr->exchangeArray(\array_values($data)); } else { \array_splice($arr, $i, 1); } return true; } } return false; }
function array_resize($arr, $size) { $size = (int)$size; if ($arr instanceof ArrayValue) { $data = as_array($arr); if ($size < \count($data)) { $data = \array_slice($data, 0, $size); } else { while (\count($data) < $size) { $data[] = null; } } $arr->exchangeArray($data); } else { $n = \count($arr); if ($size < $n) { \array_splice($arr, $size); } else { while (\count($arr) < $size) { $arr[] = null; } } } return true; }
function array_set($arr, $from, $to, $val) { $from = (int)$from; $to = (int)$to; for ($i = $from; $i <= $to; $i++) { $arr[$i] = $val; } return true; }
function array_swap($arr, $i, $j) { $i=(int)$i; $j=(int)$j; $t=$arr[$i]; $arr[$i]=$arr[$j]; $arr[$j]=$t; return true; }
/**
 * Declared callback arity (formals only). UDFs/closures are emitted as
 * `function($a, $b = …, ...$arguments)` — ignore the trailing CF bag.
 */
function cb_arity($cb)
{
    try {
        $count = static function ($r): int {
            $n = $r->getNumberOfParameters();
            return $r->isVariadic() ? max(0, $n - 1) : $n;
        };
        if ($cb instanceof \Closure || (\is_object($cb) && \method_exists($cb, '__invoke'))) {
            return $count(new \ReflectionFunction($cb));
        }
        if (\is_string($cb) && \function_exists($cb)) {
            return $count(new \ReflectionFunction($cb));
        }
        if (\is_array($cb)) {
            return $count(new \ReflectionMethod($cb[0], $cb[1]));
        }
    } catch (\Throwable $e) {
    }
    return 1;
}
function array_each($arr, $cb) { $i = 1; $n = cb_arity($cb); foreach ($arr as $v) { if ($n >= 3) { $cb($v, $i, $arr); } elseif ($n === 2) { $cb($v, $i); } else { $cb($v); } $i++; } return true; }
function array_map($arr, $cb) { $data = as_array($arr); $n = cb_arity($cb); $out = []; $i = 1; foreach ($data as $v) { if ($n >= 3) $out[] = $cb($v, $i, $arr); elseif ($n === 2) $out[] = $cb($v, $i); else $out[] = $cb($v); $i++; } return new ArrayValue($out); }
function array_filter($arr, $cb) { $data = as_array($arr); $n = cb_arity($cb); $out = []; $i = 1; foreach ($data as $v) { $ok = ($n >= 3) ? $cb($v, $i, $arr) : (($n === 2) ? $cb($v, $i) : $cb($v)); if (to_bool($ok)) $out[] = $v; $i++; } return new ArrayValue($out); }
function array_reduce($arr, $cb, $init = null)
{
    $acc = $init;
    $arity = cb_arity($cb);
    foreach (\array_values(as_array($arr)) as $index => $value) {
        $acc = match (true) {
            $arity >= 4 => $cb($acc, $value, $index + 1, $arr),
            $arity === 3 => $cb($acc, $value, $index + 1),
            default => $cb($acc, $value),
        };
    }
    return $acc;
}
function array_every($arr, $cb) { $data = as_array($arr); if (!$data) return false; $n = cb_arity($cb); $i = 1; foreach ($data as $v) { $ok = ($n >= 3) ? $cb($v, $i, $arr) : (($n === 2) ? $cb($v, $i) : $cb($v)); if (!to_bool($ok)) return false; $i++; } return true; }
function array_some($arr, $cb) { $data = as_array($arr); if (!$data) return false; $n = cb_arity($cb); $i = 1; foreach ($data as $v) { $ok = ($n >= 3) ? $cb($v, $i, $arr) : (($n === 2) ? $cb($v, $i) : $cb($v)); if (to_bool($ok)) return true; $i++; } return false; }
function array_contains_nocase($arr, $val) { foreach ($arr as $v) { if (\strcasecmp((string)$v, (string)$val) === 0) return true; } return false; }

function array_find($array, $needle, bool $nocase = false): int
{
    $position = 0;
    foreach (as_array($array) as $value) {
        $position++;
        $matches = match (true) {
            $needle instanceof \Closure => to_bool($needle($value)),
            $nocase && \is_string($value) && \is_string($needle) => \strcasecmp($value, $needle) === 0,
            default => $value === $needle,
        };
        if ($matches) {
            return $position;
        }
    }
    return 0;
}

/** CF 1-based positions of all matches. */
function array_find_all($arr, $val, bool $nocase = false): ArrayValue
{
    $out = [];
    $i = 1;
    foreach (as_array($arr) as $v) {
        $ok = $nocase ? (\strcasecmp((string) $v, (string) $val) === 0) : ($v == $val);
        if ($ok) {
            $out[] = $i;
        }
        $i++;
    }
    return new ArrayValue($out);
}

function array_find_all_nocase($arr, $val): ArrayValue
{
    return array_find_all($arr, $val, true);
}

function array_merge_cf($a, $b): ArrayValue
{
    return new ArrayValue(\array_merge(\array_values(as_array($a)), \array_values(as_array($b))));
}

function array_median($arr)
{
    $nums = [];
    foreach (as_array($arr) as $v) {
        if (\is_numeric($v)) {
            $nums[] = (float) $v;
        }
    }
    $n = \count($nums);
    if ($n === 0) {
        return 0;
    }
    \sort($nums, \SORT_NUMERIC);
    $mid = intdiv($n, 2);
    return $n % 2 ? $nums[$mid] : (($nums[$mid - 1] + $nums[$mid]) / 2);
}

function array_index_exists($arr, $index): bool
{
    $i = (int) $index;
    if ($i < 1) {
        return false;
    }
    return $i <= \count(as_array($arr));
}

function array_is_defined($arr, $index): bool
{
    if (!array_index_exists($arr, $index)) {
        return false;
    }
    $data = \array_values(as_array($arr));
    $v = $data[(int) $index - 1] ?? null;
    return $v !== null;
}

function array_to_struct($arr): Struct
{
    $s = new Struct();
    $i = 1;
    foreach (as_array($arr) as $v) {
        $s[(string) $i] = $v;
        $i++;
    }
    return $s;
}
