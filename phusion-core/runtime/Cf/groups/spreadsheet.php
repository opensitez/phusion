<?php
/**
 * Cf runtime group: spreadsheet
 * cfspreadsheet + Spreadsheet* builtins via Composer `phpoffice/phpspreadsheet`.
 */
namespace Cf;


/**
 * CF spreadsheet object — wraps \PhpOffice\PhpSpreadsheet\Spreadsheet workbook.
 * ArrayAccess for a few CF-ish keys; prefer Spreadsheet::* helpers.
 */
final class SpreadsheetBook extends \ArrayObject
{
    public \PhpOffice\PhpSpreadsheet\Spreadsheet $book;
    public bool $xlsx;

    public function __construct(\PhpOffice\PhpSpreadsheet\Spreadsheet $book, bool $xlsx = true)
    {
        $this->book = $book;
        $this->xlsx = $xlsx;
        parent::__construct([
            '__cf_spreadsheet' => true,
            'xlsx' => $xlsx,
            'sheetcount' => $book->getSheetCount(),
            'activesheetname' => $book->getActiveSheet()->getTitle(),
        ], \ArrayObject::ARRAY_AS_PROPS);
    }

    public function refreshMeta(): void
    {
        $this['sheetcount'] = $this->book->getSheetCount();
        $this['activesheetname'] = $this->book->getActiveSheet()->getTitle();
        $this['xlsx'] = $this->xlsx;
    }
}

/** `<cfspreadsheet>` + SpreadsheetNew / AddRows / … */
final class Spreadsheet
{
    use Attrs;

    /**
     * Tag entry: action=read|write|update.
     *
     * @param array<string,mixed> $attrs
     * @return mixed query | SpreadsheetBook | string (csv/html) | bool
     */
    public static function run(string $action, array $attrs = [])
    {
        self::requireLib();
        $action = \strtolower($action !== '' ? $action : 'read');
        return match ($action) {
            'read' => self::read($attrs),
            'write' => self::write($attrs),
            'update' => self::update($attrs),
            default => throw new ExpressionException('cfspreadsheet: unsupported action ' . $action),
        };
    }

    /** @param array<string,mixed> $attrs */
    public static function read(array $attrs)
    {
        $src = (string) self::atr($attrs, 'src', self::atr($attrs, 'filename', ''));
        if ($src === '' || !\is_file($src)) {
            throw new ExpressionException('cfspreadsheet read: src file required');
        }
        $password = self::atr($attrs, 'password');
        $reader = \PhpOffice\PhpSpreadsheet\IOFactory::createReaderForFile($src);
        if ($password !== null && $password !== '' && \method_exists($reader, 'setPassword')) {
            $reader->setPassword((string) $password);
        }
        if (\method_exists($reader, 'setReadDataOnly')) {
            $reader->setReadDataOnly(true);
        }
        $book = $reader->load($src);
        $sheet = self::pickSheet($book, $attrs);
        $rows = self::sheetToMatrix($sheet, $attrs);
        $format = \strtolower((string) self::atr($attrs, 'format', ''));
        $wantQuery = self::atr($attrs, 'query') !== null && self::atr($attrs, 'query') !== '';
        // format=csv|html always return string for name=
        if ($format === 'csv') {
            return self::matrixToCsv($rows);
        }
        if ($format === 'html') {
            return self::matrixToHtml($rows);
        }
        if ($wantQuery || $format === 'query') {
            return self::matrixToQuery($rows, $attrs);
        }
        // Default: spreadsheet object (active sheet already selected)
        $book->setActiveSheetIndex($book->getIndex($sheet));
        $xlsx = !\preg_match('/\\.xls$/i', $src) || \preg_match('/\\.xlsx$/i', $src);
        return new SpreadsheetBook($book, $xlsx);
    }

    /** @param array<string,mixed> $attrs */
    public static function write(array $attrs): bool
    {
        $file = (string) self::atr($attrs, 'filename', self::atr($attrs, 'destination', ''));
        if ($file === '') {
            throw new ExpressionException('cfspreadsheet write: filename required');
        }
        $overwrite = self::truthy(self::atr($attrs, 'overwrite', false), false);
        if (\is_file($file) && !$overwrite) {
            throw new ExpressionException('cfspreadsheet write: file exists (overwrite=false)');
        }
        $book = self::bookFromAttrs($attrs, true);
        $sheet = $book->book->getActiveSheet();
        $name = self::atr($attrs, 'sheetname');
        if ($name !== null && $name !== '') {
            $sheet->setTitle(self::safeSheetTitle((string) $name));
        }
        if (self::truthy(self::atr($attrs, 'autosize', true), true)) {
            self::autoSize($sheet);
        }
        self::applyPassword($book->book, $attrs);
        self::saveBook($book, $file);
        return true;
    }

    /** Add a sheet to an existing file. @param array<string,mixed> $attrs */
    public static function update(array $attrs): bool
    {
        $file = (string) self::atr($attrs, 'filename', '');
        if ($file === '' || !\is_file($file)) {
            throw new ExpressionException('cfspreadsheet update: existing filename required');
        }
        $existing = \PhpOffice\PhpSpreadsheet\IOFactory::load($file);
        $incoming = self::bookFromAttrs($attrs, false);
        $srcSheet = $incoming->book->getActiveSheet();
        $title = self::atr($attrs, 'sheetname');
        $title = $title !== null && $title !== ''
            ? self::safeSheetTitle((string) $title)
            : self::safeSheetTitle($srcSheet->getTitle());
        // Unique title
        $base = $title;
        $i = 1;
        while ($existing->sheetNameExists($title)) {
            $title = $base . '_' . (++$i);
        }
        // Create sheet on the target workbook (copy() leaves a detached parent → autosize/save fails).
        $new = $existing->createSheet();
        $new->setTitle($title);
        foreach ($srcSheet->toArray(null, true, true, false) as $ri => $row) {
            foreach ($row as $ci => $val) {
                if ($val === null || $val === '') {
                    continue;
                }
                $new->setCellValue([$ci + 1, $ri + 1], self::cellValue($val));
            }
        }
        $xlsx = (bool) \preg_match('/\\.xlsx$/i', $file);
        $wrap = new SpreadsheetBook($existing, $xlsx);
        if (self::truthy(self::atr($attrs, 'autosize', true), true)) {
            self::autoSize($new);
        }
        self::applyPassword($existing, $attrs);
        self::saveBook($wrap, $file);
        return true;
    }

    // ─── Spreadsheet* builtins ───────────────────────────────────────────────

    /** SpreadsheetNew([sheetName|xlsxBool], [xlsxBool]) */
    public static function createNew($arg1 = null, $arg2 = null): SpreadsheetBook
    {
        self::requireLib();
        $xlsx = true;
        $sheetName = 'Sheet1';
        if (\is_bool($arg1) || self::isYesNo($arg1)) {
            $xlsx = self::truthy($arg1, true);
        } elseif ($arg1 !== null && $arg1 !== '') {
            $sheetName = (string) $arg1;
            if ($arg2 !== null) {
                $xlsx = self::truthy($arg2, true);
            }
        }
        $book = new \PhpOffice\PhpSpreadsheet\Spreadsheet();
        $book->getActiveSheet()->setTitle(self::safeSheetTitle($sheetName));
        return new SpreadsheetBook($book, $xlsx);
    }

    /**
     * SpreadsheetAddRows — CF: omit row → append; with row, insert defaults true.
     * $datatype: CF expression string or array of expressions (one per row), e.g. "NUMERIC:1-3;STRING:4".
     */
    public static function addRows(
        $ss,
        $data,
        $startRow = null,
        $startCol = null,
        $insert = null,
        $datatype = null,
        $includeColumnNames = false
    ): bool {
        $book = self::asBook($ss);
        $sheet = $book->book->getActiveSheet();
        $matrix = self::dataToMatrix($data);
        if (self::truthy($includeColumnNames, false) && (\is_array($data) || $data instanceof \ArrayAccess) && isset($data['columns'])) {
            $hdr = [];
            foreach (as_array($data['columns']) as $c) {
                $hdr[] = (string) $c;
            }
            \array_unshift($matrix, $hdr);
        }
        $append = ($startRow === null || $startRow === '');
        if ($append) {
            $r = (int) $sheet->getHighestDataRow();
            $r = $r < 1 ? 1 : $r + 1;
            if ($sheet->getHighestDataColumn() === 'A' && $sheet->getCell('A1')->getValue() === null && $r === 2) {
                $r = 1;
            }
            $c = 1;
            $doInsert = false;
        } else {
            $r = \max(1, (int) $startRow);
            $c = \max(1, (int) ($startCol === null || $startCol === '' ? 1 : $startCol));
            $doInsert = $insert === null || $insert === '' ? true : self::truthy($insert, true);
        }
        if ($doInsert && $matrix) {
            $sheet->insertNewRowBefore($r, \count($matrix));
        }
        $typeMaps = self::normalizeDatatypeMaps($datatype, \count($matrix));
        foreach ($matrix as $i => $row) {
            $col = $c;
            $typeMap = $typeMaps[$i] ?? $typeMaps[0] ?? [];
            $ci = 1; // 1-based index within the written row (CF datatype column numbers)
            foreach ($row as $val) {
                $type = $typeMap[$ci] ?? $typeMap[-1] ?? null;
                $sheet->setCellValue([$col, $r + $i], self::coerceTypedValue($val, $type));
                $col++;
                $ci++;
            }
        }
        $book->refreshMeta();
        return true;
    }

    public static function addRow($ss, $data, $row = null, $column = null, $insert = null, $datatype = null): bool
    {
        if (\is_string($data)) {
            $data = \str_getcsv($data, ',', '"', '\\');
        }
        return self::addRows($ss, [$data], $row, $column, $insert, $datatype);
    }

    public static function addColumn($ss, $data, $startRow = 1, $startCol = 1, bool $insert = false): bool
    {
        $book = self::asBook($ss);
        $sheet = $book->book->getActiveSheet();
        if (\is_string($data)) {
            $data = \preg_split('/\s*,\s*/', $data) ?: [];
        }
        $vals = \array_values(as_array($data));
        $r = \max(1, (int) $startRow);
        $c = \max(1, (int) $startCol);
        if ($insert) {
            $sheet->insertNewColumnBefore(\PhpOffice\PhpSpreadsheet\Cell\Coordinate::stringFromColumnIndex($c), 1);
        }
        foreach ($vals as $i => $v) {
            $sheet->setCellValue([$c, $r + $i], self::cellValue($v));
        }
        $book->refreshMeta();
        return true;
    }

    /** Low-level: column, row, value */
    public static function setCell($ss, $column, $row, $value): bool
    {
        $book = self::asBook($ss);
        $book->book->getActiveSheet()->setCellValue(
            [self::colIndex($column), \max(1, (int) $row)],
            self::cellValue($value)
        );
        return true;
    }

    /** CF SpreadsheetSetCellValue(spreadsheetObj, value, row, column) */
    public static function setCellValue($ss, $value, $row, $column): bool
    {
        return self::setCell($ss, $column, $row, $value);
    }

