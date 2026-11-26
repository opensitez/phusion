<?php
/**
 * Cf runtime group: struct / collection access
 * Keepable PHP API for converted apps.
 */
namespace Cf;

if (!\class_exists(__NAMESPACE__.'\\Struct', false)) {
    class Struct extends \ArrayObject
    {
        public $caseSensitive = false;
        public $ordered = false;

        public function __construct($input = [], $flags = 0, $iteratorClass = 'ArrayIterator')
        {
            parent::__construct($input, $flags, $iteratorClass);
        }
    }
}

/**
 * CF → PHP collection / member access.
 * Lists stay 1-based on the CF side; PHP storage is 0-based.
 */
final class Access
{
    public static function isList($a): bool
    {
        if ($a instanceof Struct) {
            return false;
        }
        $a = Value::toArray($a);
        return \is_array($a) && \array_is_list($a);
    }

    /**
     * Resolve a CF key/index to a PHP array key.
     * List indexes are CF 1-based (runtime); numeric literals are folded at transpile time.
     * String keys apply struct case policy.
     */
    public static function key($collection, $key)
    {
        if (self::isList($collection) && (\is_int($key) || \is_float($key) || (\is_string($key) && \preg_match('/^[+-]?\d+$/', \trim((string) $key))))) {
            $n = (int) $key;
            if ($n < 1) {
                throw new ExpressionException('Array index less than 1 is not valid');
            }
            return $n - 1;
        }
        if (\is_string($key)) {
            if (($collection instanceof Struct) && !empty($collection->caseSensitive)) {
                return $key;
            }
            return \strtolower($key);
        }
        return $key;
    }

    /** Read with a PHP 0-based list index (transpile-folded CF position). Throws on OOR. */
    public static function phpGet($collection, $phpIndex)
    {
        // Struct / map: folded numeric indexes address string keys ("42"), not list slots.
        if (!self::isList($collection)) {
            return self::get($collection, ((int) $phpIndex) + 1);
        }
        $k = (int) $phpIndex;
        $arr = Value::toArray($collection);
        if (!\array_key_exists($k, $arr)) {
            throw new ExpressionException('Array index out of range');
        }
        return $collection instanceof \ArrayObject ? $collection[$k] : $arr[$k];
    }

    public static function get($collection, $cfKey)
    {
        // `obj["name"]` / `obj[name](args)` on a component → member or method lookup.
        if (\is_object($collection) && !($collection instanceof \ArrayObject) && !($collection instanceof \ArrayAccess)
            && !($collection instanceof \stdClass) && \is_string($cfKey)) {
            return self::property($collection, $cfKey);
        }
        if (self::isList($collection)) {
            $k = self::key($collection, $cfKey);
            $arr = Value::toArray($collection);
            if (!\array_key_exists($k, $arr)) {
                throw new ExpressionException('Array index out of range');
            }
            return $collection instanceof \ArrayObject ? $collection[$k] : $arr[$k];
        }
        if ($collection instanceof \ArrayObject || \is_array($collection)) {
            if (\is_string($cfKey)) {
                if ($collection instanceof \ArrayObject) {
                    if ($collection->offsetExists($cfKey)) {
                        return $collection[$cfKey];
                    }
                } elseif (\array_key_exists($cfKey, $collection)) {
                    return $collection[$cfKey];
                }
                if (!(($collection instanceof Struct) && !empty($collection->caseSensitive))) {
                    foreach ($collection as $pk => $pv) {
                        if (\is_string($pk) && \strcasecmp($pk, $cfKey) === 0) {
                            return $pv;
                        }
                        if ((string) $pk === $cfKey) {
                            return $pv;
                        }
                    }
                    return null;
                }
                return null;
            }
            $k = self::key($collection, $cfKey);
            return $collection[$k] ?? null;
        }
        return $collection[self::key($collection, $cfKey)];
    }

    /** Mutate a CF collection. First arg is not by-ref so call sites may pass temporaries
     *  (`child(x)[1]=…`); ArrayObject/Struct/Query are object handles. */
    public static function set($collection, $cfKey, $value): void
    {
        if (self::isList($collection) && (\is_int($cfKey) || \is_float($cfKey) || (\is_string($cfKey) && \preg_match('/^[+-]?\d+$/', \trim((string) $cfKey))))) {
            $collection[self::key($collection, $cfKey)] = $value;
            return;
        }
        if (\is_string($cfKey)) {
            self::setProperty($collection, $cfKey, $value);
            return;
        }
        $collection[self::key($collection, $cfKey)] = $value;
    }

