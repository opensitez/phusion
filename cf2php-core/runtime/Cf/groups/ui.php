<?php
/**
 * Cf runtime group: ui
 * HTML/JS stand-ins for Adobe CF UI / Ajax tags — working equivalents, not clones.
 */
namespace Cf;

/** Shared attr bag helpers for UI widgets. */
trait UiAttrs
{
    /** @param array<string,mixed> $attrs */
    protected static function atr(array $attrs, string $key, $default = null)
    {
        foreach ($attrs as $k => $v) {
            if (\strcasecmp((string) $k, $key) === 0) {
                return $v;
            }
        }
        return $default;
    }

    /** @param array<string,mixed> $attrs */
    protected static function h(array $attrs, string $key, string $default = ''): string
    {
        $v = self::atr($attrs, $key, $default);
        return \htmlspecialchars((string) $v, ENT_QUOTES, 'UTF-8');
    }

    /** @param array<string,mixed> $attrs @param list<string> $skip */
    protected static function htmlAttrs(array $attrs, array $skip = []): string
    {
        $skip = \array_map('strtolower', $skip);
        $out = '';
        foreach ($attrs as $k => $v) {
            $lk = \strtolower((string) $k);
            if (\in_array($lk, $skip, true) || $v === null || $v === false) {
                continue;
            }
            if ($v === true) {
                $out .= ' ' . \htmlspecialchars($lk, ENT_QUOTES, 'UTF-8');
                continue;
            }
            $out .= ' ' . \htmlspecialchars($lk, ENT_QUOTES, 'UTF-8') . '="'
                . \htmlspecialchars((string) $v, ENT_QUOTES, 'UTF-8') . '"';
        }
        return $out;
    }
}

final class Form
{
    use UiAttrs;

    /** @param array<string,mixed> $attrs */
    public static function open(array $attrs = []): string
    {
        $name = self::h($attrs, 'name', 'cfForm');
        $action = self::h($attrs, 'action', '');
        $method = \strtolower((string) self::atr($attrs, 'method', 'post'));
        if ($method === '') {
            $method = 'post';
        }
        $extra = self::htmlAttrs($attrs, ['name', 'action', 'method', 'format']);
        return '<form name="' . $name . '" id="' . $name . '" method="'
            . \htmlspecialchars($method, ENT_QUOTES, 'UTF-8') . '" action="' . $action
            . '" class="cf-form"' . $extra . '>';
    }

    public static function close(): string
    {
        return '</form>';
    }
}

final class Input
{
    use UiAttrs;

    /** @param array<string,mixed> $attrs */
    public static function create(array $attrs = []): string
    {
        $name = self::h($attrs, 'name', 'input');
        $type = \strtolower((string) self::atr($attrs, 'type', 'text'));
        if ($type === '' || $type === 'textinput') {
            $type = 'text';
        }
        if ($type === 'submit' || $type === 'button' || $type === 'reset') {
            $value = self::h($attrs, 'value', self::atr($attrs, 'label', 'Submit'));
            return '<button type="' . \htmlspecialchars($type, ENT_QUOTES, 'UTF-8')
                . '" name="' . $name . '" class="cf-input"'
                . self::htmlAttrs($attrs, ['name', 'type', 'label']) . '>'
                . $value . '</button>';
        }
        return '<input type="' . \htmlspecialchars($type, ENT_QUOTES, 'UTF-8')
            . '" name="' . $name . '" id="' . $name . '" class="cf-input"'
            . self::htmlAttrs($attrs, ['name', 'type']) . '>';
    }
}

final class Select
{
    use UiAttrs;

    /** @param array<string,mixed> $attrs */
    public static function open(array $attrs = []): string
    {
        $name = self::h($attrs, 'name', 'select');
        return '<select name="' . $name . '" id="' . $name . '" class="cf-select"'
            . self::htmlAttrs($attrs, ['name']) . '>';
    }

    public static function close(): string
    {
        return '</select>';
    }
}

final class Textarea
{
    use UiAttrs;

    /** @param array<string,mixed> $attrs */
    public static function open(array $attrs = []): string
    {
        $name = self::h($attrs, 'name', 'textarea');
        return '<textarea name="' . $name . '" id="' . $name . '" class="cf-textarea"'
            . self::htmlAttrs($attrs, ['name', 'value']) . '>'
            . self::h($attrs, 'value', '');
    }

    public static function close(): string
    {
        return '</textarea>';
    }
}

final class Button
{
    use UiAttrs;

    /** @param array<string,mixed> $attrs */
    public static function create(array $attrs = []): string
    {
        $label = self::h($attrs, 'label', self::atr($attrs, 'value', 'Button'));
        $type = self::h($attrs, 'type', 'button');
        $name = self::h($attrs, 'name', '');
        $n = $name !== '' ? ' name="' . $name . '"' : '';
        return '<button type="' . $type . '"' . $n . ' class="cf-button"'
            . self::htmlAttrs($attrs, ['name', 'type', 'label', 'value']) . '>'
            . $label . '</button>';
    }
}

final class Slider
{
    use UiAttrs;

    /** @param array<string,mixed> $attrs */
    public static function create(array $attrs = []): string
    {
        $name = self::h($attrs, 'name', 'slider');
        $min = self::h($attrs, 'min', '0');
        $max = self::h($attrs, 'max', '100');
        $value = self::h($attrs, 'value', $min);
        return '<input type="range" name="' . $name . '" id="' . $name
            . '" min="' . $min . '" max="' . $max . '" value="' . $value
            . '" class="cf-slider"' . self::htmlAttrs($attrs, ['name', 'min', 'max', 'value']) . '>';
    }
}

/**
 * HTML data grid (stand-in for `<cfgrid>`).
 *
 * - Column types: string, numeric/integer/float, boolean, date, datetime, textarea, select/combobox
 * - `selectmode="edit"` / column `select="yes"` → inputs named `{grid}[{row}][{field}]`
 * - Insert / delete rows + refresh (JS); persistence via Grid::persist / GridUpdate
 */
final class Grid
{
    use UiAttrs;