    /** CF SpreadsheetGetCellValue(spreadsheetObj, row, column) */
    public static function getCellValue($ss, $row, $column)
    {
        $book = self::asBook($ss);
        return $book->book->getActiveSheet()
            ->getCell([self::colIndex($column), \max(1, (int) $row)])
            ->getCalculatedValue();
    }

    /** Alias kept for older emit: (ss, column, row) */
    public static function getCell($ss, $column, $row)
    {
        return self::getCellValue($ss, $row, $column);
    }

    public static function setCellFormula($ss, $formula, $row, $column): bool
    {
        $book = self::asBook($ss);
        $f = \ltrim((string) $formula);
        if ($f !== '' && $f[0] !== '=') {
            $f = '=' . $f;
        }
        $book->book->getActiveSheet()->setCellValue(
            [self::colIndex($column), \max(1, (int) $row)],
            $f
        );
        return true;
    }

    public static function getCellFormula($ss, $row, $column = null)
    {
        $book = self::asBook($ss);
        $sheet = $book->book->getActiveSheet();
        // SpreadsheetGetCellFormula(ss) → all formulas; (ss, row, col) → one
        if ($column === null && ($row === null || $row === '')) {
            $out = [];
            foreach ($sheet->getCoordinates() as $coord) {
                $cell = $sheet->getCell($coord);
                if ($cell->isFormula()) {
                    $out[$coord] = $cell->getValue();
                }
            }
            return $out;
        }
        if ($column === null) {
            // (ss, row) invalid alone — treat $row as column letter? require both
            throw new ExpressionException('SpreadsheetGetCellFormula: row and column required');
        }
        $cell = $sheet->getCell([self::colIndex($column), \max(1, (int) $row)]);
        return $cell->isFormula() ? $cell->getValue() : '';
    }

    public static function mergeCells($ss, $startRow, $startCol, $endRow, $endCol): bool
    {
        $book = self::asBook($ss);
        $a = \PhpOffice\PhpSpreadsheet\Cell\Coordinate::stringFromColumnIndex(self::colIndex($startCol))
            . \max(1, (int) $startRow);
        $b = \PhpOffice\PhpSpreadsheet\Cell\Coordinate::stringFromColumnIndex(self::colIndex($endCol))
            . \max(1, (int) $endRow);
        $book->book->getActiveSheet()->mergeCells("$a:$b");
        return true;
    }

    public static function deleteRows($ss, $range): bool
    {
        $book = self::asBook($ss);
        $sheet = $book->book->getActiveSheet();
        $lastCol = self::colIndex($sheet->getHighestDataColumn());
        foreach (self::expandIndexRanges((string) $range) as $r) {
            for ($c = 1; $c <= \max(1, $lastCol); $c++) {
                $sheet->setCellValue([$c, $r], null);
            }
        }
        return true;
    }

    public static function deleteRow($ss, $row): bool
    {
        return self::deleteRows($ss, (string) (int) $row);
    }

    public static function deleteColumns($ss, $range): bool
    {
        $book = self::asBook($ss);
        $sheet = $book->book->getActiveSheet();
        $lastRow = \max(1, (int) $sheet->getHighestDataRow());
        foreach (self::expandIndexRanges((string) $range) as $c) {
            for ($r = 1; $r <= $lastRow; $r++) {
                $sheet->setCellValue([$c, $r], null);
            }
        }
        return true;
    }

    public static function deleteColumn($ss, $column): bool
    {
        return self::deleteColumns($ss, (string) self::colIndex($column));
    }

    public static function createSheet($ss, $name = null): bool
    {
        $book = self::asBook($ss);
        $title = self::safeSheetTitle((string) ($name !== null && $name !== '' ? $name : 'Sheet' . ($book->book->getSheetCount() + 1)));
        $base = $title;
        $i = 1;
        while ($book->book->sheetNameExists($title)) {
            $title = self::safeSheetTitle($base . '_' . (++$i));
        }
        $book->book->createSheet()->setTitle($title);
        $book->book->setActiveSheetIndexByName($title);
        $book->refreshMeta();
        return true;
    }

    public static function removeSheet($ss, $name = null): bool
    {
        $book = self::asBook($ss);
        if ($name === null || $name === '') {
            $idx = $book->book->getActiveSheetIndex();
        } elseif (\is_numeric($name)) {
            $idx = \max(0, (int) $name - 1);
        } else {
            $found = $book->book->getSheetByName((string) $name);
            if ($found === null) {
                throw new ExpressionException('SpreadsheetRemoveSheet: sheet not found');
            }
            $idx = $book->book->getIndex($found);
        }
        if ($book->book->getSheetCount() <= 1) {
            throw new ExpressionException('SpreadsheetRemoveSheet: cannot remove the only sheet');
        }
        $book->book->removeSheetByIndex($idx);
        $book->refreshMeta();
        return true;
    }

    public static function setActiveSheet($ss, $name): bool
    {
        $book = self::asBook($ss);
        $book->book->setActiveSheetIndexByName((string) $name);
        $book->refreshMeta();
        return true;
    }

    public static function setActiveSheetNumber($ss, $number): bool
    {
        $book = self::asBook($ss);
        $book->book->setActiveSheetIndex(\max(0, (int) $number - 1));
        $book->refreshMeta();
        return true;
    }

    public static function setColumnWidth($ss, $column, $width): bool
    {
        $book = self::asBook($ss);
        $letter = \PhpOffice\PhpSpreadsheet\Cell\Coordinate::stringFromColumnIndex(self::colIndex($column));
        $book->book->getActiveSheet()->getColumnDimension($letter)->setWidth((float) $width);
        return true;
    }

    public static function setRowHeight($ss, $row, $height): bool
    {
        $book = self::asBook($ss);
        $book->book->getActiveSheet()->getRowDimension(\max(1, (int) $row))->setRowHeight((float) $height);
        return true;
    }

    public static function getColumnCount($ss): int
    {
        $book = self::asBook($ss);
        return self::colIndex($book->book->getActiveSheet()->getHighestDataColumn());
    }

    /**
     * SpreadsheetShiftRows(ss, start [, rows]) or (ss, start, end, rows).
     * CF: copy range by ±rows and overwrite destination; clear source.
     */
    public static function shiftRows($ss, $start, $endOrRows = null, $rows = null): bool
    {
        $book = self::asBook($ss);
        $sheet = $book->book->getActiveSheet();
        $startR = \max(1, (int) $start);
        if ($rows === null) {
            // (ss, start) → down 1; (ss, start, rows) → single row by rows
            $endR = $startR;
            $amount = $endOrRows === null || $endOrRows === '' ? 1 : (int) $endOrRows;
        } else {
            $endR = \max($startR, (int) $endOrRows);
            $amount = (int) $rows;
        }
        if ($amount === 0) {
            return true;
        }
        $lastCol = \max(1, self::colIndex($sheet->getHighestDataColumn()));
        $block = [];
        for ($r = $startR; $r <= $endR; $r++) {
            $row = [];
            for ($c = 1; $c <= $lastCol; $c++) {
                $row[$c] = $sheet->getCell([$c, $r])->getValue();
            }
            $block[$r] = $row;
        }
        // Clear source first when shifting "away" overlaps; CF overwrites destination
        for ($r = $startR; $r <= $endR; $r++) {
            for ($c = 1; $c <= $lastCol; $c++) {
                $sheet->setCellValue([$c, $r], null);
            }
        }
        foreach ($block as $r => $row) {
            $dest = $r + $amount;
            if ($dest < 1) {
                continue;
            }
            foreach ($row as $c => $val) {
                $sheet->setCellValue([$c, $dest], $val);
            }
        }
        $book->refreshMeta();
        return true;
    }

    /** SpreadsheetShiftColumns(ss, start [, cols]) or (ss, start, end, cols). */
    public static function shiftColumns($ss, $start, $endOrCols = null, $cols = null): bool
    {
        $book = self::asBook($ss);
        $sheet = $book->book->getActiveSheet();
        $startC = self::colIndex($start);
        if ($cols === null) {
            $endC = $startC;
            $amount = $endOrCols === null || $endOrCols === '' ? 1 : (int) $endOrCols;
        } else {
            $endC = \max($startC, self::colIndex($endOrCols));
            $amount = (int) $cols;
        }
        if ($amount === 0) {
            return true;
        }
        $lastRow = \max(1, (int) $sheet->getHighestDataRow());
        $block = [];
        for ($c = $startC; $c <= $endC; $c++) {
            $col = [];
            for ($r = 1; $r <= $lastRow; $r++) {
                $col[$r] = $sheet->getCell([$c, $r])->getValue();
            }
            $block[$c] = $col;
        }
        for ($c = $startC; $c <= $endC; $c++) {
            for ($r = 1; $r <= $lastRow; $r++) {
                $sheet->setCellValue([$c, $r], null);
            }
        }
        foreach ($block as $c => $col) {
            $dest = $c + $amount;
            if ($dest < 1) {
                continue;
            }
            foreach ($col as $r => $val) {
                $sheet->setCellValue([$dest, $r], $val);
            }
        }
        $book->refreshMeta();
        return true;
    }

    public static function readBinary(string $path): string
    {
        if (!\is_file($path)) {
            throw new ExpressionException('SpreadsheetReadBinary: file not found');
        }
        $bin = \file_get_contents($path);
        if ($bin === false) {
            throw new ExpressionException('SpreadsheetReadBinary: unable to read');
        }
        return $bin;
    }

    public static function addFreezePane($ss, $row = 1, $column = 1): bool
    {
        $book = self::asBook($ss);
        $book->book->getActiveSheet()->freezePane(
            \PhpOffice\PhpSpreadsheet\Cell\Coordinate::stringFromColumnIndex(self::colIndex($column))
            . \max(1, (int) $row)
        );
        return true;
    }

    public static function addInfo($ss, $info): bool
    {
        $book = self::asBook($ss);
        $props = $book->book->getProperties();
        $info = as_array($info);
        foreach ($info as $k => $v) {
            $key = \strtolower((string) $k);
            $val = (string) $v;
            match ($key) {
                'title' => $props->setTitle($val),
                'subject' => $props->setSubject($val),
                'author', 'creator' => $props->setCreator($val),
                'keywords' => $props->setKeywords($val),
                'description', 'comments' => $props->setDescription($val),
                'category' => $props->setCategory($val),
                'company' => $props->setCompany($val),
                'manager' => $props->setManager($val),
                default => null,
            };
        }
        return true;
    }

    public static function setHeader($ss, $left = '', $center = '', $right = ''): bool
    {
        $book = self::asBook($ss);
        $h = $book->book->getActiveSheet()->getHeaderFooter();
        $h->setOddHeader(
            '&L' . (string) $left . '&C' . (string) $center . '&R' . (string) $right
        );
        return true;
    }

    public static function setFooter($ss, $left = '', $center = '', $right = ''): bool
    {
        $book = self::asBook($ss);
        $h = $book->book->getActiveSheet()->getHeaderFooter();
        $h->setOddFooter(
            '&L' . (string) $left . '&C' . (string) $center . '&R' . (string) $right
        );
        return true;
    }