    /** `q.col[row]` — query column cell, else property then list/struct get. */
    public static function columnAt($object, string $name, $row)
    {
        if (\function_exists(__NAMESPACE__.'\\is_query') && is_query($object)) {
            return query_get_cell($object, $name, $row);
        }
        return self::get(self::property($object, $name), $row);
    }

    public static function setColumnAt($object, string $name, $row, $value): void
    {
        if (\function_exists(__NAMESPACE__.'\\is_query') && is_query($object)) {
            query_set_cell($object, $name, $value, $row);
            return;
        }
        $col = self::property($object, $name);
        self::set($col, $row, $value);
        // Re-store when the column was a by-value array copy.
        if (\is_array($col) && !($col instanceof \ArrayObject)) {
            self::setProperty($object, $name, $col);
        }
    }

    public static function property($object, string $name)
    {
        if (\function_exists(__NAMESPACE__.'\\is_query') && is_query($object)) {
            $lk = \strtolower($name);
            if ($lk === 'recordcount' || $lk === 'record_count') {
                return query_record_count($object);
            }
            if ($lk === 'columnlist' || $lk === 'column_list') {
                return query_column_list($object);
            }
            if ($lk === 'currentrow' || $lk === 'current_row') {
                return $object['currentrow'] ?? 1;
            }
            if (query_column_exists($object, $lk)) {
                $r = (int) ($object['currentrow'] ?? 1);
                if ($r < 1) {
                    $r = 1;
                }
                return query_get_cell($object, $lk, $r);
            }
            return null;
        }
        if (\is_object($object) && !($object instanceof \ArrayObject)) {
            if ($object instanceof \stdClass) {
                foreach ((array) $object as $pk => $pv) {
                    if (\strcasecmp((string) $pk, $name) === 0) {
                        return $pv;
                    }
                }
                return null;
            }
            foreach (\get_object_vars($object) as $pk => $_) {
                // The component `variables` scope is private to the instance.
                if ($pk === 'variables' && !($object instanceof \ArrayAccess)) {
                    continue;
                }
                if (\strcasecmp($pk, $name) === 0) {
                    return $object->$pk;
                }
            }
            // CF `obj.method()` — public methods are callable members (case-insensitive).
            foreach (\get_class_methods($object) as $m) {
                if (\strcasecmp($m, $name) === 0) {
                    return \Closure::fromCallable([$object, $m]);
                }
            }
            // Component `onMissingMethod(name, args)` handles undefined / inaccessible calls.
            if (!($object instanceof \ArrayAccess) && \method_exists($object, 'onMissingMethod')
                && \is_callable([$object, 'onMissingMethod'])) {
                return function (...$a) use ($object, $name) {
                    return $object->onMissingMethod($name, missing_method_args($a));
                };
            }
            // Magic / ArrayAccess proxies (e.g. CallerProxy).
            if ($object instanceof \ArrayAccess) {
                foreach ([$name, \strtolower($name)] as $cand) {
                    if ($object->offsetExists($cand)) {
                        return $object->offsetGet($cand);
                    }
                }
            } elseif (\method_exists($object, '__get')) {
                return $object->{$name};
            }
            return null;
        }
        if ($object instanceof \ArrayObject || \is_array($object)) {
            $cs = ($object instanceof Struct) && !empty($object->caseSensitive);
            foreach ($object as $pk => $pv) {
                if ($cs) {
                    if ((string) $pk === $name) {
                        return $pv;
                    }
                } elseif ((\is_string($pk) && \strcasecmp($pk, $name) === 0) || (string) $pk === $name) {
                    return $pv;
                }
            }
            return null;
        }
        return null;
    }

    /**
     * Read a property, creating an empty Struct when missing/non-struct.
     * Used for deep assignment chains (`request.item.detail.name = …`).
     */
    public static function ensureProperty($object, string $name)
    {
        $v = self::property($object, $name);
        if ($v === null || (!\is_array($v) && !($v instanceof \ArrayObject) && !($v instanceof \stdClass))) {
            $v = new Struct([]);
            self::setProperty($object, $name, $v);
        }
        return $v;
    }

