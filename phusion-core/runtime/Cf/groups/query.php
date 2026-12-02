<?php
/** Cf runtime group: query — source of truth; embedded into phusion. */
namespace Cf;

/** CF's script query command. A Query instance is the resulting rowset. */
final class QueryCommand
{
    private string $sql = '';
    private array $attributes = [];
    private array $parameters = [];
    private ?Query $result = null;
    private array $prefix = [];

    public function __construct($argumentcollection = null, ...$attributes)
    {
        $this->setAttributes($argumentcollection, ...$attributes);
    }

    public function setAttributes($argumentcollection = null, ...$attributes): self
    {
        if ($argumentcollection !== null) {
            $attributes += arg_collection($argumentcollection);
        }
        $this->attributes = arg_collection($attributes) + $this->attributes;
        if (isset($this->attributes['sql'])) {
            $this->sql = (string) $this->attributes['sql'];
            unset($this->attributes['sql']);
        }
        return $this;
    }

    public function setSql($sql): self
    {
        $this->sql = (string) $sql;
        return $this;
    }

    public function setDbType($dbtype): self
    {
        $this->attributes['dbtype'] = $dbtype;
        return $this;
    }

    public function setDatasource($datasource): self
    {
        $this->attributes['datasource'] = $datasource;
        return $this;
    }

    public function addParam($name = null, $value = null, $cfsqltype = 'cf_sql_varchar', $null = false, $list = false, $separator = ','): self
    {
        $parameter = ['value' => $value, 'cfsqltype' => $cfsqltype, 'null' => $null, 'list' => $list, 'separator' => $separator];
        if ($name === null || $name === '') {
            $this->parameters[] = $parameter;
        } else {
            $this->parameters[\strtolower(\ltrim((string) $name, ':'))] = $parameter;
        }
        return $this;
    }

    public function clearParams(): self
    {
        $this->parameters = [];
        return $this;
    }

    public function execute($sql = null): self
    {
        if ($sql !== null) {
            $this->setSql($sql);
        }
        $tables = \array_filter($this->attributes, __NAMESPACE__ . '\\is_query');
        [$this->result, $this->prefix] = query_execute_result($this->sql, $this->parameters, $this->attributes, $tables);
        return $this;
    }

    public function getResult(): ?Query
    {
        return $this->result;
    }

    public function getPrefix(): array
    {
        return $this->prefix;
    }
}

/** Object-backed query so mutations reach the caller (CF pass-by-reference). */
if (!\class_exists(__NAMESPACE__.'\\Query', false)) {
    class Query extends ArrayValue
    {
        public function __construct($input = [])
        {
            parent::__construct($input);
        }

        public function offsetExists($key): bool
        {
            if ($key === null) {
                return false;
            }
            $lk = \is_string($key) ? \strtolower($key) : $key;
            if ($lk === 'recordcount' || $lk === 'record_count' || $lk === 'columnlist' || $lk === 'column_list') {
                return true;
            }
            // Use parent storage only — never call helpers that re-enter ArrayAccess.
            if (parent::offsetExists($key) || (\is_string($key) && parent::offsetExists($lk))) {
                return true;
            }
            if (\is_string($key)) {
                $cols = parent::offsetExists('columns') ? parent::offsetGet('columns') : [];
                $want = \strtolower($key);
                foreach ((array) $cols as $c) {
                    if (\strtolower((string) $c) === $want) {
                        return true;
                    }
                }
            }
            return false;
        }

        public function &offsetGet($key): mixed
        {
            $result = null;
            if ($key === null) {
                return $result;
            }
            $lk = \is_string($key) ? \strtolower($key) : $key;
            if ($lk === 'recordcount' || $lk === 'record_count') {
                $data = parent::offsetExists('data') ? parent::offsetGet('data') : [];
                $result = \is_array($data) ? \count($data) : 0;
                return $result;
            }
            if ($lk === 'columnlist' || $lk === 'column_list') {
                $cols = parent::offsetExists('columns') ? parent::offsetGet('columns') : [];
                $result = \implode(',', (array) $cols);
                return $result;
            }
            // Structural keys (data, columns, currentrow, …)
            if (parent::offsetExists($key)) {
                return parent::offsetGet($key);
            }
            if (\is_string($key) && parent::offsetExists($lk)) {
                return parent::offsetGet($lk);
            }
            // CF `$query.col` — column proxy (check columns via parent storage).
            if (\is_string($key)) {
                $cols = parent::offsetExists('columns') ? parent::offsetGet('columns') : [];
                $want = \strtolower($key);
                foreach ((array) $cols as $c) {
                    if (\strtolower((string) $c) === $want) {
                        $result = new QueryColumn($this, $key);
                        return $result;
                    }
                }
            }
            return $result;
        }
    }

    /**
     * Query column: PHP 0-based ArrayAccess (matches transpile fold of CF `col[1]` → `[0]`)
     * + stringable current-row cell.
     */
    class QueryColumn implements \ArrayAccess, \Countable, \IteratorAggregate, \Stringable
    {
        public function __construct(private Query $query, private string $column) {}

        public function offsetExists($offset): bool
        {
            $i = (int) $offset;
            return $i >= 0 && $i < query_record_count($this->query);
        }

        public function offsetGet($offset): mixed
        {
            // CF rows are 1-based; emitted indexes are transpile-folded PHP 0-based.
            return query_get_cell($this->query, $this->column, (int) $offset + 1);
        }

        public function offsetSet($offset, $value): void
        {
            $row = $offset === null
                ? query_current_row($this->query)
                : ((int) $offset + 1);
            query_set_cell($this->query, $this->column, $value, $row);
        }

        public function offsetUnset($offset): void
        {
            // no-op
        }

        public function count(): int
        {
            return query_record_count($this->query);
        }

        public function getIterator(): \Traversable
        {
            return new \ArrayIterator(\iterator_to_array(query_column_data($this->query, $this->column)));
        }

        public function __toString(): string
        {
            return Value::string($this->currentValue());
        }

        public function currentValue(): mixed
        {
            return query_get_cell($this->query, $this->column, query_current_row($this->query));
        }
    }
}

function query_wrap(array $q): Query
{
    if (!isset($q['query'])) {
        $q['query'] = true;
    }
    if (!isset($q['currentrow'])) {
        $q['currentrow'] = 1;
    }
    return new Query($q);
}

function query_data_get($q): array
{
    // Prefer raw storage to avoid Query ArrayAccess re-entry.
    if ($q instanceof Query) {
        $d = $q->getArrayCopy()['data'] ?? [];
        return \is_array($d) ? $d : as_array($d);
    }
    if ($q instanceof ArrayValue) {
        $d = $q->getArrayCopy()['data'] ?? [];
        return \is_array($d) ? $d : as_array($d);
    }
    return \is_array($q['data'] ?? null) ? $q['data'] : [];
}