    public static function formatRow($ss, $format, $row): bool
    {
        $last = self::colIndex(self::asBook($ss)->book->getActiveSheet()->getHighestDataColumn());
        return self::formatRange($ss, $format, (int) $row, 1, (int) $row, \max(1, $last));
    }

    public static function formatRows($ss, $format, $range): bool
    {
        foreach (self::expandIndexRanges((string) $range) as $r) {
            self::formatRow($ss, $format, $r);
        }
        return true;
    }

    public static function formatColumn($ss, $format, $column): bool
    {
        $c = self::colIndex($column);
        $last = (int) self::asBook($ss)->book->getActiveSheet()->getHighestDataRow();
        return self::formatRange($ss, $format, 1, $c, \max(1, $last), $c);
    }

    public static function formatColumns($ss, $format, $range): bool
    {
        foreach (self::expandIndexRanges((string) $range) as $c) {
            self::formatColumn($ss, $format, $c);
        }
        return true;
    }

    public static function formatCell($ss, $format, $column, $row): bool
    {
        $c = self::colIndex($column);
        $r = \max(1, (int) $row);
        return self::formatRange($ss, $format, $r, $c, $r, $c);
    }

    public static function formatCellRange($ss, $format, $startRow, $startCol, $endRow, $endCol): bool
    {
        return self::formatRange(
            $ss,
            $format,
            \max(1, (int) $startRow),
            self::colIndex($startCol),
            \max(1, (int) $endRow),
            self::colIndex($endCol)
        );
    }

    /** @param string|array $format CF struct or JSON-ish keys: bold, italic, color, bgcolor, fontsize, alignment, dataformat, … */
    public static function formatRange($ss, $format, int $r1, int $c1, int $r2, int $c2): bool
    {
        $book = self::asBook($ss);
        $sheet = $book->book->getActiveSheet();
        $fmt = as_array($format);
        if (\is_string($format) && $fmt === []) {
            // "bold,color=red" style list
            foreach (\preg_split('/\s*,\s*/', $format) ?: [] as $part) {
                if (\str_contains($part, '=')) {
                    [$k, $v] = \explode('=', $part, 2);
                    $fmt[\strtolower(\trim($k))] = \trim($v);
                } else {
                    $fmt[\strtolower(\trim($part))] = true;
                }
            }
        }
        $range = \PhpOffice\PhpSpreadsheet\Cell\Coordinate::stringFromColumnIndex(\max(1, $c1))
            . \max(1, $r1)
            . ':'
            . \PhpOffice\PhpSpreadsheet\Cell\Coordinate::stringFromColumnIndex(\max(1, $c2))
            . \max(1, $r2);
        $style = $sheet->getStyle($range);
        $font = $style->getFont();
        if (self::truthy($fmt['bold'] ?? null)) {
            $font->setBold(true);
        }
        if (self::truthy($fmt['italic'] ?? null)) {
            $font->setItalic(true);
        }
        if (self::truthy($fmt['underline'] ?? null)) {
            $font->setUnderline(\PhpOffice\PhpSpreadsheet\Style\Font::UNDERLINE_SINGLE);
        }
        if (self::truthy($fmt['strikeout'] ?? $fmt['strikethrough'] ?? null)) {
            $font->setStrikethrough(true);
        }
        if (isset($fmt['fontsize']) || isset($fmt['size'])) {
            $font->setSize((float) ($fmt['fontsize'] ?? $fmt['size']));
        }
        if (isset($fmt['font']) || isset($fmt['fontname'])) {
            $font->setName((string) ($fmt['font'] ?? $fmt['fontname']));
        }
        if (isset($fmt['color']) || isset($fmt['fontcolor'])) {
            $rgb = self::colorRgb((string) ($fmt['color'] ?? $fmt['fontcolor']));
            if ($rgb) {
                $font->getColor()->setRGB($rgb);
            }
        }
        if (isset($fmt['fillpattern'])) {
            $style->getFill()->setFillType(self::fillPatternFromName((string) $fmt['fillpattern']));
        }
        if (isset($fmt['bgcolor']) || isset($fmt['backgroundcolor']) || isset($fmt['fgcolor'])) {
            $rgb = self::colorRgb((string) ($fmt['bgcolor'] ?? $fmt['backgroundcolor'] ?? $fmt['fgcolor']));
            if ($rgb) {
                $fill = $style->getFill();
                if ($fill->getFillType() === \PhpOffice\PhpSpreadsheet\Style\Fill::FILL_NONE
                    || $fill->getFillType() === null) {
                    $fill->setFillType(\PhpOffice\PhpSpreadsheet\Style\Fill::FILL_SOLID);
                }
                $fill->getStartColor()->setRGB($rgb);
            }
        }
        $align = $style->getAlignment();
        if (isset($fmt['alignment']) || isset($fmt['horizontalalignment']) || isset($fmt['halign'])) {
            $a = \strtolower((string) ($fmt['alignment'] ?? $fmt['horizontalalignment'] ?? $fmt['halign']));
            $a = \str_replace([' ', '-'], '_', $a);
            $map = [
                'left' => \PhpOffice\PhpSpreadsheet\Style\Alignment::HORIZONTAL_LEFT,
                'center' => \PhpOffice\PhpSpreadsheet\Style\Alignment::HORIZONTAL_CENTER,
                'centre' => \PhpOffice\PhpSpreadsheet\Style\Alignment::HORIZONTAL_CENTER,
                'right' => \PhpOffice\PhpSpreadsheet\Style\Alignment::HORIZONTAL_RIGHT,
                'justify' => \PhpOffice\PhpSpreadsheet\Style\Alignment::HORIZONTAL_JUSTIFY,
                'distributed' => \PhpOffice\PhpSpreadsheet\Style\Alignment::HORIZONTAL_DISTRIBUTED,
                'general' => \PhpOffice\PhpSpreadsheet\Style\Alignment::HORIZONTAL_GENERAL,
                'fill' => \PhpOffice\PhpSpreadsheet\Style\Alignment::HORIZONTAL_FILL,
                'center_selection' => \PhpOffice\PhpSpreadsheet\Style\Alignment::HORIZONTAL_CENTER_CONTINUOUS,
                'centerselection' => \PhpOffice\PhpSpreadsheet\Style\Alignment::HORIZONTAL_CENTER_CONTINUOUS,
            ];
            if (isset($map[$a])) {
                $align->setHorizontal($map[$a]);
            }
        }
        if (isset($fmt['verticalalignment']) || isset($fmt['valign'])) {
            $a = \strtolower((string) ($fmt['verticalalignment'] ?? $fmt['valign']));
            $a = \str_replace([' ', '-'], '_', $a);
            $a = \preg_replace('/^vertical_/', '', $a) ?? $a;
            $map = [
                'top' => \PhpOffice\PhpSpreadsheet\Style\Alignment::VERTICAL_TOP,
                'center' => \PhpOffice\PhpSpreadsheet\Style\Alignment::VERTICAL_CENTER,
                'centre' => \PhpOffice\PhpSpreadsheet\Style\Alignment::VERTICAL_CENTER,
                'bottom' => \PhpOffice\PhpSpreadsheet\Style\Alignment::VERTICAL_BOTTOM,
                'justify' => \PhpOffice\PhpSpreadsheet\Style\Alignment::VERTICAL_JUSTIFY,
                'distributed' => \PhpOffice\PhpSpreadsheet\Style\Alignment::VERTICAL_DISTRIBUTED,
            ];
            if (isset($map[$a])) {
                $align->setVertical($map[$a]);
            }
        }
        if (isset($fmt['textwrap']) || isset($fmt['wraptext']) || isset($fmt['wrapping'])) {
            $align->setWrapText(self::truthy($fmt['textwrap'] ?? $fmt['wraptext'] ?? $fmt['wrapping'], true));
        }
        if (isset($fmt['indent']) || isset($fmt['indentation'])) {
            $align->setIndent((int) ($fmt['indent'] ?? $fmt['indentation']));
        }
        if (isset($fmt['rotation']) || isset($fmt['textrotation'])) {
            $align->setTextRotation((int) ($fmt['rotation'] ?? $fmt['textrotation']));
        }
        if (isset($fmt['dataformat']) || isset($fmt['numberformat']) || isset($fmt['mask'])) {
            $style->getNumberFormat()->setFormatCode(
                (string) ($fmt['dataformat'] ?? $fmt['numberformat'] ?? $fmt['mask'])
            );
        }
        $borders = $style->getBorders();
        $borderStyle = \PhpOffice\PhpSpreadsheet\Style\Border::BORDER_THIN;
        if (isset($fmt['borderstyle']) || isset($fmt['linestyle'])) {
            $borderStyle = self::borderStyleFromName((string) ($fmt['borderstyle'] ?? $fmt['linestyle']));
        }
        $globalBorderColor = null;
        if (isset($fmt['bordercolor']) || isset($fmt['linestylecolor'])) {
            $globalBorderColor = self::colorRgb((string) ($fmt['bordercolor'] ?? $fmt['linestylecolor']));
        }
        if (self::truthy($fmt['border'] ?? null)) {
            $all = $borders->getAllBorders();
            $all->setBorderStyle($borderStyle);
            if ($globalBorderColor) {
                $all->getColor()->setRGB($globalBorderColor);
            }
        }
        foreach (
            [
                'topborder' => 'getTop',
                'bottomborder' => 'getBottom',
                'leftborder' => 'getLeft',
                'rightborder' => 'getRight',
            ] as $key => $getter
        ) {
            $colorKey = $key . 'color';
            $hasSide = \array_key_exists($key, $fmt);
            $hasColor = isset($fmt[$colorKey]);
            if (!$hasSide && !$hasColor) {
                continue;
            }
            $side = $borders->$getter();
            if ($hasSide) {
                $spec = $fmt[$key];
                if (\is_string($spec) && $spec !== '' && !self::truthy($spec, false)) {
                    $side->setBorderStyle(self::borderStyleFromName($spec));
                } elseif (self::truthy($spec, true)) {
                    $side->setBorderStyle($borderStyle);
                } else {
                    $side->setBorderStyle(\PhpOffice\PhpSpreadsheet\Style\Border::BORDER_NONE);
                }
            } elseif ($side->getBorderStyle() === \PhpOffice\PhpSpreadsheet\Style\Border::BORDER_NONE
                || $side->getBorderStyle() === null) {
                // Color-only side key: ensure a visible style
                $side->setBorderStyle($borderStyle);
            }
            $rgb = $hasColor
                ? self::colorRgb((string) $fmt[$colorKey])
                : $globalBorderColor;
            if ($rgb) {
                $side->getColor()->setRGB($rgb);
            }
        }
        if (isset($fmt['locked'])) {
            $style->getProtection()->setLocked(
                self::truthy($fmt['locked'], true)
                    ? \PhpOffice\PhpSpreadsheet\Style\Protection::PROTECTION_PROTECTED
                    : \PhpOffice\PhpSpreadsheet\Style\Protection::PROTECTION_UNPROTECTED
            );
        }
        if (isset($fmt['hidden'])) {
            $style->getProtection()->setHidden(
                self::truthy($fmt['hidden'], true)
                    ? \PhpOffice\PhpSpreadsheet\Style\Protection::PROTECTION_PROTECTED
                    : \PhpOffice\PhpSpreadsheet\Style\Protection::PROTECTION_UNPROTECTED
            );
        }
        return true;
    }