    public static function setProperty($object, string $name, $value): void
    {
        if ($object === null) {
            throw new ExpressionException('Cannot set property on null');
        }
        if (\is_object($object) && !($object instanceof \ArrayObject) && !($object instanceof \stdClass)) {
            if ($object instanceof \ArrayAccess) {
                $object->offsetSet(\strtolower($name), $value);
                return;
            }
            foreach (\get_object_vars($object) as $pk => $_) {
                if ($pk === 'variables') {
                    continue;
                }
                if (\strcasecmp($pk, $name) === 0) {
                    $object->$pk = $value;
                    return;
                }
            }
            if (\strcasecmp($name, 'variables') === 0) {
                throw new ExpressionException('The variables scope of a component cannot be assigned externally');
            }
            $object->$name = $value;
            return;
        }
        if (($object instanceof Struct) && !empty($object->caseSensitive)) {
            $object[$name] = $value;
            return;
        }
        $found = null;
        if ($object instanceof \ArrayObject || \is_array($object)) {
            foreach ($object as $pk => $_) {
                if ((\is_string($pk) && \strcasecmp($pk, $name) === 0) || (string) $pk === $name) {
                    $found = $pk;
                    break;
                }
            }
        }
        if ($found !== null) {
            $object[$found] = $value;
        } else {
            $object[$name] = $value;
        }
    }

    /** Values for list arrays; keys for structs (CF for-in / cfloop array). */
    public static function iterate($collection)
    {
        if ($collection instanceof \ArrayObject) {
            $a = $collection->getArrayCopy();
            return \array_is_list($a) ? $a : \array_keys($a);
        }
        if (\is_array($collection) && !\array_is_list($collection)) {
            return \array_keys($collection);
        }
        return $collection;
    }
}