/** Yield one-based row windows. A group window spans adjacent matching rows. */
function query_row_windows(
    $query, $start = 1, $end = null, $maxRows = null, ?string $group = null, $caseSensitive = false
): \Generator {
    $rows = \array_values(query_data_get($query));
    $first = \max(1, (int) $start) - 1;
    $limit = $end === null ? \count($rows) : \min(\count($rows), (int) $end);
    $maximum = $maxRows === null ? -1 : (int) $maxRows;
    $sensitive = Value::asBool($caseSensitive);
    for ($position = $first, $emitted = 0; $position < $limit
        && ($maximum < 0 || $emitted < $maximum); ++$emitted) {
        $row = $rows[$position];
        $next = $position + 1;
        if ($group !== null) {
            $value = Access::property($row, $group);
            while ($next < $limit) {
                $candidate = Access::property($rows[$next], $group);
                $matches = $sensitive && \is_string($value) && \is_string($candidate)
                    ? $candidate === $value : Value::equals($candidate, $value);
                if (!$matches) {
                    break;
                }
                ++$next;
            }
        }
        yield [$position + 1, $row, $next];
        $position = $next;
    }
}

function query_data_set($q, array $data): void
{
    $q['data'] = $data;
}

function query_colkey($q, $col) { $want = \strtolower((string)$col); foreach (($q['columns'] ?? []) as $c) { if (\strtolower($c) === $want) return \strtolower($c); } return $want; }
function query_type_is_numeric($type): bool { $t = \strtolower((string)$type); return \in_array($t, ['integer','int','bigint','smallint','tinyint','double','float','decimal','numeric','number','money'], true); }
function query_coerce($type, $val) { if ($val === null) return null; $t = \strtolower((string)$type); if ($t === 'integer' || $t === 'int' || $t === 'bigint' || $t === 'smallint' || $t === 'tinyint') { if (\is_numeric($val)) return (int)$val; return $val; } if ($t === 'double' || $t === 'float' || $t === 'decimal' || $t === 'numeric' || $t === 'number' || $t === 'money') { if (\is_numeric($val)) return 0 + $val; return $val; } if ($t === 'bit' || $t === 'boolean' || $t === 'bool') return to_bool($val); if ($t === 'varchar' || $t === 'string' || $t === 'char' || $t === 'text' || $t === 'longvarchar' || $t === 'nvarchar' || $t === 'clob') { if (\is_bool($val)) return $val ? 'true' : 'false'; if ($val instanceof \DateTimeInterface) return $val->format('Y-m-d H:i:s'); if (\is_array($val) || $val instanceof ArrayValue) return $val; return (string)$val; } return $val; }
function query_row_get($row, $col) { $want = \strtolower((string)$col); foreach ($row as $k => $v) { if (\is_string($k) && \strcasecmp($k, $want) === 0) return $v; } return null; }
function query_row_has($row, $col): bool { $want = \strtolower((string)$col); foreach ($row as $k => $_) { if (\is_string($k) && \strcasecmp($k, $want) === 0) return true; } return false; }
function query_empty_cell($type) { $t = \strtolower((string)$type); if ($t === '' || $t === 'varchar' || $t === 'string' || $t === 'char' || $t === 'text' || $t === 'longvarchar' || $t === 'nvarchar' || $t === 'clob') return ''; return null; }
function query_data_is_column_oriented($data, array $columns): bool { $a = as_array($data); if ($a === []) return false; if (\array_is_list($a)) return false; foreach ($columns as $c) { if (!query_row_has($a, $c)) continue; $v = query_row_get($a, $c); if (\is_array($v) || $v instanceof ArrayValue) return true; } return false; }
function query_build_row(array $columns, array $typeMap, $src, bool $missingAsEmpty = true): array
{
    $src = as_array($src);
    $src = \is_array($src) ? $src : [];
    $positional = \array_is_list($src);
    $row = [];
    foreach ($columns as $index => $column) {
        $key = \strtolower($column);
        $type = $typeMap[$key] ?? null;
        if ($positional ? \array_key_exists($index, $src) : query_row_has($src, $column)) {
            $value = $positional ? $src[$index] : query_row_get($src, $column);
            $row[$key] = $type === null ? $value : query_coerce($type, $value);
        } else {
            $row[$key] = $missingAsEmpty ? query_empty_cell($type ?? 'varchar') : null;
        }
    }
    return $row;
}
function query_iterate_rows($query): \Generator
{
    $count = query_record_count($query);
    for ($row = 1; $row <= $count; $row++) {
        yield query_row_data($query, $row);
    }
}