    /**
     * SpreadSheetAddAutofilter(ss, "A1:F1") — header-only ranges expand through last data row.
     */
    public static function addAutofilter($ss, string $range): bool
    {
        $book = self::asBook($ss);
        $sheet = $book->book->getActiveSheet();
        $range = \strtoupper(\str_replace(' ', '', \trim($range)));
        if ($range === '') {
            $range = $sheet->calculateWorksheetDimension();
        } elseif (\preg_match('/^([A-Z]+)(\\d+):([A-Z]+)\\2$/', $range, $m)) {
            $last = \max((int) $m[2], (int) $sheet->getHighestDataRow());
            $range = $m[1] . $m[2] . ':' . $m[3] . $last;
        }
        $sheet->setAutoFilter($range);
        return true;
    }

    /**
     * SpreadsheetAddImage — (ss, path, anchor) | (ss, data, type, anchor).
     * Anchor: "startRow,startColumn,endRow,endColumn".
     */
    public static function addImage($ss, $image, $arg2 = null, $arg3 = null, $arg4 = null): bool
    {
        $book = self::asBook($ss);
        $sheet = $book->book->getActiveSheet();

        $path = null;
        $binary = null;
        $type = 'png';
        $anchor = '';

        if (\is_string($image) && \is_file($image)) {
            $path = $image;
            if (\is_string($arg2) && \preg_match('/^\\d+\\s*,/', $arg2)) {
                $anchor = $arg2;
                if (\is_string($arg3) && !\preg_match('/^\\d+\\s*,/', $arg3)) {
                    $type = \strtolower($arg3);
                } elseif (\is_string($arg4)) {
                    $type = \strtolower($arg4);
                }
            } elseif (\is_string($arg2) && \in_array(\strtolower($arg2), ['png', 'jpg', 'jpeg', 'gif', 'dib'], true)) {
                $type = \strtolower($arg2);
                $anchor = (string) $arg3;
            } else {
                $anchor = (string) $arg2;
            }
        } elseif ($image instanceof \GdImage || \is_resource($image) || \is_string($image)) {
            if ($image instanceof \GdImage || \is_resource($image)) {
                \ob_start();
                \imagepng($image);
                $binary = \ob_get_clean() ?: '';
                $type = 'png';
            } else {
                $binary = $image;
            }
            if (\is_string($arg2) && \in_array(\strtolower($arg2), ['png', 'jpg', 'jpeg', 'gif', 'dib'], true)) {
                $type = \strtolower($arg2);
                $anchor = (string) $arg3;
            } elseif (\is_string($arg2) && \preg_match('/^\\d+\\s*,/', $arg2)) {
                $anchor = $arg2;
            } else {
                $anchor = (string) ($arg3 ?? $arg2);
                if (\is_string($arg2) && !\preg_match('/^\\d+\\s*,/', (string) $arg2)) {
                    $type = \strtolower((string) $arg2);
                }
            }
        } else {
            throw new ExpressionException('SpreadsheetAddImage: image path or image data required');
        }

        $anchor = \trim($anchor);
        if ($anchor === '') {
            $anchor = '1,1,8,6';
        }
        $parts = \array_map('intval', \preg_split('/\s*,\s*/', $anchor) ?: []);
        $r1 = \max(1, $parts[0] ?? 1);
        $c1 = \max(1, $parts[1] ?? 1);
        $r2 = \max($r1, $parts[2] ?? ($r1 + 7));
        $c2 = \max($c1, $parts[3] ?? ($c1 + 5));
        $coord = \PhpOffice\PhpSpreadsheet\Cell\Coordinate::stringFromColumnIndex($c1) . $r1;

        if ($path !== null) {
            $drawing = new \PhpOffice\PhpSpreadsheet\Worksheet\Drawing();
            $drawing->setPath($path);
            $drawing->setName(\basename($path));
        } else {
            $gd = @\imagecreatefromstring((string) $binary);
            if ($gd === false) {
                throw new ExpressionException('SpreadsheetAddImage: unable to decode image data');
            }
            $drawing = new \PhpOffice\PhpSpreadsheet\Worksheet\MemoryDrawing();
            $drawing->setImageResource($gd);
            $drawing->setName('image');
            $drawing->setMimeType(match ($type) {
                'jpg', 'jpeg' => \PhpOffice\PhpSpreadsheet\Worksheet\MemoryDrawing::MIMETYPE_JPEG,
                'gif' => \PhpOffice\PhpSpreadsheet\Worksheet\MemoryDrawing::MIMETYPE_GIF,
                default => \PhpOffice\PhpSpreadsheet\Worksheet\MemoryDrawing::MIMETYPE_PNG,
            });
            $drawing->setRenderingFunction(
                ($type === 'jpg' || $type === 'jpeg')
                    ? \PhpOffice\PhpSpreadsheet\Worksheet\MemoryDrawing::RENDERING_JPEG
                    : \PhpOffice\PhpSpreadsheet\Worksheet\MemoryDrawing::RENDERING_PNG
            );
        }
        $drawing->setCoordinates($coord);
        $drawing->setWidth(\max(32, ($c2 - $c1 + 1) * 64));
        $drawing->setHeight(\max(32, ($r2 - $r1 + 1) * 20));
        $drawing->setWorksheet($sheet);
        return true;
    }

    /** SpreadsheetSetCellComment(ss, commentStruct|string, row, column) */
    public static function setCellComment($ss, $comment, $row, $column): bool
    {
        $book = self::asBook($ss);
        $sheet = $book->book->getActiveSheet();
        $c = as_array($comment);
        $text = \is_string($comment) ? $comment : (string) ($c['comment'] ?? $c['text'] ?? '');
        $author = (string) ($c['author'] ?? 'phusion');
        $rich = new \PhpOffice\PhpSpreadsheet\RichText\RichText();
        $run = $rich->createTextRun($text);
        $font = $run->getFont();
        if ($font) {
            if (self::truthy($c['bold'] ?? null)) {
                $font->setBold(true);
            }
            if (self::truthy($c['italic'] ?? null)) {
                $font->setItalic(true);
            }
            if (isset($c['size'])) {
                $font->setSize((float) $c['size']);
            }
            if (isset($c['font'])) {
                $font->setName((string) $c['font']);
            }
            if (isset($c['color'])) {
                $rgb = self::colorRgb((string) $c['color']);
                if ($rgb) {
                    $font->getColor()->setRGB($rgb);
                }
            }
        }
        $cellComment = $sheet->getComment([self::colIndex($column), \max(1, (int) $row)]);
        $cellComment->setAuthor($author);
        $cellComment->setText($rich);
        if (isset($c['visible'])) {
            $cellComment->setVisible(self::truthy($c['visible'], false));
        }
        if (isset($c['fillcolor']) || isset($c['backgroundcolor'])) {
            $rgb = self::colorRgb((string) ($c['fillcolor'] ?? $c['backgroundcolor']));
            if ($rgb) {
                $cellComment->getFillColor()->setRGB($rgb);
            }
        }
        if (isset($c['width'])) {
            $w = (string) $c['width'];
            $cellComment->setWidth(\preg_match('/[a-z]/i', $w) ? $w : $w . 'pt');
        }
        if (isset($c['height'])) {
            $h = (string) $c['height'];
            $cellComment->setHeight(\preg_match('/[a-z]/i', $h) ? $h : $h . 'pt');
        }
        // CF anchor: "startRow,startCol,endRow,endCol" → size/margins in approx char cells
        if (isset($c['anchor']) && \is_string($c['anchor'])) {
            $p = \array_map('intval', \preg_split('/\s*,\s*/', $c['anchor']) ?: []);
            if (\count($p) >= 4) {
                [$r1, $c1, $r2, $c2] = $p;
                $cols = \max(1, $c2 - $c1 + 1);
                $rows = \max(1, $r2 - $r1 + 1);
                $cellComment->setWidth(($cols * 48) . 'pt');
                $cellComment->setHeight(($rows * 18) . 'pt');
                if ($c1 > 1) {
                    $cellComment->setMarginLeft((($c1 - 1) * 48) . 'pt');
                }
                if ($r1 > 1) {
                    $cellComment->setMarginTop((($r1 - 1) * 18) . 'pt');
                }
            }
        }
        if (isset($c['linestyle']) || isset($c['borderstyle'])) {
            // Comment box border isn't fully exposed; map color if provided
            $rgb = self::colorRgb((string) ($c['linestylecolor'] ?? $c['bordercolor'] ?? 'black'));
            if ($rgb && (!isset($c['fillcolor']) && !isset($c['backgroundcolor']))) {
                // keep fill; linestyle alone doesn't set fill
            }
        }
        return true;
    }

    /**
     * CF member calls: spreadsheetObj.addRows(...), .formatCell(...), .autoAddFilter(...), …
     * @param list<mixed> $args
     */
    public static function memberCall(SpreadsheetBook $ss, string $method, array $args)
    {
        $m = \strtolower($method);
        // Adobe aliases
        $m = match ($m) {
            'autoaddfilter', 'addautofilters' => 'addautofilter',
            'addrows' => 'addrows',
            default => $m,
        };
        $map = [
            'addrow' => 'addRow',
            'addrows' => 'addRows',
            'addcolumn' => 'addColumn',
            'addautofilter' => 'addAutofilter',
            'addimage' => 'addImage',
            'addinfo' => 'addInfo',
            'addfreezepane' => 'addFreezePane',
            'addfreezepanes' => 'addFreezePane',
            'addpagebreaks' => 'addPagebreaks',
            'addsplitpane' => 'addSplitPane',
            'addchart' => 'addChart',
            'createsheet' => 'createSheet',
            'removesheet' => 'removeSheet',
            'setactivesheet' => 'setActiveSheet',
            'setactivesheetnumber' => 'setActiveSheetNumber',
            'setcellvalue' => 'setCellValue',
            'setcellformula' => 'setCellFormula',
            'setcellcomment' => 'setCellComment',
            'setcolumnwidth' => 'setColumnWidth',
            'setrowheight' => 'setRowHeight',
            'setheader' => 'setHeader',
            'setfooter' => 'setFooter',
            'getcellvalue' => 'getCellValue',
            'getcellformula' => 'getCellFormula',
            'getcellcomment' => 'getCellComment',
            'getcolumncount' => 'getColumnCount',
            'formatcell' => 'formatCell',
            'formatcellrange' => 'formatCellRange',
            'formatrow' => 'formatRow',
            'formatrows' => 'formatRows',
            'formatcolumn' => 'formatColumn',
            'formatcolumns' => 'formatColumns',
            'mergecells' => 'mergeCells',
            'deleterow' => 'deleteRow',
            'deleterows' => 'deleteRows',
            'deletecolumn' => 'deleteColumn',
            'deletecolumns' => 'deleteColumns',
            'shiftrows' => 'shiftRows',
            'shiftcolumns' => 'shiftColumns',
            'info' => 'info',
            'write' => 'writeFile',
        ];
        if (!isset($map[$m])) {
            throw new ExpressionException('No matching Method [' . $method . '] found on spreadsheet object');
        }
        $fn = $map[$m];
        // formatCell CF member: (format, row, column) — our method is (ss, format, column, row) via formatCell
        if ($fn === 'formatCell' && \count($args) >= 3) {
            return self::formatCell($ss, $args[0], $args[2], $args[1]);
        }
        if ($fn === 'writeFile') {
            return self::writeFile($ss, (string) ($args[0] ?? ''), (bool) ($args[1] ?? true), isset($args[2]) ? (string) $args[2] : null);
        }
        return self::$fn($ss, ...$args);
    }