    /**
     * @param array<string,mixed> $attrs grid attrs (name, query, selectmode, …)
     * @param list<array<string,mixed>> $columns column defs (name, header, select, type, values, …)
     * @param list<array<string,mixed>> $rows optional static rows (when no query)
     */
    public static function render(array $attrs = [], array $columns = [], array $rows = []): string
    {
        $name = self::h($attrs, 'name', 'grid');
        $query = self::atr($attrs, 'query', null);
        $selectMode = \strtolower((string) self::atr($attrs, 'selectmode', 'row'));
        $gridEditable = $selectMode === 'edit'
            || self::truthy(self::atr($attrs, 'editable', false));
        $multi = $selectMode === 'multirow' || $selectMode === 'multi';
        $insert = self::truthy(self::atr($attrs, 'insert', $gridEditable));
        $delete = self::truthy(self::atr($attrs, 'delete', $gridEditable || $multi));
        $refreshUrl = (string) self::atr($attrs, 'href', self::atr($attrs, 'bind', ''));

        if ($columns === [] && $query !== null) {
            $columns = self::columnsFromQuery($query);
        }

        $normCols = [];
        foreach ($columns as $col) {
            $normCols[] = \is_array($col) ? $col : ['name' => (string) $col];
        }
        $columnsJson = \htmlspecialchars(
            \json_encode(\array_map(static function ($c) {
                return [
                    'name' => (string) (self::atr($c, 'name', 'col')),
                    'header' => (string) (self::atr($c, 'header', self::atr($c, 'name', 'col'))),
                    'type' => \strtolower((string) self::atr($c, 'type', 'string')),
                    'select' => self::columnEditable($c, true),
                    'values' => self::atr($c, 'values', self::atr($c, 'valueslist', '')),
                ];
            }, $normCols)),
            ENT_QUOTES,
            'UTF-8'
        );

        $class = 'cf-grid' . ($gridEditable ? ' cf-grid-editable' : '');
        $wrapId = 'cf_grid_wrap_' . \preg_replace('/[^a-zA-Z0-9_]/', '_', $name);

        $html = '<div class="cf-grid-wrap" id="' . $wrapId . '" data-grid="' . $name . '">';
        if ($insert || $delete || $refreshUrl !== '') {
            $html .= '<div class="cf-grid-toolbar">';
            if ($insert) {
                $html .= '<button type="button" class="cf-grid-insert" data-grid="' . $name . '">Insert</button> ';
            }
            if ($delete) {
                $html .= '<button type="button" class="cf-grid-delete" data-grid="' . $name . '">Delete</button> ';
            }
            if ($refreshUrl !== '') {
                $html .= '<button type="button" class="cf-grid-refresh" data-url="'
                    . \htmlspecialchars($refreshUrl, ENT_QUOTES, 'UTF-8') . '">Refresh</button>';
            } else {
                $html .= '<button type="button" class="cf-grid-refresh">Refresh</button>';
            }
            $html .= '</div>';
        }

        $html .= '<table class="' . $class . '" id="' . $name . '" data-name="' . $name . '"'
            . ($gridEditable ? ' data-editable="1"' : '')
            . ' data-columns="' . $columnsJson . '"'
            . self::htmlAttrs($attrs, [
                'name', 'query', 'format', 'selectmode', 'editable', 'columns', 'rows',
                'insert', 'delete', 'href', 'bind',
            ])
            . '>';
        $html .= '<thead><tr>';
        if ($multi || $delete) {
            $html .= '<th class="cf-grid-select"><input type="checkbox" class="cf-grid-select-all"></th>';
        }
        foreach ($normCols as $col) {
            $field = (string) (self::atr($col, 'name', 'col'));
            $header = (string) (self::atr($col, 'header', $field));
            $html .= '<th data-field="' . \htmlspecialchars($field, ENT_QUOTES, 'UTF-8') . '">'
                . \htmlspecialchars($header, ENT_QUOTES, 'UTF-8') . '</th>';
        }
        $html .= '</tr></thead><tbody>';

        $dataRows = $rows;
        if ($query !== null) {
            $dataRows = self::rowsFromQuery($query, $normCols);
        }

        $showSelect = $multi || $delete;
        if ($dataRows === []) {
            $colspan = \count($normCols) + ($showSelect ? 1 : 0);
            $html .= '<tr class="cf-grid-empty"><td colspan="' . \max(1, $colspan)
                . '">No records</td></tr>';
        } else {
            $i = 0;
            foreach ($dataRows as $row) {
                $i++;
                $html .= self::renderRow($name, $i, $row, $normCols, $gridEditable, $showSelect);
            }
        }

        $html .= '</tbody></table>';
        // Track inserts / deletes for persist()
        $html .= '<input type="hidden" name="' . $name . '__inserted" value="" class="cf-grid-inserted">';
        $html .= '<input type="hidden" name="' . $name . '__deleted" value="" class="cf-grid-deleted">';
        $html .= self::gridScript($name, $wrapId, $gridEditable, $showSelect);
        $html .= '</div>';
        return $html;
    }

    /**
     * Posted cell edits: `{grid}[row][field] => value` (1-based row keys).
     * @return array<int,array<string,mixed>>
     */
    public static function posted(string $gridName, ?array $source = null): array
    {
        $source = $source ?? $_POST;
        $bag = $source[$gridName] ?? null;
        if (!\is_array($bag)) {
            return [];
        }
        $out = [];
        foreach ($bag as $rowIdx => $fields) {
            if (!\is_array($fields)) {
                continue;
            }
            $out[(int) $rowIdx] = $fields;
        }
        \ksort($out);
        return $out;
    }

    /** @return list<int> */
    public static function postedDeleted(string $gridName, ?array $source = null): array
    {
        $source = $source ?? $_POST;
        $raw = (string) ($source[$gridName . '__deleted'] ?? '');
        if ($raw === '') {
            return [];
        }
        $ids = [];
        foreach (\preg_split('/\s*,\s*/', $raw) as $p) {
            if ($p !== '' && \is_numeric($p)) {
                $ids[] = (int) $p;
            }
        }
        return $ids;
    }

    /** @return list<int> */
    public static function postedInserted(string $gridName, ?array $source = null): array
    {
        $source = $source ?? $_POST;
        $raw = (string) ($source[$gridName . '__inserted'] ?? '');
        if ($raw === '') {
            return [];
        }
        $ids = [];
        foreach (\preg_split('/\s*,\s*/', $raw) as $p) {
            if ($p !== '' && \is_numeric($p)) {
                $ids[] = (int) $p;
            }
        }
        return $ids;
    }