function struct_new($type = null) { $s = new Struct([]); $t = \strtolower(\trim((string)($type ?? ''))); if ($t === 'casesensitive' || $t === 'case-sensitive' || $t === 'case_sensitive') { $s->caseSensitive = true; } elseif ($t === 'ordered' || $t === 'orderedstruct') { $s->ordered = true; } return $s; }
function struct_is_case_sensitive($s) { return ($s instanceof Struct) && !empty($s->caseSensitive); }
function struct_clear(&$s) { if ($s instanceof \ArrayObject) { $s->exchangeArray([]); return true; } if (\is_array($s)) { foreach (\array_keys($s) as $k) unset($s[$k]); return true; } return false; }
function struct_append(&$dest, $src, $overwrite = true) { $src = as_array($src); $overwrite = to_bool($overwrite); $cs = struct_is_case_sensitive($dest); foreach ($src as $k => $v) { $found = null; if ($dest instanceof \ArrayObject || \is_array($dest)) { foreach ($dest as $dk => $_) { if ($cs) { if ((string)$dk === (string)$k) { $found = $dk; break; } } elseif ((\is_string($dk) && \is_string($k) && \strcasecmp($dk, $k) === 0) || (string)$dk === (string)$k) { $found = $dk; break; } } } if ($found !== null) { if ($overwrite) $dest[$found] = $v; } else { $dest[$k] = $v; } } return true; }
function struct_key_exists($s, $k) { $k = (string)$k; $cs = struct_is_case_sensitive($s); foreach (as_array($s) as $sk => $_) { if ($cs) { if ((string)$sk === $k) return true; } elseif ((\is_string($sk) && \strcasecmp($sk, $k) === 0) || (string)$sk === $k) return true; } return false; }
function struct_find($s, $k) { $k = (string)$k; $cs = struct_is_case_sensitive($s); foreach (as_array($s) as $sk => $sv) { if ($cs) { if ((string)$sk === $k) return $sv; } elseif ((\is_string($sk) && \strcasecmp($sk, $k) === 0) || (string)$sk === $k) return $sv; } throw new ExpressionException('Cannot find ' . $k . ' key in struct'); }
function struct_insert(&$s, $k, $v, $overwrite = false) { $k = (string)$k; $overwrite = to_bool($overwrite); $cs = struct_is_case_sensitive($s); $found = null; foreach (as_array($s) as $sk => $_) { if ($cs) { if ((string)$sk === $k) { $found = $sk; break; } } elseif ((\is_string($sk) && \strcasecmp($sk, $k) === 0) || (string)$sk === $k) { $found = $sk; break; } } if ($found !== null) { if (!$overwrite) { throw new ExpressionException('Cannot insert duplicate key into struct: ' . $k); } $s[$found] = $v; return true; } $s[$k] = $v; return true; }
function struct_update(&$s, $k, $v) { $k = (string)$k; $cs = struct_is_case_sensitive($s); foreach (as_array($s) as $sk => $_) { if ($cs) { if ((string)$sk === $k) { $s[$sk] = $v; return true; } } elseif ((\is_string($sk) && \strcasecmp($sk, $k) === 0) || (string)$sk === $k) { $s[$sk] = $v; return true; } } throw new ExpressionException('Cannot find ' . $k . ' key in struct'); }
function struct_copy($s) { $out = struct_new(struct_is_case_sensitive($s) ? 'casesensitive' : (($s instanceof Struct && !empty($s->ordered)) ? 'ordered' : null)); foreach (as_array($s) as $k => $v) { $out[$k] = $v; } return $out; }
function duplicate($v) {
    if ($v instanceof Struct) {
        $out = struct_copy($v);
        foreach (as_array($out) as $k => $sv) { $out[$k] = duplicate($sv); }
        return $out;
    }
    if (\function_exists(__NAMESPACE__.'\\is_query') && is_query($v)) {
        $copy = [];
        foreach ($v as $k => $sv) { $copy[$k] = duplicate($sv); }
        if (\is_array($copy['data'] ?? null)) {
            $copy['data'] = \array_map(static function ($row) { return duplicate($row); }, $copy['data']);
        }
        return query_wrap($copy);
    }
    if ($v instanceof \ArrayObject) {
        $out = new \ArrayObject([]);
        foreach ($v as $k => $sv) { $out[$k] = duplicate($sv); }
        return $out;
    }
    if (\is_array($v)) {
        $out = [];
        foreach ($v as $k => $sv) { $out[$k] = duplicate($sv); }
        return $out;
    }
    if (\is_object($v) && !($v instanceof \Closure) && !($v instanceof \Throwable) && \strncmp(\get_class($v), 'Cf\\', 3) !== 0) {
        $c = clone $v;
        foreach (\get_object_vars($c) as $pk => $pv) { $c->$pk = duplicate($pv); }
        return $c;
    }
    return $v;
}
function is_structish($v) { return ($v instanceof Struct) || ($v instanceof \stdClass) || (\is_array($v) && !\array_is_list($v)) || ($v instanceof \ArrayObject && !($v instanceof Struct) && !\array_is_list($v->getArrayCopy())); }
function struct_find_key($s, $key, $scope = 'one') { $key = (string)$key; $all = (\strtolower((string)$scope) === 'all'); $cs = struct_is_case_sensitive($s); $out = new \ArrayObject([]); $walk = null; $walk = function($node, $path) use (&$walk, &$out, $key, $all, $cs) { foreach (as_array($node) as $k => $v) { $match = $cs ? ((string)$k === $key) : (\is_string($k) && \strcasecmp($k, $key) === 0); if ($match) { $out[] = new Struct(['key' => (string)$k, 'path' => $path . '.' . $k, 'owner' => $node]); if (!$all) return true; } if (is_structish($v)) { if ($walk($v, $path . '.' . $k)) return true; } } return false; }; $walk($s, ''); return $out; }
function struct_find_value($s, $val, $scope = 'one') { $all = (\strtolower((string)$scope) === 'all'); $out = new \ArrayObject([]); $walk = null; $walk = function($node, $path) use (&$walk, &$out, $val, $all) { foreach (as_array($node) as $k => $v) { if (equals($v, $val)) { $out[] = new Struct(['key' => (string)$k, 'path' => $path . '.' . $k, 'owner' => $node, 'value' => $v]); if (!$all) return true; } if (is_structish($v)) { if ($walk($v, $path . '.' . $k)) return true; } } return false; }; $walk($s, ''); return $out; }
function query_row_data($q, $row) { $i = ((int)$row) - 1; if ($i < 0 || $i >= \count($q['data'])) throw new ExpressionException('queryRowData row out of range'); $src = $q['data'][$i]; $out = []; foreach ($q['columns'] as $c) { $out[\strtolower($c)] = $src[\strtolower($c)] ?? null; } return new Struct($out); }
function struct_each($s, $cb) { $map = as_array($s); $n = cb_arity($cb); foreach ($map as $k => $v) { if ($n >= 3) $cb($k, $v, $s); elseif ($n === 2) $cb($k, $v); else $cb($v); } return true; }
function struct_map($s, $cb) { $map = as_array($s); $n = cb_arity($cb); $out = struct_copy($s); foreach (as_array($out) as $k => $_) { unset($out[$k]); } foreach ($map as $k => $v) { if ($n >= 3) $out[$k] = $cb($k, $v, $s); elseif ($n === 2) $out[$k] = $cb($k, $v); else $out[$k] = $cb($v); } return $out; }
function struct_filter($s, $cb) { $map = as_array($s); $n = cb_arity($cb); $out = struct_copy($s); foreach (as_array($out) as $k => $_) { unset($out[$k]); } foreach ($map as $k => $v) { $ok = ($n >= 3) ? $cb($k, $v, $s) : (($n === 2) ? $cb($k, $v) : $cb($v)); if (to_bool($ok)) $out[$k] = $v; } return $out; }
function struct_reduce($s, $cb, $init = null) { $map = as_array($s); $n = cb_arity($cb); $hasInit = \func_num_args() >= 3; $keys = \array_keys($map); if (!$keys) return $hasInit ? $init : null; if ($hasInit) { $acc = $init; $start = 0; } else { $acc = $map[$keys[0]]; $start = 1; } for ($i = $start; $i < \count($keys); $i++) { $k = $keys[$i]; $v = $map[$k]; if ($n >= 4) $acc = $cb($acc, $k, $v, $s); elseif ($n === 3) $acc = $cb($acc, $k, $v); else $acc = $cb($acc, $k); } return $acc; }
function struct_delete(&$s, $k) { $k = (string)$k; $cs = struct_is_case_sensitive($s); if ($s instanceof \ArrayObject) { foreach ($s->getArrayCopy() as $sk => $_) { $match = $cs ? ((string)$sk === $k) : ((\is_string($sk) && \strcasecmp($sk, $k) === 0) || $sk === $k); if ($match) { $s->offsetUnset($sk); return true; } } return false; } foreach ($s as $sk => $_) { if ($cs ? ((string)$sk === $k) : (\is_string($sk) && \strcasecmp($sk, $k) === 0)) { $k = $sk; break; } } if (!\is_array($s) || !\array_key_exists($k, $s)) return false; unset($s[$k]); return true; }
function get_application_settings() {
    if (\class_exists(__NAMESPACE__ . '\\Config', false)) {
        $bag = Config::all();
    } elseif (\function_exists(__NAMESPACE__ . '\\app_settings_bag')) {
        $bag = app_settings_bag();
    } else {
        $bag = $GLOBALS['app_settings'] ?? [];
    }
    $out = [];
    foreach ($bag as $k => $v) {
        $out[$k] = $v;
    }
    if (!empty($GLOBALS['default_datasource']) && empty($out['datasource'])) {
        $out['datasource'] = $GLOBALS['default_datasource'];
    }
    if (!empty($GLOBALS['datasources'])) {
        $out['datasources'] = $GLOBALS['datasources'];
    }
    return new Struct($out);
}