    /** SpreadSheetAddPagebreaks(ss, rowBreaksCsv [, colBreaksCsv]) */
    public static function addPagebreaks($ss, $rowBreaks = '', $colBreaks = ''): bool
    {
        $book = self::asBook($ss);
        $sheet = $book->book->getActiveSheet();
        foreach (self::expandIndexRanges((string) $rowBreaks) as $r) {
            $sheet->setBreak('A' . $r, \PhpOffice\PhpSpreadsheet\Worksheet\Worksheet::BREAK_ROW);
        }
        foreach (self::expandIndexRanges((string) $colBreaks) as $c) {
            $letter = \PhpOffice\PhpSpreadsheet\Cell\Coordinate::stringFromColumnIndex($c);
            $sheet->setBreak($letter . '1', \PhpOffice\PhpSpreadsheet\Worksheet\Worksheet::BREAK_COLUMN);
        }
        return true;
    }

    /** SpreadsheetAddSplitPane(ss, xSplit, ySplit [, topLeftCell]) */
    public static function addSplitPane($ss, $xSplit = 0, $ySplit = 0, $topLeft = null): bool
    {
        $book = self::asBook($ss);
        $col = \max(1, (int) $xSplit);
        $row = \max(1, (int) $ySplit);
        $cell = ($topLeft !== null && $topLeft !== '')
            ? (string) $topLeft
            : \PhpOffice\PhpSpreadsheet\Cell\Coordinate::stringFromColumnIndex($col) . $row;
        $book->book->getActiveSheet()->freezePane($cell);
        return true;
    }

    /**
     * Chart helper (PhpSpreadsheet; Adobe CF has no SpreadsheetAddChart).
     * SpreadsheetAddChart(ss, type, dataRange [, title [, anchor]])
     * type: bar|line|pie|area|doughnut; dataRange e.g. A1:B10 (col1 labels, col2 values).
     */
    public static function addChart($ss, string $type, string $dataRange, $title = '', $anchor = 'E2'): bool
    {
        $book = self::asBook($ss);
        $sheet = $book->book->getActiveSheet();
        $plotType = match (\strtolower(\trim($type))) {
            'line', 'linechart' => \PhpOffice\PhpSpreadsheet\Chart\DataSeries::TYPE_LINECHART,
            'pie', 'piechart' => \PhpOffice\PhpSpreadsheet\Chart\DataSeries::TYPE_PIECHART,
            'area', 'areachart' => \PhpOffice\PhpSpreadsheet\Chart\DataSeries::TYPE_AREACHART,
            'doughnut', 'donut' => \PhpOffice\PhpSpreadsheet\Chart\DataSeries::TYPE_DOUGHNUTCHART,
            default => \PhpOffice\PhpSpreadsheet\Chart\DataSeries::TYPE_BARCHART,
        };
        $range = \strtoupper(\str_replace(' ', '', $dataRange));
        if (\str_contains($range, '!')) {
            $range = \preg_replace('/^.*!/', '', $range) ?? $range;
        }
        if (!\preg_match('/^([A-Z]+)(\\d+):([A-Z]+)(\\d+)$/', $range, $m)) {
            throw new ExpressionException('SpreadsheetAddChart: dataRange must look like A1:B10');
        }
        $c1 = \PhpOffice\PhpSpreadsheet\Cell\Coordinate::columnIndexFromString($m[1]);
        $r1 = (int) $m[2];
        $c2 = \PhpOffice\PhpSpreadsheet\Cell\Coordinate::columnIndexFromString($m[3]);
        $r2 = (int) $m[4];
        $sheetTitle = $sheet->getTitle();
        $qTitle = "'" . \str_replace("'", "''", $sheetTitle) . "'";
        $catCol = \PhpOffice\PhpSpreadsheet\Cell\Coordinate::stringFromColumnIndex($c1);
        $valCol = \PhpOffice\PhpSpreadsheet\Cell\Coordinate::stringFromColumnIndex(\min($c2, $c1 + 1));
        $n = \max(1, $r2 - $r1);
        $cats = new \PhpOffice\PhpSpreadsheet\Chart\DataSeriesValues(
            \PhpOffice\PhpSpreadsheet\Chart\DataSeriesValues::DATASERIES_TYPE_STRING,
            "{$qTitle}!{$catCol}" . ($r1 + 1) . ":{$catCol}{$r2}",
            null,
            $n
        );
        $vals = new \PhpOffice\PhpSpreadsheet\Chart\DataSeriesValues(
            \PhpOffice\PhpSpreadsheet\Chart\DataSeriesValues::DATASERIES_TYPE_NUMBER,
            "{$qTitle}!{$valCol}" . ($r1 + 1) . ":{$valCol}{$r2}",
            null,
            $n
        );
        $series = new \PhpOffice\PhpSpreadsheet\Chart\DataSeries(
            $plotType,
            \PhpOffice\PhpSpreadsheet\Chart\DataSeries::GROUPING_STANDARD,
            [0],
            [],
            [$cats],
            [$vals]
        );
        if ($plotType === \PhpOffice\PhpSpreadsheet\Chart\DataSeries::TYPE_BARCHART) {
            $series->setPlotDirection(\PhpOffice\PhpSpreadsheet\Chart\DataSeries::DIRECTION_COL);
        }
        $chart = new \PhpOffice\PhpSpreadsheet\Chart\Chart(
            'chart' . \uniqid('', true),
            ($title !== null && $title !== '') ? new \PhpOffice\PhpSpreadsheet\Chart\Title((string) $title) : null,
            new \PhpOffice\PhpSpreadsheet\Chart\Legend(
                \PhpOffice\PhpSpreadsheet\Chart\Legend::POSITION_RIGHT,
                null,
                false
            ),
            new \PhpOffice\PhpSpreadsheet\Chart\PlotArea(null, [$series])
        );
        $anchor = \trim((string) $anchor);
        if (\preg_match('/^\\d+\\s*,/', $anchor)) {
            $p = \array_map('intval', \preg_split('/\s*,\s*/', $anchor) ?: []);
            $chart->setTopLeftPosition(
                \PhpOffice\PhpSpreadsheet\Cell\Coordinate::stringFromColumnIndex(\max(1, $p[1] ?? 5))
                . \max(1, $p[0] ?? 2)
            );
            $chart->setBottomRightPosition(
                \PhpOffice\PhpSpreadsheet\Cell\Coordinate::stringFromColumnIndex(\max(1, $p[3] ?? 12))
                . \max(1, $p[2] ?? 15)
            );
        } else {
            $cell = $anchor !== '' ? \strtoupper($anchor) : 'E2';
            $chart->setTopLeftPosition($cell);
            if (\preg_match('/^([A-Z]+)(\\d+)$/', $cell, $cm)) {
                $ci = \PhpOffice\PhpSpreadsheet\Cell\Coordinate::columnIndexFromString($cm[1]);
                $chart->setBottomRightPosition(
                    \PhpOffice\PhpSpreadsheet\Cell\Coordinate::stringFromColumnIndex($ci + 10)
                    . ((int) $cm[2] + 12)
                );
            }
        }
        $sheet->addChart($chart);
        return true;
    }

    public static function writeFile($ss, string $filename, bool $overwrite = true, ?string $password = null): bool
    {
        $book = self::asBook($ss);
        if (\is_file($filename) && !$overwrite) {
            throw new ExpressionException('spreadsheetWrite: file exists');
        }
        if ($password !== null && $password !== '') {
            self::applyPassword($book->book, ['password' => $password]);
        }
        self::saveBook($book, $filename);
        return true;
    }

    public static function readFile(string $path, $sheet = null): SpreadsheetBook
    {
        self::requireLib();
        if (!\is_file($path)) {
            throw new ExpressionException('spreadsheetRead: file not found');
        }
        $book = \PhpOffice\PhpSpreadsheet\IOFactory::load($path);
        if ($sheet !== null && $sheet !== '') {
            if (\is_numeric($sheet)) {
                $book->setActiveSheetIndex(\max(0, (int) $sheet - 1));
            } else {
                $book->setActiveSheetIndexByName((string) $sheet);
            }
        }
        $xlsx = (bool) \preg_match('/\\.xlsx$/i', $path);
        return new SpreadsheetBook($book, $xlsx);
    }

    public static function info($ss): array
    {
        $book = self::asBook($ss);
        $props = $book->book->getProperties();
        $names = [];
        $visibility = [];
        foreach ($book->book->getAllSheets() as $s) {
            $names[] = $s->getTitle();
            $state = $s->getSheetState();
            $visibility[$s->getTitle()] = match ($state) {
                \PhpOffice\PhpSpreadsheet\Worksheet\Worksheet::SHEETSTATE_HIDDEN => 'HIDDEN',
                \PhpOffice\PhpSpreadsheet\Worksheet\Worksheet::SHEETSTATE_VERYHIDDEN => 'VERY_HIDDEN',
                default => 'VISIBLE',
            };
        }
        $created = $props->getCreated();
        $modified = $props->getModified();
        return [
            'author' => $props->getCreator(),
            'category' => $props->getCategory(),
            'comments' => $props->getDescription(),
            'creationdate' => $created ? \date('Y-m-d H:i:s', (int) $created) : null,
            'lastedited' => $modified ? \date('Y-m-d H:i:s', (int) $modified) : null,
            'lastauthor' => $props->getLastModifiedBy(),
            'lastsaved' => $modified ? \date('Y-m-d H:i:s', (int) $modified) : null,
            'keywords' => $props->getKeywords(),
            'manager' => $props->getManager(),
            'company' => $props->getCompany(),
            'subject' => $props->getSubject(),
            'title' => $props->getTitle(),
            'sheets' => \count($names),
            'sheetnames' => $names,
            'spreadsheettype' => $book->xlsx ? 'xlsx' : 'xls',
            'spreadsheettypes' => $book->xlsx ? 'xlsx' : 'xls',
            'visibility' => $visibility,
            'sheetcount' => \count($names),
            'activesheetname' => $book->book->getActiveSheet()->getTitle(),
            'xlsx' => $book->xlsx,
        ];
    }