    /**
     * Apply posted grid changes onto a CF query (in place) and return a change summary.
     *
     * @param list<array<string,mixed>> $columns
     * @return array{updated:int,inserted:int,deleted:int,query:mixed}
     */
    public static function persist(string $gridName, &$query, array $columns = [], ?array $source = null): array
    {
        $source = $source ?? $_POST;
        $posted = self::posted($gridName, $source);
        $deleted = self::postedDeleted($gridName, $source);
        $inserted = self::postedInserted($gridName, $source);

        if ($columns === [] && $query !== null) {
            $columns = self::columnsFromQuery($query);
        }
        $colTypes = [];
        foreach ($columns as $col) {
            $col = \is_array($col) ? $col : ['name' => (string) $col];
            $field = \strtolower((string) self::atr($col, 'name', ''));
            if ($field !== '') {
                $colTypes[$field] = \strtolower((string) self::atr($col, 'type', 'string'));
            }
        }

        $rows = self::rowsFromQuery($query, $columns);
        $updated = 0;

        // Updates (existing 1-based indices, skipping deleted)
        foreach ($posted as $idx => $fields) {
            if (\in_array($idx, $deleted, true) || \in_array($idx, $inserted, true)) {
                continue;
            }
            $i = $idx - 1;
            if ($i < 0 || $i >= \count($rows)) {
                continue;
            }
            foreach ($fields as $field => $val) {
                $fk = \strtolower((string) $field);
                $rows[$i][$fk] = self::coerceType($val, $colTypes[$fk] ?? 'string');
            }
            $updated++;
        }

        // Inserts: new rows from posted data with inserted indices
        $insertCount = 0;
        foreach ($inserted as $idx) {
            $fields = $posted[$idx] ?? [];
            $row = [];
            foreach ($colTypes as $fk => $type) {
                $row[$fk] = self::coerceType($fields[$fk] ?? '', $type);
            }
            foreach ($fields as $field => $val) {
                $fk = \strtolower((string) $field);
                $row[$fk] = self::coerceType($val, $colTypes[$fk] ?? 'string');
            }
            $rows[] = $row;
            $insertCount++;
        }

        // Deletes: remove highest indices first
        $del = $deleted;
        \rsort($del, SORT_NUMERIC);
        $deleteCount = 0;
        foreach ($del as $idx) {
            if (\in_array($idx, $inserted, true)) {
                // inserted-then-deleted: drop from end bag already handled by not inserting
                continue;
            }
            $i = $idx - 1;
            if ($i >= 0 && $i < \count($rows)) {
                \array_splice($rows, $i, 1);
                $deleteCount++;
            }
        }

        $query = self::queryFromRows($rows, $columns);
        return [
            'updated' => $updated,
            'inserted' => $insertCount,
            'deleted' => $deleteCount,
            'query' => $query,
        ];
    }

    /**
     * Persist posted grid edits to a database table (cfgridupdate datasource/tablename).
     * Keys identify rows for UPDATE/DELETE; non-key fields are written from the POST payload.
     *
     * @param list<string> $keyColumns
     * @param list<array<string,mixed>> $columns optional type info
     * @return array{updated:int,inserted:int,deleted:int}
     */
    public static function persistTable(
        string $gridName,
        $datasource,
        string $table,
        array $keyColumns = [],
        array $columns = [],
        ?array $source = null
    ): array {
        $source = $source ?? $_POST;
        $pdo = $datasource instanceof \PDO
            ? $datasource
            : (\function_exists(__NAMESPACE__ . '\\pdo') ? pdo($datasource) : null);
        if (!$pdo instanceof \PDO) {
            throw new ExpressionException('cfgridupdate: datasource required');
        }
        $table = \preg_replace('/[^a-zA-Z0-9_\\.]+/', '', $table) ?? $table;
        $posted = self::posted($gridName, $source);
        $deleted = self::postedDeleted($gridName, $source);
        $inserted = self::postedInserted($gridName, $source);

        $colTypes = [];
        $allFields = [];
        foreach ($columns as $col) {
            $col = \is_array($col) ? $col : ['name' => (string) $col];
            $field = \strtolower((string) self::atr($col, 'name', ''));
            if ($field === '') {
                continue;
            }
            $allFields[] = $field;
            $colTypes[$field] = \strtolower((string) self::atr($col, 'type', 'string'));
        }
        if ($keyColumns === [] && $allFields) {
            $keyColumns = [$allFields[0]];
        }
        $keyColumns = \array_map(static fn ($k) => \strtolower((string) $k), $keyColumns);

        $updated = 0;
        $insertCount = 0;
        $deleteCount = 0;

        foreach ($deleted as $idx) {
            if (\in_array($idx, $inserted, true)) {
                continue;
            }
            $fields = $posted[$idx] ?? [];
            if ($fields === [] || $keyColumns === []) {
                continue;
            }
            $where = [];
            $params = [];
            foreach ($keyColumns as $k) {
                if (!\array_key_exists($k, $fields)) {
                    continue 2;
                }
                $where[] = $k . ' = ?';
                $params[] = self::coerceType($fields[$k], $colTypes[$k] ?? 'string');
            }
            if ($where) {
                $sql = 'DELETE FROM ' . $table . ' WHERE ' . \implode(' AND ', $where);
                $stmt = $pdo->prepare($sql);
                $stmt->execute($params);
                $deleteCount += $stmt->rowCount();
            }
        }

        foreach ($posted as $idx => $fields) {
            if (\in_array($idx, $deleted, true)) {
                continue;
            }
            $norm = [];
            foreach ($fields as $field => $val) {
                $fk = \strtolower((string) $field);
                $norm[$fk] = self::coerceType($val, $colTypes[$fk] ?? 'string');
            }
            if (\in_array($idx, $inserted, true)) {
                $cols = \array_keys($norm);
                if ($cols === []) {
                    continue;
                }
                $sql = 'INSERT INTO ' . $table . ' (' . \implode(',', $cols) . ') VALUES ('
                    . \implode(',', \array_fill(0, \count($cols), '?')) . ')';
                $stmt = $pdo->prepare($sql);
                $stmt->execute(\array_values($norm));
                $insertCount++;
                continue;
            }
            $set = [];
            $params = [];
            foreach ($norm as $fk => $val) {
                if (\in_array($fk, $keyColumns, true)) {
                    continue;
                }
                $set[] = $fk . ' = ?';
                $params[] = $val;
            }
            $where = [];
            foreach ($keyColumns as $k) {
                if (!\array_key_exists($k, $norm)) {
                    continue 2;
                }
                $where[] = $k . ' = ?';
                $params[] = $norm[$k];
            }
            if ($set && $where) {
                $sql = 'UPDATE ' . $table . ' SET ' . \implode(', ', $set)
                    . ' WHERE ' . \implode(' AND ', $where);
                $stmt = $pdo->prepare($sql);
                $stmt->execute($params);
                $updated += \max(1, $stmt->rowCount());
            }
        }

        return [
            'updated' => $updated,
            'inserted' => $insertCount,
            'deleted' => $deleteCount,
        ];
    }

