<?php
/**
 * Cf runtime group: struct / collection access
 * Keepable PHP API for converted apps.
 */
namespace Cf;

if (!\class_exists(__NAMESPACE__.'\\Struct', false)) {
    /**
     * CF struct as a PHP map with clean `$s['key']` ArrayAccess.
     *
     * @param bool $caseSensitive false (default) → CF-style case-insensitive keys,
     *                            preserving first-inserted spelling on iteration.
     */
    class Struct implements \ArrayAccess, \IteratorAggregate, \Countable, \JsonSerializable
    {
        public bool $caseSensitive = false;
        public bool $ordered = false;

        /** @var array<int|string, mixed> displayKey => value */
        private array $data = [];

        /** @var array<string, int|string> lowercase => displayKey (CI mode only) */
        private array $index = [];

        /**
         * @param array|\Traversable|Struct|null $input
         * @param bool|int $caseSensitive bool flag; int ignored (legacy collection flags)
         */
        public function __construct($input = [], $caseSensitive = false)
        {
            if (\is_int($caseSensitive)) {
                $caseSensitive = false; // legacy collection flags
            }
            $this->caseSensitive = (bool) $caseSensitive;

            if ($input instanceof self) {
                $this->caseSensitive = $input->caseSensitive;
                $this->ordered = $input->ordered;
                foreach ($input->data as $k => $v) {
                    $this->offsetSet($k, $v);
                }
                return;
            }
            if ($input instanceof \Traversable) {
                foreach ($input as $k => $v) {
                    $this->offsetSet($k, $v);
                }
                return;
            }
            if (\is_array($input)) {
                foreach ($input as $k => $v) {
                    $this->offsetSet($k, $v);
                }
            }
        }

        public function getArrayCopy(): array
        {
            return $this->data;
        }

        public function exchangeArray($input): array
        {
            $old = $this->data;
            $this->data = [];
            $this->index = [];
            if ($input instanceof \Traversable || \is_array($input)) {
                foreach ($input as $k => $v) {
                    $this->offsetSet($k, $v);
                }
            }
            return $old;
        }

        public function count(): int
        {
            return \count($this->data);
        }

        public function __call(string $name, array $arguments): mixed
        {
            return Member::callWithArgs($this, $name, $arguments);
        }

        public function getIterator(): \Traversable
        {
            return new \ArrayIterator($this->data);
        }

        public function jsonSerialize(): mixed
        {
            return $this->data;
        }

        /** Resolve request key → existing display key, or null if missing. */
        private function resolveKey($offset): int|string|null
        {
            if ($offset instanceof \Stringable) {
                $offset = (string) $offset;
            }
            if (\is_int($offset) || (\is_string($offset) && \preg_match('/^[+-]?\d+$/', $offset))) {
                return \array_key_exists($offset, $this->data) ? $offset : null;
            }
            if (!\is_string($offset) && !\is_int($offset) && !\is_float($offset) && !\is_bool($offset)) {
                return null;
            }
            $key = (string) $offset;
            if ($this->caseSensitive) {
                return \array_key_exists($key, $this->data) ? $key : null;
            }
            $lk = \strtolower($key);
            return $this->index[$lk] ?? null;
        }

        public function offsetExists($offset): bool
        {
            return $this->resolveKey($offset) !== null;
        }

        public function &offsetGet($offset): mixed
        {
            $k = $this->resolveKey($offset);
            if ($k === null) {
                // No auto-vivify on read (breaks isset/`??`). Nested writes need the
                // intermediate key created first; return by ref when it exists.
                $null = null;
                return $null;
            }
            return $this->data[$k];
        }

        public function offsetSet($offset, $value): void
        {
            if ($offset === null) {
                $this->data[] = $value;
                return;
            }
            if ($offset instanceof \Stringable) {
                $offset = (string) $offset;
            }
            if (\is_int($offset) || (\is_string($offset) && \preg_match('/^[+-]?\d+$/', (string) $offset))) {
                // PHP already normalizes canonical integer keys and preserves strings such as "01".
                $this->data[$offset] = $value;
                return;
            }
            $key = (string) $offset;
            if ($this->caseSensitive) {
                $this->data[$key] = $value;
                return;
            }
            $lk = \strtolower($key);
            if (isset($this->index[$lk])) {
                $display = $this->index[$lk];
                $this->data[$display] = $value;
            } else {
                $this->data[$key] = $value;
                $this->index[$lk] = $key;
            }
        }

        public function offsetUnset($offset): void
        {
            $k = $this->resolveKey($offset);
            if ($k === null) {
                return;
            }
            unset($this->data[$k]);
            if (!$this->caseSensitive && \is_string($k)) {
                unset($this->index[\strtolower($k)]);
            }
        }
    }
}

/**
 * CF → PHP collection / member access.
 * Lists stay 1-based on the CF side; PHP storage is 0-based.
 */
/** Named CFC functions remain receiver-relative when installed on another component. */
final class ComponentMethodValue
{
    private static ?\WeakMap $methods = null;

    public static function mark(\Closure $method): \Closure
    {
        self::$methods ??= new \WeakMap();
        self::$methods[$method] = true;
        return $method;
    }

    public static function bind($value, object $receiver)
    {
        if ($value instanceof \Closure && isset(self::$methods[$value])) {
            return self::mark($value->bindTo($receiver, $receiver));
        }
        return $value;
    }
}

/** Expose a generated component's public members through CF struct syntax. */
trait ComponentMembers
{
    public function __call($name, $args)
    {
        $method = Access::injectedMethod($this, $name);
        if ($method === null) {
            throw new ExpressionException('No matching Method [' . $name . '] found');
        }
        return apply($method, $args);
    }

    public function offsetExists(mixed $key): bool
    {
        return Access::publicMemberName($this, (string) $key) !== null;
    }

    public function &offsetGet(mixed $key): mixed
    {
        $member = Access::publicMemberName($this, (string) $key);
        if ($member !== null) {
            return $this->$member;
        }
        $value = Access::property($this, (string) $key);
        return $value;
    }

    public function offsetSet(mixed $key, mixed $value): void
    {
        $member = Access::publicMemberName($this, (string) $key) ?? \strtolower((string) $key);
        $this->$member = $value;
    }

    public function offsetUnset(mixed $key): void
    {
        $member = Access::publicMemberName($this, (string) $key);
        if ($member !== null) {
            unset($this->$member);
        }
    }
}

final class Access
{
    private static ?\WeakMap $privateMembers = null;

    public static function setMemberVisibility(object $object, string $name, bool $public): void
    {
        self::$privateMembers ??= new \WeakMap();
        $members = self::$privateMembers[$object] ?? [];
        $name = \strtolower($name);
        if ($public) {
            unset($members[$name]);
        } else {
            $members[$name] = true;
        }
        self::$privateMembers[$object] = $members;
    }