    /**
     * SpreadsheetGetCellComment(ss [, row, column]) —
     * omit row/col → all comments keyed by "row,column"; else one comment struct.
     */
    public static function getCellComment($ss, $row = null, $column = null)
    {
        $book = self::asBook($ss);
        $sheet = $book->book->getActiveSheet();
        if ($row === null || $row === '' || $column === null || $column === '') {
            $out = [];
            foreach ($sheet->getComments() as $coord => $comment) {
                [$c, $r] = \PhpOffice\PhpSpreadsheet\Cell\Coordinate::coordinateFromString($coord);
                $out[(int) $r . ',' . \PhpOffice\PhpSpreadsheet\Cell\Coordinate::columnIndexFromString($c)] =
                    self::commentToStruct($comment);
            }
            return $out;
        }
        $comment = $sheet->getComment([self::colIndex($column), \max(1, (int) $row)]);
        return self::commentToStruct($comment);
    }

    // ─── internals ───────────────────────────────────────────────────────────

    private static function requireLib(): void
    {
        if (!\class_exists(\PhpOffice\PhpSpreadsheet\Spreadsheet::class)) {
            throw new ExpressionException(
                'cfspreadsheet requires Composer package phpoffice/phpspreadsheet — run `composer install`'
            );
        }
    }

    private static function asBook($ss): SpreadsheetBook
    {
        if ($ss instanceof SpreadsheetBook) {
            return $ss;
        }
        if ($ss instanceof \PhpOffice\PhpSpreadsheet\Spreadsheet) {
            return new SpreadsheetBook($ss, true);
        }
        if ((\is_array($ss) || $ss instanceof \ArrayAccess) && isset($ss['__cf_spreadsheet']) && isset($ss['book']) && $ss['book'] instanceof \PhpOffice\PhpSpreadsheet\Spreadsheet) {
            return new SpreadsheetBook($ss['book'], (bool) ($ss['xlsx'] ?? true));
        }
        throw new ExpressionException('Expected a ColdFusion spreadsheet object');
    }

    /** @param array<string,mixed> $attrs */
    private static function bookFromAttrs(array $attrs, bool $createEmpty): SpreadsheetBook
    {
        $name = self::atr($attrs, 'name');
        $query = self::atr($attrs, 'query');
        $format = \strtolower((string) self::atr($attrs, 'format', ''));

        if ($query !== null && $query !== '') {
            $q = self::resolveVar($query);
            $book = self::createNew(self::atr($attrs, 'sheetname', 'Sheet1'), true);
            self::addRows($book, $q, 1, 1, false);
            return $book;
        }
        if ($name !== null && $name !== '') {
            $val = self::resolveVar($name);
            if ($val instanceof SpreadsheetBook || $val instanceof \PhpOffice\PhpSpreadsheet\Spreadsheet) {
                return self::asBook($val);
            }
            if ($format === 'csv' || (\is_string($val) && $format === '')) {
                $book = self::createNew(self::atr($attrs, 'sheetname', 'Sheet1'), true);
                $matrix = self::csvToMatrix((string) $val);
                self::addRows($book, $matrix, 1, 1, false);
                return $book;
            }
            // treat as query-like
            if (\is_array($val) || $val instanceof \ArrayObject) {
                $book = self::createNew(self::atr($attrs, 'sheetname', 'Sheet1'), true);
                self::addRows($book, $val, 1, 1, false);
                return $book;
            }
        }
        if ($createEmpty) {
            return self::createNew(self::atr($attrs, 'sheetname', 'Sheet1'), true);
        }
        throw new ExpressionException('cfspreadsheet: name or query required');
    }

    private static function resolveVar($nameOrValue)
    {
        if (!\is_string($nameOrValue)) {
            return $nameOrValue;
        }
        // Already a resolved object passed from emit
        if ($nameOrValue instanceof SpreadsheetBook || $nameOrValue instanceof \PhpOffice\PhpSpreadsheet\Spreadsheet) {
            return $nameOrValue;
        }
        $key = \trim($nameOrValue);
        if ($key === '') {
            return $nameOrValue;
        }
        // variables scope / globals
        foreach ([$GLOBALS['variables'] ?? null, $GLOBALS, $_REQUEST] as $bag) {
            if (!\is_array($bag) && !$bag instanceof \ArrayAccess) {
                continue;
            }
            foreach ($bag as $k => $v) {
                if (\is_string($k) && \strcasecmp($k, $key) === 0) {
                    return $v;
                }
            }
        }
        try {
            return get_variable($key);
        } catch (\Throwable $e) {
            return $nameOrValue;
        }
    }

    /** @param array<string,mixed> $attrs */
    private static function pickSheet(\PhpOffice\PhpSpreadsheet\Spreadsheet $book, array $attrs): \PhpOffice\PhpSpreadsheet\Worksheet\Worksheet
    {
        $sheetName = self::atr($attrs, 'sheetname');
        $sheetNum = self::atr($attrs, 'sheet');
        if ($sheetName !== null && $sheetName !== '') {
            return $book->getSheetByName((string) $sheetName)
                ?? throw new ExpressionException('cfspreadsheet: sheet not found: ' . $sheetName);
        }
        if ($sheetNum !== null && $sheetNum !== '') {
            $i = \max(0, (int) $sheetNum - 1);
            if ($i >= $book->getSheetCount()) {
                throw new ExpressionException('cfspreadsheet: sheet index out of range');
            }
            return $book->getSheet($i);
        }
        return $book->getActiveSheet();
    }

    /**
     * @param array<string,mixed> $attrs
     * @return list<list<mixed>>
     */
    private static function sheetToMatrix(\PhpOffice\PhpSpreadsheet\Worksheet\Worksheet $sheet, array $attrs): array
    {
        $all = $sheet->toArray(null, true, true, false);
        $rowFilter = self::parseRanges((string) self::atr($attrs, 'rows', ''));
        $colFilter = self::parseRanges((string) self::atr($attrs, 'columns', ''));
        $out = [];
        foreach ($all as $ri => $row) {
            $r1 = $ri + 1;
            if ($rowFilter && !self::inRanges($r1, $rowFilter)) {
                continue;
            }
            $line = [];
            foreach ($row as $ci => $val) {
                $c1 = $ci + 1;
                if ($colFilter && !self::inRanges($c1, $colFilter)) {
                    continue;
                }
                $line[] = $val;
            }
            $out[] = $line;
        }
        return $out;
    }

    /**
     * @param list<list<mixed>> $rows
     * @param array<string,mixed> $attrs
     */
    private static function matrixToQuery(array $rows, array $attrs)
    {
        $headerRow = self::atr($attrs, 'headerrow');
        $excludeHeader = self::truthy(self::atr($attrs, 'excludeheaderrow', false), false);
        $columnnames = self::atr($attrs, 'columnnames');
        $cols = [];
        $dataRows = $rows;
        if ($columnnames !== null && $columnnames !== '') {
            $cols = \array_map('trim', \preg_split('/\s*,\s*/', (string) $columnnames) ?: []);
        } elseif ($headerRow !== null && $headerRow !== '') {
            $hi = \max(1, (int) $headerRow) - 1;
            $cols = \array_map(static fn($v) => (string) ($v ?? ''), $rows[$hi] ?? []);
            if ($excludeHeader) {
                unset($dataRows[$hi]);
                $dataRows = \array_values($dataRows);
            }
        } elseif ($rows) {
            $width = \max(\array_map('count', $rows) ?: [0]);
            for ($i = 1; $i <= $width; $i++) {
                $cols[] = 'col_' . $i;
            }
        }
        if (!$cols && $rows) {
            $width = \count($rows[0]);
            for ($i = 1; $i <= $width; $i++) {
                $cols[] = 'col_' . $i;
            }
        }
        // unique column names
        $seen = [];
        foreach ($cols as $i => $c) {
            $c = $c === '' ? 'col_' . ($i + 1) : $c;
            $base = $c;
            $n = 1;
            while (isset($seen[\strtolower($c)])) {
                $c = $base . '_' . (++$n);
            }
            $seen[\strtolower($c)] = true;
            $cols[$i] = $c;
        }
        $data = [];
        foreach ($dataRows as $row) {
            $rec = [];
            foreach ($cols as $i => $c) {
                $rec[\strtolower($c)] = $row[$i] ?? null;
            }
            $data[] = $rec;
        }
        return query_new($cols, null, $data);
    }

    /** @param list<list<mixed>> $rows */
    private static function matrixToCsv(array $rows): string
    {
        $fh = \fopen('php://temp', 'r+');
        foreach ($rows as $row) {
            \fputcsv($fh, \array_map(static fn($v) => $v === null ? '' : (string) $v, $row), ',', '"', '\\');
        }
        \rewind($fh);
        $csv = \stream_get_contents($fh) ?: '';
        \fclose($fh);
        return $csv;
    }

    /** @param list<list<mixed>> $rows */
    private static function matrixToHtml(array $rows): string
    {
        $html = '<table>';
        foreach ($rows as $row) {
            $html .= '<tr>';
            foreach ($row as $cell) {
                $html .= '<td>' . \htmlspecialchars((string) ($cell ?? ''), ENT_QUOTES, 'UTF-8') . '</td>';
            }
            $html .= '</tr>';
        }
        return $html . '</table>';
    }

    /** @return list<list<mixed>> */
    private static function dataToMatrix($data): array
    {
        if ($data instanceof SpreadsheetBook) {
            return $data->book->getActiveSheet()->toArray(null, true, true, false);
        }
        // CF query
        if ((\is_array($data) || $data instanceof \ArrayAccess) && (isset($data['query']) || isset($data['columns']))) {
            $cols = as_array($data['columns'] ?? []);
            $rows = query_data_get($data);
            $out = [];
            // header row optional — CF SpreadsheetAddRows includes data only
            foreach ($rows as $row) {
                $line = [];
                foreach ($cols as $c) {
                    $line[] = query_row_get($row, $c);
                }
                // if no columns, values in order
                if (!$cols) {
                    $line = \array_values(as_array($row));
                }
                $out[] = $line;
            }
            return $out;
        }
        if (\is_string($data)) {
            return self::csvToMatrix($data);
        }
        $arr = as_array($data);
        if ($arr === []) {
            return [];
        }
        // list of rows
        if (\array_is_list($arr)) {
            $out = [];
            foreach ($arr as $row) {
                if (\is_array($row) || $row instanceof \ArrayObject) {
                    $out[] = \array_values(as_array($row));
                } else {
                    $out[] = [$row];
                }
            }
            return $out;
        }
        // single struct row
        return [\array_values($arr)];
    }

    /** @return list<list<string>> */
    private static function csvToMatrix(string $csv): array
    {
        $out = [];
        $fh = \fopen('php://temp', 'r+');
        \fwrite($fh, $csv);
        \rewind($fh);
        while (($row = \fgetcsv($fh, 0, ',', '"', '\\')) !== false) {
            $out[] = $row;
        }
        \fclose($fh);
        return $out;
    }