    /** @deprecated use render() */
    public static function open(array $attrs = []): string
    {
        return self::render($attrs, [], []);
    }

    public static function close(): string
    {
        return '';
    }

    /** @param mixed $row @param list<array<string,mixed>> $columns */
    private static function renderRow(
        string $name,
        int $i,
        $row,
        array $columns,
        bool $gridEditable,
        bool $showSelect
    ): string {
        $row = \is_array($row) || $row instanceof \ArrayAccess ? $row : [];
        $html = '<tr class="cf-grid-row" data-row="' . $i . '">';
        if ($showSelect) {
            $html .= '<td class="cf-grid-select"><input type="checkbox" name="'
                . $name . '_selected[]" value="' . $i . '" class="cf-grid-row-select"></td>';
        }
        foreach ($columns as $col) {
            $field = (string) (self::atr($col, 'name', ''));
            $val = self::cellValue($row, $field);
            $editable = self::columnEditable($col, $gridEditable);
            $html .= '<td data-field="' . \htmlspecialchars($field, ENT_QUOTES, 'UTF-8') . '">';
            $html .= $editable
                ? self::editControl($name, $i, $field, $val, $col)
                : self::displayValue($val, $col);
            $html .= '</td>';
        }
        $html .= '</tr>';
        return $html;
    }

    /** @param array<string,mixed> $col */
    private static function displayValue($val, array $col): string
    {
        $type = \strtolower((string) self::atr($col, 'type', 'string'));
        if ($type === 'boolean' || $type === 'yesno' || $type === 'checkbox') {
            return self::truthy($val) ? 'Yes' : 'No';
        }
        return \htmlspecialchars((string) $val, ENT_QUOTES, 'UTF-8');
    }

    /** @param array<string,mixed> $col */
    private static function columnEditable(array $col, bool $gridEditDefault): bool
    {
        if (\array_key_exists('select', $col) || \array_key_exists('Select', $col)) {
            return self::truthy(self::atr($col, 'select', false));
        }
        if (\array_key_exists('editable', $col)) {
            return self::truthy(self::atr($col, 'editable', false));
        }
        return $gridEditDefault;
    }

    private static function truthy($v): bool
    {
        if (\is_bool($v)) {
            return $v;
        }
        $s = \strtolower(\trim((string) $v));
        return \in_array($s, ['1', 'true', 'yes', 'on'], true);
    }

    private static function coerceType($val, string $type)
    {
        $type = \strtolower($type);
        if ($type === 'boolean' || $type === 'yesno' || $type === 'checkbox') {
            return self::truthy($val);
        }
        if ($type === 'integer' || $type === 'int') {
            return (int) $val;
        }
        if ($type === 'numeric' || $type === 'float' || $type === 'double' || $type === 'currency') {
            return \is_numeric($val) ? 0 + $val : 0;
        }
        return (string) $val;
    }

    /** @param array<string,mixed> $col */
    private static function editControl(
        string $grid,
        int $row,
        string $field,
        $val,
        array $col
    ): string {
        $type = \strtolower((string) self::atr($col, 'type', 'string'));
        $inputName = $grid . '[' . $row . '][' . $field . ']';
        $escName = \htmlspecialchars($inputName, ENT_QUOTES, 'UTF-8');
        $escVal = \htmlspecialchars((string) $val, ENT_QUOTES, 'UTF-8');
        $values = self::atr($col, 'values', self::atr($col, 'valueslist', null));

        if ($type === 'boolean' || $type === 'yesno' || $type === 'checkbox') {
            $checked = self::truthy($val) ? ' checked' : '';
            return '<input type="hidden" name="' . $escName . '" value="0">'
                . '<input type="checkbox" name="' . $escName . '" value="1"' . $checked . '>';
        }
        if ($type === 'select' || $type === 'combobox' || $type === 'dropdown_list' || $values !== null && $values !== '') {
            $opts = self::parseValues($values);
            $html = '<select name="' . $escName . '">';
            foreach ($opts as $opt) {
                $ov = \htmlspecialchars((string) $opt, ENT_QUOTES, 'UTF-8');
                $sel = ((string) $val === (string) $opt) ? ' selected' : '';
                $html .= '<option value="' . $ov . '"' . $sel . '>' . $ov . '</option>';
            }
            $html .= '</select>';
            return $html;
        }
        if ($type === 'numeric' || $type === 'integer' || $type === 'int' || $type === 'float' || $type === 'double' || $type === 'currency') {
            $step = ($type === 'integer' || $type === 'int') ? '1' : 'any';
            return '<input type="number" step="' . $step . '" name="' . $escName . '" value="' . $escVal . '">';
        }
        if ($type === 'date') {
            $d = self::formatDateInput($val, false);
            return '<input type="date" name="' . $escName . '" value="' . \htmlspecialchars($d, ENT_QUOTES, 'UTF-8') . '">';
        }
        if ($type === 'datetime' || $type === 'timestamp') {
            $d = self::formatDateInput($val, true);
            return '<input type="datetime-local" name="' . $escName . '" value="' . \htmlspecialchars($d, ENT_QUOTES, 'UTF-8') . '">';
        }
        if ($type === 'textarea' || $type === 'memo') {
            return '<textarea name="' . $escName . '">' . $escVal . '</textarea>';
        }
        if ($type === 'password') {
            return '<input type="password" name="' . $escName . '" value="' . $escVal . '">';
        }
        if ($type === 'email') {
            return '<input type="email" name="' . $escName . '" value="' . $escVal . '">';
        }
        if ($type === 'url') {
            return '<input type="url" name="' . $escName . '" value="' . $escVal . '">';
        }
        return '<input type="text" name="' . $escName . '" value="' . $escVal . '">';
    }

    /** @return list<string> */
    private static function parseValues($values): array
    {
        if (\is_array($values) || $values instanceof \Traversable) {
            $out = [];
            foreach ($values as $v) {
                $out[] = (string) $v;
            }
            return $out;
        }
        $s = \trim((string) $values);
        if ($s === '') {
            return [];
        }
        return \preg_split('/\s*,\s*/', $s) ?: [];
    }

    private static function formatDateInput($val, bool $withTime): string
    {
        if ($val instanceof \DateTimeInterface) {
            return $withTime ? $val->format('Y-m-d\\TH:i') : $val->format('Y-m-d');
        }
        $s = \trim((string) $val);
        if ($s === '') {
            return '';
        }
        $ts = \strtotime($s);
        if ($ts === false) {
            return $s;
        }
        return $withTime ? \date('Y-m-d\\TH:i', $ts) : \date('Y-m-d', $ts);
    }