    public static function isPublicMember(object $object, string $name): bool
    {
        return $name !== 'variables' && !isset(self::$privateMembers[$object][\strtolower($name)]);
    }

    public static function injectedMethod(object $component, string $name): ?callable
    {
        $member = self::publicMemberName($component, $name);
        if ($member === null || !\is_callable($component->$member)) {
            return null;
        }
        return ComponentMethodValue::bind($component->$member, $component);
    }

    public static function publicMemberName(object $component, string $name): ?string
    {
        foreach (\get_object_vars($component) as $member => $_) {
            if (self::isPublicMember($component, $member) && \strcasecmp($member, $name) === 0) {
                return $member;
            }
        }
        return null;
    }

    public static function componentVariable(object $component, $name, array $fields, array $methods)
    {
        $name = (string) $name;
        $value = self::get($fields, $name);
        if ($value !== null) {
            return ComponentMethodValue::bind($value, $component);
        }
        foreach ($methods as $method) {
            if (!\str_starts_with($method, '__') && \strcasecmp($method, $name) === 0) {
                return (new \ReflectionMethod($component, $method))->getClosure($component);
            }
        }
        return null;
    }

    public static function componentVariables(object $component, array $fields, array $methods): array
    {
        $values = \array_change_key_case($fields, \CASE_LOWER);
        foreach ($methods as $method) {
            $key = \strtolower($method);
            if (!\str_starts_with($key, '__') && !isset($values[$key])
                && !\in_array($key, ['offsetget', 'offsetexists', 'offsetset', 'offsetunset'], true)) {
                $values[$key] = (new \ReflectionMethod($component, $method))->getClosure($component);
            }
        }
        return $values;
    }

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
     * String keys: Struct handles case via ArrayAccess — return the key as given.
     */
    public static function key($collection, $key)
    {
        if ($key instanceof \Stringable) {
            $key = (string) $key;
        }
        if (self::isList($collection) && (\is_int($key) || \is_float($key) || (\is_string($key) && \preg_match('/^[+-]?\d+$/', \trim((string) $key))))) {
            $n = (int) $key;
            if ($n < 1) {
                throw new ExpressionException('Array index less than 1 is not valid');
            }
            return $n - 1;
        }
        if ($collection instanceof Struct) {
            return $key;
        }
        if (\is_string($key)) {
            return \strtolower($key);
        }
        return $key;
    }

    /** Dot notation has a compiled spelling for CF structs. Native bags retain their keys. */
    public static function dotKey($collection, string $name): string|int
    {
        if ($collection instanceof Struct) {
            return $name;
        }
        $key = \strtolower($name);
        if (\is_array($collection) || $collection instanceof ArrayValue) {
            if (isset($collection[$key])) {
                return $key;
            }
            foreach ($collection as $existing => $_) {
                if ((\is_string($existing) && \strcasecmp($existing, $name) === 0)
                    || (string) $existing === $name) {
                    return $existing;
                }
            }
        }
        return $key;
    }

    public static function dot($collection, string $name)
    {
        if ($collection instanceof \ArrayAccess) {
            return $collection[self::dotKey($collection, $name)];
        }
        if (\is_array($collection)) {
            return $collection[self::dotKey($collection, $name)] ?? null;
        }
        return self::property($collection, $name);
    }

    /** Resolve a writable intermediate field once, including for native PHP arrays. */
    public static function &dotSlot(&$collection, string $name)
    {
        $key = $collection === null ? $name : self::dotKey($collection, $name);
        return self::writableSlot($collection, $key);
    }

    public static function &indexSlot(&$collection, $index)
    {
        $key = $collection === null ? $index : self::key($collection, $index);
        return self::writableSlot($collection, $key);
    }

    private static function &writableSlot(&$collection, $key)
    {
        if ($collection === null) {
            $collection = new Struct();
        }
        if (!isset($collection[$key])) {
            $collection[$key] = new Struct();
        }
        return $collection[$key];
    }

    public static function setDot(&$collection, string $name, $value): void
    {
        if ($collection === null) {
            $collection = new Struct();
        }
        if (\is_array($collection) || $collection instanceof \ArrayAccess) {
            $collection[self::dotKey($collection, $name)] = $value;
        } else {
            self::setProperty($collection, $name, $value);
        }
    }

    /** Read with a PHP 0-based list index (transpile-folded CF position). Throws on OOR. */
    public static function phpGet($collection, $phpIndex)
    {
        if ($collection instanceof DimensionedArray) {
            return $collection[$phpIndex];
        }
        // Struct / map: folded numeric indexes address string keys ("42"), not list slots.
        if (!self::isList($collection)) {
            return self::get($collection, ((int) $phpIndex) + 1);
        }
        $k = (int) $phpIndex;
        $arr = Value::toArray($collection);
        if (!\array_key_exists($k, $arr)) {
            throw new ExpressionException('Array index out of range');
        }
        return $collection instanceof ArrayValue ? $collection[$k] : $arr[$k];
    }