    private static function saveBook(SpreadsheetBook $book, string $file): void
    {
        $dir = \dirname($file);
        if ($dir !== '' && $dir !== '.' && !\is_dir($dir)) {
            @\mkdir($dir, 0777, true);
        }
        $xlsx = $book->xlsx || (bool) \preg_match('/\\.xlsx$/i', $file);
        if (!$xlsx && !\preg_match('/\\.xls$/i', $file)) {
            $xlsx = true;
        }
        $writer = $xlsx ? new \PhpOffice\PhpSpreadsheet\Writer\Xlsx($book->book) : new \PhpOffice\PhpSpreadsheet\Writer\Xls($book->book);
        if ($xlsx && \method_exists($writer, 'setIncludeCharts')) {
            $writer->setIncludeCharts(true);
        }
        $writer->save($file);
    }

    /** @param array<string,mixed> $attrs */
    private static function applyPassword(\PhpOffice\PhpSpreadsheet\Spreadsheet $book, array $attrs): void
    {
        $password = self::atr($attrs, 'password');
        if ($password === null || $password === '') {
            return;
        }
        $pass = (string) $password;
        $sec = $book->getSecurity();
        $sec->setLockWindows(true);
        $sec->setLockStructure(true);
        $sec->setWorkbookPassword($pass);
        foreach ($book->getAllSheets() as $sheet) {
            $prot = $sheet->getProtection();
            $prot->setPassword($pass);
            $prot->setSheet(true);
            $prot->setSort(true);
            $prot->setInsertRows(true);
            $prot->setInsertColumns(true);
            $prot->setDeleteRows(true);
            $prot->setDeleteColumns(true);
        }
    }

    /**
     * Parse CF datatype expression(s) into per-row maps of 1-based column → STRING|NUMERIC|DATE.
     * Sentinel key -1 = default type for unspecified columns.
     * @return list<array<int,string>>
     */
    private static function normalizeDatatypeMaps($datatype, int $rowCount): array
    {
        if ($datatype === null || $datatype === '') {
            return [];
        }
        $list = [];
        if (\is_array($datatype) || $datatype instanceof \ArrayObject) {
            foreach (as_array($datatype) as $item) {
                $list[] = self::parseDatatypeExpression((string) $item);
            }
        } else {
            $list[] = self::parseDatatypeExpression((string) $datatype);
        }
        if ($list === []) {
            return [];
        }
        while (\count($list) < $rowCount) {
            $list[] = $list[0];
        }
        return $list;
    }

    /** @return array<int,string> */
    private static function parseDatatypeExpression(string $expr): array
    {
        $expr = \trim($expr);
        if ($expr === '') {
            return [];
        }
        $map = [];
        if (\preg_match('/^(STRING|NUMERIC|DATE)\\s*$/i', $expr, $m)) {
            return [-1 => \strtoupper($m[1])];
        }
        foreach (\preg_split('/\\s*;\\s*/', $expr) ?: [] as $part) {
            $part = \trim($part);
            if ($part === '') {
                continue;
            }
            if (!\preg_match('/^(STRING|NUMERIC|DATE)\\s*:\\s*(.*)$/i', $part, $m)) {
                if (\preg_match('/^(STRING|NUMERIC|DATE)\\s*$/i', $part, $m2)) {
                    $map[-1] = \strtoupper($m2[1]);
                }
                continue;
            }
            $type = \strtoupper($m[1]);
            $cols = \trim($m[2]);
            if ($cols === '') {
                $map[-1] = $type;
                continue;
            }
            foreach (self::expandIndexRanges($cols) as $n) {
                $map[$n] = $type;
            }
        }
        return $map;
    }

    private static function coerceTypedValue($val, ?string $type)
    {
        if ($type === null || $type === '') {
            return self::cellValue($val);
        }
        $type = \strtoupper($type);
        if ($type === 'STRING') {
            return $val === null ? '' : (string) $val;
        }
        if ($type === 'NUMERIC') {
            if ($val === null || $val === '') {
                return null;
            }
            return \is_numeric($val) ? 0 + $val : self::cellValue($val);
        }
        if ($type === 'DATE') {
            if ($val === null || $val === '') {
                return null;
            }
            if ($val instanceof \DateTimeInterface) {
                return \PhpOffice\PhpSpreadsheet\Shared\Date::PHPToExcel($val);
            }
            $ts = \strtotime((string) $val);
            return $ts !== false
                ? \PhpOffice\PhpSpreadsheet\Shared\Date::PHPToExcel($ts)
                : self::cellValue($val);
        }
        return self::cellValue($val);
    }

    private static function borderStyleFromName(string $name): string
    {
        $n = \strtolower(\str_replace([' ', '-'], '_', \trim($name)));
        $n = \preg_replace('/[^a-z0-9_]/', '', $n) ?? $n;
        // Normalize CF / POI aliases to underscore keys
        $aliases = [
            'dash_dot' => 'dashdot',
            'dash_dot_dot' => 'dashdotdot',
            'medium_dash_dot' => 'mediumdashdot',
            'medium_dash_dot_dot' => 'mediumdashdotdot',
            'medium_dashed' => 'mediumdashed',
            'slanted_dash_dot' => 'slanteddashdot',
            'slant_dash_dot' => 'slanteddashdot',
        ];
        $n = $aliases[$n] ?? \str_replace('_', '', $n);
        return match ($n) {
            'none' => \PhpOffice\PhpSpreadsheet\Style\Border::BORDER_NONE,
            'hair' => \PhpOffice\PhpSpreadsheet\Style\Border::BORDER_HAIR,
            'dotted', 'dotsys', 'dotgel' => \PhpOffice\PhpSpreadsheet\Style\Border::BORDER_DOTTED,
            'dashed', 'dashsys', 'dashgel', 'longdashgel' => \PhpOffice\PhpSpreadsheet\Style\Border::BORDER_DASHED,
            'dashdot', 'dashdotsys', 'dashdotgel', 'longdashdotgel' => \PhpOffice\PhpSpreadsheet\Style\Border::BORDER_DASHDOT,
            'dashdotdot', 'dashdotdotsys', 'longdashdotdotgel' => \PhpOffice\PhpSpreadsheet\Style\Border::BORDER_DASHDOTDOT,
            'medium' => \PhpOffice\PhpSpreadsheet\Style\Border::BORDER_MEDIUM,
            'mediumdashed' => \PhpOffice\PhpSpreadsheet\Style\Border::BORDER_MEDIUMDASHED,
            'mediumdashdot' => \PhpOffice\PhpSpreadsheet\Style\Border::BORDER_MEDIUMDASHDOT,
            'mediumdashdotdot' => \PhpOffice\PhpSpreadsheet\Style\Border::BORDER_MEDIUMDASHDOTDOT,
            'slanteddashdot', 'slantdashdot' => \PhpOffice\PhpSpreadsheet\Style\Border::BORDER_SLANTDASHDOT,
            'thick' => \PhpOffice\PhpSpreadsheet\Style\Border::BORDER_THICK,
            'double' => \PhpOffice\PhpSpreadsheet\Style\Border::BORDER_DOUBLE,
            'thin' => \PhpOffice\PhpSpreadsheet\Style\Border::BORDER_THIN,
            default => \PhpOffice\PhpSpreadsheet\Style\Border::BORDER_THIN,
        };
    }

    private static function fillPatternFromName(string $name): string
    {
        $n = \strtolower(\str_replace([' ', '-'], '_', \trim($name)));
        return match ($n) {
            'nofill', 'none' => \PhpOffice\PhpSpreadsheet\Style\Fill::FILL_NONE,
            'solid_foreground', 'solid', 'solidforeground' => \PhpOffice\PhpSpreadsheet\Style\Fill::FILL_SOLID,
            'fine_dots', 'finedots', 'grey_125', 'gray_125' => \PhpOffice\PhpSpreadsheet\Style\Fill::FILL_PATTERN_GRAY125,
            'alt_bars', 'altbars', 'less_dots', 'lessdots' => \PhpOffice\PhpSpreadsheet\Style\Fill::FILL_PATTERN_LIGHTGRAY,
            'sparse_dots', 'sparsedots', 'least_dots', 'leastdots' => \PhpOffice\PhpSpreadsheet\Style\Fill::FILL_PATTERN_GRAY0625,
            'thick_horz_bands', 'thickhorzbands' => \PhpOffice\PhpSpreadsheet\Style\Fill::FILL_PATTERN_DARKHORIZONTAL,
            'thick_vert_bands', 'thickvertbands' => \PhpOffice\PhpSpreadsheet\Style\Fill::FILL_PATTERN_DARKVERTICAL,
            'thick_backward_diag', 'thickbackwarddiag' => \PhpOffice\PhpSpreadsheet\Style\Fill::FILL_PATTERN_DARKDOWN,
            'thick_forward_diag', 'thickforwarddiag' => \PhpOffice\PhpSpreadsheet\Style\Fill::FILL_PATTERN_DARKUP,
            'big_spots', 'bigspots', 'diamonds' => \PhpOffice\PhpSpreadsheet\Style\Fill::FILL_PATTERN_DARKGRID,
            'squares' => \PhpOffice\PhpSpreadsheet\Style\Fill::FILL_PATTERN_DARKTRELLIS,
            default => \PhpOffice\PhpSpreadsheet\Style\Fill::FILL_SOLID,
        };
    }

    /** @return array<string,mixed> */
    private static function commentToStruct(\PhpOffice\PhpSpreadsheet\Comment $comment): array
    {
        $text = $comment->getText();
        return [
            'comment' => $text ? $text->getPlainText() : '',
            'author' => $comment->getAuthor(),
            'visible' => $comment->getVisible(),
            'bold' => false,
            'italic' => false,
            'underline' => false,
        ];
    }

    private static function autoSize(\PhpOffice\PhpSpreadsheet\Worksheet\Worksheet $sheet): void
    {
        $highest = \PhpOffice\PhpSpreadsheet\Cell\Coordinate::columnIndexFromString($sheet->getHighestColumn());
        for ($c = 1; $c <= $highest; $c++) {
            $sheet->getColumnDimension(\PhpOffice\PhpSpreadsheet\Cell\Coordinate::stringFromColumnIndex($c))->setAutoSize(true);
        }
    }

    private static function safeSheetTitle(string $name): string
    {
        $name = \preg_replace('/[\\\\\\/\\*\\?\\:\\[\\]]/', '', $name) ?? $name;
        $name = \trim($name);
        if ($name === '') {
            $name = 'Sheet1';
        }
        return \mb_substr($name, 0, 31);
    }

    private static function colIndex($column): int
    {
        if (\is_numeric($column)) {
            return \max(1, (int) $column);
        }
        return \PhpOffice\PhpSpreadsheet\Cell\Coordinate::columnIndexFromString(\strtoupper(\trim((string) $column)));
    }

    private static function cellValue($v)
    {
        if ($v instanceof \DateTimeInterface) {
            return \PhpOffice\PhpSpreadsheet\Shared\Date::PHPToExcel($v);
        }
        if (\is_bool($v)) {
            return $v;
        }
        return $v;
    }

    private static function isYesNo($v): bool
    {
        if (!\is_string($v)) {
            return false;
        }
        return \in_array(\strtolower(\trim($v)), ['yes', 'no', 'true', 'false', 'y', 'n', '1', '0'], true);
    }