    private static function gridScript(string $name, string $wrapId, bool $editable, bool $showSelect): string
    {
        $n = \json_encode($name);
        $w = \json_encode($wrapId);
        return '<script>(function(){'
            . 'var wrap=document.getElementById(' . $w . ');if(!wrap)return;'
            . 'var table=wrap.querySelector("table.cf-grid");if(!table)return;'
            . 'var name=' . $n . ';'
            . 'var cols=JSON.parse(table.getAttribute("data-columns")||"[]");'
            . 'var inserted=wrap.querySelector(".cf-grid-inserted");'
            . 'var deleted=wrap.querySelector(".cf-grid-deleted");'
            . 'function nextRow(){var m=0;table.querySelectorAll("tbody tr.cf-grid-row").forEach(function(tr){m=Math.max(m,parseInt(tr.getAttribute("data-row"),10)||0);});return m+1;}'
            . 'function mark(el,v){if(!el)return;var cur=(el.value?el.value.split(",").filter(Boolean):[]);if(cur.indexOf(String(v))<0)cur.push(String(v));el.value=cur.join(",");}'
            . 'function unmark(el,v){if(!el)return;el.value=(el.value?el.value.split(",").filter(Boolean):[]).filter(function(x){return x!==String(v);}).join(",");}'
            . 'function control(row,col,val){var f=col.name,t=(col.type||"string").toLowerCase(),nm=name+"["+row+"]["+f+"]",esc=function(s){return String(s).replace(/&/g,"&amp;").replace(/"/g,"&quot;").replace(/</g,"&lt;");};'
            . 'if(t==="boolean"||t==="yesno"||t==="checkbox"){return \'<input type="hidden" name="\'+nm+\'" value="0"><input type="checkbox" name="\'+nm+\'" value="1">\';}'
            . 'if(t==="numeric"||t==="integer"||t==="int"||t==="float"||t==="double"||t==="currency"){return \'<input type="number" name="\'+nm+\'" value="\'+esc(val||"")+\'">\';}'
            . 'if(t==="date"){return \'<input type="date" name="\'+nm+\'" value="\'+esc(val||"")+\'">\';}'
            . 'if(t==="datetime"||t==="timestamp"){return \'<input type="datetime-local" name="\'+nm+\'" value="\'+esc(val||"")+\'">\';}'
            . 'if(t==="textarea"||t==="memo"){return \'<textarea name="\'+nm+\'">\'+esc(val||"")+\'</textarea>\';}'
            . 'if(t==="select"||t==="combobox"||col.values){var opts=String(col.values||"").split(/\\s*,\\s*/),h=\'<select name="\'+nm+\'">\';opts.forEach(function(o){if(!o)return;h+=\'<option value="\'+esc(o)+\'">\'+esc(o)+\'</option>\';});return h+"</select>";}'
            . 'return \'<input type="text" name="\'+nm+\'" value="\'+esc(val||"")+\'">\';}'
            . 'wrap.addEventListener("click",function(e){'
            . 'var t=e.target;if(!t)return;'
            . 'if(t.classList.contains("cf-grid-select-all")){wrap.querySelectorAll(".cf-grid-row-select").forEach(function(c){c.checked=t.checked;});return;}'
            . 'if(t.classList.contains("cf-grid-refresh")){var u=t.getAttribute("data-url");if(u){location.href=u;}else{location.reload();}return;}'
            . 'if(t.classList.contains("cf-grid-insert")){var tb=table.querySelector("tbody");var empty=tb.querySelector(".cf-grid-empty");if(empty)empty.remove();var r=nextRow();var tr=document.createElement("tr");tr.className="cf-grid-row cf-grid-row-new";tr.setAttribute("data-row",r);var html="";'
            . ($showSelect ? 'html+=\'<td class="cf-grid-select"><input type="checkbox" name="\'+name+\'_selected[]" value="\'+r+\'" class="cf-grid-row-select" checked></td>\';' : '')
            . 'cols.forEach(function(c){html+=\'<td data-field="\'+c.name+\'">\'+(c.select!==false?control(r,c,""):"")+\'</td>\';});tr.innerHTML=html;tb.appendChild(tr);mark(inserted,r);return;}'
            . 'if(t.classList.contains("cf-grid-delete")){table.querySelectorAll("tbody tr.cf-grid-row").forEach(function(tr){var cb=tr.querySelector(".cf-grid-row-select");if(cb&&cb.checked){var r=tr.getAttribute("data-row");if(tr.classList.contains("cf-grid-row-new")){unmark(inserted,r);}else{mark(deleted,r);}tr.remove();}});'
            . 'if(!table.querySelector("tbody tr.cf-grid-row")){var cspan=cols.length' . ($showSelect ? '+1' : '') . ';table.querySelector("tbody").innerHTML=\'<tr class="cf-grid-empty"><td colspan="\'+cspan+\'">No records</td></tr>\';}return;}'
            . '});'
            . '})();</script>';
    }

    /** @param mixed $query @return list<array<string,mixed>> */
    private static function columnsFromQuery($query): array
    {
        $cols = [];
        if (\is_array($query) || $query instanceof \ArrayAccess) {
            $list = $query['columns'] ?? null;
            if (\is_array($list) || $list instanceof \Traversable) {
                foreach ($list as $c) {
                    $cols[] = ['name' => (string) $c, 'header' => (string) $c];
                }
            }
        }
        return $cols;
    }

    /**
     * @param mixed $query
     * @param list<array<string,mixed>> $columns
     * @return list<array<string,mixed>>
     */
    private static function rowsFromQuery($query, array $columns): array
    {
        if (\function_exists(__NAMESPACE__ . '\\query_data_get')) {
            try {
                $data = query_data_get($query);
                if (\is_array($data)) {
                    return \array_values($data);
                }
            } catch (\Throwable $e) {
                // fall through
            }
        }
        if ($query instanceof \Traversable) {
            return \iterator_to_array($query, false);
        }
        if (\is_array($query)) {
            if (isset($query['data']) && \is_array($query['data'])) {
                return \array_values($query['data']);
            }
            if ($query !== [] && \array_is_list($query)) {
                return $query;
            }
        }
        return [];
    }