    public static function get($collection, $cfKey)
    {
        if ($cfKey instanceof \Stringable) {
            $cfKey = (string) $cfKey;
        }
        if ($collection instanceof DimensionedArray) {
            return $collection[self::key($collection, $cfKey)];
        }
        // Struct: ArrayAccess owns case policy — no scan.
        if ($collection instanceof Struct) {
            return $collection[$cfKey];
        }
        // `obj["name"]` / `obj[name](args)` on a component → member or method lookup.
        if (\is_object($collection) && !($collection instanceof ArrayValue)
            && !($collection instanceof \stdClass) && \is_string($cfKey)) {
            return self::property($collection, $cfKey);
        }
        if (self::isList($collection)) {
            $k = self::key($collection, $cfKey);
            $arr = Value::toArray($collection);
            if (!\array_key_exists($k, $arr)) {
                throw new ExpressionException('Array index out of range');
            }
            return $collection instanceof ArrayValue ? $collection[$k] : $arr[$k];
        }
        if ($collection instanceof ArrayValue || \is_array($collection)) {
            if (\is_string($cfKey)) {
                if ($collection instanceof ArrayValue) {
                    if ($collection->offsetExists($cfKey)) {
                        return $collection[$cfKey];
                    }
                } elseif (\array_key_exists($cfKey, $collection)) {
                    return $collection[$cfKey];
                }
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
            $k = self::key($collection, $cfKey);
            return $collection[$k] ?? null;
        }
        return $collection[self::key($collection, $cfKey)] ?? null;
    }

    /** Mutate a CF collection. First arg is not by-ref so call sites may pass temporaries
     *  (`child(x)[1]=…`); ArrayValue/Struct/Query are object handles. */
    public static function set($collection, $cfKey, $value): void
    {
        if ($collection instanceof Struct) {
            $collection[$cfKey] = $value;
            return;
        }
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
    public static function columnAt($object, string $name, $row, bool $preserveKeyCase = false)
    {
        if ($object instanceof \DOMNode && \function_exists(__NAMESPACE__ . '\\xml_get')) {
            return xml_get($object, $name, $row);
        }
        if (\function_exists(__NAMESPACE__.'\\is_query') && is_query($object)) {
            return query_get_cell($object, $name, $row);
        }
        $key = $preserveKeyCase ? $name : \strtoupper($name);
        return self::get(self::property($object, $key), $row);
    }

    public static function setColumnAt($object, string $name, $row, $value, bool $preserveKeyCase = false): void
    {
        if (\function_exists(__NAMESPACE__.'\\is_query') && is_query($object)) {
            query_set_cell($object, $name, $value, $row);
            return;
        }
        $name = $preserveKeyCase ? $name : \strtoupper($name);
        $col = self::property($object, $name);
        if ($col === null) {
            $col = new Struct([]);
            self::setProperty($object, $name, $col);
        }
        self::set($col, $row, $value);
        // Re-store when the column was a by-value array copy.
        if (\is_array($col) && !($col instanceof ArrayValue)) {
            self::setProperty($object, $name, $col);
        }
    }

    /**
     * Soft CF access checks for MetaAttr(roles= / access=package) before member invoke.
     * Package: only enforced between different App\ namespaces (pages may still call).
     */
    public static function assertMethodAllowed($object, string $method): void
    {
        if (!\is_object($object) || !\class_exists(__NAMESPACE__ . '\\MetaAttr', false)) {
            return;
        }
        try {
            $rc = new \ReflectionClass($object);
            $rm = null;
            foreach ($rc->getMethods() as $m) {
                if (\strcasecmp($m->getName(), $method) === 0) {
                    $rm = $m;
                    break;
                }
            }
            if ($rm === null) {
                return;
            }
            $attrs = $rm->getAttributes(MetaAttr::class);
            if (!$attrs) {
                return;
            }
            /** @var MetaAttr $a */
            $a = $attrs[0]->newInstance();
            if ($a->roles !== null && $a->roles !== '' && \function_exists(__NAMESPACE__ . '\\user_has_roles')) {
                if (!user_has_roles($a->roles)) {
                    throw new ExpressionException('User is not in required role(s) for method ' . $method);
                }
            }
            if (($a->access ?? '') === 'package') {
                $objNs = $rc->getNamespaceName();
                $callerNs = null;
                foreach (\debug_backtrace(\DEBUG_BACKTRACE_IGNORE_ARGS, 8) as $frame) {
                    if (!empty($frame['class']) && \strcasecmp((string) $frame['class'], $rc->getName()) !== 0) {
                        $callerNs = (new \ReflectionClass($frame['class']))->getNamespaceName();
                        break;
                    }
                }
                // Soft: only when another App\ class in a different namespace calls in.
                if ($callerNs !== null
                    && \stripos($objNs, 'App') === 0
                    && \stripos($callerNs, 'App') === 0
                    && \strcasecmp($objNs, $callerNs) !== 0) {
                    throw new ExpressionException('Package method ' . $method . ' is not accessible from ' . $callerNs);
                }
            }
        } catch (ExpressionException $e) {
            throw $e;
        } catch (\Throwable $e) {
            // Reflection / attribute failures are non-fatal for soft checks.
        }
    }

    /** Check the caller of a CF private override that shares a PHP virtual method slot. */
    public static function canCallPrivateOverride(object $receiver): bool
    {
        $frames = \debug_backtrace(\DEBUG_BACKTRACE_IGNORE_ARGS | \DEBUG_BACKTRACE_PROVIDE_OBJECT);
        foreach (\array_slice($frames, 2) as $frame) {
            $caller = $frame['class'] ?? $frame['function'];
            if (\str_starts_with($caller, __NAMESPACE__ . '\\')) {
                continue;
            }
            $callerObject = $frame['object'] ?? null;
            return $callerObject === $receiver
                || ($callerObject !== null && \get_class($callerObject) === \get_class($receiver));
        }
        return false;
    }

    public static function inaccessiblePrivateOverride(object $receiver, string $method, array $args)
    {
        if (\method_exists($receiver, 'onMissingMethod') && \is_callable([$receiver, 'onMissingMethod'])) {
            return $receiver->onMissingMethod($method, missing_method_args($args));
        }
        throw new ExpressionException('Private method ' . $method . ' is not accessible');
    }

    public static function property($object, string $name)
    {
        // Native DOM: child element by name (`doc.library`). Special CF members are
        // rewritten at emit time to documentElement / nodeName / xml_text / ….
        if ($object instanceof \DOMNode && \function_exists(__NAMESPACE__.'\\xml_get')) {
            return xml_get($object, $name);
        }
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
        if ($object instanceof Struct) {
            return $object[$name];
        }
        if (\is_object($object) && !($object instanceof ArrayValue)) {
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
                if (!self::isPublicMember($object, $pk)) {
                    continue;
                }
                if (\strcasecmp($pk, $name) === 0) {
                    return ComponentMethodValue::bind($object->$pk, $object);
                }
            }
            // CF `obj.method()` — public methods are callable members (case-insensitive).
            foreach (\get_class_methods($object) as $m) {
                if (\strcasecmp($m, $name) === 0) {
                    $factory = '__cfMethodValue_' . $m;
                    if (\method_exists($object, $factory)) {
                        return (new \ReflectionMethod($object, $factory))->invoke($object);
                    }
                    return \Closure::fromCallable([$object, $m]);
                }
            }
            // Magic / ArrayAccess proxies (e.g. CallerProxy).
            if ($object instanceof \ArrayAccess && $object->offsetExists($name)) {
                return $object->offsetGet($name);
            }
            // Component `onMissingMethod(name, args)` handles undefined / inaccessible calls.
            if (\method_exists($object, 'onMissingMethod')
                && \is_callable([$object, 'onMissingMethod'])) {
                return function (...$a) use ($object, $name) {
                    return $object->onMissingMethod($name, missing_method_args($a));
                };
            }
            if (!($object instanceof \ArrayAccess) && \method_exists($object, '__get')) {
                return $object->{$name};
            }
            return null;
        }
        if ($object instanceof ArrayValue || \is_array($object)) {
            foreach ($object as $pk => $pv) {
                if ((\is_string($pk) && \strcasecmp($pk, $name) === 0) || (string) $pk === $name) {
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
        if ($v === null || (!\is_array($v) && !($v instanceof ArrayValue) && !($v instanceof \stdClass))) {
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
        if ($object instanceof Struct) {
            $object[$name] = $value;
            return;
        }
        if (\is_object($object) && !($object instanceof ArrayValue) && !($object instanceof \stdClass)) {
            if ($object instanceof \ArrayAccess) {
                $object->offsetSet($name, $value);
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
        $found = null;
        if ($object instanceof ArrayValue || \is_array($object)) {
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
        if ($collection instanceof Struct) {
            return \array_keys($collection->getArrayCopy());
        }
        if ($collection instanceof ArrayValue) {
            $a = $collection->getArrayCopy();
            return \array_is_list($a) ? $a : \array_keys($a);
        }
        if (\is_array($collection) && !\array_is_list($collection)) {
            return \array_keys($collection);
        }
        return $collection;
    }
}

/**
 * CF member-function dispatch: `"hi".len()`, `arr.map(cb)`, `st.keyExists(k)`,
 * plus CFC methods and callable struct/array keys.
 */
final class Member
{
    /** Lucee evaluates the arguments even when the receiver is null. */
    public static function callSafely($object, string $method, array $args)
    {
        return $object === null ? null : self::callWithArgs($object, $method, $args);
    }

    public static function call($object, string $method, ...$args)
    {
        return self::callWithArgs($object, $method, $args);
    }

    public static function callWithArgs($object, string $method, array $args)
    {
        $m = \strtolower($method);

        // SpreadsheetBook members (CF: sheet.addRows(...), sheet.formatCell(...), …)
        if ($object instanceof SpreadsheetBook && \class_exists(__NAMESPACE__ . '\\Spreadsheet', false)) {
            return Spreadsheet::memberCall($object, $m, $args);
        }

        // CFC / plain object method or onMissingMethod proxy.
        if (\is_object($object)
            && !($object instanceof Struct)
            && !($object instanceof ArrayValue)
            && !($object instanceof \stdClass)
            && !(function_exists(__NAMESPACE__.'\\is_query') && is_query($object))) {
            Access::assertMethodAllowed($object, $method);
            $prop = Access::property($object, $method);
            if (\is_callable($prop)) {
                // Coerce CF "yes"/"4" into native bool / int|float before PHP type checks.
                return apply($prop, $args);
            }
        }

        // Callable stored on a struct/array key (`callbacks.transform(x)`).
        if ($object instanceof Struct || \is_array($object) || $object instanceof ArrayValue) {
            $prop = Access::property($object, $method);
            if (\is_callable($prop)) {
                return apply($prop, $args);
            }
        }

        if ($m === 'len' || $m === 'length') {
            return self::len($object);
        }
        if ($m === 'isempty') {
            return self::len($object) === 0;
        }
        if ($m === 'split' && \is_string($object)) {
            return java_string_split($object, ...\array_values($args));
        }
        if ($m === 'getclass' && (\is_string($object) || $object instanceof \DateTimeInterface)) {
            return new JavaClassName(\is_string($object) ? 'java.lang.String' : 'java.util.Date');
        }
        if ($m === 'toinstant' && $object instanceof \DateTimeInterface) {
            return JavaLocalDateTime::createFromInterface($object);
        }
        if ($m === 'tostring' && ($object instanceof Struct || $object instanceof ArrayValue || \is_array($object))) {
            return self::collectionString($object);
        }

        $fn = self::resolve($object, $m);
        if ($fn !== null) {
            return $fn($object, ...\array_values($args));
        }

        throw new ExpressionException('No matching Method ['.$method.'] found');
    }

    private static function collectionString($value, int $depth = 0): string
    {
        if ($depth >= 64) {
            return '…';
        }
        if ($value instanceof Struct || $value instanceof ArrayValue || \is_array($value)) {
            $items = as_array($value);
            $list = !($value instanceof Struct) && \array_is_list($items);
            $parts = [];
            foreach ($items as $key => $item) {
                $part = self::collectionString($item, $depth + 1);
                $parts[] = $list ? $part : $key . '={' . $part . '}';
            }
            return ($list ? '[' : '{') . \implode(', ', $parts) . ($list ? ']' : '}');
        }
        if (\is_object($value) && !($value instanceof \DateTimeInterface) && !($value instanceof \Stringable)) {
            return \get_class($value);
        }
        return $value === null ? 'null' : Value::string($value);
    }

    private static function len($object): int
    {
        if (\is_string($object)) {
            return len($object);
        }
        if (\is_numeric($object) || \is_bool($object)) {
            return \strlen(Value::string($object));
        }
        if (function_exists(__NAMESPACE__.'\\is_query') && is_query($object)) {
            return (int) query_record_count($object);
        }
        if ($object instanceof Struct || (\is_array($object) && !Access::isList($object))) {
            return \count(Value::toArray($object));
        }
        if (\is_array($object) || $object instanceof ArrayValue) {
            return (int) array_len($object);
        }
        if ($object instanceof \DateTimeInterface) {
            return \strlen($object->format('Y-m-d H:i:s'));
        }
        if (\is_object($object)) {
            return \count(\get_object_vars($object));
        }
        return \strlen(Value::string($object));
    }

    /** @return (callable)|null */
    private static function resolve($object, string $m)
    {
        $isQuery = function_exists(__NAMESPACE__.'\\is_query') && is_query($object);
        $isDate = $object instanceof \DateTimeInterface;
        $isList = !$isQuery && (\is_array($object) || $object instanceof ArrayValue) && Access::isList($object);
        $isStruct = !$isQuery && !$isList && (
            $object instanceof Struct
            || $object instanceof \stdClass
            || ($object instanceof \ArrayAccess && $object instanceof \Traversable)
            || (\is_array($object) && !Access::isList($object))
            || ($object instanceof ArrayValue && !Access::isList($object))
        );
        $isString = !$isQuery && !$isDate && !$isList && !$isStruct
            && (\is_string($object) || \is_numeric($object) || \is_bool($object) || $object === null);

        if ($isQuery) {
            return match ($m) {
                'recordcount' => fn($q) => query_record_count($q),
                'columnlist' => fn($q) => query_column_list($q),
                'columndata' => fn($q, $col) => query_column_data($q, $col),
                'map' => fn($q, $cb) => query_map($q, $cb),
                'filter' => fn($q, $cb) => query_filter($q, $cb),
                'each' => fn($q, $cb) => query_each($q, $cb),
                'rowdata' => fn($q, $row) => query_row_data($q, $row),
                default => null,
            };
        }

        if ($isDate) {
            return match ($m) {
                'year' => fn($d) => (int) dt($d)->format('Y'),
                'month' => fn($d) => (int) dt($d)->format('n'),
                'day' => fn($d) => (int) dt($d)->format('j'),
                'hour' => fn($d) => (int) dt($d)->format('G'),
                'minute' => fn($d) => (int) dt($d)->format('i'),
                'second' => fn($d) => (int) dt($d)->format('s'),
                'dateformat' => fn($d, $mask = 'dd-mmm-yy') => date_format($d, $mask),
                'timeformat' => fn($d, $mask = 'hh:mm tt') => time_format($d, $mask),
                'dateadd' => fn($d, $part, $n) => date_add($part, $n, $d),
                'datediff' => fn($d, $part, $other) => date_diff($part, $d, $other),
                default => null,
            };
        }

        if ($isList) {
            return match ($m) {
                'first' => fn($a) => Access::get($a, 1),
                'last' => fn($a) => Access::get($a, array_len($a)),
                'append' => function ($a, $v, $merge = false) {
                    array_append($a, $v, $merge);
                    return $a;
                },
                'addall' => fn($a, $other) => array_len($other) > 0 && array_append($a, $other, true),
                'prepend' => fn($a, $v) => array_prepend($a, $v),
                'find' => function ($a, $v) {
                    $i = \array_search($v, Value::toArray($a), true);
                    return $i === false ? 0 : $i + 1;
                },
                'findnocase' => function ($a, $v) {
                    $i = \array_search(\strtolower((string) $v), \array_map('strtolower', Value::toArray($a)));
                    return $i === false ? 0 : $i + 1;
                },
                'contains' => fn($a, $v) => \in_array($v, Value::toArray($a), false),
                'containsnocase' => fn($a, $v) => array_contains_nocase($a, $v),
                'delete' => fn($a, $v) => array_delete($a, $v),
                'deletenocase' => fn($a, $v) => array_delete($a, $v, true),
                'deleteat' => fn($a, $pos) => array_delete_at($a, ((int) $pos) - 1),
                'insertat' => fn($a, $pos, $v) => array_insert_at($a, ((int) $pos) - 1, $v),
                'map' => fn($a, $cb) => array_map($a, $cb),
                'filter' => fn($a, $cb) => array_filter($a, $cb),
                'each' => fn($a, $cb) => array_each($a, $cb),
                'reduce' => function ($a, $cb, ...$rest) {
                    return $rest ? array_reduce($a, $cb, $rest[0]) : array_reduce($a, $cb);
                },
                'every' => fn($a, $cb) => array_every($a, $cb),
                'some' => fn($a, $cb) => array_some($a, $cb),
                'sort' => fn($a, $type = 'text', $order = 'asc') => array_sort($a, $type, $order),
                'slice' => fn($a, $offset, $length = null) => array_slice($a, ((int) $offset) - 1, $length),
                'tolist' => fn($a, $delim = ',') => \implode($delim, Value::toArray($a)),
                'resize' => fn($a, $n) => array_resize($a, $n),
                'swap' => fn($a, $i, $j) => array_swap($a, ((int) $i) - 1, ((int) $j) - 1),
                'isdefined', 'indexexists' => function ($a, $idx) {
                    $k = ((int) $idx) - 1;
                    $arr = Value::toArray($a);
                    return \array_key_exists($k, $arr);
                },
                default => null,
            };
        }

        if ($isStruct) {
            return match ($m) {
                'count' => fn($s) => \count(Value::toArray($s)),
                'keyexists', 'haskey' => fn($s, $k) => struct_key_exists($s, $k),
                'keyarray' => fn($s) => new ArrayValue(struct_keys($s)),
                'keylist' => fn($s, $delim = ',') => \implode($delim, struct_keys($s)),
                'find' => fn($s, $k) => struct_find($s, $k),
                'insert' => fn($s, $k, $v, $overwrite = false) => struct_insert($s, $k, $v, $overwrite),
                'update' => fn($s, $k, $v) => struct_update($s, $k, $v),
                'delete' => fn($s, $k) => struct_delete($s, $k),
                'clear' => fn($s) => struct_clear($s),
                'append' => function ($s, $src, $overwrite = true) {
                    struct_append($s, $src, $overwrite);
                    return $s;
                },
                'copy' => fn($s) => struct_copy($s),
                'each' => fn($s, $cb) => struct_each($s, $cb),
                'map' => fn($s, $cb) => struct_map($s, $cb),
                'filter' => fn($s, $cb) => struct_filter($s, $cb),
                'every' => fn($s, $cb) => struct_every($s, $cb),
                'some' => fn($s, $cb) => struct_some($s, $cb),
                'reduce' => function ($s, $cb, ...$rest) {
                    return $rest ? struct_reduce($s, $cb, $rest[0]) : struct_reduce($s, $cb);
                },
                default => null,
            };
        }

        if ($isString || \is_scalar($object) || $object === null) {
            // String / list-as-string members.
            return match ($m) {
                'ucase' => fn($s) => \strtoupper(Value::string($s)),
                'lcase' => fn($s) => \strtolower(Value::string($s)),
                'trim' => fn($s) => \trim(Value::string($s)),
                'ltrim' => fn($s) => \ltrim(Value::string($s)),
                'rtrim' => fn($s) => \rtrim(Value::string($s)),
                'startswith' => fn($s, $prefix, $offset = 0) => java_string_starts_with(Value::string($s), Value::string($prefix), (int) $offset),
                'endswith' => fn($s, $suffix) => \str_ends_with(Value::string($s), Value::string($suffix)),
                'substring' => fn($s, $start, $end = null) => java_string_substring(Value::string($s), (int) $start, $end === null ? null : (int) $end),
                'charat' => fn($s, $index) => java_string_substring(Value::string($s), (int) $index, (int) $index + 1),
                'indexof' => fn($s, $needle, $start = 0) => java_string_index(Value::string($s), Value::string($needle), (int) $start, false),
                'lastindexof' => fn($s, $needle, $start = null) => java_string_index(Value::string($s), Value::string($needle), $start, true),
                'gettoken' => __NAMESPACE__ . '\\get_token',
                'matches' => fn($s, $pattern) => java_string_matches(Value::string($s), Value::string($pattern)),
                'left' => fn($s, $n) => \substr(Value::string($s), 0, (int) $n),
                'right' => fn($s, $n) => \substr(Value::string($s), -(int) $n),
                'mid' => function ($s, $start, $count = null) {
                    $str = Value::string($s);
                    $start = ((int) $start) - 1;
                    return $count === null ? \substr($str, $start) : \substr($str, $start, (int) $count);
                },
                'reverse' => fn($s) => \strrev(Value::string($s)),
                'find' => function ($s, $sub, $start = 1) {
                    $p = \strpos(Value::string($s), (string) $sub, \max(0, ((int) $start) - 1));
                    return $p === false ? 0 : $p + 1;
                },
                'findnocase' => function ($s, $sub, $start = 1) {
                    $p = \stripos(Value::string($s), (string) $sub, \max(0, ((int) $start) - 1));
                    return $p === false ? 0 : $p + 1;
                },
                'replace' => function ($s, $sub1, $sub2, $scope = 'one') {
                    $str = Value::string($s);
                    if (\strtolower((string) $scope) === 'all') {
                        return \str_replace((string) $sub1, (string) $sub2, $str);
                    }
                    $p = \strpos($str, (string) $sub1);
                    if ($p === false) {
                        return $str;
                    }
                    return \substr_replace($str, (string) $sub2, $p, \strlen((string) $sub1));
                },
                'replacenocase' => function ($s, $sub1, $sub2, $scope = 'one') {
                    $str = Value::string($s);
                    if (\strtolower((string) $scope) === 'all') {
                        return \str_ireplace((string) $sub1, (string) $sub2, $str);
                    }
                    $p = \stripos($str, (string) $sub1);
                    if ($p === false) {
                        return $str;
                    }
                    return \substr_replace($str, (string) $sub2, $p, \strlen((string) $sub1));
                },
                'compare' => fn($s, $o) => \strcmp(Value::string($s), Value::string($o)),
                'comparenocase' => fn($s, $o) => \strcasecmp(Value::string($s), Value::string($o)),
                'listlen', 'listlength' => fn($s, $delim = ',') => \count(list_items($s, $delim)),
                'listgetat' => function ($s, $pos, $delim = ',') {
                    $items = list_items($s, $delim);
                    $i = ((int) $pos) - 1;
                    if ($i < 0 || $i >= \count($items)) {
                        throw new ExpressionException('Invalid list index');
                    }
                    return $items[$i];
                },
                'listfirst' => function ($s, $delim = ',') {
                    $items = list_items($s, $delim);
                    return $items[0] ?? '';
                },
                'listlast' => function ($s, $delim = ',') {
                    $items = list_items($s, $delim);
                    return $items ? $items[\count($items) - 1] : '';
                },
                'listappend' => __NAMESPACE__ . '\\list_append',
                'listprepend' => fn($s, $item, $delim = ',') => list_prepend($s, $item, $delim),
                'listfind' => fn($s, $item, $delim = ',') => list_find($s, $item, $delim, false),
                'listfindnocase' => fn($s, $item, $delim = ',') => list_find($s, $item, $delim, true),
                'listtoarray' => __NAMESPACE__ . '\\list_to_array',
                'listfilter' => __NAMESPACE__ . '\\list_filter',
                'listmap' => __NAMESPACE__ . '\\list_map',
                'listreduce' => __NAMESPACE__ . '\\list_reduce',
                'listeach' => __NAMESPACE__ . '\\list_each',
                'listevery' => __NAMESPACE__ . '\\list_every',
                'listsome' => __NAMESPACE__ . '\\list_some',
                'tostring' => fn($s) => Value::string($s),
                default => null,
            };
        }

        return null;
    }
}

function struct_new($type = null)
{
    // structNew() / structNew(true) / structNew("casesensitive") / structNew("ordered")
    $cs = false;
    $ordered = false;
    if (\is_bool($type)) {
        $cs = $type;
    } else {
        $t = \strtolower(\trim((string) ($type ?? '')));
        if ($t === 'casesensitive' || $t === 'case-sensitive' || $t === 'case_sensitive' || $t === 'true' || $t === 'yes') {
            $cs = true;
        } elseif ($t === 'ordered' || $t === 'orderedstruct') {
            $ordered = true;
        }
    }
    $s = new Struct([], $cs);
    $s->ordered = $ordered;
    return $s;
}
function struct_is_case_sensitive($s) { return ($s instanceof Struct) && !empty($s->caseSensitive); }

function struct_keys($value): array
{
    $data = as_array($value);
    if (\is_array($data)) {
        return \array_keys($data);
    }
    if (!\is_object($value)) {
        throw new ExpressionException('Struct key enumeration requires a struct or component');
    }
    $keys = [];
    foreach (\get_object_vars($value) as $name => $_) {
        if (Access::isPublicMember($value, $name)) {
            $keys[\strtolower($name)] = $name;
        }
    }
    foreach ((new \ReflectionObject($value))->getMethods(\ReflectionMethod::IS_PUBLIC) as $method) {
        $name = $method->getName();
        $lower = \strtolower($name);
        if (!$method->isStatic() && !\str_starts_with($lower, '__')
            && !\in_array($lower, ['offsetget', 'offsetset', 'offsetexists', 'offsetunset'], true)) {
            $keys[$lower] ??= $name;
        }
    }
    return \array_values($keys);
}

function struct_clear(&$s)
{
    if ($s instanceof Struct || $s instanceof ArrayValue) {
        $s->exchangeArray([]);
        return true;
    }
    if (\is_array($s)) {
        foreach (\array_keys($s) as $k) {
            unset($s[$k]);
        }
        return true;
    }
    return false;
}
function struct_append(&$dest, $src, $overwrite = true) {
    $overwrite = to_bool($overwrite);
    foreach (as_array($src) as $key => $value) {
        if ($dest instanceof \ArrayAccess && !($dest instanceof ArrayValue)) {
            if ($overwrite || !$dest->offsetExists($key)) {
                $dest[$key] = $value;
            }
            continue;
        }

        $existing = null;
        if ($dest instanceof ArrayValue || \is_array($dest)) {
            foreach ($dest as $candidate => $_) {
                if (\strcasecmp((string) $candidate, (string) $key) === 0) {
                    $existing = $candidate;
                    break;
                }
            }
        }
        if ($overwrite || $existing === null) {
            $dest[$existing ?? $key] = $value;
        }
    }
    return true;
}
function struct_key_exists($s, $k)
{
    if ($s instanceof Struct) {
        return $s->offsetExists($k);
    }
    $k = (string) $k;
    // CF: structKeyExists(component, "method") — ArrayAccess components still expose methods.
    if (\is_object($s) && !($s instanceof Struct) && !($s instanceof ArrayValue) && !\is_array($s)) {
        if ($s instanceof \ArrayAccess && $s->offsetExists($k)) {
            return true;
        }
        if (\method_exists($s, $k) || (Access::isPublicMember($s, $k)
            && (\property_exists($s, $k) || isset($s->{$k})))) {
            return true;
        }
        foreach (\get_class_methods($s) as $m) {
            if (\strcasecmp($m, $k) === 0) {
                return true;
            }
        }
        return false;
    }
    $cs = struct_is_case_sensitive($s);
    foreach (as_array($s) as $sk => $_) {
        if ($cs) {
            if ((string) $sk === $k) {
                return true;
            }
        } elseif ((\is_string($sk) && \strcasecmp($sk, $k) === 0) || (string) $sk === $k) {
            return true;
        }
    }
    return false;
}
/** With legacy null handling, an assigned null is absent from component variables. */
function component_scope_key_exists(array $variables, array $methods, $key): bool
{
    $nullSupport = \class_exists(Config::class, false) && to_bool(Config::get('enableNullSupport'));
    $key = (string) $key;
    foreach ($variables as $name => $value) {
        if (\strcasecmp((string) $name, $key) === 0) {
            return $nullSupport || $value !== null;
        }
    }
    foreach ($methods as $method) {
        if (!\str_starts_with($method, '__') && \strcasecmp($method, $key) === 0) {
            return true;
        }
    }
    return false;
}

function component_scope_delete(object $component, $key, $indicatenotexisting = false): bool
{
    $name = Access::publicMemberName($component, (string) $key);
    if ($name === null) {
        return !to_bool($indicatenotexisting);
    }
    unset($component->$name);
    return true;
}

function struct_find($s, $k)
{
    if ($s instanceof Struct) {
        if (!$s->offsetExists($k)) {
            throw new ExpressionException('Cannot find ' . $k . ' key in struct');
        }
        return $s[$k];
    }
    $k = (string) $k;
    $cs = struct_is_case_sensitive($s);
    foreach (as_array($s) as $sk => $sv) {
        if ($cs) {
            if ((string) $sk === $k) {
                return $sv;
            }
        } elseif ((\is_string($sk) && \strcasecmp($sk, $k) === 0) || (string) $sk === $k) {
            return $sv;
        }
    }
    throw new ExpressionException('Cannot find ' . $k . ' key in struct');
}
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
    if ($v instanceof ArrayValue) {
        $out = $v instanceof DimensionedArray
            ? new DimensionedArray($v->getDimension())
            : new ArrayValue([]);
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
function is_structish($v)
{
    if ($v instanceof Struct || $v instanceof \stdClass) {
        return true;
    }
    // Java HashMap shim used as CF struct/map in cache factories.
    if (\class_exists(JavaHashMap::class, false) && $v instanceof JavaHashMap) {
        return true;
    }
    if (\is_array($v) && !\array_is_list($v)) {
        return true;
    }
    if ($v instanceof ArrayValue && !\array_is_list($v->getArrayCopy())) {
        return true;
    }
    return false;
}
function struct_find_key($s, $key, $scope = 'one') { $key = (string)$key; $all = (\strtolower((string)$scope) === 'all'); $cs = struct_is_case_sensitive($s); $out = new ArrayValue([]); $walk = null; $walk = function($node, $path) use (&$walk, &$out, $key, $all, $cs) { foreach (as_array($node) as $k => $v) { $match = $cs ? ((string)$k === $key) : (\is_string($k) && \strcasecmp($k, $key) === 0); if ($match) { $out[] = new Struct(['key' => (string)$k, 'path' => $path . '.' . $k, 'owner' => $node]); if (!$all) return true; } if (is_structish($v)) { if ($walk($v, $path . '.' . $k)) return true; } } return false; }; $walk($s, ''); return $out; }
function struct_find_value($s, $val, $scope = 'one') { $all = (\strtolower((string)$scope) === 'all'); $out = new ArrayValue([]); $walk = null; $walk = function($node, $path) use (&$walk, &$out, $val, $all) { foreach (as_array($node) as $k => $v) { if (equals($v, $val)) { $out[] = new Struct(['key' => (string)$k, 'path' => $path . '.' . $k, 'owner' => $node, 'value' => $v]); if (!$all) return true; } if (is_structish($v)) { if ($walk($v, $path . '.' . $k)) return true; } } return false; }; $walk($s, ''); return $out; }
function query_row_data($q, $row) { $i = ((int)$row) - 1; if ($i < 0 || $i >= \count($q['data'])) throw new ExpressionException('queryRowData row out of range'); $src = $q['data'][$i]; $out = []; foreach ($q['columns'] as $c) { $out[\strtolower($c)] = $src[\strtolower($c)] ?? null; } return new Struct($out); }
function struct_each($s, $cb) { $map = as_array($s); $n = cb_arity($cb); foreach ($map as $k => $v) { if ($n >= 3) $cb($k, $v, $s); elseif ($n === 2) $cb($k, $v); else $cb($v); } return true; }
function struct_map($s, $cb) { $map = as_array($s); $n = cb_arity($cb); $out = struct_copy($s); foreach (as_array($out) as $k => $_) { unset($out[$k]); } foreach ($map as $k => $v) { if ($n >= 3) $out[$k] = $cb($k, $v, $s); elseif ($n === 2) $out[$k] = $cb($k, $v); else $out[$k] = $cb($v); } return $out; }
function struct_filter($s, $cb) { $map = as_array($s); $n = cb_arity($cb); $out = struct_copy($s); foreach (as_array($out) as $k => $_) { unset($out[$k]); } foreach ($map as $k => $v) { $ok = ($n >= 3) ? $cb($k, $v, $s) : (($n === 2) ? $cb($k, $v) : $cb($v)); if (to_bool($ok)) $out[$k] = $v; } return $out; }
function struct_reduce($s, $cb, $init = null)
{
    $acc = $init;
    $arity = cb_arity($cb);
    foreach (as_array($s) as $key => $value) {
        $acc = match (true) {
            $arity >= 4 => $cb($acc, $key, $value, $s),
            $arity === 3 => $cb($acc, $key, $value),
            default => $cb($acc, $key),
        };
    }
    return $acc;
}
function struct_delete(&$s, $k)
{
    if ($s instanceof Struct) {
        if (!$s->offsetExists($k)) {
            return false;
        }
        unset($s[$k]);
        return true;
    }
    $k = (string) $k;
    $cs = struct_is_case_sensitive($s);
    if ($s instanceof ArrayValue) {
        foreach ($s->getArrayCopy() as $sk => $_) {
            $match = $cs ? ((string) $sk === $k) : ((\is_string($sk) && \strcasecmp($sk, $k) === 0) || $sk === $k);
            if ($match) {
                $s->offsetUnset($sk);
                return true;
            }
        }
        return false;
    }
    foreach ($s as $sk => $_) {
        if ($cs ? ((string) $sk === $k) : (\is_string($sk) && \strcasecmp($sk, $k) === 0)) {
            $k = $sk;
            break;
        }
    }
    if (!\is_array($s) || !\array_key_exists($k, $s)) {
        return false;
    }
    unset($s[$k]);
    return true;
}
function get_application_settings() {
    return get_application_metadata();
}

/** Adobe getApplicationMetadata() / getApplicationSettings() — app this.* bag. */
function get_application_metadata() {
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
    if (!isset($out['name']) && !empty($GLOBALS['app_name'])) {
        $out['name'] = $GLOBALS['app_name'];
    }
    if (\defined('APP_NAME') && empty($out['name'])) {
        $out['name'] = APP_NAME;
    }
    return new Struct($out);
}

/**
 * toScript(value [, JS var name [, outputFormat]]) — serialize CF value to JS.
 * outputFormat: "javascript" (default) | "json".
 */
function to_script($value, $jsName = null, $outputFormat = 'javascript'): string
{
    $fmt = \strtolower((string) ($outputFormat ?? 'javascript'));
    if ($fmt === 'json') {
        $json = \json_encode(
            to_script_normalize($value),
            JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_SLASHES
        );
        return $json === false ? 'null' : $json;
    }
    $js = to_script_js($value);
    $name = $jsName === null || $jsName === '' ? null : (string) $jsName;
    if ($name === null) {
        return $js;
    }
    return $name . ' = ' . $js . ';';
}

function to_script_normalize($v)
{
    if ($v instanceof Struct || $v instanceof ArrayValue) {
        $v = as_array($v);
    }
    if (\is_array($v)) {
        $out = [];
        foreach ($v as $k => $x) {
            $out[$k] = to_script_normalize($x);
        }
        return $out;
    }
    if ($v instanceof \DateTimeInterface) {
        return $v->format('c');
    }
    if (\is_object($v) && \method_exists($v, '__toString')) {
        return (string) $v;
    }
    return $v;
}

function to_script_js($v): string
{
    if ($v === null) {
        return 'null';
    }
    if (\is_bool($v)) {
        return $v ? 'true' : 'false';
    }
    if (\is_int($v) || \is_float($v)) {
        return \json_encode($v);
    }
    if (\is_string($v)) {
        return \json_encode($v, JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_SLASHES);
    }
    if ($v instanceof \DateTimeInterface) {
        return \json_encode($v->format('c'));
    }
    if ($v instanceof Struct || (\is_array($v) && !\array_is_list(as_array($v)))) {
        $parts = [];
        foreach (as_array($v) as $k => $x) {
            $parts[] = \json_encode((string) $k) . ':' . to_script_js($x);
        }
        return '{' . \implode(',', $parts) . '}';
    }
    if (\is_array($v) || $v instanceof ArrayValue) {
        $parts = [];
        foreach (as_array($v) as $x) {
            $parts[] = to_script_js($x);
        }
        return '[' . \implode(',', $parts) . ']';
    }
    if (\is_object($v)) {
        return \json_encode((string) $v);
    }
    return 'null';
}

/**
 * CFC unscoped read: local → arguments → instance property.
 *
 * @param object $thisObj
 * @param array|null $local
 * @param mixed $arguments
 */
function component_var($thisObj, $local, $arguments, string $name)
{
    $lk = \strtolower($name);
    if (\is_array($local) && \array_key_exists($lk, $local)) {
        return $local[$lk];
    }
    if ($arguments !== null && \function_exists(__NAMESPACE__ . '\\arg_has') && arg_has($arguments, $lk)) {
        return $arguments[$lk];
    }
    return Access::property($thisObj, $name);
}

/**
 * CFC unscoped write: local → arguments → instance property (no variables bag).
 *
 * @param object $thisObj
 * @param array $local
 * @param mixed $arguments
 * @param mixed $value
 */
function component_var_set($thisObj, array &$local, $arguments, string $name, $value): void
{
    $lk = \strtolower($name);
    if (\array_key_exists($lk, $local)) {
        $local[$lk] = $value;
        return;
    }
    if ($arguments !== null && \function_exists(__NAMESPACE__ . '\\arg_has') && arg_has($arguments, $lk)) {
        $arguments[$lk] = $value;
        return;
    }
    if (\is_object($thisObj)) {
        Access::setProperty($thisObj, $name, $value);
    }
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
        if ($found || !(\is_array($scope) || $scope instanceof ArrayValue)) return;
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
        if (\is_array($cur) || $cur instanceof ArrayValue) {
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

/**
 * Sort struct by key or value. Returns array of keys in sorted order (CF structSort).
 */
function struct_sort($s, $sortType = 'text', $sortOrder = 'asc', $path = null)
{
    $data = as_array($s);
    $type = \strtolower((string) $sortType);
    $desc = \strtolower((string) $sortOrder) === 'desc';
    $keys = \array_keys($data);
    \usort($keys, static function ($a, $b) use ($data, $type, $path) {
        $va = $path ? (as_array($data[$a] ?? [])[(string) $path] ?? null) : $a;
        $vb = $path ? (as_array($data[$b] ?? [])[(string) $path] ?? null) : $b;
        if ($type === 'numeric') {
            return ((float) $va) <=> ((float) $vb);
        }
        return \strcasecmp((string) $va, (string) $vb);
    });
    if ($desc) {
        $keys = \array_reverse($keys);
    }
    return new ArrayValue($keys);
}

function struct_to_sorted($s, $sortType = 'text', $sortOrder = 'asc', $path = null): Struct
{
    $out = new Struct();
    foreach (struct_sort($s, $sortType, $sortOrder, $path) as $k) {
        $out[$k] = as_array($s)[$k] ?? null;
    }
    return $out;
}

function struct_every($s, $cb): bool
{
    $data = as_array($s);
    if (!$data) {
        return false;
    }
    foreach ($data as $k => $v) {
        if (!to_bool($cb($k, $v, $s))) {
            return false;
        }
    }
    return true;
}

function struct_some($s, $cb): bool
{
    foreach (as_array($s) as $k => $v) {
        if (to_bool($cb($k, $v, $s))) {
            return true;
        }
    }
    return false;
}

function struct_equals($a, $b): bool
{
    $aa = as_array($a);
    $bb = as_array($b);
    if (\count($aa) !== \count($bb)) {
        return false;
    }
    foreach ($aa as $k => $v) {
        $found = false;
        foreach ($bb as $bk => $bv) {
            if (\is_string($k) && \is_string($bk) ? \strcasecmp($k, $bk) === 0 : (string) $k === (string) $bk) {
                $found = true;
                if ($v != $bv) {
                    return false;
                }
                break;
            }
        }
        if (!$found) {
            return false;
        }
    }
    return true;
}