function query_new($cols, $types = null, $data = null) {
    if (\is_string($cols)) { $cols = \preg_split('/\s*,\s*/', \trim($cols)); }
    $columns = [];
    foreach ((array)$cols as $c) { $c = \trim((string)$c); if ($c !== '') $columns[] = $c; }
    $typeMap = [];
    if (\is_string($types) && $types !== '') {
        $tl = \preg_split('/\s*,\s*/', \trim($types));
        $tl = \array_values(\array_filter(\array_map(static function ($t) { return \trim((string)$t); }, $tl), static function ($t) { return $t !== ''; }));
        if (\count($tl) !== \count($columns)) {
            throw new ExpressionException('queryNew column type list length must match column list length');
        }
        foreach ($columns as $i => $c) { $typeMap[\strtolower($c)] = \strtolower($tl[$i]); }
    } elseif (\is_array($types) || $types instanceof ArrayValue) {
        $data = $types;
        $types = null;
    }
    $rows = [];
    if ($data !== null) {
        if (query_data_is_column_oriented($data, $columns)) {
            $src = as_array($data);
            $n = 0;
            foreach ($columns as $c) {
                if (!query_row_has($src, $c)) continue;
                $vals = as_array(query_row_get($src, $c));
                $n = \max($n, \count($vals));
            }
            for ($i = 0; $i < $n; $i++) {
                $rowSrc = [];
                foreach ($columns as $c) {
                    if (!query_row_has($src, $c)) continue;
                    $vals = \array_values(as_array(query_row_get($src, $c)));
                    if (\array_key_exists($i, $vals)) $rowSrc[$c] = $vals[$i];
                }
                $rows[] = query_build_row($columns, $typeMap, $rowSrc, true);
            }
        } else {
            $raw = as_array($data);
            if ($raw !== [] && !\array_is_list($raw) && !query_data_is_column_oriented($data, $columns)) {
                // Single row struct (not a list of rows).
                $looksLikeRow = false;
                foreach ($columns as $c) { if (query_row_has($raw, $c)) { $looksLikeRow = true; break; } }
                if ($looksLikeRow) { $raw = [$raw]; } else { $raw = []; }
            }
            foreach ($raw as $src) { $rows[] = query_build_row($columns, $typeMap, $src, true); }
        }
    }
    return query_wrap(['query'=>true,'columns'=>$columns,'types'=>$typeMap,'data'=>$rows,'currentrow'=>1]);
}
function query_add_row($q, $count = 1) {
    $data = query_data_get($q);
    $cols = $q['columns'] ?? [];
    $types = $q['types'] ?? [];
    if (\is_array($count) || $count instanceof ArrayValue) {
        $data[] = query_build_row($cols, $types, $count, true);
        query_data_set($q, $data);
        return \count($data);
    }
    if ($count === null || $count === '') { $count = 1; }
    $count = \max(1, (int)$count);
    for ($i = 0; $i < $count; $i++) {
        $row = [];
        foreach ($cols as $c) { $row[\strtolower($c)] = null; }
        $data[] = $row;
    }
    query_data_set($q, $data);
    return \count($data);
}
function query_set_cell($q, $col, $val, $row = 1) { $col = query_colkey($q, $col); $i = ((int)$row) - 1; $data = query_data_get($q); if ($i < 0 || $i >= \count($data)) throw new ExpressionException('querySetCell row out of range'); if (!empty($q['types'][$col])) $val = query_coerce($q['types'][$col], $val); $data[$i][$col] = $val; query_data_set($q, $data); return true; }
function query_get_cell($q, $col, $row = 1) { $col = query_colkey($q, $col); $i = ((int)$row) - 1; $data = query_data_get($q); return $data[$i][$col] ?? null; }
function query_record_count($q) { return \count(query_data_get($q)); }
function query_columns_raw($q): array
{
    if ($q instanceof Query || $q instanceof ArrayValue) {
        return (array) ($q->getArrayCopy()['columns'] ?? []);
    }
    return (array) ($q['columns'] ?? []);
}
function query_column_list($q) { return \implode(',', query_columns_raw($q)); }
function query_column_exists($q, $col) { $want = \strtolower((string)$col); foreach (query_columns_raw($q) as $c) { if (\strtolower((string)$c) === $want) return true; } return false; }
function query_add_column($q, $name, $typeOrData = null, $data = null) { $name = \trim((string)$name); if ($name === '') return false; if ($data === null && (\is_array($typeOrData) || $typeOrData instanceof ArrayValue)) { $data = $typeOrData; $type = null; } else { $type = $typeOrData; } if ($data === null) $data = []; $data = \array_values(as_array($data)); $cols = $q['columns'] ?? []; if (!query_column_exists($q, $name)) { $cols[] = $name; $q['columns'] = $cols; } $key = \strtolower($name); $types = $q['types'] ?? []; if ($type !== null && $type !== '') { $types[$key] = \strtolower((string)$type); $q['types'] = $types; } $rows = query_data_get($q); $n = \count($rows); $m = \count($data); if ($m > $n) { for ($i = $n; $i < $m; $i++) { $row = []; foreach ($cols as $c) { $row[\strtolower($c)] = null; } $rows[] = $row; } $n = $m; } for ($i = 0; $i < $n; $i++) { $v = \array_key_exists($i, $data) ? $data[$i] : null; if (!empty($types[$key])) $v = query_coerce($types[$key], $v); $rows[$i][$key] = $v; } query_data_set($q, $rows); return true; }
function query_delete_column($q, $col) {
    $want = \strtolower((string)$col);
    $cols = $q['columns'] ?? [];
    $kept = [];
    $removed = false;
    foreach ($cols as $c) {
        if (\strtolower($c) === $want) { $removed = true; continue; }
        $kept[] = $c;
    }
    if (!$removed) return false;
    $q['columns'] = $kept;
    $types = $q['types'] ?? [];
    unset($types[$want]);
    $q['types'] = $types;
    $rows = query_data_get($q);
    foreach ($rows as &$row) { unset($row[$want]); }
    unset($row);
    query_data_set($q, $rows);
    return true;
}
function query_delete_row($q, $row) { $i = ((int)$row) - 1; $data = query_data_get($q); if ($i < 0 || $i >= \count($data)) throw new ExpressionException('queryDeleteRow row out of range'); \array_splice($data, $i, 1); query_data_set($q, $data); return true; }
function query_clear($q) { query_data_set($q, []); return true; }
function query_column_data($q, $col) { $col = query_colkey($q, $col); $out = []; foreach (query_data_get($q) as $row) { $out[] = $row[$col] ?? null; } return new ArrayValue($out); }

/** CF 1-based row as struct. */
function query_get_row($q, $row = 1): Struct
{
    $i = ((int) $row) - 1;
    $data = query_data_get($q);
    if ($i < 0 || $i >= \count($data)) {
        throw new ExpressionException('queryGetRow row out of range');
    }
    return new Struct($data[$i]);
}

function query_column_array($q): ArrayValue
{
    return new ArrayValue($q['columns'] ?? []);
}

function query_every($q, $cb): bool
{
    $rows = query_data_get($q);
    if (!$rows) {
        return false;
    }
    $i = 1;
    foreach ($rows as $row) {
        if (!to_bool($cb(new Struct($row), $i, $q))) {
            return false;
        }
        $i++;
    }
    return true;
}

function query_some($q, $cb): bool
{
    $i = 1;
    foreach (query_data_get($q) as $row) {
        if (to_bool($cb(new Struct($row), $i, $q))) {
            return true;
        }
        $i++;
    }
    return false;
}