    /** @param list<array<string,mixed>> $rows @param list<array<string,mixed>> $columns */
    private static function queryFromRows(array $rows, array $columns)
    {
        $colNames = [];
        foreach ($columns as $col) {
            $col = \is_array($col) ? $col : ['name' => (string) $col];
            $n = (string) self::atr($col, 'name', '');
            if ($n !== '') {
                $colNames[] = $n;
            }
        }
        if ($colNames === [] && $rows) {
            $colNames = \array_map('strval', \array_keys($rows[0]));
        }
        if (\function_exists(__NAMESPACE__ . '\\query_from_rows')) {
            return query_from_rows($rows, $colNames);
        }
        return ['query' => true, 'columns' => $colNames, 'data' => $rows, 'currentrow' => 1];
    }

    /** @param mixed $row */
    private static function cellValue($row, string $field)
    {
        if ($field === '') {
            return '';
        }
        if (\function_exists(__NAMESPACE__ . '\\query_row_get') && (\is_array($row) || $row instanceof \ArrayAccess)) {
            $v = query_row_get($row, $field);
            return $v === null ? '' : $v;
        }
        if (\is_array($row)) {
            foreach ($row as $k => $v) {
                if (\is_string($k) && \strcasecmp($k, $field) === 0) {
                    return $v;
                }
            }
        }
        return '';
    }
}

final class GridColumn
{
    use UiAttrs;

    /** Column defs are consumed by Grid::render; standalone echo is a header cell. */
    public static function create(array $attrs = []): string
    {
        $header = self::h($attrs, 'header', self::atr($attrs, 'name', 'col'));
        $name = self::h($attrs, 'name', $header);
        return '<th data-field="' . $name . '">' . $header . '</th>';
    }
}

final class GridRow
{
    use UiAttrs;

    public static function create(array $attrs = []): string
    {
        $cells = '';
        foreach ($attrs as $k => $v) {
            if (\strcasecmp((string) $k, 'name') === 0) {
                continue;
            }
            $cells .= '<td>' . \htmlspecialchars((string) $v, ENT_QUOTES, 'UTF-8') . '</td>';
        }
        return '<tr class="cf-grid-row">' . $cells . '</tr>';
    }
}

/**
 * `<cfgridupdate>` — same job as CF: take the posted grid and write it back
 * (to a query var and/or a DB table). Under the hood it's plain PDO / query structs.
 */
final class GridUpdate
{
    use UiAttrs;

    /**
     * @param array<string,mixed> $attrs grid, query?, datasource?, tablename?, keyonly?/keycolumns?, columns?
     * @return array{updated:int,inserted:int,deleted:int,query?:mixed}
     */
    public static function create(array $attrs = []): array
    {
        $grid = (string) self::atr($attrs, 'grid', '');
        if ($grid === '') {
            return ['updated' => 0, 'inserted' => 0, 'deleted' => 0];
        }
        $columns = self::atr($attrs, 'columns', []);
        if (!\is_array($columns)) {
            $columns = [];
        }

        $table = self::atr($attrs, 'tablename', self::atr($attrs, 'table', null));
        $ds = self::atr($attrs, 'datasource', null);
        $result = ['updated' => 0, 'inserted' => 0, 'deleted' => 0];

        if ($table !== null && $table !== '' && $ds !== null && $ds !== '') {
            $keys = self::atr($attrs, 'keycolumns', self::atr($attrs, 'keyonly', []));
            if (\is_string($keys)) {
                $keys = \preg_split('/\s*,\s*/', $keys) ?: [];
            }
            if (!\is_array($keys)) {
                $keys = [];
            }
            $result = Grid::persistTable($grid, $ds, (string) $table, $keys, $columns);
        }

        if (\array_key_exists('query', $attrs)) {
            $query = $attrs['query'];
            $qResult = Grid::persist($grid, $query, $columns);
            $result['query'] = $qResult['query'];
            if (empty($table)) {
                $result['updated'] = $qResult['updated'];
                $result['inserted'] = $qResult['inserted'];
                $result['deleted'] = $qResult['deleted'];
            }
        }

        return $result;
    }
}

final class Tree
{
    use UiAttrs;

    /** @param array<string,mixed> $attrs */
    public static function open(array $attrs = []): string
    {
        $name = self::h($attrs, 'name', 'tree');
        return '<ul class="cf-tree" id="' . $name . '"'
            . self::htmlAttrs($attrs, ['name']) . '>';
    }

    public static function close(): string
    {
        return '</ul>';
    }
}

final class TreeItem
{
    use UiAttrs;

    /** @param array<string,mixed> $attrs */
    public static function create(array $attrs = []): string
    {
        $label = self::h($attrs, 'display', self::atr($attrs, 'value', 'item'));
        $value = self::h($attrs, 'value', $label);
        return '<li class="cf-tree-item" data-value="' . $value . '"'
            . self::htmlAttrs($attrs, ['display', 'value', 'parent', 'img', 'imgopen']) . '>'
            . $label . '</li>';
    }
}

final class Calendar
{
    use UiAttrs;

    /** @param array<string,mixed> $attrs */
    public static function create(array $attrs = []): string
    {
        $name = self::h($attrs, 'name', 'calendar');
        $value = self::h($attrs, 'selecteddate', self::atr($attrs, 'value', ''));
        return '<input type="date" name="' . $name . '" id="' . $name . '" value="' . $value
            . '" class="cf-calendar"' . self::htmlAttrs($attrs, ['name', 'selecteddate', 'value']) . '>';
    }
}

/**
 * `<cfchart>` — SVG bar/line/pie (reuses `\Cf\Report` chart renderer when available).
 * Nested `<cfchartseries>` / `<cfchartdata item= value=>` feed the series.
 */
final class Chart
{
    use UiAttrs;

    /** @var list<array{attrs:array<string,mixed>,series:list<array{attrs:array<string,mixed>,data:list<array{item:string,value:float}>}>}> */
    private static array $stack = [];

    /** @param array<string,mixed> $attrs */
    public static function open(array $attrs = []): string
    {
        self::$stack[] = ['attrs' => $attrs, 'series' => []];
        return '';
    }

    public static function close(): string
    {
        if (self::$stack === []) {
            return '';
        }
        $chart = \array_pop(self::$stack);
        return self::render($chart['attrs'], $chart['series']);
    }

    /** @internal @return array{attrs:array<string,mixed>,series:list<array{attrs:array<string,mixed>,data:list<array{item:string,value:float}>}>}|null */
    public static function &currentRef(): array
    {
        if (self::$stack === []) {
            self::$stack[] = ['attrs' => [], 'series' => []];
        }
        $i = \count(self::$stack) - 1;
        return self::$stack[$i];
    }

    /** @internal */
    public static function hasOpen(): bool
    {
        return self::$stack !== [];
    }