// Thin aliases — prefer Access::* / Value::* in new code.
function is_list($a) { return Access::isList($a); }
function php_key($a, $i) { return Access::key($a, $i); }
function get($a, $i) { return Access::get($a, $i); }
function set(&$a, $i, $v) { Access::set($a, $i, $v); }
function prop($o, $k) { return Access::property($o, (string)$k); }
function prop_set(&$o, $k, $v) { Access::setProperty($o, (string)$k, $v); }

/** structGet("a.b.c"): first segment resolved from the variables scope (then other scopes), rest walked case-insensitively. */
function struct_get($path)
{
    $parts = \explode('.', (string)$path);
    $first = (string)\array_shift($parts);
    $found = false;
    $cur = null;
    $lookup = static function ($scope, string $key) use (&$found, &$cur): void {
        if ($found || !(\is_array($scope) || $scope instanceof \ArrayObject)) return;
        foreach ($scope as $k => $v) {
            if ((string)$k === $key || (\is_string($k) && \strcasecmp($k, $key) === 0)) { $found = true; $cur = $v; return; }
        }
    };
    $lookup($GLOBALS['variables'] ?? null, $first);
    foreach (['request', 'session', 'application', 'server', 'url', 'form', 'cookie', 'client'] as $sc) {
        if ($found) break;
        $lookup($GLOBALS[$sc] ?? ($GLOBALS['variables'][$sc] ?? null), $first);
    }
    if (!$found) {
        // `structGet("scope.key")` where scope is a named scope.
        $sc = \strtolower($first);
        if ($parts && \in_array($sc, ['variables', 'request', 'session', 'application', 'server', 'url', 'form', 'cookie', 'client'], true)) {
            $scopeVal = $sc === 'variables' ? ($GLOBALS['variables'] ?? null) : ($GLOBALS[$sc] ?? ($GLOBALS['variables'][$sc] ?? null));
            if ($scopeVal !== null) { $found = true; $cur = $scopeVal; }
        }
    }
    if (!$found) {
        throw new ExpressionException('Variable ' . $first . ' is undefined');
    }
    foreach ($parts as $seg) {
        $hit = false;
        if (\is_array($cur) || $cur instanceof \ArrayObject) {
            foreach ($cur as $k => $v) {
                if ((string)$k === $seg || (\is_string($k) && \strcasecmp($k, $seg) === 0)) { $cur = $v; $hit = true; break; }
            }
        }
        if (!$hit) {
            throw new ExpressionException('Cannot find ' . $seg . ' in path ' . $path);
        }
    }
    return $cur;
}