function query_current_row($q): int
{
    return (int) ($q['currentrow'] ?? $q['currentRow'] ?? 1);
}
function query_cmp($a, $b, $type): int {
    $t = \strtolower((string)$type);
    if (query_type_is_numeric($t)) {
        $na = ($a === null || $a === '') ? 0.0 : (float)$a;
        $nb = ($b === null || $b === '') ? 0.0 : (float)$b;
        return $na <=> $nb;
    }
    if ($t === 'bit' || $t === 'boolean' || $t === 'bool') {
        return ((int)to_bool($a)) <=> ((int)to_bool($b));
    }
    if ($t === 'date' || $t === 'datetime' || $t === 'timestamp' || $t === 'time') {
        $ta = qoq_sql_value($a);
        $tb = qoq_sql_value($b);
        return \strcmp((string)$ta, (string)$tb);
    }
    return \strcasecmp((string)($a ?? ''), (string)($b ?? ''));
}
function query_sort($q, $col, $dir = 'asc') {
    $key = query_colkey($q, $col);
    $type = ($q['types'][$key] ?? null) ?: 'varchar';
    $desc = \strtolower((string)$dir) === 'desc';
    $data = query_data_get($q);
    \usort($data, static function ($a, $b) use ($key, $type, $desc) {
        $cmp = query_cmp($a[$key] ?? null, $b[$key] ?? null, $type);
        return $desc ? -$cmp : $cmp;
    });
    query_data_set($q, \array_values($data));
    return true;
}
function query_row_struct($q, array $row): Struct {
    $out = [];
    foreach (($q['columns'] ?? []) as $c) {
        $k = \strtolower($c);
        $out[$k] = $row[$k] ?? null;
    }
    return new Struct($out);
}
function query_clone_schema($q, array $rows = []) {
    return query_wrap([
        'query' => true,
        'columns' => \array_values($q['columns'] ?? []),
        'types' => $q['types'] ?? [],
        'data' => $rows,
        'currentrow' => 1,
    ]);
}
function query_each($q, $callback) {
    $i = 1;
    foreach (query_data_get($q) as $row) {
        $callback(query_row_struct($q, $row), $i, $q);
        $i++;
    }
}
function query_filter($q, $callback) {
    $out = [];
    $i = 1;
    foreach (query_data_get($q) as $row) {
        if (to_bool($callback(query_row_struct($q, $row), $i, $q))) {
            $out[] = $row;
        }
        $i++;
    }
    return query_clone_schema($q, $out);
}
function query_map($q, $callback) {
    $cols = $q['columns'] ?? [];
    $types = $q['types'] ?? [];
    $out = [];
    $i = 1;
    foreach (query_data_get($q) as $row) {
        $mapped = $callback(query_row_struct($q, $row), $i, $q);
        $out[] = query_build_row($cols, $types, $mapped === null ? $row : $mapped, true);
        $i++;
    }
    return query_clone_schema($q, $out);
}
function query_reverse($q)
{
    $rows = \array_reverse(query_data_get($q));
    return query_clone_schema($q, \array_values($rows));
}

/** 1-based offset + length (Adobe querySlice). */
function query_slice($q, $offset, $length = null)
{
    $data = query_data_get($q);
    $start = max(0, (int) $offset - 1);
    if ($length === null || $length === '') {
        $slice = \array_slice($data, $start);
    } else {
        $slice = \array_slice($data, $start, max(0, (int) $length));
    }
    return query_clone_schema($q, \array_values($slice));
}

function query_reduce($q, $callback, $initial = null) {
    $acc = $initial;
    $i = 1;
    foreach (query_data_get($q) as $row) {
        $acc = $callback($acc, query_row_struct($q, $row), $i, $q);
        $i++;
    }
    return $acc;
}
/** value_list(query, column [, delim]) — preferred form from codegen for valueList(q.col). */
function value_list($query, $column = null, $delim = ',') {
    if (is_query($query) && $column !== null && $column !== '') {
        $key = query_colkey($query, $column);
        $vals = [];
        foreach (query_data_get($query) as $row) { $vals[] = Value::string($row[$key] ?? ''); }
        return \implode((string)$delim, $vals);
    }
    // Fallback: first arg is already a list of values.
    $vals = \array_values(as_array($query));
    $d = $column === null || $column === '' ? ',' : (string)$column;
    return \implode($d, \array_map(static function ($v) { return Value::string($v); }, $vals));
}
function quoted_value_list($query, $column = null, $delim = ',') {
    $d = ',';
    if (is_query($query) && $column !== null && $column !== '') {
        $list = value_list($query, $column, $delim);
        $d = (string)$delim;
    } else {
        $list = value_list($query, $column, $delim);
        $d = ($column === null || $column === '') ? ',' : (string)$column;
    }
    if ($list === '') return '';
    $parts = $d === '' ? [$list] : \explode($d, $list);
    return \implode($d, \array_map(static function ($p) { return "'" . \str_replace("'", "''", $p) . "'"; }, $parts));
}
function is_query($q)
{
    if ($q instanceof Query) {
        return true;
    }
    if ($q instanceof ArrayValue) {
        $q = $q->getArrayCopy();
    }
    return \is_array($q) && !empty($q['query']) && isset($q['columns'], $q['data']);
}
function query_from_rows($rows, $columns = null) {
    $rows = \array_values(as_array($rows));
    if ($columns !== null) {
        $cols = [];
        foreach ((array)$columns as $c) { $c = \trim((string)$c); if ($c !== '') $cols[] = $c; }
        $data = [];
        foreach ($rows as $src) {
            $row = [];
            foreach ($cols as $c) { $row[\strtolower($c)] = \is_array($src) || $src instanceof ArrayValue ? (query_row_get(as_array($src), $c)) : null; }
            $data[] = $row;
        }
        return query_wrap(['query'=>true,'columns'=>$cols,'types'=>[],'data'=>$data,'currentrow'=>1]);
    }
    if (!$rows) return query_wrap(['query'=>true,'columns'=>[],'types'=>[],'data'=>[],'currentrow'=>1]);
    $columns = [];
    foreach (\array_keys($rows[0]) as $c) { $columns[] = (string)$c; }
    $data = [];
    foreach ($rows as $src) { $row = []; foreach ($columns as $c) { $row[\strtolower($c)] = $src[$c] ?? null; } $data[] = $row; }
    return query_wrap(['query'=>true,'columns'=>$columns,'types'=>[],'data'=>$data,'currentrow'=>1]);
}
/**
 * Shape a CF query for SerializeJSON.
 * @param mixed $queryFormat true/column, false/row (default), or struct
 * @return array|object
 */
function query_json_shape($q, $queryFormat = null, bool $preserveColumnCase = false)
{
    $fmt = 'row';
    if ($queryFormat === true || $queryFormat === 1) {
        $fmt = 'column';
    } elseif ($queryFormat === false || $queryFormat === 0 || $queryFormat === null || $queryFormat === '') {
        $fmt = 'row';
    } else {
        $s = \strtolower(\trim((string) $queryFormat));
        if ($s === 'column' || $s === 'columns' || $s === 'true' || $s === 'yes') {
            $fmt = 'column';
        } elseif ($s === 'struct' || $s === 'array' || $s === 'row-struct') {
            $fmt = 'struct';
        } else {
            $fmt = 'row';
        }
    }
    $columns = \array_values(as_array($q['columns'] ?? []));
    $cols = \array_map(
        static fn($column) => $preserveColumnCase ? (string) $column : \strtoupper((string) $column),
        $columns,
    );
    $rows = query_data_get($q);
    $cell = static fn($row, $column) => json_ready(
        query_row_get(as_array($row), $column),
        $queryFormat,
        $preserveColumnCase,
    );
    if ($fmt === 'struct') {
        $out = [];
        foreach ($rows as $row) {
            $obj = [];
            foreach ($columns as $index => $column) {
                $obj[$cols[$index]] = $cell($row, $column);
            }
            $out[] = (object) $obj;
        }
        return $out;
    }
    if ($fmt === 'column') {
        $data = [];
        foreach ($columns as $index => $column) {
            $vals = [];
            foreach ($rows as $row) {
                $vals[] = $cell($row, $column);
            }
            $data[$cols[$index]] = $vals;
        }
        return [
            'ROWCOUNT' => \count($rows),
            'COLUMNS' => $cols,
            'DATA' => (object) $data,
        ];
    }
    // row (default)
    $data = [];
    foreach ($rows as $row) {
        $line = [];
        foreach ($columns as $column) {
            $line[] = $cell($row, $column);
        }
        $data[] = $line;
    }
    return [
        'COLUMNS' => $cols,
        'DATA' => $data,
    ];
}