    private static function colorRgb(string $color): ?string
    {
        $color = \ltrim(\trim($color), '#');
        // HSSFColor-ish names CF documents + common aliases
        $named = [
            'black' => '000000', 'white' => 'FFFFFF', 'red' => 'FF0000', 'bright_green' => '00FF00',
            'blue' => '0000FF', 'yellow' => 'FFFF00', 'pink' => 'FFC0CB', 'turquoise' => '00FFFF',
            'dark_red' => '800000', 'green' => '008000', 'dark_blue' => '000080', 'dark_yellow' => '808000',
            'violet' => '800080', 'teal' => '008080', 'grey_25_percent' => 'C0C0C0', 'grey_50_percent' => '808080',
            'cornflower_blue' => '6495ED', 'maroon' => '800000', 'lemon_chiffon' => 'FFFACD',
            'orchid' => 'DA70D6', 'coral' => 'FF7F50', 'royal_blue' => '4169E1',
            'light_cornflower_blue' => '87CEFA', 'sky_blue' => '87CEEB', 'light_turquoise' => 'AFEEEE',
            'light_green' => '90EE90', 'light_yellow' => 'FFFFE0', 'pale_blue' => 'ADEAEA',
            'rose' => 'FF007F', 'lavender' => 'E6E6FA', 'tan' => 'D2B48C', 'light_blue' => 'ADD8E6',
            'aqua' => '00FFFF', 'lime' => '00FF00', 'gold' => 'FFD700', 'light_orange' => 'FFD280',
            'orange' => 'FFA500', 'blue_grey' => '6699CC', 'grey_40_percent' => '969696',
            'dark_teal' => '003333', 'sea_green' => '2E8B57', 'dark_green' => '006400',
            'olive_green' => '556B2F', 'brown' => 'A52A2A', 'plum' => 'DDA0DD', 'indigo' => '4B0082',
            'grey_80_percent' => '333333', 'automatic' => '000000',
            // short aliases
            'gray' => '808080', 'grey' => '808080', 'cyan' => '00FFFF', 'magenta' => 'FF00FF',
            'navy' => '000080', 'olive' => '808000', 'silver' => 'C0C0C0',
        ];
        $l = \strtolower(\str_replace([' ', '-'], '_', $color));
        if (isset($named[$l])) {
            return $named[$l];
        }
        // camelCase / no underscores
        $compact = \str_replace('_', '', $l);
        foreach ($named as $k => $rgb) {
            if (\str_replace('_', '', $k) === $compact) {
                return $rgb;
            }
        }
        if (\preg_match('/^[0-9A-Fa-f]{6}$/', $color)) {
            return \strtoupper($color);
        }
        if (\preg_match('/^[0-9A-Fa-f]{3}$/', $color)) {
            return \strtoupper($color[0] . $color[0] . $color[1] . $color[1] . $color[2] . $color[2]);
        }
        return null;
    }

    /** Expand "1,3-5,9" → [1,3,4,5,9] */
    private static function expandIndexRanges(string $spec): array
    {
        $out = [];
        foreach (self::parseRanges($spec) as [$a, $b]) {
            for ($n = \min($a, $b); $n <= \max($a, $b); $n++) {
                $out[] = $n;
            }
        }
        return $out;
    }

    /** @return list<array{0:int,1:int}> */
    private static function parseRanges(string $spec): array
    {
        $spec = \trim($spec);
        if ($spec === '') {
            return [];
        }
        $out = [];
        foreach (\preg_split('/\s*,\s*/', $spec) ?: [] as $part) {
            if (\preg_match('/^(\\d+)\\s*-\\s*(\\d+)$/', $part, $m)) {
                $out[] = [(int) $m[1], (int) $m[2]];
            } elseif (\ctype_digit($part)) {
                $n = (int) $part;
                $out[] = [$n, $n];
            }
        }
        return $out;
    }

    /** @param list<array{0:int,1:int}> $ranges */
    private static function inRanges(int $n, array $ranges): bool
    {
        foreach ($ranges as [$a, $b]) {
            if ($n >= \min($a, $b) && $n <= \max($a, $b)) {
                return true;
            }
        }
        return false;
    }
}

// ─── free functions (fn_map targets) ─────────────────────────────────────────

function spreadsheet_new($arg1 = null, $arg2 = null): SpreadsheetBook
{
    return Spreadsheet::createNew($arg1, $arg2);
}

function spreadsheet_add_rows($ss, $data, $startRow = null, $startCol = null, $insert = null, $datatype = null, $includeColumnNames = false): bool
{
    return Spreadsheet::addRows($ss, $data, $startRow, $startCol, $insert, $datatype, $includeColumnNames);
}

function spreadsheet_add_row($ss, $data, $row = null, $column = null, $insert = null, $datatype = null): bool
{
    return Spreadsheet::addRow($ss, $data, $row, $column, $insert, $datatype);
}

function spreadsheet_add_column($ss, $data, $startRow = 1, $startCol = 1, $insert = false): bool
{
    return Spreadsheet::addColumn($ss, $data, $startRow, $startCol, (bool) $insert);
}

/** CF order: value, row, column */
function spreadsheet_set_cell($ss, $value, $row, $column): bool
{
    return Spreadsheet::setCellValue($ss, $value, $row, $column);
}

/** CF order: row, column */
function spreadsheet_get_cell($ss, $row, $column)
{
    return Spreadsheet::getCellValue($ss, $row, $column);
}

function spreadsheet_set_cell_formula($ss, $formula, $row, $column): bool
{
    return Spreadsheet::setCellFormula($ss, $formula, $row, $column);
}

function spreadsheet_get_cell_formula($ss, $row = null, $column = null)
{
    return Spreadsheet::getCellFormula($ss, $row, $column);
}

function spreadsheet_format_row($ss, $format, $row): bool
{
    return Spreadsheet::formatRow($ss, $format, $row);
}

function spreadsheet_format_rows($ss, $format, $range): bool
{
    return Spreadsheet::formatRows($ss, $format, $range);
}

function spreadsheet_format_column($ss, $format, $column): bool
{
    return Spreadsheet::formatColumn($ss, $format, $column);
}

function spreadsheet_format_columns($ss, $format, $range): bool
{
    return Spreadsheet::formatColumns($ss, $format, $range);
}

/** CF SpreadsheetFormatCell(ss, format, row, column) */
function spreadsheet_format_cell($ss, $format, $row, $column): bool
{
    return Spreadsheet::formatCell($ss, $format, $column, $row);
}

function spreadsheet_format_cell_range($ss, $format, $startRow, $startCol, $endRow, $endCol): bool
{
    return Spreadsheet::formatCellRange($ss, $format, $startRow, $startCol, $endRow, $endCol);
}

function spreadsheet_merge_cells($ss, $startRow, $startCol, $endRow, $endCol): bool
{
    return Spreadsheet::mergeCells($ss, $startRow, $startCol, $endRow, $endCol);
}

function spreadsheet_delete_row($ss, $row): bool
{
    return Spreadsheet::deleteRow($ss, $row);
}

function spreadsheet_delete_rows($ss, $range): bool
{
    return Spreadsheet::deleteRows($ss, $range);
}

function spreadsheet_delete_column($ss, $column): bool
{
    return Spreadsheet::deleteColumn($ss, $column);
}

function spreadsheet_delete_columns($ss, $range): bool
{
    return Spreadsheet::deleteColumns($ss, $range);
}

function spreadsheet_create_sheet($ss, $name = null): bool
{
    return Spreadsheet::createSheet($ss, $name);
}

function spreadsheet_remove_sheet($ss, $name = null): bool
{
    return Spreadsheet::removeSheet($ss, $name);
}

function spreadsheet_set_active_sheet($ss, $name): bool
{
    return Spreadsheet::setActiveSheet($ss, $name);
}

function spreadsheet_set_active_sheet_number($ss, $number): bool
{
    return Spreadsheet::setActiveSheetNumber($ss, $number);
}

function spreadsheet_set_column_width($ss, $column, $width): bool
{
    return Spreadsheet::setColumnWidth($ss, $column, $width);
}

function spreadsheet_set_row_height($ss, $row, $height): bool
{
    return Spreadsheet::setRowHeight($ss, $row, $height);
}

function spreadsheet_get_column_count($ss): int
{
    return Spreadsheet::getColumnCount($ss);
}

function spreadsheet_shift_rows($ss, $start, $endOrRows = null, $rows = null): bool
{
    return Spreadsheet::shiftRows($ss, $start, $endOrRows, $rows);
}

function spreadsheet_shift_columns($ss, $start, $endOrCols = null, $cols = null): bool
{
    return Spreadsheet::shiftColumns($ss, $start, $endOrCols, $cols);
}

function spreadsheet_read_binary($path): string
{
    return Spreadsheet::readBinary((string) $path);
}

function spreadsheet_add_freeze_pane($ss, $row = 1, $column = 1): bool
{
    return Spreadsheet::addFreezePane($ss, $row, $column);
}

function spreadsheet_add_autofilter($ss, $range): bool
{
    return Spreadsheet::addAutofilter($ss, (string) $range);
}

function spreadsheet_add_image($ss, $image, $arg2 = null, $arg3 = null, $arg4 = null): bool
{
    return Spreadsheet::addImage($ss, $image, $arg2, $arg3, $arg4);
}

function spreadsheet_set_cell_comment($ss, $comment, $row, $column): bool
{
    return Spreadsheet::setCellComment($ss, $comment, $row, $column);
}

function spreadsheet_get_cell_comment($ss, $row = null, $column = null)
{
    return Spreadsheet::getCellComment($ss, $row, $column);
}

function spreadsheet_add_pagebreaks($ss, $rowBreaks = '', $colBreaks = ''): bool
{
    return Spreadsheet::addPagebreaks($ss, $rowBreaks, $colBreaks);
}

function spreadsheet_add_split_pane($ss, $xSplit = 0, $ySplit = 0, $topLeft = null): bool
{
    return Spreadsheet::addSplitPane($ss, $xSplit, $ySplit, $topLeft);
}

function spreadsheet_add_chart($ss, $type, $dataRange, $title = '', $anchor = 'E2'): bool
{
    return Spreadsheet::addChart($ss, (string) $type, (string) $dataRange, $title, $anchor);
}

function spreadsheet_add_info($ss, $info): bool
{
    return Spreadsheet::addInfo($ss, $info);
}

function spreadsheet_set_header($ss, $left = '', $center = '', $right = ''): bool
{
    return Spreadsheet::setHeader($ss, $left, $center, $right);
}

function spreadsheet_set_footer($ss, $left = '', $center = '', $right = ''): bool
{
    return Spreadsheet::setFooter($ss, $left, $center, $right);
}

function spreadsheet_write($ss, $filename, $overwrite = true, $password = null): bool
{
    return Spreadsheet::writeFile($ss, (string) $filename, (bool) $overwrite, $password !== null ? (string) $password : null);
}

function spreadsheet_read($path, $sheet = null): SpreadsheetBook
{
    return Spreadsheet::readFile((string) $path, $sheet);
}

function spreadsheet_info($ss): array
{
    return Spreadsheet::info($ss);
}