    /**
     * @param array<string,mixed> $attrs
     * @param list<array{attrs:array<string,mixed>,data:list<array{item:string,value:float}>}> $series
     */
    private static function render(array $attrs, array $series): string
    {
        $type = \strtolower((string) self::atr(
            $attrs,
            'type',
            self::atr($series[0]['attrs'] ?? [], 'type', 'bar')
        ));
        $title = (string) self::atr($attrs, 'title', '');
        $w = (int) self::atr($attrs, 'chartwidth', self::atr($attrs, 'width', 560));
        $h = (int) self::atr($attrs, 'chartheight', self::atr($attrs, 'height', 280));
        $points = [];
        foreach ($series as $s) {
            foreach ($s['data'] as $d) {
                $points[] = ['label' => $d['item'], 'value' => $d['value']];
            }
        }
        // query= style: category + value columns
        $query = self::atr($attrs, 'query', null);
        if ($points === [] && $query !== null && $query !== '') {
            $cat = (string) self::atr($attrs, 'categorycolumn', self::atr($attrs, 'itemcolumn', ''));
            $val = (string) self::atr($attrs, 'valuecolumn', '');
            if (\function_exists(__NAMESPACE__ . '\\is_query') && is_query($query)) {
                foreach (query_data_get($query) as $row) {
                    $row = as_array($row);
                    $points[] = [
                        'label' => (string) ($row[\strtolower($cat)] ?? $row[$cat] ?? ''),
                        'value' => (float) ($row[\strtolower($val)] ?? $row[$val] ?? 0),
                    ];
                }
            } elseif (\is_array($query) || $query instanceof \ArrayObject) {
                foreach (as_array($query) as $row) {
                    $row = as_array($row);
                    $points[] = [
                        'label' => (string) ($row[\strtolower($cat)] ?? $row[$cat] ?? ''),
                        'value' => (float) ($row[\strtolower($val)] ?? $row[$val] ?? 0),
                    ];
                }
            }
        }
        if ($points === []) {
            return '<div class="cf-chart cf-chart-empty">No chart data</div>';
        }
        if (\class_exists(__NAMESPACE__ . '\\Report', false) && \method_exists(Report::class, 'renderChartSvg')) {
            return '<div class="cf-chart">' . Report::renderChartSvg($type, $points, [
                'title' => $title,
                'width' => $w,
                'height' => $h,
            ]) . '</div>';
        }
        // Fallback: simple HTML table
        $out = '<div class="cf-chart"><table class="cf-chart-fallback"><caption>'
            . \htmlspecialchars($title, ENT_QUOTES, 'UTF-8') . '</caption>';
        foreach ($points as $p) {
            $out .= '<tr><td>' . \htmlspecialchars($p['label'], ENT_QUOTES, 'UTF-8')
                . '</td><td>' . \htmlspecialchars((string) $p['value'], ENT_QUOTES, 'UTF-8') . '</td></tr>';
        }
        return $out . '</table></div>';
    }
}

final class ChartSeries
{
    use UiAttrs;

    /** @param array<string,mixed> $attrs */
    public static function open(array $attrs = []): string
    {
        if (!Chart::hasOpen()) {
            Chart::open([]);
        }
        $cur = &Chart::currentRef();
        $cur['series'][] = ['attrs' => $attrs, 'data' => []];
        return '';
    }

    public static function close(): string
    {
        return '';
    }
}

final class ChartData
{
    use UiAttrs;

    /** @param array<string,mixed> $attrs */
    public static function create(array $attrs = []): string
    {
        if (!Chart::hasOpen()) {
            return '';
        }
        $cur = &Chart::currentRef();
        if ($cur['series'] === []) {
            $cur['series'][] = ['attrs' => [], 'data' => []];
        }
        $i = \count($cur['series']) - 1;
        $cur['series'][$i]['data'][] = [
            'item' => (string) self::atr($attrs, 'item', ''),
            'value' => (float) self::atr($attrs, 'value', 0),
        ];
        return '';
    }
}

final class Div
{
    use UiAttrs;

    /** @param array<string,mixed> $attrs */
    public static function open(array $attrs = []): string
    {
        $id = self::h($attrs, 'id', self::atr($attrs, 'name', 'cfdiv'));
        $bind = self::atr($attrs, 'bind', null);
        $extra = self::htmlAttrs($attrs, ['id', 'name', 'bind']);
        $data = $bind !== null ? ' data-bind="' . \htmlspecialchars((string) $bind, ENT_QUOTES, 'UTF-8') . '"' : '';
        return '<div id="' . $id . '" class="cf-div"' . $data . $extra . '>';
    }

    public static function close(): string
    {
        return '</div>';
    }
}

final class Window
{
    use UiAttrs;

    /** @param array<string,mixed> $attrs */
    public static function open(array $attrs = []): string
    {
        $name = self::h($attrs, 'name', 'window');
        $title = self::h($attrs, 'title', $name);
        return '<dialog class="cf-window" id="' . $name . '" open'
            . self::htmlAttrs($attrs, ['name', 'title', 'initshow', 'draggable', 'resizable'])
            . '><header class="cf-window-title">' . $title . '</header><div class="cf-window-body">';
    }

    public static function close(): string
    {
        return '</div></dialog>';
    }
}

final class Layout
{
    use UiAttrs;

    /** @param array<string,mixed> $attrs */
    public static function open(array $attrs = []): string
    {
        $name = self::h($attrs, 'name', 'layout');
        $type = self::h($attrs, 'type', 'hbox');
        return '<div class="cf-layout cf-layout-' . $type . '" id="' . $name . '"'
            . self::htmlAttrs($attrs, ['name', 'type']) . '>';
    }

    public static function close(): string
    {
        return '</div>';
    }
}

final class LayoutArea
{
    use UiAttrs;

    /** @param array<string,mixed> $attrs */
    public static function open(array $attrs = []): string
    {
        $name = self::h($attrs, 'name', 'area');
        $pos = self::h($attrs, 'position', 'center');
        return '<section class="cf-layout-area" data-position="' . $pos . '" id="' . $name . '"'
            . self::htmlAttrs($attrs, ['name', 'position', 'size', 'source']) . '>';
    }

    public static function close(): string
    {
        return '</section>';
    }
}

final class Pod
{
    use UiAttrs;

    /** @param array<string,mixed> $attrs */
    public static function open(array $attrs = []): string
    {
        $title = self::h($attrs, 'title', 'Pod');
        $name = self::h($attrs, 'name', 'pod');
        return '<aside class="cf-pod" id="' . $name . '"'
            . self::htmlAttrs($attrs, ['name', 'title', 'source'])
            . '><header>' . $title . '</header><div class="cf-pod-body">';
    }