/** CF `returntype="array"` — list of row structs (associative arrays). */
function query_to_array($q): array
{
    if (!is_query($q)) {
        return \array_values(as_array($q));
    }
    $out = [];
    foreach (query_data_get($q) as $row) {
        $out[] = as_array($row);
    }
    return $out;
}

/**
 * CF `returntype="struct"` — map keyed by first column (or $keyColumn).
 * @return Struct
 */
function query_to_struct($q, $keyColumn = null)
{
    $out = [];
    if (!is_query($q)) {
        return new Struct(as_array($q));
    }
    $cols = $q['columns'] ?? [];
    $key = $keyColumn !== null && $keyColumn !== ''
        ? (string) $keyColumn
        : (string) ($cols[0] ?? '');
    $ck = \strtolower($key);
    foreach (query_data_get($q) as $row) {
        $row = as_array($row);
        $k = (string) ($row[$ck] ?? $row[$key] ?? '');
        $out[$k] = $row;
    }
    return new Struct($out);
}

function pdo_result_columns(\PDOStatement $stmt): array {
    $cols = [];
    try {
        $n = $stmt->columnCount();
        for ($i = 0; $i < $n; $i++) {
            $meta = $stmt->getColumnMeta($i);
            if (\is_array($meta) && isset($meta['name']) && $meta['name'] !== '') {
                $name = (string) $meta['name'];
                $cols[\strtolower($name)] ??= $name;
            }
        }
    } catch (\Throwable $e) {}
    return \array_values($cols);
}
function query_from_pdo_stmt($stmt, array $rows) {
    return $rows ? query_from_rows($rows) : query_from_rows([], pdo_result_columns($stmt));
}
function qoq_sql_type($type): string {
    $t = \strtolower((string)$type);
    if (\in_array($t, ['integer','int','bigint','smallint','tinyint','bit','boolean','bool'], true)) return 'INTEGER';
    if (\in_array($t, ['double','float','decimal','numeric','number','money'], true)) return 'REAL';
    return 'TEXT';
}
function qoq_sql_value($v) {
    if ($v === null) return null;
    if ($v instanceof \DateTimeInterface) return $v->format('Y-m-d H:i:s');
    if (\is_bool($v)) return $v ? 1 : 0;
    if (\is_array($v) || $v instanceof ArrayValue) return Value::string($v);
    return $v;
}
function query_cache_dir() { $root = $GLOBALS['app_root'] ?? (\defined('__CF_APP_ROOT__') ? __CF_APP_ROOT__ : sys_get_temp_dir()); $dir = \rtrim((string)$root, "/\\") . DIRECTORY_SEPARATOR . '.phusion' . DIRECTORY_SEPARATOR . 'qcache'; if (!\is_dir($dir)) { @\mkdir($dir, 0777, true); } return $dir; }
function query_cache_key($sql, $params, $opts = []) { $opts = as_array($opts); $id = map_get($opts, ['cacheID', 'cacheId', 'cacheid'], null); if ($id !== null && $id !== '') return 'id_' . md5((string)$id); return 'q_' . md5((string)$sql . "\0" . \serialize($params)); }
function query_cache_get($key, $cachedWithin, $cachedAfter) { $path = query_cache_dir() . DIRECTORY_SEPARATOR . $key . '.cache'; if (!\is_file($path)) return null; $raw = @file_get_contents($path); if ($raw === false || $raw === '') return null; $entry = @\unserialize($raw); if (!\is_array($entry) || !isset($entry['q'], $entry['meta'], $entry['stored_at'])) return null; $stored = (float)$entry['stored_at']; if ($cachedAfter !== null && $cachedAfter !== '') { $afterTs = \is_numeric($cachedAfter) ? (float)$cachedAfter : (float)strtotime((string)$cachedAfter); if ($afterTs > 0 && $stored < $afterTs) return null; } if ($cachedWithin !== null && $cachedWithin !== '') { $ttl = \is_numeric($cachedWithin) ? (float)$cachedWithin : (float)strtotime((string)$cachedWithin, 0); if ($ttl > 0 && (\microtime(true) - $stored) > $ttl) return null; } $meta = $entry['meta']; $meta['cached'] = true; $meta['executiontime'] = 0; return ['q'=>$entry['q'], 'meta'=>$meta]; }
function query_cache_put($key, $q, $meta) { $path = query_cache_dir() . DIRECTORY_SEPARATOR . $key . '.cache'; $entry = ['stored_at'=>\microtime(true), 'q'=>$q, 'meta'=>$meta]; @\file_put_contents($path, \serialize($entry), LOCK_EX); }

/**
 * Resolve leftover CF `#expr#` inside SQL: variables.X / arguments.X from the
 * calling CFC, bare method calls like renderActiveClause(...), else evaluate().
 */
function sql_interpolate_expr(string $expr)
{
    $expr = \trim($expr);
    if ($expr === '') {
        return '';
    }
    $bt = \debug_backtrace(\DEBUG_BACKTRACE_PROVIDE_OBJECT, 16);
    $callerObj = null;
    $callerArgs = [];
    $callerFn = '';
    foreach ($bt as $frame) {
        $fn = (string)($frame['function'] ?? '');
        if ($fn === 'sql_run' || $fn === 'sql_interpolate_expr' || $fn === '{closure}') {
            continue;
        }
        if (isset($frame['object']) && \is_object($frame['object'])) {
            $callerObj = $frame['object'];
            $callerArgs = $frame['args'] ?? [];
            $callerFn = $fn;
            break;
        }
    }
    // variables.fieldlist / arguments.siteID
    if (\preg_match('/^(variables|arguments)\.([A-Za-z_][A-Za-z0-9_]*)$/i', $expr, $m)) {
        $scope = \strtolower($m[1]);
        $leaf = $m[2];
        if ($scope === 'variables' && $callerObj !== null) {
            foreach (\get_object_vars($callerObj) as $pk => $pv) {
                if (\strcasecmp((string)$pk, $leaf) === 0) {
                    return $pv;
                }
            }
        }
        if ($scope === 'arguments') {
            foreach ($callerArgs as $a) {
                if (\is_array($a) || $a instanceof \ArrayAccess) {
                    foreach ($a as $ak => $av) {
                        if (\is_string($ak) && \strcasecmp($ak, $leaf) === 0) {
                            return $av;
                        }
                    }
                }
            }
            if ($callerObj !== null && $callerFn !== '') {
                try {
                    $rm = new \ReflectionMethod($callerObj, $callerFn);
                    foreach ($rm->getParameters() as $i => $param) {
                        if (\strcasecmp($param->getName(), $leaf) === 0) {
                            return $callerArgs[$i] ?? null;
                        }
                    }
                } catch (\Throwable $e) {
                }
            }
        }
    }
    // renderActiveClause("tcontent", arguments.siteID) / method(...) on caller
    if ($callerObj !== null && \preg_match('/^([A-Za-z_][A-Za-z0-9_]*)\((.*)\)$/s', $expr, $m)) {
        $method = $m[1];
        $argSrc = \trim($m[2]);
        $callArgs = [];
        if ($argSrc !== '') {
            $parts = \preg_split('/,(?=(?:[^\'"]|\'[^\']*\'|"[^"]*")*$)/', $argSrc) ?: [];
            foreach ($parts as $p) {
                $p = \trim($p);
                if ($p === '') {
                    continue;
                }
                if (\preg_match('/^([\'"])(.*)\\1$/s', $p, $qm)) {
                    $callArgs[] = $qm[2];
                } elseif (\preg_match('/^(variables|arguments)\.([A-Za-z_][A-Za-z0-9_]*)$/i', $p)) {
                    $callArgs[] = sql_interpolate_expr($p);
                } else {
                    try {
                        $callArgs[] = evaluate($p);
                    } catch (\Throwable $e) {
                        $callArgs[] = $p;
                    }
                }
            }
        }
        foreach (\get_class_methods($callerObj) as $cm) {
            if (\strcasecmp($cm, $method) === 0) {
                \ob_start();
                $ret = $callerObj->{$cm}(...$callArgs);
                $out = \ob_get_clean();
                if ($ret !== null && $ret !== '') {
                    return $ret;
                }
                return $out;
            }
        }
    }
    if ($callerObj !== null && \preg_match('/^[A-Za-z_][A-Za-z0-9_]*$/', $expr)) {
        foreach (\get_object_vars($callerObj) as $pk => $pv) {
            if (\strcasecmp((string)$pk, $expr) === 0) {
                return $pv;
            }
        }
    }
    return evaluate($expr);
}

function sql_run($pdo, $sqlJoined, $binds, $maxRows = -1, $opts = []) {
    $t0 = \microtime(true);
    $opts = as_array($opts);
    if (!\is_array($opts)) $opts = [];
    $parts = \preg_split('/(__CF_PARAM__)/', (string)$sqlJoined, -1, PREG_SPLIT_DELIM_CAPTURE);
    $clean = [];
    foreach ($parts as $p) { if ($p === '') continue; $clean[] = ($p === '__CF_PARAM__') ? '__CF_PARAM__' : $p; }
    list($sql, $params, $types) = sql_expand($clean, $binds);
    // MySQL treats `#` as a line comment — expand leftover CF `#expr#` interpolations.
    if (\str_contains($sql, '#')) {
        $sql = \preg_replace_callback('/#([^#\r\n]+)#/', static function ($m) {
            try {
                $v = sql_interpolate_expr(\trim($m[1]));
                if (\is_bool($v)) return $v ? '1' : '0';
                if ($v === null) return '';
                if (\is_object($v) && \method_exists($v, '__toString')) return (string)$v;
                if (\is_array($v) || $v instanceof ArrayValue) return '';
                return (string)$v;
            } catch (\Throwable $e) {
                return '';
            }
        }, $sql) ?? $sql;
    }
    $params = \array_map(static function ($v) { return qoq_sql_value($v); }, $params);
    $cachedWithin = map_get($opts, ['cachedWithin', 'cachedwithin'], null);
    $cachedAfter = map_get($opts, ['cachedAfter', 'cachedafter'], null);
    $useCache = ($cachedWithin !== null && $cachedWithin !== '' && $cachedWithin !== false) || ($cachedAfter !== null && $cachedAfter !== '' && $cachedAfter !== false) || (map_get($opts, ['cacheID', 'cacheId', 'cacheid'], null) !== null);
    $cacheKey = $useCache ? query_cache_key($sql, $params, $opts) : null;
    if ($useCache) { $hit = query_cache_get($cacheKey, $cachedWithin, $cachedAfter); if ($hit !== null) return [$hit['q'], $hit['meta']]; }
    $timeout = map_get($opts, ['timeout'], null);
    if ($timeout !== null && $timeout !== '') {
        $sec = (int)$timeout;
        if ($sec < 0) $sec = 0;
        try { $pdo->setAttribute(\PDO::ATTR_TIMEOUT, $sec); } catch (\Throwable $e) {}
        if (\defined('\PDO::MYSQL_ATTR_READ_TIMEOUT')) { try { $pdo->setAttribute(\PDO::MYSQL_ATTR_READ_TIMEOUT, $sec); } catch (\Throwable $e) {} }
    }
    $stmt = $pdo->prepare($sql);
    foreach ($params as $i => $v) { $stmt->bindValue($i + 1, $v, $types[$i] ?? \PDO::PARAM_STR); }
    $stmt->execute();
    // Some PDO drivers discard column metadata when the cursor advances or closes.
    $columns = pdo_result_columns($stmt);
    $rawSets = sp_drain_sets($stmt);
    try { $stmt->closeCursor(); } catch (\Throwable $e) {}
    $rows = $rawSets[0] ?? [];
    if ((int)$maxRows >= 0) $rows = \array_slice($rows, 0, (int)$maxRows);
    $q = $rows ? query_from_rows($rows) : query_from_rows([], $columns);
    $meta = ['sql'=>$sql,'sqlparameters'=>$params,'recordcount'=>query_record_count($q),'columnlist'=>query_column_list($q),'executiontime'=>(\microtime(true)-$t0)*1000,'cached'=>false,'generatedkey'=>$pdo->lastInsertId()];
    if ($useCache) { query_cache_put($cacheKey, $q, $meta); }
    return [$q, $meta];
}
/**
 * Resolve a QoQ FROM/JOIN table name to a query object.
 * CF allows bare names (`rs`) and scoped names (`variables.rsScripts`); the latter
 * lives on the CFC instance (`$this->rsscripts`) and/or `$GLOBALS['variables']`.
 */