    public static function close(): string
    {
        return '</div></aside>';
    }
}

final class Tooltip
{
    use UiAttrs;

    /** @param array<string,mixed> $attrs */
    public static function open(array $attrs = []): string
    {
        $text = self::h($attrs, 'tooltip', self::atr($attrs, 'title', ''));
        return '<span class="cf-tooltip" title="' . $text . '"'
            . self::htmlAttrs($attrs, ['tooltip', 'title', 'source']) . '>';
    }

    public static function close(): string
    {
        return '</span>';
    }
}

final class ProgressBar
{
    use UiAttrs;

    /** @param array<string,mixed> $attrs */
    public static function create(array $attrs = []): string
    {
        $name = self::h($attrs, 'name', 'progress');
        $value = (float) self::atr($attrs, 'value', 0);
        $max = (float) self::atr($attrs, 'max', 100);
        return '<progress class="cf-progressbar" id="' . $name . '" value="'
            . $value . '" max="' . $max . '"'
            . self::htmlAttrs($attrs, ['name', 'value', 'max']) . '></progress>';
    }
}

final class MessageBox
{
    use UiAttrs;

    /** @param array<string,mixed> $attrs */
    public static function create(array $attrs = []): string
    {
        $title = self::h($attrs, 'title', 'Message');
        $message = self::h($attrs, 'message', '');
        $type = self::h($attrs, 'type', 'info');
        return '<div class="cf-messagebox cf-messagebox-' . $type . '" role="alert"'
            . self::htmlAttrs($attrs, ['title', 'message', 'type'])
            . '><strong>' . $title . '</strong> ' . $message . '</div>';
    }
}

final class Map
{
    use UiAttrs;

    /** @param array<string,mixed> $attrs */
    public static function open(array $attrs = []): string
    {
        $name = self::h($attrs, 'name', 'map');
        $center = self::h($attrs, 'centerlatitude', '') . ',' . self::h($attrs, 'centerlongitude', '');
        return '<div class="cf-map" id="' . $name . '" data-center="' . $center . '"'
            . self::htmlAttrs($attrs, ['name', 'centerlatitude', 'centerlongitude', 'width', 'height'])
            . ' style="min-height:240px;background:#e8eef3">';
    }

    public static function close(): string
    {
        return '</div>';
    }
}

final class MapItem
{
    use UiAttrs;

    /** @param array<string,mixed> $attrs */
    public static function create(array $attrs = []): string
    {
        $lat = self::h($attrs, 'latitude', '0');
        $lon = self::h($attrs, 'longitude', '0');
        $tip = self::h($attrs, 'tip', self::atr($attrs, 'name', 'marker'));
        return '<div class="cf-map-item" data-lat="' . $lat . '" data-lon="' . $lon . '">'
            . $tip . '</div>';
    }
}

final class Menu
{
    use UiAttrs;

    /** @param array<string,mixed> $attrs */
    public static function open(array $attrs = []): string
    {
        $name = self::h($attrs, 'name', 'menu');
        return '<nav class="cf-menu" id="' . $name . '"><ul'
            . self::htmlAttrs($attrs, ['name', 'type']) . '>';
    }

    public static function close(): string
    {
        return '</ul></nav>';
    }
}

final class MenuItem
{
    use UiAttrs;

    /** @param array<string,mixed> $attrs */
    public static function create(array $attrs = []): string
    {
        $label = self::h($attrs, 'display', self::atr($attrs, 'name', 'item'));
        $href = self::h($attrs, 'href', '#');
        return '<li class="cf-menu-item"><a href="' . $href . '"'
            . self::htmlAttrs($attrs, ['display', 'name', 'href']) . '>' . $label . '</a></li>';
    }
}

final class MediaPlayer
{
    use UiAttrs;

    /** @param array<string,mixed> $attrs */
    public static function create(array $attrs = []): string
    {
        $src = self::h($attrs, 'source', self::atr($attrs, 'src', ''));
        $name = self::h($attrs, 'name', 'player');
        return '<video class="cf-mediaplayer" id="' . $name . '" controls src="' . $src . '"'
            . self::htmlAttrs($attrs, ['name', 'source', 'src']) . '></video>';
    }
}

final class AjaxProxy
{
    use UiAttrs;

    /** @param array<string,mixed> $attrs */
    public static function create(array $attrs = []): string
    {
        $cfc = self::h($attrs, 'cfc', '');
        $js = self::h($attrs, 'jsclassname', 'CfProxy');
        // Lightweight stub: app can replace with real XHR to the CFC endpoint.
        return '<script>window[' . \json_encode($js)
            . ']=window[' . \json_encode($js) . ']||{cfc:' . \json_encode($cfc)
            . ',call:function(m,a){return fetch(this.cfc,{method:"POST",headers:{"Content-Type":"application/json"},body:JSON.stringify({method:m,args:a||{}})}).then(function(r){return r.json();});}};</script>';
    }
}

final class AjaxImport
{
    use UiAttrs;

    /** @param array<string,mixed> $attrs */
    public static function create(array $attrs = []): string
    {
        $tags = self::h($attrs, 'tags', '');
        $script = self::h($attrs, 'scriptsrc', '');
        $css = self::h($attrs, 'css', '');
        $out = '<!-- cfajaximport tags=' . $tags . ' -->';
        if ($script !== '') {
            $out .= '<script src="' . $script . '"></script>';
        }
        if ($css !== '') {
            $out .= '<link rel="stylesheet" href="' . $css . '">';
        }
        return $out;
    }
}

final class ObjectCache
{
    use UiAttrs;

    /** @param array<string,mixed> $attrs */
    public static function create(array $attrs = []): string
    {
        $action = \strtolower((string) self::atr($attrs, 'action', 'clear'));
        if ($action === 'clear' || $action === '') {
            if (\function_exists(__NAMESPACE__ . '\\cache_clear')) {
                cache_clear();
            }
        }
        return '';
    }
}

final class NtAuthenticate
{
    use UiAttrs;

    /**
     * No NTLM in typical PHP — use REMOTE_USER / PHP_AUTH_USER when present.
     * @param array<string,mixed> $attrs
     * @return array{authuser:string,authok:bool}
     */
    public static function create(array $attrs = []): array
    {
        $user = (string) ($_SERVER['REMOTE_USER'] ?? $_SERVER['PHP_AUTH_USER'] ?? '');
        return [
            'authuser' => $user,
            'authok' => $user !== '',
        ];
    }
}