function qoq_resolve_query(string $name) {
    $parts = \explode('.', $name);
    $leaf = \strtolower((string)\end($parts));
    $candidates = [$leaf, \strtolower($name), \strtolower(\str_replace('.', '_', $name))];
    $bag = $GLOBALS['variables'] ?? null;
    if (\is_array($bag) || $bag instanceof \ArrayAccess) {
        foreach ($candidates as $k) {
            if (isset($bag[$k]) && is_query($bag[$k])) {
                return $bag[$k];
            }
        }
        foreach ($bag as $bk => $bv) {
            foreach ($candidates as $k) {
                if (\strcasecmp((string)$bk, $k) === 0 && is_query($bv)) {
                    return $bv;
                }
            }
        }
    }
    // Caller's CFC variables scope is `$this->prop` — walk frames for a matching query prop.
    $bt = \debug_backtrace(\DEBUG_BACKTRACE_PROVIDE_OBJECT, 20);
    foreach ($bt as $frame) {
        $obj = $frame['object'] ?? null;
        if (!\is_object($obj)) {
            continue;
        }
        foreach (\get_object_vars($obj) as $pk => $pv) {
            if (\strcasecmp((string)$pk, $leaf) === 0 && is_query($pv)) {
                return $pv;
            }
        }
    }
    return null;
}

function qoq_source_names(string $sql): array
{
    // Capture identifiers and list punctuation outside quoted text and comments.
    \preg_match_all(<<<'REGEX'
        ~'(?:''|[^'])*'|"(?:""|[^"])*"|`(?:``|[^`])*`|\[[^\]]*\]|--[^\r\n]*|/\*[\s\S]*?\*/|([a-z_][a-z_0-9]*(?:\.[a-z_][a-z_0-9]*)*|[(),;])~i
        REGEX, $sql, $matches);
    $sources = [];
    $from = [];
    $depth = 0;
    $expectSource = false;
    foreach ($matches[1] as $token) {
        if ($token === '') {
            continue;
        }
        $key = \strtolower($token);
        if ($expectSource && !\str_contains('(),;', $token)) {
            $sources[$key] ??= $token;
            $expectSource = false;
            continue;
        }
        switch ($key) {
            case 'from':
            case 'join':
                $from[$depth] = true;
                $expectSource = true;
                continue 2;
            case ',':
                $expectSource = isset($from[$depth]);
                continue 2;
            case '(':
                ++$depth;
                break;
            case ')':
                unset($from[$depth]);
                --$depth;
                break;
            case 'select':
            case 'where':
            case 'group':
            case 'having':
            case 'order':
            case 'limit':
            case 'union':
            case 'intersect':
            case 'except':
            case ';':
                unset($from[$depth]);
                break;
        }
        $expectSource = false;
    }
    return \array_values($sources);
}

function qoq($sqlJoined, $binds, $maxRows = -1, array $locals = []) {
    $t0 = \microtime(true);
    $parts = \preg_split('/(__CF_PARAM__)/', (string)$sqlJoined, -1, PREG_SPLIT_DELIM_CAPTURE);
    $clean = [];
    foreach ($parts as $p) { if ($p === '') continue; $clean[] = ($p === '__CF_PARAM__') ? '__CF_PARAM__' : $p; }
    list($sql, $params, $types) = sql_expand($clean, $binds);
    $params = \array_map(static function ($v) { return qoq_sql_value($v); }, $params);
    $pdo = new \PDO('sqlite::memory:');
    $pdo->setAttribute(\PDO::ATTR_ERRMODE, \PDO::ERRMODE_EXCEPTION);
    if ($names = qoq_source_names($sql)) {
        \usort($names, static function ($a, $b) { return \strlen($b) - \strlen($a); });
        $rewrites = [];
        foreach ($names as $name) {
            $key = \strtolower($name);
            $src = $locals[$key] ?? null;
            if (\str_starts_with($key, 'local.')) {
                $src = $locals[\substr($key, 6)] ?? null;
            }
            if (!is_query($src)) {
                $src = qoq_resolve_query($name);
            }
            if (!is_query($src)) {
                continue;
            }
            // SQLite has no schema.table for in-memory QoQ — flatten dotted names.
            $sqliteName = \strtolower(\str_replace('.', '_', $name));
            $cols = $src['columns'] ?? [];
            // Empty result sets often have no columns yet — synthesize from first row or a stub.
            if (!$cols) {
                $data0 = query_data_get($src);
                if ($data0) {
                    $cols = \array_keys(\is_array($data0[0]) ? $data0[0] : []);
                }
            }
            if (!$cols) {
                // Still empty: create a placeholder so UNION/JOIN against empty queries works.
                $pdo->exec('CREATE TABLE "' . \str_replace('"', '""', $sqliteName) . '" ("__empty" TEXT)');
                $rewrites[$name] = $sqliteName;
                continue;
            }
            $typeMap = $src['types'] ?? [];
            $defs = [];
            foreach ($cols as $c) {
                $sqlType = qoq_sql_type($typeMap[\strtolower($c)] ?? 'varchar');
                $defs[] = '"' . \str_replace('"', '""', $c) . '" ' . $sqlType;
            }
            $pdo->exec('CREATE TABLE "' . \str_replace('"', '""', $sqliteName) . '" (' . \implode(',', $defs) . ')');
            $ph = \implode(',', \array_fill(0, \count($cols), '?'));
            $ins = $pdo->prepare('INSERT INTO "' . \str_replace('"', '""', $sqliteName) . '" VALUES (' . $ph . ')');
            foreach (query_data_get($src) as $row) {
                $vals = [];
                foreach ($cols as $c) { $vals[] = qoq_sql_value($row[\strtolower($c)] ?? null); }
                $ins->execute($vals);
            }
            $rewrites[$name] = $sqliteName;
        }
        foreach ($rewrites as $from => $to) {
            $sql = \preg_replace('/\b' . \preg_quote($from, '/') . '\b/i', '"' . \str_replace('"', '""', $to) . '"', $sql);
        }
    }
    $stmt = $pdo->prepare($sql);
    foreach ($params as $i => $v) { $stmt->bindValue($i + 1, $v, $types[$i] ?? \PDO::PARAM_STR); }
    $stmt->execute();
    $rows = $stmt->fetchAll(\PDO::FETCH_ASSOC);
    if ((int)$maxRows >= 0) $rows = \array_slice($rows, 0, (int)$maxRows);
    $q = query_from_pdo_stmt($stmt, $rows);
    $meta = ['sql'=>$sql,'sqlparameters'=>$params,'recordcount'=>query_record_count($q),'columnlist'=>query_column_list($q),'executiontime'=>(\microtime(true)-$t0)*1000,'cached'=>false,'generatedkey'=>''];
    return [$q, $meta];
}
function query_bind_spec($v): array {
    $row = as_array($v);
    if (\is_array($row) && (map_get($row, ['value']) !== null || \array_key_exists('value', $row) || map_get($row, ['null']) !== null)) {
        return [
            'v' => map_get($row, ['value']),
            't' => map_get($row, ['cfsqltype', 'cfSqlType', 'sqltype', 'sqlType'], 'CF_SQL_VARCHAR'),
            'null' => to_bool(map_get($row, ['null'], false)),
            'list' => to_bool(map_get($row, ['list'], false)),
            'sep' => map_get($row, ['separator', 'Separator'], ','),
        ];
    }
    return ['v'=>$v,'t'=>'CF_SQL_VARCHAR','null'=>false,'list'=>false,'sep'=>','];
}
function query_execute($sql, $params = [], $options = [], array $locals = []) {
    return query_execute_result($sql, $params, $options, $locals)[0];
}

function query_execute_result($sql, $params = [], $options = [], array $locals = []): array {
    $opts = as_array($options);
    if (!\is_array($opts)) $opts = [];
    $ds = map_get($opts, ['datasource', 'dataSource']);
    $max = map_get($opts, ['maxrows', 'maxRows'], -1);
    $dbtype = \strtolower((string)map_get($opts, ['dbtype', 'dbType'], ''));
    $paramMap = as_array($params);
    $sqlOut = (string)$sql;
    $binds = [];
    $hasNamedPlaceholders = \preg_match('/:[A-Za-z_][A-Za-z0-9_]*/', $sqlOut) === 1;
    $isNamedStruct = $hasNamedPlaceholders && $paramMap !== [] && !\array_is_list($paramMap);
    if ($isNamedStruct) {
        $byName = [];
        foreach ($paramMap as $k => $v) { $byName[\strtolower((string)$k)] = query_bind_spec($v); }
        $sqlOut = \preg_replace_callback('/:([A-Za-z_][A-Za-z0-9_]*)/', static function ($m) use (&$binds, $byName) {
            $key = \strtolower($m[1]);
            $binds[] = $byName[$key] ?? ['v'=>null,'t'=>'CF_SQL_VARCHAR','null'=>true,'list'=>false,'sep'=>','];
            return '?';
        }, $sqlOut);
    } else {
        foreach (\array_values($paramMap) as $v) { $binds[] = query_bind_spec($v); }
        if (\strpos($sqlOut, '?') === false && $binds && $hasNamedPlaceholders) {
            $bi = 0;
            $sqlOut = \preg_replace_callback('/:([A-Za-z_][A-Za-z0-9_]*)/', static function ($m) use (&$bi) {
                $bi++;
                return '?';
            }, $sqlOut);
        }
    }
    $joined = \preg_replace('/\?/', '__CF_PARAM__', $sqlOut);
    if ($dbtype === 'query') { return qoq($joined, $binds, $max, $locals); }
    $qopts = [];
    foreach (['timeout','cachedWithin','cachedwithin','cachedAfter','cachedafter','cacheID','cacheId','cacheid'] as $k) {
        if (\array_key_exists($k, $opts)) $qopts[$k] = $opts[$k];
    }
    return sql_run(pdo($ds), $joined, $binds, $max, $qopts);
}
function sp_normalize_results($rawSets, $resultSpecs) { $specs = \array_values((array)$resultSpecs); $named = []; $used = []; $seq = 0; foreach ($specs as $spec) { if (\is_string($spec)) { $spec = ['name'=>$spec]; } $name = \strtolower((string)($spec['name'] ?? ('resultset' . ($seq + 1)))); $rs = isset($spec['resultset']) && $spec['resultset'] !== null && $spec['resultset'] !== '' ? (int)$spec['resultset'] : null; if ($rs === null) { while (isset($used[$seq])) $seq++; $idx = $seq; $seq++; } else { $idx = \max(0, $rs - 1); } $used[$idx] = true; $rows = $rawSets[$idx] ?? []; $max = isset($spec['maxrows']) ? (int)$spec['maxrows'] : -1; if ($max >= 0) $rows = \array_slice($rows, 0, $max); $named[$name] = query_from_rows($rows); } if (!$specs) { foreach ($rawSets as $i => $rows) { $named['resultset' . ($i + 1)] = query_from_rows($rows); } } return $named; }
function dbinfo($pdo, $type, $table = null, $pattern = null, $dbname = null) {
    $type = \strtolower((string)$type);
    $driver = $pdo->getAttribute(\PDO::ATTR_DRIVER_NAME);
    if ($type === 'version') {
        return query_from_rows([['database_productname'=>$driver,'database_version'=>(string)$pdo->getAttribute(\PDO::ATTR_SERVER_VERSION),'driver_name'=>'pdo_'.$driver,'driver_version'=>(string)$pdo->getAttribute(\PDO::ATTR_CLIENT_VERSION)]]);
    }
    if ($driver === 'sqlite') {
        if ($type === 'tables') {
            $rows = $pdo->query("SELECT name AS table_name, type AS table_type FROM sqlite_master WHERE type IN ('table','view') ORDER BY name")->fetchAll(\PDO::FETCH_ASSOC);
            return query_from_rows($rows);
        }
        if ($type === 'columns' && $table) {
            $rows = $pdo->query('PRAGMA table_info(' . $pdo->quote($table) . ')')->fetchAll(\PDO::FETCH_ASSOC);
            $out = [];
            foreach ($rows as $r) {
                $out[] = ['column_name'=>$r['name'],'type_name'=>$r['type'],'is_nullable'=>$r['notnull'] ? 'NO' : 'YES','is_primarykey'=>$r['pk'] ? 'YES' : 'NO'];
            }
            return query_from_rows($out);
        }
        if ($type === 'index' && $table) {
            $rows = $pdo->query('PRAGMA index_list(' . $pdo->quote($table) . ')')->fetchAll(\PDO::FETCH_ASSOC);
            return query_from_rows($rows);
        }
    }
    if ($driver === 'mysql' && $type === 'index' && $table) {
        $stmt = $pdo->prepare(
            'SELECT index_name, column_name, non_unique, seq_in_index AS ordinal_position
               FROM information_schema.statistics
              WHERE table_schema = COALESCE(?, DATABASE()) AND table_name = ?
              ORDER BY index_name, seq_in_index'
        );
        $stmt->execute([$dbname, $table]);
        return query_from_pdo_stmt($stmt, $stmt->fetchAll(\PDO::FETCH_ASSOC));
    }
    try {
        if ($type === 'tables') {
            // Scope to current database — unscoped information_schema spans all schemas.
            $rows = $pdo->query("SELECT table_name, table_type FROM information_schema.tables WHERE table_schema = DATABASE()")->fetchAll(\PDO::FETCH_ASSOC);
            return query_from_rows($rows);
        }
        if ($type === 'columns' && $table) {
            $stmt = $pdo->prepare('SELECT column_name, data_type AS type_name, character_maximum_length AS column_size, is_nullable FROM information_schema.columns WHERE table_schema = DATABASE() AND table_name = ?');
            $stmt->execute([$table]);
            return query_from_rows($stmt->fetchAll(\PDO::FETCH_ASSOC));
        }
    } catch (\Throwable $e) {}
    return query_from_rows([]);
}
