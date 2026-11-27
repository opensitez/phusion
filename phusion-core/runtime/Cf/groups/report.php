<?php
/**
 * Cf runtime group: report
 *
 * Idiomatic cfreport — NOT Adobe Report Builder (.cfr) or Crystal (.rpt).
 * Renders a query and/or HTML / JSON report-spec to html|pdf|excel|csv|rtf|docx.
 *
 * ## Migration-ready report spec (JSON)
 *
 * `template=` may point at `*.json` / `*.report.json` / `*.cfreport.json` — a
 * declarative definition future CFR→JRXML migrators should emit. Runtime
 * cfreport attrs (query, format, filename, params, …) override the spec.
 *
 * Spec shape (version 1):
 * {
 *   "version": 1,
 *   "title": "Sales",
 *   "format": "pdf",
 *   "template": "optional-body.html",
 *   "header": "<p>$P{period}</p>",
 *   "footer": "",
 *   "columns": ["region","name","amount"],
 *   "labels": {"amount":"Amount"},
 *   "formats": {"amount":"0.00"},
 *   "groupby": "region,city",
 *   "aggregates": {"amount":"sum","name":"count"},
 *   "sortby": "amount,desc",
 *   "zebra": true,
 *   "rownumbers": true,
 *   "hideGroupColumns": true,
 *   "maxrows": 500,
 *   "emptyMessage": "No data",
 *   "detailTemplate": "<tr><td>$F{name}</td><td>$F{amount}</td></tr>",
 *   "aligns": {"amount":"right"},
 *   "runningtotals": "amount",
 *   "grandtotal": true,
 *   "theme": "striped|compact|corporate|dark",
 *   "rowstyles": "amount>1000:background:#ffe8e8|amount<0:color:#c00",
 *   "headerStyle": "background:#234;color:#fff",
 *   "totalStyle": "font-weight:bold",
 *   "chart": "bar|line|pie|doughnut",
 *   "chartcategory": "region",
 *   "chartvalue": "amount",
 *   "charttitle": "By region",
 *   "chartposition": "below|above",
 *   "crosstab": true,
 *   "crosstabrows": "region",
 *   "crosstabcols": "month",
 *   "crosstabvalue": "amount",
 *   "crosstabaggregate": "sum",
 *   "crosstabtotals": true,
 *   "filter": "amount>0|region=East",
 *   "calc": "margin=price-cost,total=qty*price",
 *   "percentof": "amount",
 *   "groupHeader": "<strong>$F{region}</strong>",
 *   "groupFooter": "Subtotal $V{sum_amount}",
 *   "pagebreak": "group",
 *   "pagenumbers": true,
 *   "pageNumberFormat": "Page {PAGE_NUM} of {PAGE_COUNT}",
 *   "fields": [{"name":"margin","expr":"price-cost","label":"Margin","format":"0.00"}],
 *   "bands": {"title":"…","pageHeader":"…","summary":"…"},
 *   "params": ["period"],
 *   "sqlHint": "SELECT … — documentation only, not executed"
 * }
 *
 * Placeholders: {{name}} / #name# / $P{name}; $V{sum_amount}; detailTemplate $F{col}.
 * Charts render as SVG (html/pdf/rtf/docx); excel also embeds PhpSpreadsheet charts when possible.
 * format=xml dumps rows; style= may be inline CSS or a .css file path.
 *
 * Tag attrs (same keys as spec) still work without a JSON file.
 * CFR/RPT templates error out until a migrator exists.
 */
namespace Cf;

final class Report
{
    use Attrs;

    /** Spec file extensions accepted as declarative report definitions. */
    private const SPEC_EXT = '/\\.(report\\.)?json$/i';

    /**
     * @param array<string,mixed> $attrs
     * @return mixed string|true (bytes / HTML / true when written)
     */
    public static function run(string $action = 'run', array $attrs = [])
    {
        unset($action);
        return self::render($attrs);
    }

    /**
     * Run from a declarative spec (array or JSON file path). Runtime $attrs win.
     *
     * @param array<string,mixed>|string $spec
     * @param array<string,mixed> $attrs
     * @return mixed
     */
    public static function fromSpec($spec, array $attrs = [])
    {
        if (\is_string($spec)) {
            $loaded = self::loadSpecFile($spec);
            $attrs = self::mergeSpec($loaded, $attrs);
        } elseif (\is_array($spec) || $spec instanceof \ArrayObject) {
            $attrs = self::mergeSpec(as_array($spec), $attrs);
        } else {
            throw new ExpressionException('cfreport: fromSpec expects array or JSON path');
        }
        return self::render($attrs);
    }

    /**
     * Render already-built HTML to html|pdf|rtf|docx (used by cfdocument format=…).
     *
     * @param array<string,mixed> $attrs
     * @return mixed
     */
    public static function fromHtml(string $html, array $attrs = [])
    {
        $format = \strtolower(\trim((string) self::atr($attrs, 'format', 'pdf')));
        $format = match ($format) {
            'htm', 'html' => 'html',
            'rtf' => 'rtf',
            'docx', 'word', 'doc' => 'docx',
            'flashpaper', 'pdf', '' => 'pdf',
            default => $format,
        };
        return match ($format) {
            'html' => self::deliverHtml($html, $attrs),
            'rtf', 'docx' => self::deliverWord($html, $format, $attrs),
            'pdf' => self::deliverPdf($html, \array_merge($attrs, ['format' => 'pdf'])),
            default => throw new ExpressionException(
                'cfdocument/cfreport: unsupported HTML export format "' . $format
                . '" (html, pdf, rtf, docx)'
            ),
        };
    }

    /**
     * @param array<string,mixed> $attrs
     * @return mixed
     */
    public static function render(array $attrs)
    {
        $attrs = self::resolveTemplateSpec($attrs);
        $attrs = self::expandFieldsAndBands($attrs);

        $format = \strtolower(\trim((string) self::atr($attrs, 'format', 'pdf')));
        $format = match ($format) {
            'excel', 'xlsx', 'xls', 'spreadsheet' => 'excel',
            'htm', 'html' => 'html',
            'csv' => 'csv',
            'xml' => 'xml',
            'rtf' => 'rtf',
            'docx', 'word', 'doc' => 'docx',
            'flashpaper', 'pdf', '' => 'pdf',
            default => $format,
        };

        $template = (string) self::atr($attrs, 'template', '');
        if ($template !== '' && \preg_match('/\\.(cfr|rpt)$/i', $template)) {
            throw new ExpressionException(
                'cfreport: Adobe CFR/Crystal templates are not supported; '
                . 'migrate to a .report.json spec + optional HTML, or use query= attrs '
                . '(format=pdf|html|excel|csv|xml|rtf|docx)'
            );
        }
        // Spec already consumed — don't treat JSON path as HTML body
        if ($template !== '' && \preg_match(self::SPEC_EXT, $template)) {
            $template = '';
        }

        $params = as_array(self::atr($attrs, 'params', []));
        $query = self::atr($attrs, 'query');
        $title = (string) self::atr(
            $attrs,
            'title',
            self::atr($attrs, 'reporttitle', 'Report')
        );

        // Precompute aggregates for $V{…} placeholders when we have a query
        if ($query !== null && $query !== '') {
            $prep = self::prepareTable($query, $attrs);
            $attrs['__cf_report_vars'] = self::variableMap($prep['rows'], $prep['aggregates']);
        }

        if (\in_array($format, ['excel', 'csv', 'xml'], true)) {
            if ($query === null || $query === '') {
                throw new ExpressionException(
                    'cfreport: format=' . $format . ' requires query= (row data)'
                );
            }
            return match ($format) {
                'csv' => self::deliverCsv($query, $attrs),
                'xml' => self::deliverXml($query, $title, $attrs),
                default => self::deliverExcel($query, $title, $attrs),
            };
        }

        $html = self::buildHtml($template, $query, $params, $title, $attrs);
        return match ($format) {
            'html' => self::deliverHtml($html, $attrs),
            'pdf' => self::deliverPdf($html, $attrs),
            'rtf', 'docx' => self::deliverWord($html, $format, $attrs),
            default => throw new ExpressionException(
                'cfreport: unsupported format "' . $format
                . '" (supported: html, pdf, excel, csv, xml, rtf, docx)'
            ),
        };
    }

    /**
     * If template= is a JSON report spec, merge it under runtime attrs.
     * @param array<string,mixed> $attrs
     * @return array<string,mixed>
     */
    private static function resolveTemplateSpec(array $attrs): array
    {
        $template = (string) self::atr($attrs, 'template', self::atr($attrs, 'spec', ''));
        if ($template === '') {
            return $attrs;
        }
        if (\preg_match('/\\.(cfr|rpt)$/i', $template)) {
            return $attrs; // error later
        }
        $path = self::resolveReadablePath($template);
        if ($path !== null && \preg_match(self::SPEC_EXT, $path)) {
            $spec = self::loadSpecFile($path);
            // Spec may name an HTML body as template= — keep that after merge
            $attrs = self::mergeSpec($spec, $attrs);
            // Clear consumed spec path unless merge left a different HTML template
            if ((string) self::atr($attrs, 'template', '') === $template) {
                unset($attrs['template']);
            }
        }
        return $attrs;
    }

    /** @return array<string,mixed> */
    private static function loadSpecFile(string $path): array
    {
        $resolved = self::resolveReadablePath($path);
        if ($resolved === null) {
            throw new ExpressionException('cfreport: report spec not found: ' . $path);
        }
        $raw = (string) \file_get_contents($resolved);
        $data = \json_decode($raw, true);
        if (!\is_array($data)) {
            throw new ExpressionException('cfreport: invalid JSON report spec: ' . $resolved);
        }
        return $data;
    }

    /**
     * Spec provides defaults; runtime attrs override (except empty runtime values).
     *
     * @param array<string,mixed> $spec
     * @param array<string,mixed> $attrs
     * @return array<string,mixed>
     */
    private static function mergeSpec(array $spec, array $attrs): array
    {
        // Drop migrator-only documentation keys from becoming render attrs noise
        unset($spec['sqlHint'], $spec['sql'], $spec['version'], $spec['source'], $spec['migratedFrom']);
        $out = $spec;
        foreach ($attrs as $k => $v) {
            if ($v === null || $v === '') {
                continue;
            }
            $out[$k] = $v;
        }
        return $out;
    }

    /**
     * Expand fields[] and bands{} into the flat attrs prepareTable already understands.
     * @param array<string,mixed> $attrs
     * @return array<string,mixed>
     */
    private static function expandFieldsAndBands(array $attrs): array
    {
        $bands = as_array(self::atr($attrs, 'bands', []));
        if ($bands !== []) {
            if (!isset($attrs['title']) && isset($bands['title']) && \is_string($bands['title'])) {
                // Jasper title band is often HTML/text, not the caption string — use as header if long
                $t = $bands['title'];
                if (\strlen(\strip_tags($t)) < 80 && !\str_contains($t, '<')) {
                    $attrs['title'] = $t;
                } else {
                    $attrs['header'] = ($attrs['header'] ?? '') . $t;
                }
            }
            foreach (['pageHeader' => 'header', 'pageheader' => 'header', 'header' => 'header',
                'summary' => 'footer', 'pageFooter' => 'footer', 'pagefooter' => 'footer',
                'footer' => 'footer'] as $from => $to) {
                if (!empty($bands[$from]) && empty($attrs[$to])) {
                    $attrs[$to] = (string) $bands[$from];
                }
            }
        }

        $fields = self::atr($attrs, 'fields', null);
        if ($fields === null || $fields === '') {
            return $attrs;
        }
        $list = as_array($fields);
        if ($list === []) {
            return $attrs;
        }
        $cols = [];
        $labels = as_array(self::atr($attrs, 'labels', []));
        $formats = as_array(self::atr($attrs, 'formats', []));
        $aligns = as_array(self::atr($attrs, 'aligns', self::atr($attrs, 'align', [])));
        $aggregates = as_array(self::atr($attrs, 'aggregates', []));
        $fieldCalcs = [];
        foreach ($list as $f) {
            if (\is_string($f)) {
                $cols[] = $f;
                continue;
            }
            $f = as_array($f);
            $name = (string) ($f['name'] ?? $f['field'] ?? '');
            if ($name === '') {
                continue;
            }
            $cols[] = $name;
            if (isset($f['label']) && $f['label'] !== '') {
                $labels[$name] = (string) $f['label'];
            }
            if (isset($f['format']) && $f['format'] !== '') {
                $formats[$name] = (string) $f['format'];
            }
            if (isset($f['align']) && $f['align'] !== '') {
                $aligns[$name] = (string) $f['align'];
            }
            if (isset($f['aggregate']) && $f['aggregate'] !== '') {
                $aggregates[$name] = (string) $f['aggregate'];
            } elseif (isset($f['calculation']) && $f['calculation'] !== '') {
                // Jasper variable calculation names
                $calc = \strtolower((string) $f['calculation']);
                $aggregates[$name] = match ($calc) {
                    'count' => 'count',
                    'countdistinct', 'count_distinct', 'distinctcount' => 'count_distinct',
                    'average' => 'avg',
                    'lowest', 'min' => 'min',
                    'highest', 'max' => 'max',
                    default => 'sum',
                };
            }
            $expr = (string) ($f['expr'] ?? $f['expression'] ?? $f['calc'] ?? $f['formula'] ?? '');
            if ($expr !== '') {
                $fieldCalcs[$name] = $expr;
            }
        }
        if ($fieldCalcs !== []) {
            $existing = as_array(self::atr($attrs, 'calc', self::atr($attrs, 'calcs', [])));
            if (\is_string(self::atr($attrs, 'calc', self::atr($attrs, 'calcs', '')))) {
                // keep string calc=; field exprs go to __field_calcs
            } else {
                $attrs['calc'] = $fieldCalcs + $existing;
            }
            $attrs['__field_calcs'] = $fieldCalcs;
        }
        if ($cols !== [] && empty($attrs['columns']) && empty($attrs['columnlist'])) {
            $attrs['columns'] = $cols;
        }
        if ($labels !== [] && empty($attrs['labels']) && empty($attrs['columnlabels'])) {
            $attrs['labels'] = $labels;
        }
        if ($formats !== [] && empty($attrs['formats']) && empty($attrs['columnformats'])) {
            $attrs['formats'] = $formats;
        }
        if ($aggregates !== [] && empty($attrs['aggregates']) && empty($attrs['totals'])) {
            $attrs['aggregates'] = $aggregates;
        }
        if ($aligns !== [] && empty($attrs['aligns']) && empty($attrs['align'])) {
            $attrs['aligns'] = $aligns;
        }
        return $attrs;
    }

    /** @return ?string absolute path if readable */
    private static function resolveReadablePath(string $path): ?string
    {
        $path = \trim($path);
        if ($path === '') {
            return null;
        }
        if (\is_file($path)) {
            return $path;
        }
        foreach ([getcwd(), \dirname(getcwd() ?: '.')] as $base) {
            if (!$base) {
                continue;
            }
            $c = $base . DIRECTORY_SEPARATOR . $path;
            if (\is_file($c)) {
                return $c;
            }
        }
        return null;
    }

    /**
     * @param list<array<string,mixed>> $rows
     * @param array<string,string> $aggregates
     * @return array<string,mixed>
     */
    private static function variableMap(array $rows, array $aggregates): array
    {
        $vals = self::computeAggregates($rows, $aggregates);
        $out = [];
        $seen = [];
        foreach ($aggregates as $col => $op) {
            $ck = \strtolower((string) $col);
            if (isset($seen[$ck])) {
                continue;
            }
            $seen[$ck] = true;
            $v = $vals[$ck] ?? $vals[$col] ?? '';
            $out[$op . '_' . $ck] = $v;
            $out[$op . '_' . $col] = $v;
            // Jasper-ish short aliases
            $out[$ck] = $v;
        }
        $out['recordcount'] = \count($rows);
        $out['RECORDCOUNT'] = \count($rows);
        return $out;
    }

    /**
     * @param mixed $query
     * @param array<string,mixed> $params
     * @param array<string,mixed> $attrs
     */
    private static function buildHtml(
        string $template,
        $query,
        array $params,
        string $title,
        array $attrs
    ): string {
        $html = self::loadTemplate($template);
        $table = self::queryToHtmlTable($query, $title, $attrs);
        $chart = ($query !== null && $query !== '') ? self::chartSvg($query, $attrs) : '';
        $chartPos = \strtolower((string) self::atr($attrs, 'chartposition', 'below'));
        if ($chart !== '') {
            $table = ($chartPos === 'above' || $chartPos === 'top')
                ? $chart . $table
                : $table . $chart;
        }
        $vars = as_array(self::atr($attrs, '__cf_report_vars', []));
        $header = self::applyPlaceholders((string) self::atr($attrs, 'header', ''), $params, $vars);
        $footer = self::applyPlaceholders((string) self::atr($attrs, 'footer', ''), $params, $vars);
        $block = $header . $table . $footer;

        if ($html === '') {
            return self::wrapDocument($block !== '' ? $block : '<p>Empty report</p>', $title, $attrs);
        }

        $html = self::applyPlaceholders($html, $params, $vars);
        if ($table !== '') {
            if (\str_contains($html, '{{rows}}') || \str_contains($html, '{{data}}')
                || \str_contains($html, '#rows#') || \str_contains($html, '#data#')) {
                $html = \str_replace(
                    ['{{rows}}', '{{data}}', '#rows#', '#data#'],
                    [$table, $table, $table, $table],
                    $html
                );
            } elseif (!\preg_match('/<table\\b/i', $html)) {
                $html .= "\n" . $block;
            }
        } elseif ($header !== '' || $footer !== '') {
            $html = $header . $html . $footer;
        }
        if (!\preg_match('/<html\\b/i', $html)) {
            $html = self::wrapDocument($html, $title, $attrs);
        }
        return $html;
    }

    private static function loadTemplate(string $template): string
    {
        $template = \trim($template);
        if ($template === '') {
            return '';
        }
        if (\is_file($template)) {
            return (string) \file_get_contents($template);
        }
        // relative to cwd / template dirs
        foreach ([getcwd(), dirname(getcwd() ?: '.')] as $base) {
            if ($base && \is_file($base . DIRECTORY_SEPARATOR . $template)) {
                return (string) \file_get_contents($base . DIRECTORY_SEPARATOR . $template);
            }
        }
        // treat as inline HTML / fragment
        return $template;
    }

    /**
     * {{name}} / #name# / $P{name} from params; $V{op_col} / $V{name} from aggregates.
     *
     * @param array<string,mixed> $params
     * @param array<string,mixed> $vars
     */
    private static function applyPlaceholders(string $html, array $params, array $vars = []): string
    {
        if ($html === '') {
            return '';
        }
        // $P / $V first — bare {name} must not rewrite inside $P{name}
        foreach ($params as $k => $v) {
            if (\is_int($k)) {
                continue;
            }
            $key = (string) $k;
            $val = self::paramString($v);
            $html = \str_replace('$P{' . $key . '}', $val, $html);
        }
        foreach ($vars as $k => $v) {
            if (\is_int($k)) {
                continue;
            }
            $key = (string) $k;
            $val = self::paramString($v);
            $html = \str_replace('$V{' . $key . '}', $val, $html);
        }
        foreach ($params as $k => $v) {
            if (\is_int($k)) {
                continue;
            }
            $key = (string) $k;
            $val = self::paramString($v);
            $html = \str_replace(
                ['{{' . $key . '}}', '#' . $key . '#'],
                [$val, $val],
                $html
            );
        }
        foreach ($vars as $k => $v) {
            if (\is_int($k)) {
                continue;
            }
            $key = (string) $k;
            $val = self::paramString($v);
            $html = \str_replace('{{' . $key . '}}', $val, $html);
        }
        return $html;
    }

    /** @deprecated use applyPlaceholders */
    private static function applyParams(string $html, array $params): string
    {
        return self::applyPlaceholders($html, $params, []);
    }

    private static function paramString($v): string
    {
        if ($v === null) {
            return '';
        }
        if (\is_bool($v)) {
            return $v ? 'true' : 'false';
        }
        if (\is_array($v) || $v instanceof \ArrayObject) {
            return \htmlspecialchars(\json_encode(as_array($v), JSON_UNESCAPED_UNICODE) ?: '', ENT_QUOTES, 'UTF-8');
        }
        return \htmlspecialchars((string) $v, ENT_QUOTES, 'UTF-8');
    }

    /**
     * @param mixed $query
     * @param array<string,mixed> $attrs
     */
    private static function queryToHtmlTable($query, string $title, array $attrs = []): string
    {
        if (self::truthy(self::atr($attrs, 'crosstab', self::atr($attrs, 'pivot', false)), false)) {
            return self::crosstabHtml($query, $title, $attrs);
        }
        $prep = self::prepareTable($query, $attrs);
        $cols = $prep['cols'];
        $labels = $prep['labels'];
        $rows = $prep['rows'];
        $formats = $prep['formats'];
        $aligns = $prep['aligns'];
        $groupbys = $prep['groupbys'];
        $aggregates = $prep['aggregates'];
        $rowStyles = self::parseRowStyles($attrs);
        $headerStyle = (string) self::atr($attrs, 'headerstyle', self::atr($attrs, 'headerStyle', ''));
        $totalStyle = (string) self::atr($attrs, 'totalstyle', self::atr($attrs, 'totalStyle', ''));
        $detailTpl = (string) self::atr(
            $attrs,
            'detailtemplate',
            self::atr($attrs, 'rowtemplate', '')
        );
        if ($rows === []) {
            $msg = (string) self::atr($attrs, 'emptymessage', self::atr($attrs, 'empty', 'No data'));
            return '<p class="cf-report-empty">' . \htmlspecialchars($msg, ENT_QUOTES, 'UTF-8') . '</p>';
        }
        $theme = \strtolower((string) self::atr($attrs, 'theme', ''));
        $zebra = self::truthy(self::atr($attrs, 'zebra', $theme === 'striped'), $theme === 'striped');
        $n = \count($cols);
        $tblClass = 'cf-report' . ($theme !== '' ? ' theme-' . \preg_replace('/[^a-z0-9_-]/', '', $theme) : '');
        $out = '<table class="' . $tblClass . '" border="1" cellpadding="4" cellspacing="0" style="border-collapse:collapse;width:100%">';
        if ($title !== '') {
            $out .= '<caption style="caption-side:top;font-weight:bold;margin-bottom:8px">'
                . \htmlspecialchars($title, ENT_QUOTES, 'UTF-8') . '</caption>';
        }
        if ($detailTpl === '' || !\preg_match('/<tr\\b/i', $detailTpl)) {
            $thStyle = $headerStyle !== '' ? ' style="' . \htmlspecialchars($headerStyle, ENT_QUOTES, 'UTF-8') . '"' : '';
            $out .= '<thead><tr>';
            foreach ($cols as $c) {
                $align = self::cssAlign($aligns[$c] ?? $aligns[\strtolower($c)] ?? '');
                // merge align into style if headerStyle set
                if ($thStyle !== '' && $align !== '') {
                    $a = \strtolower(\trim((string) ($aligns[$c] ?? '')));
                    $out .= '<th style="' . \htmlspecialchars($headerStyle . ';text-align:' . $a, ENT_QUOTES, 'UTF-8') . '">'
                        . \htmlspecialchars($labels[$c] ?? (string) $c, ENT_QUOTES, 'UTF-8') . '</th>';
                } else {
                    $out .= '<th' . ($thStyle !== '' ? $thStyle : $align) . '>'
                        . \htmlspecialchars($labels[$c] ?? (string) $c, ENT_QUOTES, 'UTF-8') . '</th>';
                }
            }
            $out .= '</tr></thead>';
        }
        $out .= '<tbody>';
        $rowNum = 0;
        $out .= self::htmlGroupLevel(
            $rows,
            $groupbys,
            0,
            $cols,
            $labels,
            $formats,
            $aligns,
            $aggregates,
            $zebra,
            $detailTpl,
            $n,
            $rowNum,
            $rowStyles,
            $totalStyle,
            $attrs
        );
        $showGrand = self::truthy(self::atr($attrs, 'grandtotal', self::atr($attrs, 'showtotals', true)), true);
        if ($aggregates !== [] && $rows !== [] && $showGrand) {
            $out .= self::htmlAggregateRow(
                $rows,
                $cols,
                $formats,
                $aligns,
                $aggregates,
                'totals',
                'Total',
                $totalStyle
            );
        }
        $out .= '</tbody></table>';
        return $out;
    }

    /**
     * @param list<array<string,mixed>> $rows
     * @param list<string> $groupbys
     * @param list<string> $cols
     * @param array<string,string> $labels
     * @param array<string,string> $formats
     * @param array<string,string> $aligns
     * @param array<string,string> $aggregates
     */
    /**
     * @param list<array{when:string,css:string}> $rowStyles
     * @param array<string,mixed> $attrs
     */
    private static function htmlGroupLevel(
        array $rows,
        array $groupbys,
        int $level,
        array $cols,
        array $labels,
        array $formats,
        array $aligns,
        array $aggregates,
        bool $zebra,
        string $detailTpl,
        int $colspan,
        int &$rowNum,
        array $rowStyles = [],
        string $totalStyle = '',
        array $attrs = []
    ): string {
        if ($level >= \count($groupbys)) {
            $out = '';
            $i = 0;
            foreach ($rows as $row) {
                $rowNum++;
                $row = as_array($row);
                $row['__rownum'] = $rowNum;
                $row['rownum'] = $rowNum;
                $cls = $zebra && ($i++ % 2 === 1) ? 'zebra' : '';
                $extra = self::rowStyleFor($row, $rowStyles);
                $out .= self::htmlDataRow(
                    $row,
                    $cols,
                    $formats,
                    $aligns,
                    $cls,
                    $detailTpl,
                    $rowNum,
                    $extra
                );
            }
            return $out;
        }
        $gCol = $groupbys[$level];
        $out = '';
        $pad = (int) ($level * 12);
        $ghTpl = (string) self::atr($attrs, 'groupheader', self::atr($attrs, 'groupHeader', ''));
        $gfTpl = (string) self::atr($attrs, 'groupfooter', self::atr($attrs, 'groupFooter', ''));
        $doBreak = self::wantsGroupPageBreak($attrs) && $level === 0;
        $buckets = self::bucketBy($rows, $gCol);
        $bucketKeys = \array_keys($buckets);
        $bi = 0;
        foreach ($buckets as $gKey => $gRows) {
            $bi++;
            $sample = as_array($gRows[0] ?? []);
            $sample[$gCol] = $gKey;
            $sample[\strtolower($gCol)] = $gKey;
            $gVars = $aggregates !== [] ? self::variableMap($gRows, $aggregates) : [];
            if ($ghTpl !== '') {
                $inner = self::applyGroupTemplate($ghTpl, $sample, $gVars, $colspan);
                if (!\preg_match('/<tr\\b/i', $inner)) {
                    $out .= '<tr class="group-header group-level-' . $level . '"><td colspan="'
                        . $colspan . '" style="padding-left:' . $pad . 'px">' . $inner . '</td></tr>';
                } else {
                    $out .= $inner;
                }
            } else {
                $out .= '<tr class="group-header group-level-' . $level . '"><td colspan="' . $colspan
                    . '" style="padding-left:' . $pad . 'px"><strong>'
                    . \htmlspecialchars($labels[$gCol] ?? $gCol, ENT_QUOTES, 'UTF-8')
                    . ': ' . \htmlspecialchars((string) $gKey, ENT_QUOTES, 'UTF-8')
                    . '</strong></td></tr>';
            }
            $out .= self::htmlGroupLevel(
                $gRows,
                $groupbys,
                $level + 1,
                $cols,
                $labels,
                $formats,
                $aligns,
                $aggregates,
                $zebra,
                $detailTpl,
                $colspan,
                $rowNum,
                $rowStyles,
                $totalStyle,
                $attrs
            );
            if ($gfTpl !== '') {
                $inner = self::applyGroupTemplate($gfTpl, $sample, $gVars, $colspan);
                if (!\preg_match('/<tr\\b/i', $inner)) {
                    $out .= '<tr class="group-footer group-level-' . $level . '"'
                        . ($totalStyle !== '' ? ' style="' . \htmlspecialchars($totalStyle, ENT_QUOTES, 'UTF-8') . '"' : '')
                        . '><td colspan="' . $colspan . '">' . $inner . '</td></tr>';
                } else {
                    $out .= $inner;
                }
            } elseif ($aggregates !== []) {
                $out .= self::htmlAggregateRow(
                    $gRows,
                    $cols,
                    $formats,
                    $aligns,
                    $aggregates,
                    'group-footer group-level-' . $level,
                    'Subtotal',
                    $totalStyle
                );
            }
            if ($doBreak && $bi < \count($bucketKeys)) {
                $out .= '<tr class="cf-page-break"><td colspan="' . $colspan
                    . '" style="page-break-after:always;border:0;padding:0;height:0"></td></tr>';
            }
        }
        return $out;
    }

    /** @param array<string,mixed> $attrs */
    private static function wantsGroupPageBreak(array $attrs): bool
    {
        $raw = self::atr($attrs, 'pagebreak', self::atr($attrs, 'pageBreak', false));
        if ($raw === false || $raw === null || $raw === '') {
            return false;
        }
        if (\is_string($raw)) {
            $s = \strtolower(\trim($raw));
            return \in_array($s, ['1', 'true', 'yes', 'group', 'groupby', 'on'], true);
        }
        return self::truthy($raw, false);
    }

    /**
     * @param array<string,mixed> $row
     * @param array<string,mixed> $vars
     */
    private static function applyGroupTemplate(string $tpl, array $row, array $vars, int $colspan): string
    {
        $html = self::applyPlaceholders($tpl, [], $vars);
        foreach ($row as $k => $v) {
            if (!\is_string($k) && !\is_int($k)) {
                continue;
            }
            $key = (string) $k;
            $esc = \htmlspecialchars((string) $v, ENT_QUOTES, 'UTF-8');
            $html = \str_replace(
                ['$F{' . $key . '}', '$F{' . \strtolower($key) . '}', '{{' . $key . '}}'],
                [$esc, $esc, $esc],
                $html
            );
        }
        return \str_replace(
            ['{{colspan}}', '$F{colspan}', '#colspan#'],
            [(string) $colspan, (string) $colspan, (string) $colspan],
            $html
        );
    }

    /**
     * @param array<string,mixed> $row
     * @param list<string> $cols
     * @param array<string,string> $formats
     * @param array<string,string> $aligns
     */
    private static function htmlDataRow(
        array $row,
        array $cols,
        array $formats,
        array $aligns = [],
        string $trClass = '',
        string $detailTpl = '',
        int $rowNum = 0,
        string $extraStyle = ''
    ): string {
        $styleAttr = $extraStyle !== ''
            ? ' style="' . \htmlspecialchars($extraStyle, ENT_QUOTES, 'UTF-8') . '"'
            : '';
        if ($detailTpl !== '') {
            $html = $detailTpl;
            foreach ($row as $k => $v) {
                if (!\is_string($k) && !\is_int($k)) {
                    continue;
                }
                $key = (string) $k;
                $ck = \strtolower($key);
                $fmt = $formats[$ck] ?? $formats[$key] ?? null;
                $esc = \htmlspecialchars(
                    self::formatCell($v, $fmt),
                    ENT_QUOTES,
                    'UTF-8'
                );
                $html = \str_replace(
                    ['$F{' . $key . '}', '$F{' . $ck . '}', '{{' . $key . '}}', '{{' . $ck . '}}'],
                    [$esc, $esc, $esc, $esc],
                    $html
                );
            }
            $html = \str_replace(['$F{rownum}', '{{rownum}}'], [(string) $rowNum, (string) $rowNum], $html);
            if (!\preg_match('/<tr\\b/i', $html)) {
                $html = '<tr class="' . $trClass . '"' . $styleAttr . '><td colspan="'
                    . \max(1, \count($cols)) . '">' . $html . '</td></tr>';
            } elseif (\preg_match('/<tr\\b/i', $html)) {
                $attrs = '';
                if ($trClass !== '') {
                    $attrs .= ' class="' . $trClass . '"';
                }
                $attrs .= $styleAttr;
                $html = \preg_replace('/<tr\\b/i', '<tr' . $attrs, $html, 1) ?? $html;
            }
            return $html;
        }
        $out = '<tr' . ($trClass !== '' ? ' class="' . $trClass . '"' : '') . $styleAttr . '>';
        foreach ($cols as $c) {
            $ck = \strtolower((string) $c);
            if ($ck === '__rownum') {
                $out .= '<td' . self::cssAlign($aligns[$c] ?? $aligns[$ck] ?? 'right') . '>'
                    . (int) ($row['__rownum'] ?? $row['rownum'] ?? $rowNum) . '</td>';
                continue;
            }
            $val = $row[$ck] ?? $row[$c] ?? '';
            $out .= '<td' . self::cssAlign($aligns[$c] ?? $aligns[$ck] ?? '') . '>' . \htmlspecialchars(
                self::formatCell($val, $formats[$ck] ?? $formats[$c] ?? null),
                ENT_QUOTES,
                'UTF-8'
            ) . '</td>';
        }
        return $out . '</tr>';
    }

    private static function cssAlign(string $align): string
    {
        $a = \strtolower(\trim($align));
        if (!\in_array($a, ['left', 'right', 'center', 'justify'], true)) {
            return '';
        }
        return ' style="text-align:' . $a . '"';
    }

    /**
     * @param list<array<string,mixed>> $rows
     * @param list<string> $cols
     * @param array<string,string> $formats
     * @param array<string,string> $aligns
     * @param array<string,string> $aggregates col => op
     */
    private static function htmlAggregateRow(
        array $rows,
        array $cols,
        array $formats,
        array $aligns,
        array $aggregates,
        string $class,
        string $label,
        string $totalStyle = ''
    ): string {
        $vals = self::computeAggregates($rows, $aggregates);
        $styleAttr = $totalStyle !== ''
            ? ' style="' . \htmlspecialchars($totalStyle, ENT_QUOTES, 'UTF-8') . '"'
            : '';
        $out = '<tr class="' . $class . '"' . $styleAttr . '>';
        $first = true;
        foreach ($cols as $c) {
            $ck = \strtolower((string) $c);
            if ($first) {
                $cell = $label;
                $first = false;
            } elseif (isset($aggregates[$ck]) || isset($aggregates[$c])) {
                $op = $aggregates[$ck] ?? $aggregates[$c];
                $raw = $vals[$ck] ?? $vals[$c] ?? '';
                $cell = self::formatCell($raw, $formats[$ck] ?? $formats[$c] ?? null);
                if ($op === 'count' || $op === 'count_distinct') {
                    $cell = (string) $raw;
                }
            } else {
                $cell = '';
            }
            $out .= '<td' . self::cssAlign($aligns[$c] ?? $aligns[$ck] ?? '') . '><strong>'
                . \htmlspecialchars($cell, ENT_QUOTES, 'UTF-8') . '</strong></td>';
        }
        return $out . '</tr>';
    }

    /**
     * @param mixed $query
     * @return array{0: list<string>, 1: list<array<string,mixed>>}
     */
    private static function normalizeQuery($query): array
    {
        if ($query === null || $query === '') {
            return [[], []];
        }
        if (\is_string($query)) {
            // unresolved variable name — empty
            return [[], []];
        }
        if (\function_exists(__NAMESPACE__ . '\\is_query') && is_query($query)) {
            $cols = [];
            foreach (($query['columns'] ?? []) as $c) {
                $cols[] = (string) $c;
            }
            $rows = [];
            foreach (query_data_get($query) as $row) {
                $rows[] = as_array($row);
            }
            return [$cols, $rows];
        }
        $data = as_array($query);
        if ($data === []) {
            return [[], []];
        }
        // column-oriented CF query-like struct
        if (isset($data['columns']) && isset($data['data'])) {
            $cols = \array_map('strval', \array_values(as_array($data['columns'])));
            $rows = [];
            foreach (as_array($data['data']) as $row) {
                $rows[] = as_array($row);
            }
            return [$cols, $rows];
        }
        if (!\array_is_list($data)) {
            // single row struct
            $cols = \array_map('strval', \array_keys($data));
            return [$cols, [$data]];
        }
        $first = as_array($data[0] ?? []);
        if ($first === []) {
            return [[], []];
        }
        if (\array_is_list($first)) {
            // matrix: invent col1..n; optional header row via attrs not available — use C1..
            $n = \count($first);
            $cols = [];
            for ($i = 1; $i <= $n; $i++) {
                $cols[] = 'c' . $i;
            }
            $rows = [];
            foreach ($data as $row) {
                $r = [];
                foreach (\array_values(as_array($row)) as $i => $v) {
                    $r[$cols[$i] ?? ('c' . ($i + 1))] = $v;
                }
                $rows[] = $r;
            }
            return [$cols, $rows];
        }
        $cols = \array_map('strval', \array_keys($first));
        $rows = [];
        foreach ($data as $row) {
            $rows[] = as_array($row);
        }
        return [$cols, $rows];
    }

    /** @param array<string,mixed> $attrs */
    private static function wrapDocument(string $body, string $title, array $attrs): string
    {
        $t = \htmlspecialchars($title, ENT_QUOTES, 'UTF-8');
        $css = self::resolveStyleCss($attrs);
        $theme = \strtolower((string) self::atr($attrs, 'theme', ''));
        $base = 'body{font-family:Helvetica,Arial,sans-serif;font-size:12px;color:#222}'
            . 'table.cf-report th{background:#eee;text-align:left}'
            . 'table.cf-report tr.zebra td{background:#f7f7f7}'
            . 'table.cf-report tr.group-header td{background:#e8eef5}'
            . 'table.cf-report tr.group-footer td,table.cf-report tr.totals td{background:#f0f0f0}'
            . '.cf-report-chart{margin:16px 0;text-align:center}'
            . '.cf-report-chart svg{max-width:100%;height:auto}'
            . 'tr.cf-page-break td{page-break-after:always;border:0;padding:0;height:0;line-height:0}'
            . self::themeCss($theme);
        $extra = $css !== '' ? $base . $css : $base;
        $chrome = self::pageChromeHtml($attrs);
        return '<!DOCTYPE html><html><head><meta charset="utf-8"><title>' . $t
            . '</title><style>' . $extra . '</style></head><body>'
            . $chrome['header'] . $body . $chrome['footer'] . $chrome['script']
            . '</body></html>';
    }

    /** Inline CSS or contents of a .css file path. */
    private static function resolveStyleCss(array $attrs): string
    {
        $css = (string) self::atr($attrs, 'style', self::atr($attrs, 'css', ''));
        if ($css === '') {
            return '';
        }
        // Path-like: ends with .css, or exists as a file, and doesn't look like a rule block
        $looksLikePath = (bool) \preg_match('/\\.css$/i', $css)
            || (!\str_contains($css, '{') && !\str_contains($css, ':') && \strlen($css) < 512);
        if ($looksLikePath) {
            $path = self::resolveReadablePath($css);
            if ($path !== null) {
                return (string) \file_get_contents($path);
            }
        }
        return $css;
    }

    /**
     * PDF/HTML page header/footer + Dompdf page-number script.
     *
     * @return array{header:string,footer:string,script:string}
     */
    private static function pageChromeHtml(array $attrs): array
    {
        $header = '';
        $footer = '';
        $script = '';
        $ph = (string) self::atr(
            $attrs,
            'pageheaderhtml',
            self::atr($attrs, 'pdfheader', '')
        );
        // bands.pageHeader already mapped to header=; this is repeating PDF chrome
        $pf = (string) self::atr(
            $attrs,
            'pagefooterhtml',
            self::atr($attrs, 'pdffooter', '')
        );
        if ($ph !== '') {
            $header = '<div class="cf-report-page-header" style="margin-bottom:8px">' . $ph . '</div>';
        }
        if ($pf !== '') {
            $footer = '<div class="cf-report-page-footer" style="margin-top:8px">' . $pf . '</div>';
        }
        $showPn = self::truthy(
            self::atr($attrs, 'pagenumbers', self::atr($attrs, 'showpagenumbers', false)),
            false
        );
        if ($showPn) {
            $fmt = (string) self::atr(
                $attrs,
                'pagenumberformat',
                self::atr($attrs, 'pageNumberFormat', 'Page {PAGE_NUM} of {PAGE_COUNT}')
            );
            $fmtJs = \addcslashes($fmt, "\\'");
            // Dompdf canvas page_text — ignored by browsers
            $script = '<script type="text/php">'
                . 'if (isset($pdf) && isset($fontMetrics)) {'
                . '$font = $fontMetrics->get_font("Helvetica");'
                . '$size = 9;'
                . '$text = \'' . $fmtJs . '\';'
                . '$w = $pdf->get_width(); $h = $pdf->get_height();'
                . '$pdf->page_text($w/2 - 40, $h - 28, $text, $font, $size);'
                . '}'
                . '</script>';
        }
        return ['header' => $header, 'footer' => $footer, 'script' => $script];
    }

    private static function themeCss(string $theme): string
    {
        return match ($theme) {
            'striped' => 'table.theme-striped tr:nth-child(even) td{background:#f7f7f7}'
                . 'table.theme-striped th{background:#dfe6ee}',
            'compact' => 'table.theme-compact td,table.theme-compact th{padding:2px 6px;font-size:11px}',
            'corporate' => 'table.theme-corporate th{background:#1f4e79;color:#fff}'
                . 'table.theme-corporate tr.group-header td{background:#d6e3f0}'
                . 'table.theme-corporate tr.totals td,table.theme-corporate tr.group-footer td{background:#eef3f8}',
            'dark' => 'body{background:#1a1a1a;color:#e8e8e8}'
                . 'table.theme-dark{border-color:#444}'
                . 'table.theme-dark th{background:#333;color:#f0f0f0}'
                . 'table.theme-dark td{border-color:#444;color:#e8e8e8}'
                . 'table.theme-dark tr.zebra td{background:#252525}'
                . 'table.theme-dark tr.group-header td{background:#2a3340}'
                . 'table.theme-dark tr.group-footer td,table.theme-dark tr.totals td{background:#2c2c2c}',
            default => '',
        };
    }

    /** @param array<string,mixed> $attrs */
    private static function deliverHtml(string $html, array $attrs)
    {
        $file = (string) self::atr($attrs, 'filename', self::atr($attrs, 'destination', ''));
        if ($file !== '') {
            self::writeFile($file, $html, $attrs);
            return true;
        }
        return $html;
    }

    /** @param array<string,mixed> $attrs */
    private static function deliverPdf(string $html, array $attrs)
    {
        if (!\class_exists(__NAMESPACE__ . '\\Pdf', false)) {
            throw new ExpressionException('cfreport: Pdf runtime group not loaded');
        }
        return Pdf::writeHtml($html, $attrs);
    }

    /**
     * RTF / DOCX via PHPWord (HTML → Word). Adobe cfreport often used format="RTF".
     *
     * @param array<string,mixed> $attrs
     * @return string|true
     */
    private static function deliverWord(string $html, string $format, array $attrs)
    {
        self::requirePhpWord();
        $phpWord = new \PhpOffice\PhpWord\PhpWord();
        $phpWord->getSettings()->setThemeFontLang(new \PhpOffice\PhpWord\Style\Language('en-US'));
        $section = $phpWord->addSection();
        // Prefer body fragment — full HTML docs confuse the HTML importer
        $fragment = $html;
        if (\preg_match('/<body\\b[^>]*>(.*)<\\/body>/is', $html, $m)) {
            $fragment = $m[1];
        }
        try {
            \PhpOffice\PhpWord\Shared\Html::addHtml($section, $fragment, false, false);
        } catch (\Throwable $e) {
            // Fallback: plain text strip if HTML importer chokes
            $section->addText(
                \html_entity_decode(\strip_tags($fragment), ENT_QUOTES | ENT_HTML5, 'UTF-8'),
                ['name' => 'Arial', 'size' => 11]
            );
        }

        $writerName = $format === 'rtf' ? 'RTF' : 'Word2007';
        $ext = $format === 'rtf' ? '.rtf' : '.docx';
        $file = (string) self::atr($attrs, 'filename', self::atr($attrs, 'destination', ''));
        $tmp = null;
        if ($file === '') {
            $tmp = \sys_get_temp_dir() . '/cf_report_' . \bin2hex(\random_bytes(4)) . $ext;
            $file = $tmp;
        } else {
            if (!\preg_match('/\\.(rtf|docx)$/i', $file)) {
                $file .= $ext;
            }
            $overwrite = self::truthy(self::atr($attrs, 'overwrite', true), true);
            if (\is_file($file) && !$overwrite) {
                throw new ExpressionException('cfreport: file exists (overwrite=false): ' . $file);
            }
        }
        $dir = \dirname($file);
        if ($dir !== '' && $dir !== '.' && !\is_dir($dir)) {
            \mkdir($dir, 0775, true);
        }
        $writer = \PhpOffice\PhpWord\IOFactory::createWriter($phpWord, $writerName);
        $writer->save($file);
        if ($tmp !== null) {
            $bin = (string) \file_get_contents($tmp);
            @\unlink($tmp);
            return $bin;
        }
        return true;
    }

    private static function requirePhpWord(): void
    {
        if (\class_exists(\PhpOffice\PhpWord\PhpWord::class, true)) {
            return;
        }
        throw new ExpressionException(
            'cfreport format=rtf|docx requires phpoffice/phpword '
            . '(enable "word" in composer.libs.json and run composer install)'
        );
    }

    /**
     * @param mixed $query
     * @param array<string,mixed> $attrs
     */
    private static function deliverExcel($query, string $title, array $attrs)
    {
        if (!\class_exists(__NAMESPACE__ . '\\Spreadsheet', false)) {
            throw new ExpressionException('cfreport: Spreadsheet runtime group not loaded');
        }
        if (self::truthy(self::atr($attrs, 'crosstab', self::atr($attrs, 'pivot', false)), false)) {
            return self::deliverExcelCrosstab($query, $title, $attrs);
        }
        $prep = self::prepareTable($query, $attrs);
        $cols = $prep['cols'];
        $labels = $prep['labels'];
        $rows = $prep['rows'];
        $formats = $prep['formats'];
        $groupbys = $prep['groupbys'];
        $aggregates = $prep['aggregates'];
        $ss = Spreadsheet::createNew($title !== '' ? $title : 'Report', true);
        $r = 1;
        $dataStart = 2;
        $dataEnd = 1;
        if ($cols !== []) {
            $header = [];
            foreach ($cols as $c) {
                $header[] = $labels[$c] ?? (string) $c;
            }
            Spreadsheet::addRows($ss, [$header], $r, 1, false);
            Spreadsheet::formatRow($ss, ['bold' => true, 'bgcolor' => 'grey_25_percent'], $r);
            $r++;
            $dataStart = $r;
            $rowNum = 0;
            $writeRows = static function (array $chunk) use ($ss, $cols, $formats, &$r, &$rowNum): void {
                if ($chunk === []) {
                    return;
                }
                $matrix = [];
                foreach ($chunk as $row) {
                    $row = as_array($row);
                    $rowNum++;
                    $line = [];
                    foreach ($cols as $c) {
                        $ck = \strtolower((string) $c);
                        if ($ck === '__rownum') {
                            $line[] = $rowNum;
                            continue;
                        }
                        $line[] = self::formatCell(
                            $row[$ck] ?? $row[$c] ?? '',
                            $formats[$ck] ?? $formats[$c] ?? null
                        );
                    }
                    $matrix[] = $line;
                }
                Spreadsheet::addRows($ss, $matrix, $r, 1, false);
                $r += \count($matrix);
            };
            self::excelGroupLevel(
                $ss,
                $rows,
                $groupbys,
                0,
                $cols,
                $labels,
                $formats,
                $aggregates,
                $writeRows,
                $r
            );
            $dataEnd = $r - 1;
            $showGrand = self::truthy(self::atr($attrs, 'grandtotal', self::atr($attrs, 'showtotals', true)), true);
            if ($aggregates !== [] && $showGrand) {
                $r = self::excelAggregateRow($ss, $r, $cols, $formats, $aggregates, $rows, 'Total');
            }
        }
        $attrs['__chart_query'] = $query;
        self::excelAttachChart($ss, $attrs, $cols, $dataStart, $dataEnd);
        $file = (string) self::atr($attrs, 'filename', self::atr($attrs, 'destination', ''));
        if ($file === '') {
            $file = \sys_get_temp_dir() . '/cf_report_' . \bin2hex(\random_bytes(4)) . '.xlsx';
            Spreadsheet::writeFile($ss, $file, true);
            $bin = (string) \file_get_contents($file);
            @\unlink($file);
            return $bin;
        }
        if (!\preg_match('/\\.xlsx?$/i', $file)) {
            $file .= '.xlsx';
        }
        $overwrite = self::truthy(self::atr($attrs, 'overwrite', true), true);
        Spreadsheet::writeFile($ss, $file, $overwrite);
        return true;
    }

    /**
     * @param list<array<string,mixed>> $rows
     * @param list<string> $groupbys
     * @param list<string> $cols
     * @param array<string,string> $labels
     * @param array<string,string> $formats
     * @param array<string,string> $aggregates
     * @param callable(list<array<string,mixed>>):void $writeRows
     */
    private static function excelGroupLevel(
        $ss,
        array $rows,
        array $groupbys,
        int $level,
        array $cols,
        array $labels,
        array $formats,
        array $aggregates,
        callable $writeRows,
        int &$r
    ): void {
        if ($level >= \count($groupbys)) {
            $writeRows($rows);
            return;
        }
        foreach (self::bucketBy($rows, $groupbys[$level]) as $gKey => $gRows) {
            $gCol = $groupbys[$level];
            Spreadsheet::addRows(
                $ss,
                [[($labels[$gCol] ?? $gCol) . ': ' . $gKey]],
                $r,
                1,
                false
            );
            Spreadsheet::formatRow($ss, ['bold' => true, 'bgcolor' => 'light_blue'], $r);
            $r++;
            self::excelGroupLevel(
                $ss,
                $gRows,
                $groupbys,
                $level + 1,
                $cols,
                $labels,
                $formats,
                $aggregates,
                $writeRows,
                $r
            );
            if ($aggregates !== []) {
                $r = self::excelAggregateRow($ss, $r, $cols, $formats, $aggregates, $gRows, 'Subtotal');
            }
        }
    }

    /**
     * @param list<string> $cols
     * @param array<string,string> $formats
     * @param array<string,string> $aggregates
     * @param list<array<string,mixed>> $rows
     */
    private static function excelAggregateRow(
        $ss,
        int $rowNum,
        array $cols,
        array $formats,
        array $aggregates,
        array $rows,
        string $label
    ): int {
        $vals = self::computeAggregates($rows, $aggregates);
        $line = [];
        $first = true;
        foreach ($cols as $c) {
            $ck = \strtolower((string) $c);
            if ($first) {
                $line[] = $label;
                $first = false;
            } elseif (isset($aggregates[$ck]) || isset($aggregates[$c])) {
                $raw = $vals[$ck] ?? $vals[$c] ?? '';
                $line[] = self::formatCell($raw, $formats[$ck] ?? $formats[$c] ?? null);
            } else {
                $line[] = '';
            }
        }
        Spreadsheet::addRows($ss, [$line], $rowNum, 1, false);
        Spreadsheet::formatRow($ss, ['bold' => true, 'bgcolor' => 'grey_25_percent'], $rowNum);
        return $rowNum + 1;
    }

    /**
     * @param mixed $query
     * @param array<string,mixed> $attrs
     */
    private static function deliverCsv($query, array $attrs)
    {
        $prep = self::prepareTable($query, $attrs);
        $cols = $prep['cols'];
        $labels = $prep['labels'];
        $rows = $prep['rows'];
        $formats = $prep['formats'];
        $fh = \fopen('php://temp', 'r+');
        if ($fh === false) {
            throw new ExpressionException('cfreport: unable to buffer CSV');
        }
        if ($cols !== []) {
            $header = [];
            foreach ($cols as $c) {
                $header[] = $labels[$c] ?? (string) $c;
            }
            \fputcsv($fh, $header, ',', '"', '\\');
        }
        foreach ($rows as $row) {
            $line = [];
            foreach ($cols as $c) {
                $ck = \strtolower((string) $c);
                $line[] = self::formatCell(
                    $row[$ck] ?? $row[$c] ?? '',
                    $formats[$ck] ?? $formats[$c] ?? null
                );
            }
            \fputcsv($fh, $line, ',', '"', '\\');
        }
        \rewind($fh);
        $csv = \stream_get_contents($fh) ?: '';
        \fclose($fh);

        $file = (string) self::atr($attrs, 'filename', self::atr($attrs, 'destination', ''));
        if ($file !== '') {
            self::writeFile($file, $csv, $attrs);
            return true;
        }
        return $csv;
    }

    /**
     * Project / sort / label / format metadata for a query table.
     *
     * @param mixed $query
     * @param array<string,mixed> $attrs
     * @return array{
     *   cols: list<string>,
     *   labels: array<string,string>,
     *   rows: list<array<string,mixed>>,
     *   formats: array<string,string>,
     *   aligns: array<string,string>,
     *   groupbys: list<string>,
     *   aggregates: array<string,string>
     * }
     */
    private static function prepareTable($query, array $attrs): array
    {
        [$cols, $rows] = self::normalizeQuery($query);
        [$cols, $rows] = self::applyCalculatedColumns($attrs, $cols, $rows);
        $rows = self::applyRowFilter($attrs, $rows);
        $want = self::parseNameList(self::atr($attrs, 'columns', self::atr($attrs, 'columnlist', '')));
        if ($want !== []) {
            $resolved = [];
            foreach ($want as $w) {
                $hit = self::matchCol($cols, $w);
                if ($hit !== null) {
                    $resolved[] = $hit;
                }
            }
            if ($resolved !== []) {
                $cols = $resolved;
            }
        }
        $groupbyList = self::parseNameList(self::atr($attrs, 'groupby', self::atr($attrs, 'group', '')));
        $groupbys = [];
        if ($groupbyList !== []) {
            [$allCols] = self::normalizeQuery($query);
            $allCols = \array_values(\array_unique([...$allCols, ...$cols]));
            foreach ($groupbyList as $g) {
                $groupbys[] = self::matchCol($allCols, $g) ?? self::matchCol($cols, $g) ?? $g;
            }
        }
        if (self::truthy(self::atr($attrs, 'hidegroupcolumns', self::atr($attrs, 'hideGroupColumns', false)), false)
            && $groupbys !== []) {
            $hide = [];
            foreach ($groupbys as $g) {
                $hide[\strtolower($g)] = true;
            }
            $cols = \array_values(\array_filter(
                $cols,
                static fn ($c) => !isset($hide[\strtolower((string) $c)])
            ));
        }
        if (self::truthy(self::atr($attrs, 'rownumbers', self::atr($attrs, 'rownumber', false)), false)) {
            \array_unshift($cols, '__rownum');
        }
        $labels = self::parseLabels($attrs, $cols);
        if (isset($labels['__rownum']) && ($labels['__rownum'] === '__rownum' || $labels['__rownum'] === '')) {
            $labels['__rownum'] = '#';
        }
        $formats = self::parseFormats($attrs);
        $aligns = self::parseAligns($attrs, $cols);
        $aggregates = self::parseAggregates($attrs, $cols);
        $rows = self::sortRows($rows, self::atr($attrs, 'sortby', self::atr($attrs, 'orderby', '')), $cols);
        $max = self::atr($attrs, 'maxrows', self::atr($attrs, 'maxRows', null));
        if ($max !== null && $max !== '' && (int) $max > 0) {
            $rows = \array_slice($rows, 0, (int) $max);
        }
        [$cols, $labels, $aligns, $formats, $rows] = self::applyPercentOfTotal(
            $attrs,
            $cols,
            $labels,
            $aligns,
            $formats,
            $rows
        );
        [$cols, $labels, $aligns, $formats, $rows] = self::applyRunningTotals(
            $attrs,
            $cols,
            $labels,
            $aligns,
            $formats,
            $rows
        );
        return [
            'cols' => $cols,
            'labels' => $labels,
            'rows' => $rows,
            'formats' => $formats,
            'aligns' => $aligns,
            'groupbys' => $groupbys,
            'aggregates' => $aggregates,
        ];
    }

    /**
     * @param mixed $query
     * @param array<string,mixed> $attrs
     */
    private static function deliverXml($query, string $title, array $attrs)
    {
        $prep = self::prepareTable($query, $attrs);
        $cols = $prep['cols'];
        $labels = $prep['labels'];
        $rows = $prep['rows'];
        $formats = $prep['formats'];
        $root = (string) self::atr($attrs, 'xmlroot', 'report');
        $rowTag = (string) self::atr($attrs, 'xmlrow', 'row');
        $root = self::xmlTagName($root, 'report');
        $rowTag = self::xmlTagName($rowTag, 'row');
        $xml = '<?xml version="1.0" encoding="UTF-8"?>' . "\n";
        $xml .= '<' . $root
            . ($title !== '' ? ' title="' . \htmlspecialchars($title, ENT_QUOTES | ENT_XML1, 'UTF-8') . '"' : '')
            . ">\n";
        foreach ($rows as $row) {
            $row = as_array($row);
            $xml .= '  <' . $rowTag . ">\n";
            foreach ($cols as $c) {
                $ck = \strtolower((string) $c);
                if ($ck === '__rownum') {
                    continue;
                }
                $tag = self::xmlTagName((string) $c, 'col');
                $raw = $row[$ck] ?? $row[$c] ?? '';
                $val = self::formatCell($raw, $formats[$ck] ?? $formats[$c] ?? null);
                $xml .= '    <' . $tag . '>'
                    . \htmlspecialchars($val, ENT_QUOTES | ENT_XML1, 'UTF-8')
                    . '</' . $tag . ">\n";
            }
            $xml .= '  </' . $rowTag . ">\n";
        }
        $xml .= '</' . $root . ">\n";
        $file = (string) self::atr($attrs, 'filename', self::atr($attrs, 'destination', ''));
        if ($file !== '') {
            if (!\preg_match('/\\.xml$/i', $file)) {
                $file .= '.xml';
            }
            self::writeFile($file, $xml, $attrs);
            return true;
        }
        return $xml;
    }

    /**
     * @param list<string> $cols
     * @param list<array<string,mixed>> $rows
     * @return array{0:list<string>,1:list<array<string,mixed>>}
     */
    private static function applyCalculatedColumns(array $attrs, array $cols, array $rows): array
    {
        $calcs = self::parseCalcMap($attrs);
        if ($calcs === [] || $rows === []) {
            return [$cols, $rows];
        }
        foreach ($calcs as $name => $expr) {
            if (self::matchCol($cols, $name) === null) {
                $cols[] = $name;
            }
        }
        foreach ($rows as &$row) {
            $row = as_array($row);
            foreach ($calcs as $name => $expr) {
                $val = self::evalCalcExpr($expr, $row);
                $row[$name] = $val;
                $row[\strtolower($name)] = $val;
            }
        }
        unset($row);
        return [$cols, $rows];
    }

    /** @return array<string,string> name => expr */
    private static function parseCalcMap(array $attrs): array
    {
        $out = [];
        $field = as_array(self::atr($attrs, '__field_calcs', []));
        foreach ($field as $k => $v) {
            $out[(string) $k] = (string) $v;
        }
        $raw = self::atr($attrs, 'calc', self::atr($attrs, 'calcs', self::atr($attrs, 'calculated', null)));
        if ($raw === null || $raw === '' || $raw === false) {
            return $out;
        }
        if (\is_array($raw) || $raw instanceof \ArrayObject) {
            foreach (as_array($raw) as $k => $v) {
                if (\is_int($k) && \is_string($v) && \str_contains($v, '=')) {
                    [$n, $e] = \explode('=', $v, 2);
                    $out[\trim($n)] = \trim($e);
                } else {
                    $out[(string) $k] = (string) $v;
                }
            }
            return $out;
        }
        foreach (\preg_split('/\s*,\s*/', (string) $raw) ?: [] as $part) {
            if (\str_contains($part, '=')) {
                [$n, $e] = \explode('=', $part, 2);
                $n = \trim($n);
                if ($n !== '') {
                    $out[$n] = \trim($e);
                }
            }
        }
        return $out;
    }

    private static function xmlTagName(string $name, string $fallback): string
    {
        $tag = \preg_replace('/[^A-Za-z0-9_.-]/', '_', $name) ?: $fallback;
        if ($tag === '' || \preg_match('/^[0-9]/', $tag)) {
            $tag = ($fallback === 'col' ? 'c_' : $fallback . '_') . $tag;
        }
        return $tag !== '' ? $tag : $fallback;
    }

    /** @param array<string,mixed> $row */
    private static function evalCalcExpr(string $expr, array $row): int|float|string
    {
        $expr = \trim($expr);
        if ($expr === '') {
            return '';
        }
        $names = [];
        foreach ($row as $k => $_) {
            if (\is_string($k) && \preg_match('/^[A-Za-z_][\\w.]*$/', $k)) {
                $names[] = $k;
            }
        }
        \usort($names, static fn ($a, $b) => \strlen($b) <=> \strlen($a));
        $replaced = $expr;
        foreach ($names as $name) {
            $ck = \strtolower($name);
            $val = $row[$ck] ?? $row[$name] ?? 0;
            $num = \is_numeric($val) ? (0 + $val) : 0;
            // Parenthesize negatives so a-b stays valid when a is replaced with -3
            $lit = $num < 0 ? '(' . $num . ')' : (string) $num;
            $replaced = \preg_replace(
                '/\\b' . \preg_quote($name, '/') . '\\b/i',
                $lit,
                $replaced
            ) ?? $replaced;
        }
        if (!\preg_match('/^[0-9.\\s+\\-*\\/()]+$/', $replaced)) {
            return '';
        }
        try {
            return self::evalArithmetic($replaced);
        } catch (\Throwable $e) {
            return '';
        }
    }

    /** Evaluate + - * / and parentheses over a numeric expression string. */
    private static function evalArithmetic(string $expr): int|float
    {
        $tokens = [];
        $len = \strlen($expr);
        for ($i = 0; $i < $len; $i++) {
            $ch = $expr[$i];
            if (\ctype_space($ch)) {
                continue;
            }
            if (\ctype_digit($ch) || $ch === '.') {
                $j = $i;
                while ($j < $len && (\ctype_digit($expr[$j]) || $expr[$j] === '.')) {
                    $j++;
                }
                $tokens[] = 0 + \substr($expr, $i, $j - $i);
                $i = $j - 1;
                continue;
            }
            if (\in_array($ch, ['+', '-', '*', '/', '(', ')'], true)) {
                $tokens[] = $ch;
                continue;
            }
            throw new \RuntimeException('bad token');
        }
        $pos = 0;
        $parseFactor = null;
        $parseTerm = null;
        $parseExpr = null;
        $parseFactor = static function () use (&$tokens, &$pos, &$parseExpr, &$parseFactor): float {
            if (!isset($tokens[$pos])) {
                throw new \RuntimeException('eof');
            }
            $t = $tokens[$pos];
            if ($t === '+') {
                $pos++;
                return $parseFactor();
            }
            if ($t === '-') {
                $pos++;
                return -$parseFactor();
            }
            if ($t === '(') {
                $pos++;
                $v = $parseExpr();
                if (($tokens[$pos] ?? null) !== ')') {
                    throw new \RuntimeException('paren');
                }
                $pos++;
                return $v;
            }
            if (\is_int($t) || \is_float($t)) {
                $pos++;
                return (float) $t;
            }
            throw new \RuntimeException('factor');
        };
        $parseTerm = static function () use (&$tokens, &$pos, &$parseFactor): float {
            $v = $parseFactor();
            while (isset($tokens[$pos]) && ($tokens[$pos] === '*' || $tokens[$pos] === '/')) {
                $op = $tokens[$pos++];
                $r = $parseFactor();
                $v = $op === '*' ? $v * $r : ($r == 0.0 ? NAN : $v / $r);
            }
            return $v;
        };
        $parseExpr = static function () use (&$tokens, &$pos, &$parseTerm): float {
            $v = $parseTerm();
            while (isset($tokens[$pos]) && ($tokens[$pos] === '+' || $tokens[$pos] === '-')) {
                $op = $tokens[$pos++];
                $r = $parseTerm();
                $v = $op === '+' ? $v + $r : $v - $r;
            }
            return $v;
        };
        $result = $parseExpr();
        if ($pos !== \count($tokens)) {
            throw new \RuntimeException('trailing');
        }
        if (\is_nan($result) || \is_infinite($result)) {
            return 0.0;
        }
        return $result == (int) $result ? (int) $result : $result;
    }

    /**
     * @param list<array<string,mixed>> $rows
     * @return list<array<string,mixed>>
     */
    private static function applyRowFilter(array $attrs, array $rows): array
    {
        $raw = self::atr($attrs, 'filter', self::atr($attrs, 'where', null));
        if ($raw === null || $raw === '' || $raw === false || $rows === []) {
            return $rows;
        }
        $rules = [];
        if (\is_array($raw) || $raw instanceof \ArrayObject) {
            foreach (as_array($raw) as $item) {
                $s = \trim((string) $item);
                if ($s !== '') {
                    $rules[] = $s;
                }
            }
        } else {
            $s = (string) $raw;
            $parts = \preg_split('/\s*\|\s*|\s+and\s+/i', $s) ?: [$s];
            foreach ($parts as $p) {
                $p = \trim($p);
                if ($p !== '') {
                    $rules[] = $p;
                }
            }
        }
        if ($rules === []) {
            return $rows;
        }
        $out = [];
        foreach ($rows as $row) {
            $row = as_array($row);
            $ok = true;
            foreach ($rules as $rule) {
                if (!self::evalRowCondition($row, $rule)) {
                    $ok = false;
                    break;
                }
            }
            if ($ok) {
                $out[] = $row;
            }
        }
        return $out;
    }

    /**
     * @param list<string> $cols
     * @param array<string,string> $labels
     * @param array<string,string> $aligns
     * @param array<string,string> $formats
     * @param list<array<string,mixed>> $rows
     * @return array{0:list<string>,1:array<string,string>,2:array<string,string>,3:array<string,string>,4:list<array<string,mixed>>}
     */
    private static function applyPercentOfTotal(
        array $attrs,
        array $cols,
        array $labels,
        array $aligns,
        array $formats,
        array $rows
    ): array {
        $want = self::parseNameList(
            self::atr($attrs, 'percentof', self::atr($attrs, 'percent', self::atr($attrs, 'pctof', '')))
        );
        if ($want === [] || $rows === []) {
            return [$cols, $labels, $aligns, $formats, $rows];
        }
        foreach ($want as $src) {
            $hit = self::matchCol($cols, $src) ?? $src;
            $ck = \strtolower($hit);
            $total = 0.0;
            foreach ($rows as $row) {
                $row = as_array($row);
                $v = $row[$ck] ?? $row[$hit] ?? 0;
                if (\is_numeric($v)) {
                    $total += 0 + $v;
                }
            }
            $newCol = 'pct_' . \preg_replace('/[^a-z0-9_]+/i', '_', $ck);
            if (self::matchCol($cols, $newCol) !== null) {
                continue;
            }
            foreach ($rows as &$row) {
                $row = as_array($row);
                $v = $row[$ck] ?? $row[$hit] ?? 0;
                $pct = ($total == 0.0 || !\is_numeric($v)) ? 0.0 : ((0 + $v) / $total) * 100.0;
                $row[$newCol] = $pct;
                $row[\strtolower($newCol)] = $pct;
            }
            unset($row);
            $cols[] = $newCol;
            $labels[$newCol] = ($labels[$hit] ?? $hit) . ' %';
            $aligns[$newCol] = 'right';
            $aligns[\strtolower($newCol)] = 'right';
            $formats[$newCol] = $formats[\strtolower($newCol)] ?? '0.00';
        }
        return [$cols, $labels, $aligns, $formats, $rows];
    }

    /**
     * @param list<string> $cols
     * @param array<string,string> $labels
     * @param array<string,string> $aligns
     * @param array<string,string> $formats
     * @param list<array<string,mixed>> $rows
     * @return array{0:list<string>,1:array<string,string>,2:array<string,string>,3:array<string,string>,4:list<array<string,mixed>>}
     */
    private static function applyRunningTotals(
        array $attrs,
        array $cols,
        array $labels,
        array $aligns,
        array $formats,
        array $rows
    ): array {
        $want = self::parseNameList(
            self::atr($attrs, 'runningtotals', self::atr($attrs, 'runningtotal', ''))
        );
        if ($want === [] || $rows === []) {
            return [$cols, $labels, $aligns, $formats, $rows];
        }
        $sampleKeys = $cols;
        if (isset($rows[0])) {
            foreach (\array_keys(as_array($rows[0])) as $k) {
                if (\is_string($k) || \is_int($k)) {
                    $sampleKeys[] = (string) $k;
                }
            }
        }
        foreach ($want as $src) {
            $hit = self::matchCol($cols, $src) ?? self::matchCol($sampleKeys, $src) ?? $src;
            $ck = \strtolower($hit);
            $newCol = 'rt_' . \preg_replace('/[^a-z0-9_]+/i', '_', $ck);
            if (self::matchCol($cols, $newCol) !== null) {
                continue;
            }
            $run = 0.0;
            foreach ($rows as &$row) {
                $row = as_array($row);
                $v = $row[$ck] ?? $row[$hit] ?? 0;
                if (\is_numeric($v)) {
                    $run += 0 + $v;
                }
                $row[$newCol] = $run;
                $row[\strtolower($newCol)] = $run;
            }
            unset($row);
            $cols[] = $newCol;
            $labels[$newCol] = 'Running ' . ($labels[$hit] ?? $hit);
            $aligns[$newCol] = $aligns[$hit] ?? $aligns[$ck] ?? 'right';
            $aligns[\strtolower($newCol)] = $aligns[$newCol];
            if (isset($formats[$ck]) || isset($formats[$hit])) {
                $formats[$newCol] = $formats[$ck] ?? $formats[$hit];
                $formats[\strtolower($newCol)] = $formats[$newCol];
            }
        }
        return [$cols, $labels, $aligns, $formats, $rows];
    }

    /**
     * @param list<string> $cols
     * @return array<string,string>
     */
    private static function parseAligns(array $attrs, array $cols): array
    {
        $raw = self::atr($attrs, 'aligns', self::atr($attrs, 'align', null));
        $out = [];
        if ($raw === null || $raw === '') {
            return $out;
        }
        $map = as_array($raw);
        if (\is_string($raw)) {
            $map = [];
            foreach (\preg_split('/\s*,\s*/', $raw) ?: [] as $part) {
                if (\str_contains($part, '=')) {
                    [$k, $v] = \explode('=', $part, 2);
                    $map[\trim($k)] = \trim($v);
                }
            }
        }
        foreach ($map as $k => $v) {
            $hit = self::matchCol($cols, (string) $k) ?? (string) $k;
            $out[$hit] = (string) $v;
            $out[\strtolower($hit)] = (string) $v;
        }
        return $out;
    }

    /** @param mixed $raw @return list<string> */
    private static function parseNameList($raw): array
    {
        if ($raw === null || $raw === '' || $raw === false) {
            return [];
        }
        if (\is_array($raw) || $raw instanceof \ArrayObject) {
            $out = [];
            foreach (as_array($raw) as $v) {
                $s = \trim((string) $v);
                if ($s !== '') {
                    $out[] = $s;
                }
            }
            return $out;
        }
        $parts = \preg_split('/\s*,\s*/', (string) $raw) ?: [];
        $out = [];
        foreach ($parts as $p) {
            $p = \trim($p);
            if ($p !== '') {
                $out[] = $p;
            }
        }
        return $out;
    }

    /** @param list<string> $cols */
    private static function matchCol(array $cols, string $want): ?string
    {
        foreach ($cols as $c) {
            if (\strcasecmp((string) $c, $want) === 0) {
                return (string) $c;
            }
        }
        return null;
    }

    /**
     * @param list<string> $cols
     * @return array<string,string> keyed by original col name
     */
    private static function parseLabels(array $attrs, array $cols): array
    {
        $raw = self::atr($attrs, 'labels', self::atr($attrs, 'columnlabels', null));
        $out = [];
        foreach ($cols as $c) {
            $out[$c] = (string) $c;
        }
        if ($raw === null || $raw === '') {
            return $out;
        }
        if (\is_string($raw) && !\str_contains($raw, '=')) {
            $parts = self::parseNameList($raw);
            foreach ($cols as $i => $c) {
                if (isset($parts[$i])) {
                    $out[$c] = $parts[$i];
                }
            }
            return $out;
        }
        $map = as_array($raw);
        if (\is_string($raw) && \str_contains($raw, '=')) {
            $map = [];
            foreach (\preg_split('/\s*,\s*/', $raw) ?: [] as $part) {
                if (\str_contains($part, '=')) {
                    [$k, $v] = \explode('=', $part, 2);
                    $map[\trim($k)] = \trim($v);
                }
            }
        }
        foreach ($map as $k => $v) {
            $hit = self::matchCol($cols, (string) $k);
            if ($hit !== null) {
                $out[$hit] = (string) $v;
            }
        }
        return $out;
    }

    /** @return array<string,string> lower and original keys */
    private static function parseFormats(array $attrs): array
    {
        $raw = self::atr($attrs, 'formats', self::atr($attrs, 'columnformats', null));
        if ($raw === null || $raw === '') {
            return [];
        }
        $map = as_array($raw);
        if (\is_string($raw)) {
            $map = [];
            foreach (\preg_split('/\s*,\s*/', $raw) ?: [] as $part) {
                if (\str_contains($part, '=')) {
                    [$k, $v] = \explode('=', $part, 2);
                    $map[\trim($k)] = \trim($v);
                }
            }
        }
        $out = [];
        foreach ($map as $k => $v) {
            $out[\strtolower((string) $k)] = (string) $v;
            $out[(string) $k] = (string) $v;
        }
        return $out;
    }

    /**
     * @param list<string> $cols
     * @return array<string,string> col => op (also lower keys)
     */
    private static function parseAggregates(array $attrs, array $cols): array
    {
        $raw = self::atr($attrs, 'aggregates', self::atr($attrs, 'totals', self::atr($attrs, 'aggregate', null)));
        if ($raw === null || $raw === '') {
            return [];
        }
        $pairs = [];
        if (\is_string($raw)) {
            foreach (\preg_split('/\s*,\s*/', $raw) ?: [] as $part) {
                $part = \trim($part);
                if ($part === '') {
                    continue;
                }
                if (\str_contains($part, ':')) {
                    [$k, $op] = \explode(':', $part, 2);
                } elseif (\str_contains($part, '=')) {
                    [$k, $op] = \explode('=', $part, 2);
                } else {
                    $k = $part;
                    $op = 'sum';
                }
                $pairs[\trim($k)] = \strtolower(\trim($op));
            }
        } else {
            foreach (as_array($raw) as $k => $op) {
                $pairs[(string) $k] = \strtolower((string) $op);
            }
        }
        $out = [];
        foreach ($pairs as $k => $op) {
            $op = match ($op) {
                'average' => 'avg',
                'countdistinct', 'distinctcount', 'distinct' => 'count_distinct',
                default => $op,
            };
            if (!\in_array($op, ['sum', 'count', 'count_distinct', 'avg', 'min', 'max'], true)) {
                $op = 'sum';
            }
            $hit = self::matchCol($cols, $k) ?? $k;
            $out[$hit] = $op;
            $out[\strtolower($hit)] = $op;
        }
        return $out;
    }

    /**
     * @param list<array<string,mixed>> $rows
     * @param list<string> $cols
     * @return list<array<string,mixed>>
     */
    private static function sortRows(array $rows, $sortSpec, array $cols): array
    {
        $sortSpec = \trim((string) ($sortSpec ?? ''));
        if ($sortSpec === '' || $rows === []) {
            return $rows;
        }
        $parts = \preg_split('/\s*,\s*/', $sortSpec) ?: [];
        $colWant = $parts[0] ?? '';
        $dir = \strtolower($parts[1] ?? 'asc');
        $desc = $dir === 'desc' || $dir === 'descending';
        $col = self::matchCol($cols, $colWant) ?? $colWant;
        $ck = \strtolower($col);
        \usort($rows, static function ($a, $b) use ($ck, $col, $desc) {
            $a = as_array($a);
            $b = as_array($b);
            $va = $a[$ck] ?? $a[$col] ?? null;
            $vb = $b[$ck] ?? $b[$col] ?? null;
            if (\is_numeric($va) && \is_numeric($vb)) {
                $cmp = $va <=> $vb;
            } else {
                $cmp = \strnatcasecmp((string) $va, (string) $vb);
            }
            return $desc ? -$cmp : $cmp;
        });
        return $rows;
    }

    /**
     * @param list<array<string,mixed>> $rows
     * @return array<string, list<array<string,mixed>>>
     */
    private static function bucketBy(array $rows, string $groupby): array
    {
        $ck = \strtolower($groupby);
        $out = [];
        foreach ($rows as $row) {
            $row = as_array($row);
            $key = (string) ($row[$ck] ?? $row[$groupby] ?? '');
            $out[$key][] = $row;
        }
        return $out;
    }

    /**
     * @param list<array<string,mixed>> $rows
     * @param array<string,string> $aggregates
     * @return array<string, int|float|string>
     */
    private static function computeAggregates(array $rows, array $aggregates): array
    {
        $seen = [];
        $out = [];
        foreach ($aggregates as $col => $op) {
            $ck = \strtolower((string) $col);
            if (isset($seen[$ck])) {
                continue;
            }
            $seen[$ck] = true;
            $vals = [];
            foreach ($rows as $row) {
                $row = as_array($row);
                $vals[] = $row[$ck] ?? $row[$col] ?? null;
            }
            $out[$ck] = self::reduceOp($vals, $op);
            $out[$col] = $out[$ck];
        }
        return $out;
    }

    /** @param list<mixed> $vals */
    private static function reduceOp(array $vals, string $op): int|float|string
    {
        if ($op === 'count') {
            $n = 0;
            foreach ($vals as $v) {
                if ($v !== null && $v !== '') {
                    $n++;
                }
            }
            return $n;
        }
        if ($op === 'count_distinct') {
            $seen = [];
            foreach ($vals as $v) {
                if ($v === null || $v === '') {
                    continue;
                }
                $seen[\is_scalar($v) ? (string) $v : \json_encode($v)] = true;
            }
            return \count($seen);
        }
        $nums = [];
        foreach ($vals as $v) {
            if ($v === null || $v === '') {
                continue;
            }
            if (\is_numeric($v)) {
                $nums[] = 0 + $v;
            }
        }
        if ($nums === []) {
            return '';
        }
        return match ($op) {
            'min' => \min($nums),
            'max' => \max($nums),
            'avg' => \array_sum($nums) / \count($nums),
            default => \array_sum($nums),
        };
    }

    private static function formatCell($val, ?string $format): string
    {
        if ($val === null) {
            return '';
        }
        if (\is_array($val) || $val instanceof \ArrayObject) {
            return \json_encode(as_array($val), JSON_UNESCAPED_UNICODE) ?: '';
        }
        if ($val instanceof \DateTimeInterface) {
            $mask = $format && !\is_numeric(\str_replace(['.', ','], '', $format))
                ? self::phpDateMask($format)
                : 'Y-m-d H:i:s';
            return $val->format($mask);
        }
        if (\is_bool($val)) {
            return $val ? 'Yes' : 'No';
        }
        if ($format === null || $format === '') {
            return (string) $val;
        }
        $f = \strtolower(\trim($format));
        if ($f === 'currency' || $f === 'money' || $f === '$') {
            return \is_numeric($val) ? \number_format((float) $val, 2, '.', ',') : (string) $val;
        }
        if ($f === 'integer' || $f === 'int') {
            return \is_numeric($val) ? (string) (int) $val : (string) $val;
        }
        // numeric mask like 0.00 / #,##0.00
        if (\preg_match('/^[#0,.]+$/', $format)) {
            if (!\is_numeric($val)) {
                return (string) $val;
            }
            $decimals = 0;
            if (\str_contains($format, '.')) {
                $decimals = \strlen(\explode('.', $format, 2)[1]);
            }
            return \number_format((float) $val, $decimals, '.', \str_contains($format, ',') ? ',' : '');
        }
        // date-ish masks
        if (\preg_match('/[ymdhs]/i', $format) && !\preg_match('/^[#0,.]+$/', $format)) {
            $ts = \is_numeric($val) ? (int) $val : \strtotime((string) $val);
            if ($ts) {
                return \date(self::phpDateMask($format), $ts);
            }
        }
        return (string) $val;
    }

    private static function phpDateMask(string $format): string
    {
        $f = \strtolower($format);
        return match ($f) {
            'yyyy-mm-dd', 'y-m-d' => 'Y-m-d',
            'mm/dd/yyyy', 'm/d/y' => 'm/d/Y',
            'dd/mm/yyyy' => 'd/m/Y',
            'yyyy-mm-dd hh:nn:ss', 'yyyy-mm-dd hh:mm:ss' => 'Y-m-d H:i:s',
            default => \strtr($format, [
                'yyyy' => 'Y', 'yy' => 'y', 'mm' => 'm', 'dd' => 'd',
                'hh' => 'H', 'nn' => 'i', 'ss' => 's',
            ]),
        };
    }

    /** @param array<string,mixed> $attrs */
    private static function writeFile(string $file, string $contents, array $attrs): void
    {
        $overwrite = self::truthy(self::atr($attrs, 'overwrite', true), true);
        if (\is_file($file) && !$overwrite) {
            throw new ExpressionException('cfreport: file exists (overwrite=false): ' . $file);
        }
        $dir = \dirname($file);
        if ($dir !== '' && $dir !== '.' && !\is_dir($dir)) {
            \mkdir($dir, 0775, true);
        }
        if (\file_put_contents($file, $contents) === false) {
            throw new ExpressionException('cfreport: failed to write ' . $file);
        }
    }

    // ── Charts ──────────────────────────────────────────────────────────

    /**
     * Public SVG chart helper for `<cfchart>` and callers.
     *
     * @param list<array{label:string,value:float}> $points
     * @param array<string,mixed> $opts title, width, height
     */
    public static function renderChartSvg(string $type, array $points, array $opts = []): string
    {
        if ($points === []) {
            return '';
        }
        $type = \strtolower(\trim($type));
        $title = (string) ($opts['title'] ?? '');
        $w = \max(200, (int) ($opts['width'] ?? 560));
        $h = \max(120, (int) ($opts['height'] ?? 280));
        return match (true) {
            \in_array($type, ['pie', 'piechart'], true) => self::svgPie($points, $w, $h, $title, false),
            \in_array($type, ['doughnut', 'donut'], true) => self::svgPie($points, $w, $h, $title, true),
            \in_array($type, ['line', 'linechart'], true) => self::svgBarLine($points, $w, $h, $title, true),
            default => self::svgBarLine($points, $w, $h, $title, false),
        };
    }

    /**
     * SVG chart for html/pdf/word. Empty when chart attr unset or data missing.
     *
     * @param mixed $query
     * @param array<string,mixed> $attrs
     */
    private static function chartSvg($query, array $attrs): string
    {
        $type = \strtolower((string) self::atr(
            $attrs,
            'chart',
            self::atr($attrs, 'charttype', '')
        ));
        if ($type === '' || $type === 'false' || $type === '0' || $type === 'none') {
            return '';
        }
        $series = self::chartSeries($query, $attrs);
        if ($series === []) {
            return '';
        }
        $title = (string) self::atr($attrs, 'charttitle', self::atr($attrs, 'chartTitle', ''));
        $w = (int) self::atr($attrs, 'chartwidth', self::atr($attrs, 'chartWidth', 560));
        $h = (int) self::atr($attrs, 'chartheight', self::atr($attrs, 'chartHeight', 280));
        $svg = self::renderChartSvg($type, $series, [
            'title' => $title,
            'width' => $w,
            'height' => $h,
        ]);
        return $svg !== '' ? '<div class="cf-report-chart">' . $svg . '</div>' : '';
    }

    /**
     * Aggregate category → value pairs for charts.
     *
     * @param mixed $query
     * @param array<string,mixed> $attrs
     * @return list<array{label:string,value:float}>
     */
    private static function chartSeries($query, array $attrs): array
    {
        [$cols, $rows] = self::normalizeQuery($query);
        if ($rows === []) {
            return [];
        }
        $catWant = (string) self::atr(
            $attrs,
            'chartcategory',
            self::atr($attrs, 'chartlabel', self::atr($attrs, 'category', ''))
        );
        $valWant = (string) self::atr(
            $attrs,
            'chartvalue',
            self::atr($attrs, 'chartseries', self::atr($attrs, 'value', ''))
        );
        if ($catWant === '') {
            $catWant = $cols[0] ?? '';
        }
        if ($valWant === '') {
            $valWant = $cols[1] ?? ($cols[0] ?? '');
        }
        $catCol = self::matchCol($cols, $catWant) ?? $catWant;
        $valCol = self::matchCol($cols, $valWant) ?? $valWant;
        $op = \strtolower((string) self::atr($attrs, 'chartaggregate', 'sum'));
        $buckets = [];
        foreach ($rows as $row) {
            $row = as_array($row);
            $ck = \strtolower($catCol);
            $vk = \strtolower($valCol);
            $label = (string) ($row[$ck] ?? $row[$catCol] ?? '');
            $raw = $row[$vk] ?? $row[$valCol] ?? 0;
            if (!isset($buckets[$label])) {
                $buckets[$label] = [];
            }
            $buckets[$label][] = $raw;
        }
        $out = [];
        foreach ($buckets as $label => $vals) {
            $reduced = self::reduceOp($vals, $op === '' ? 'sum' : $op);
            $out[] = [
                'label' => (string) $label,
                'value' => \is_numeric($reduced) ? (float) $reduced : 0.0,
            ];
        }
        $maxPts = (int) self::atr($attrs, 'chartmax', 24);
        if ($maxPts > 0 && \count($out) > $maxPts) {
            \usort($out, static fn ($a, $b) => $b['value'] <=> $a['value']);
            $out = \array_slice($out, 0, $maxPts);
        }
        return $out;
    }

    /** @param list<array{label:string,value:float}> $series */
    private static function svgBarLine(array $series, int $w, int $h, string $title, bool $line): string
    {
        $padL = 48;
        $padR = 16;
        $padT = $title !== '' ? 36 : 16;
        $padB = 48;
        $plotW = \max(1, $w - $padL - $padR);
        $plotH = \max(1, $h - $padT - $padB);
        $max = 0.0;
        foreach ($series as $p) {
            $max = \max($max, \abs($p['value']));
        }
        if ($max <= 0) {
            $max = 1.0;
        }
        $n = \count($series);
        $gap = $plotW / \max(1, $n);
        $barW = \max(4.0, $gap * 0.62);
        $palette = self::chartPalette();
        $parts = [];
        $parts[] = '<svg xmlns="http://www.w3.org/2000/svg" width="' . $w . '" height="' . $h
            . '" viewBox="0 0 ' . $w . ' ' . $h . '" role="img">';
        $parts[] = '<rect width="100%" height="100%" fill="#fff"/>';
        if ($title !== '') {
            $parts[] = '<text x="' . (int) ($w / 2) . '" y="22" text-anchor="middle" '
                . 'font-family="Helvetica,Arial,sans-serif" font-size="14" font-weight="bold">'
                . \htmlspecialchars($title, ENT_QUOTES, 'UTF-8') . '</text>';
        }
        // axes
        $parts[] = '<line x1="' . $padL . '" y1="' . $padT . '" x2="' . $padL . '" y2="'
            . ($padT + $plotH) . '" stroke="#999" stroke-width="1"/>';
        $parts[] = '<line x1="' . $padL . '" y1="' . ($padT + $plotH) . '" x2="'
            . ($padL + $plotW) . '" y2="' . ($padT + $plotH) . '" stroke="#999" stroke-width="1"/>';
        $parts[] = '<text x="8" y="' . ($padT + 10) . '" font-size="10" fill="#666">'
            . \htmlspecialchars(\number_format($max, $max >= 100 ? 0 : 2, '.', ''), ENT_QUOTES, 'UTF-8') . '</text>';
        $points = [];
        foreach ($series as $i => $p) {
            $cx = $padL + $gap * $i + $gap / 2;
            $bh = ($plotH * (\abs($p['value']) / $max));
            $y = $padT + $plotH - $bh;
            $color = $palette[$i % \count($palette)];
            if ($line) {
                $points[] = \round($cx, 1) . ',' . \round($y, 1);
                $parts[] = '<circle cx="' . \round($cx, 1) . '" cy="' . \round($y, 1)
                    . '" r="3.5" fill="' . $color . '"/>';
            } else {
                $parts[] = '<rect x="' . \round($cx - $barW / 2, 1) . '" y="' . \round($y, 1)
                    . '" width="' . \round($barW, 1) . '" height="' . \round($bh, 1)
                    . '" fill="' . $color . '"/>';
            }
            $lab = self::truncateLabel($p['label'], 10);
            $parts[] = '<text x="' . \round($cx, 1) . '" y="' . ($padT + $plotH + 14)
                . '" text-anchor="middle" font-size="9" fill="#444" '
                . 'transform="rotate(-35 ' . \round($cx, 1) . ' ' . ($padT + $plotH + 14) . ')">'
                . \htmlspecialchars($lab, ENT_QUOTES, 'UTF-8') . '</text>';
        }
        if ($line && $points !== []) {
            $parts[] = '<polyline fill="none" stroke="' . $palette[0] . '" stroke-width="2" points="'
                . \implode(' ', $points) . '"/>';
        }
        $parts[] = '</svg>';
        return \implode('', $parts);
    }

    /** @param list<array{label:string,value:float}> $series */
    private static function svgPie(array $series, int $w, int $h, string $title, bool $doughnut): string
    {
        $cx = (int) ($w * 0.38);
        $cy = (int) ($h / 2 + ($title !== '' ? 8 : 0));
        $r = (int) \min($w * 0.28, $h * 0.38);
        $total = 0.0;
        foreach ($series as $p) {
            $total += \max(0.0, $p['value']);
        }
        if ($total <= 0) {
            $total = 1.0;
        }
        $palette = self::chartPalette();
        $parts = [];
        $parts[] = '<svg xmlns="http://www.w3.org/2000/svg" width="' . $w . '" height="' . $h
            . '" viewBox="0 0 ' . $w . ' ' . $h . '" role="img">';
        $parts[] = '<rect width="100%" height="100%" fill="#fff"/>';
        if ($title !== '') {
            $parts[] = '<text x="' . (int) ($w / 2) . '" y="22" text-anchor="middle" '
                . 'font-family="Helvetica,Arial,sans-serif" font-size="14" font-weight="bold">'
                . \htmlspecialchars($title, ENT_QUOTES, 'UTF-8') . '</text>';
        }
        $angle = -M_PI / 2;
        foreach ($series as $i => $p) {
            $slice = (\max(0.0, $p['value']) / $total) * 2 * M_PI;
            $a2 = $angle + $slice;
            $x1 = $cx + $r * \cos($angle);
            $y1 = $cy + $r * \sin($angle);
            $x2 = $cx + $r * \cos($a2);
            $y2 = $cy + $r * \sin($a2);
            $large = $slice > M_PI ? 1 : 0;
            $color = $palette[$i % \count($palette)];
            if ($slice >= 2 * M_PI - 0.0001) {
                $parts[] = '<circle cx="' . $cx . '" cy="' . $cy . '" r="' . $r . '" fill="' . $color . '"/>';
            } elseif ($slice > 0.0001) {
                $parts[] = '<path d="M' . $cx . ',' . $cy . ' L' . \round($x1, 2) . ',' . \round($y1, 2)
                    . ' A' . $r . ',' . $r . ' 0 ' . $large . ',1 ' . \round($x2, 2) . ',' . \round($y2, 2)
                    . ' Z" fill="' . $color . '"/>';
            }
            $angle = $a2;
        }
        if ($doughnut) {
            $ir = (int) ($r * 0.55);
            $parts[] = '<circle cx="' . $cx . '" cy="' . $cy . '" r="' . $ir . '" fill="#fff"/>';
        }
        $lx = (int) ($w * 0.68);
        $ly = (int) ($h * 0.22);
        foreach ($series as $i => $p) {
            $color = $palette[$i % \count($palette)];
            $pct = \round((\max(0.0, $p['value']) / $total) * 100);
            $parts[] = '<rect x="' . $lx . '" y="' . $ly . '" width="10" height="10" fill="' . $color . '"/>';
            $parts[] = '<text x="' . ($lx + 16) . '" y="' . ($ly + 9) . '" font-size="10" fill="#333">'
                . \htmlspecialchars(self::truncateLabel($p['label'], 14) . ' (' . $pct . '%)', ENT_QUOTES, 'UTF-8')
                . '</text>';
            $ly += 16;
            if ($ly > $h - 16) {
                break;
            }
        }
        $parts[] = '</svg>';
        return \implode('', $parts);
    }

    /** @return list<string> */
    private static function chartPalette(): array
    {
        return ['#4e79a7', '#f28e2b', '#e15759', '#76b7b2', '#59a14f', '#edc948', '#b07aa1', '#ff9da7', '#9c755f', '#bab0ac'];
    }

    private static function truncateLabel(string $s, int $max): string
    {
        if (\function_exists('mb_strlen')) {
            if (\mb_strlen($s) <= $max) {
                return $s;
            }
            return \mb_substr($s, 0, \max(1, $max - 1)) . '…';
        }
        if (\strlen($s) <= $max) {
            return $s;
        }
        return \substr($s, 0, \max(1, $max - 1)) . '...';
    }

    /**
     * @param list<string> $cols
     */
    private static function excelAttachChart($ss, array $attrs, array $cols, int $dataStart, int $dataEnd): void
    {
        $type = \strtolower((string) self::atr($attrs, 'chart', self::atr($attrs, 'charttype', '')));
        if ($type === '' || $type === 'none' || $type === 'false' || $cols === [] || $dataEnd < $dataStart) {
            return;
        }
        $catWant = (string) self::atr(
            $attrs,
            'chartcategory',
            self::atr($attrs, 'chartlabel', self::atr($attrs, 'category', $cols[0] ?? ''))
        );
        $valWant = (string) self::atr(
            $attrs,
            'chartvalue',
            self::atr($attrs, 'chartseries', self::atr($attrs, 'value', $cols[1] ?? ($cols[0] ?? '')))
        );
        $catIdx = null;
        $valIdx = null;
        foreach ($cols as $i => $c) {
            if (\strcasecmp((string) $c, $catWant) === 0) {
                $catIdx = $i + 1;
            }
            if (\strcasecmp((string) $c, $valWant) === 0) {
                $valIdx = $i + 1;
            }
        }
        if ($catIdx === null || $valIdx === null) {
            return;
        }
        // Build a compact 2-col block to the right for the chart data range
        $blockCol = \count($cols) + 3;
        $series = self::chartSeries(
            // reconstruct from attrs — use original query via series helper needs query;
            // fall back: read from sheet is hard; recompute from attrs stored? use chartSeries on attrs query.
            // deliverExcel already has rows — pass via temp: call chartSeries from attrs if query stored.
            // Simpler: write series into the side block using chartSeries if we re-fetch — but we don't have query here.
            // Fix signature later; for now rebuild from attrs.__chart_query if set.
            self::atr($attrs, '__chart_query', null),
            $attrs
        );
        if ($series === []) {
            // Use existing sheet columns when series empty
            $c1 = \PhpOffice\PhpSpreadsheet\Cell\Coordinate::stringFromColumnIndex($catIdx);
            $c2 = \PhpOffice\PhpSpreadsheet\Cell\Coordinate::stringFromColumnIndex($valIdx);
            $range = $c1 . ($dataStart - 1) . ':' . $c2 . $dataEnd;
            try {
                Spreadsheet::addChart(
                    $ss,
                    $type,
                    $range,
                    (string) self::atr($attrs, 'charttitle', ''),
                    \PhpOffice\PhpSpreadsheet\Cell\Coordinate::stringFromColumnIndex($blockCol) . '2'
                );
            } catch (\Throwable $e) {
                // chart embedding is best-effort
            }
            return;
        }
        $block = [['Category', 'Value']];
        foreach ($series as $p) {
            $block[] = [$p['label'], $p['value']];
        }
        Spreadsheet::addRows($ss, $block, 1, $blockCol, false);
        $endRow = \count($block);
        $c1 = \PhpOffice\PhpSpreadsheet\Cell\Coordinate::stringFromColumnIndex($blockCol);
        $c2 = \PhpOffice\PhpSpreadsheet\Cell\Coordinate::stringFromColumnIndex($blockCol + 1);
        try {
            Spreadsheet::addChart(
                $ss,
                $type,
                $c1 . '1:' . $c2 . $endRow,
                (string) self::atr($attrs, 'charttitle', ''),
                \PhpOffice\PhpSpreadsheet\Cell\Coordinate::stringFromColumnIndex($blockCol + 3) . '2'
            );
        } catch (\Throwable $e) {
            // ignore
        }
    }

    // ── Crosstab ────────────────────────────────────────────────────────

    /**
     * @param mixed $query
     * @param array<string,mixed> $attrs
     */
    private static function crosstabHtml($query, string $title, array $attrs): string
    {
        $ct = self::buildCrosstab($query, $attrs);
        if ($ct === null) {
            $msg = (string) self::atr($attrs, 'emptymessage', 'No data');
            return '<p class="cf-report-empty">' . \htmlspecialchars($msg, ENT_QUOTES, 'UTF-8') . '</p>';
        }
        ['rowKeys' => $rowKeys, 'colKeys' => $colKeys, 'matrix' => $matrix,
            'rowTotals' => $rowTotals, 'colTotals' => $colTotals, 'grand' => $grand,
            'rowLabel' => $rowLabel, 'formats' => $formats] = $ct;
        $showTotals = self::truthy(self::atr($attrs, 'crosstabtotals', true), true);
        $theme = \strtolower((string) self::atr($attrs, 'theme', ''));
        $tblClass = 'cf-report cf-crosstab' . ($theme !== '' ? ' theme-' . \preg_replace('/[^a-z0-9_-]/', '', $theme) : '');
        $headerStyle = (string) self::atr($attrs, 'headerstyle', '');
        $thStyle = $headerStyle !== '' ? ' style="' . \htmlspecialchars($headerStyle, ENT_QUOTES, 'UTF-8') . '"' : '';
        $out = '<table class="' . $tblClass . '" border="1" cellpadding="4" cellspacing="0" style="border-collapse:collapse;width:100%">';
        if ($title !== '') {
            $out .= '<caption style="caption-side:top;font-weight:bold;margin-bottom:8px">'
                . \htmlspecialchars($title, ENT_QUOTES, 'UTF-8') . '</caption>';
        }
        $out .= '<thead><tr><th' . $thStyle . '>' . \htmlspecialchars($rowLabel, ENT_QUOTES, 'UTF-8') . '</th>';
        foreach ($colKeys as $ck) {
            $out .= '<th' . $thStyle . '>' . \htmlspecialchars((string) $ck, ENT_QUOTES, 'UTF-8') . '</th>';
        }
        if ($showTotals) {
            $out .= '<th' . $thStyle . '>Total</th>';
        }
        $out .= '</tr></thead><tbody>';
        $fmt = $formats['value'] ?? null;
        foreach ($rowKeys as $rk) {
            $out .= '<tr><td><strong>' . \htmlspecialchars((string) $rk, ENT_QUOTES, 'UTF-8') . '</strong></td>';
            foreach ($colKeys as $ck) {
                $raw = $matrix[$rk][$ck] ?? '';
                $out .= '<td style="text-align:right">' . \htmlspecialchars(
                    $raw === '' ? '' : self::formatCell($raw, $fmt),
                    ENT_QUOTES,
                    'UTF-8'
                ) . '</td>';
            }
            if ($showTotals) {
                $out .= '<td style="text-align:right"><strong>' . \htmlspecialchars(
                    self::formatCell($rowTotals[$rk] ?? '', $fmt),
                    ENT_QUOTES,
                    'UTF-8'
                ) . '</strong></td>';
            }
            $out .= '</tr>';
        }
        if ($showTotals) {
            $out .= '<tr class="totals"><td><strong>Total</strong></td>';
            foreach ($colKeys as $ck) {
                $out .= '<td style="text-align:right"><strong>' . \htmlspecialchars(
                    self::formatCell($colTotals[$ck] ?? '', $fmt),
                    ENT_QUOTES,
                    'UTF-8'
                ) . '</strong></td>';
            }
            $out .= '<td style="text-align:right"><strong>' . \htmlspecialchars(
                self::formatCell($grand, $fmt),
                ENT_QUOTES,
                'UTF-8'
            ) . '</strong></td></tr>';
        }
        $out .= '</tbody></table>';
        return $out;
    }

    /**
     * @param mixed $query
     * @param array<string,mixed> $attrs
     */
    private static function deliverExcelCrosstab($query, string $title, array $attrs)
    {
        $ct = self::buildCrosstab($query, $attrs);
        $ss = Spreadsheet::createNew($title !== '' ? $title : 'Report', true);
        if ($ct !== null) {
            ['rowKeys' => $rowKeys, 'colKeys' => $colKeys, 'matrix' => $matrix,
                'rowTotals' => $rowTotals, 'colTotals' => $colTotals, 'grand' => $grand,
                'rowLabel' => $rowLabel, 'formats' => $formats] = $ct;
            $showTotals = self::truthy(self::atr($attrs, 'crosstabtotals', true), true);
            $fmt = $formats['value'] ?? null;
            $header = [$rowLabel];
            foreach ($colKeys as $ck) {
                $header[] = $ck;
            }
            if ($showTotals) {
                $header[] = 'Total';
            }
            $r = 1;
            Spreadsheet::addRows($ss, [$header], $r, 1, false);
            Spreadsheet::formatRow($ss, ['bold' => true, 'bgcolor' => 'grey_25_percent'], $r);
            $r++;
            $matrixRows = [];
            foreach ($rowKeys as $rk) {
                $line = [$rk];
                foreach ($colKeys as $ck) {
                    $raw = $matrix[$rk][$ck] ?? '';
                    $line[] = $raw === '' ? '' : self::formatCell($raw, $fmt);
                }
                if ($showTotals) {
                    $line[] = self::formatCell($rowTotals[$rk] ?? '', $fmt);
                }
                $matrixRows[] = $line;
            }
            if ($matrixRows !== []) {
                Spreadsheet::addRows($ss, $matrixRows, $r, 1, false);
                $r += \count($matrixRows);
            }
            if ($showTotals) {
                $line = ['Total'];
                foreach ($colKeys as $ck) {
                    $line[] = self::formatCell($colTotals[$ck] ?? '', $fmt);
                }
                $line[] = self::formatCell($grand, $fmt);
                Spreadsheet::addRows($ss, [$line], $r, 1, false);
                Spreadsheet::formatRow($ss, ['bold' => true, 'bgcolor' => 'grey_25_percent'], $r);
            }
        }
        $file = (string) self::atr($attrs, 'filename', self::atr($attrs, 'destination', ''));
        if ($file === '') {
            $file = \sys_get_temp_dir() . '/cf_report_' . \bin2hex(\random_bytes(4)) . '.xlsx';
            Spreadsheet::writeFile($ss, $file, true);
            $bin = (string) \file_get_contents($file);
            @\unlink($file);
            return $bin;
        }
        if (!\preg_match('/\\.xlsx?$/i', $file)) {
            $file .= '.xlsx';
        }
        Spreadsheet::writeFile($ss, $file, self::truthy(self::atr($attrs, 'overwrite', true), true));
        return true;
    }

    /**
     * @param mixed $query
     * @param array<string,mixed> $attrs
     * @return array{
     *   rowKeys:list<string>,colKeys:list<string>,
     *   matrix:array<string,array<string,int|float|string>>,
     *   rowTotals:array<string,int|float|string>,
     *   colTotals:array<string,int|float|string>,
     *   grand:int|float|string,
     *   rowLabel:string,
     *   formats:array<string,string>
     * }|null
     */
    private static function buildCrosstab($query, array $attrs): ?array
    {
        [$cols, $rows] = self::normalizeQuery($query);
        if ($rows === []) {
            return null;
        }
        $rowWant = (string) self::atr(
            $attrs,
            'crosstabrows',
            self::atr($attrs, 'rowfield', self::atr($attrs, 'rows', ''))
        );
        $colWant = (string) self::atr(
            $attrs,
            'crosstabcols',
            self::atr($attrs, 'colfield', self::atr($attrs, 'cols', ''))
        );
        $valWant = (string) self::atr(
            $attrs,
            'crosstabvalue',
            self::atr($attrs, 'valuefield', self::atr($attrs, 'value', ''))
        );
        if ($rowWant === '') {
            $rowWant = $cols[0] ?? '';
        }
        if ($colWant === '') {
            $colWant = $cols[1] ?? ($cols[0] ?? '');
        }
        if ($valWant === '') {
            $valWant = $cols[2] ?? ($cols[1] ?? ($cols[0] ?? ''));
        }
        $rowCol = self::matchCol($cols, $rowWant) ?? $rowWant;
        $colCol = self::matchCol($cols, $colWant) ?? $colWant;
        $valCol = self::matchCol($cols, $valWant) ?? $valWant;
        $op = \strtolower((string) self::atr(
            $attrs,
            'crosstabaggregate',
            self::atr($attrs, 'aggregate', 'sum')
        ));
        if ($op === '') {
            $op = 'sum';
        }
        /** @var array<string,array<string,list<mixed>>> $raw */
        $raw = [];
        $rowOrder = [];
        $colOrder = [];
        foreach ($rows as $row) {
            $row = as_array($row);
            $rk = (string) ($row[\strtolower($rowCol)] ?? $row[$rowCol] ?? '');
            $ck = (string) ($row[\strtolower($colCol)] ?? $row[$colCol] ?? '');
            $vv = $row[\strtolower($valCol)] ?? $row[$valCol] ?? 0;
            if (!isset($raw[$rk])) {
                $raw[$rk] = [];
                $rowOrder[] = $rk;
            }
            if (!isset($raw[$rk][$ck])) {
                $raw[$rk][$ck] = [];
            }
            if (!isset($colOrder[$ck])) {
                $colOrder[$ck] = true;
            }
            $raw[$rk][$ck][] = $vv;
        }
        $colKeys = \array_keys($colOrder);
        \sort($colKeys, SORT_NATURAL | SORT_FLAG_CASE);
        $rowKeys = $rowOrder;
        $matrix = [];
        $rowTotals = [];
        $colBucket = [];
        foreach ($rowKeys as $rk) {
            $matrix[$rk] = [];
            $rVals = [];
            foreach ($colKeys as $ck) {
                $cellVals = $raw[$rk][$ck] ?? [];
                $reduced = $cellVals === [] ? '' : self::reduceOp($cellVals, $op);
                $matrix[$rk][$ck] = $reduced;
                if ($reduced !== '' && \is_numeric($reduced)) {
                    $rVals[] = $reduced;
                    $colBucket[$ck][] = $reduced;
                } elseif ($op === 'count' && $reduced !== '') {
                    $rVals[] = $reduced;
                    $colBucket[$ck][] = $reduced;
                }
            }
            $rowTotals[$rk] = $rVals === [] ? '' : self::reduceOp($rVals, $op === 'avg' ? 'sum' : $op);
        }
        $colTotals = [];
        $all = [];
        foreach ($colKeys as $ck) {
            $vals = $colBucket[$ck] ?? [];
            $colTotals[$ck] = $vals === [] ? '' : self::reduceOp($vals, $op === 'avg' ? 'sum' : $op);
            foreach ($vals as $v) {
                $all[] = $v;
            }
        }
        $grand = $all === [] ? '' : self::reduceOp($all, $op === 'avg' ? 'sum' : $op);
        $formats = self::parseFormats($attrs);
        $valFmt = $formats[\strtolower($valCol)] ?? $formats[$valCol] ?? ($formats['value'] ?? '');
        $labels = self::parseLabels($attrs, [$rowCol]);
        return [
            'rowKeys' => $rowKeys,
            'colKeys' => $colKeys,
            'matrix' => $matrix,
            'rowTotals' => $rowTotals,
            'colTotals' => $colTotals,
            'grand' => $grand,
            'rowLabel' => $labels[$rowCol] ?? $rowCol,
            'formats' => ['value' => (string) $valFmt],
        ];
    }

    // ── Row styling ─────────────────────────────────────────────────────

    /**
     * @return list<array{when:string,css:string}>
     */
    private static function parseRowStyles(array $attrs): array
    {
        $raw = self::atr($attrs, 'rowstyles', self::atr($attrs, 'rowstyle', null));
        if ($raw === null || $raw === '' || $raw === false) {
            return [];
        }
        $out = [];
        if (\is_array($raw) || $raw instanceof \ArrayObject) {
            foreach (as_array($raw) as $item) {
                if (\is_string($item) && \str_contains($item, ':')) {
                    [$when, $css] = \explode(':', $item, 2);
                    // may be field>n:css — first colon after condition
                    if (\preg_match('/^(.+?)[:|](.+)$/s', $item, $m)) {
                        // Prefer | separator for when|css; else last-resort split on first :
                    }
                    $parts = \preg_split('/\|/', $item, 2) ?: [];
                    if (\count($parts) === 2) {
                        $out[] = ['when' => \trim($parts[0]), 'css' => \trim($parts[1])];
                        continue;
                    }
                    // "amount>10:color:red" — split on first : that is not part of > < =
                    if (\preg_match('/^([^:]+(?:[<>!=]=?|contains|=)[^:]*):(.+)$/i', $item, $m)) {
                        $out[] = ['when' => \trim($m[1]), 'css' => \trim($m[2])];
                    }
                    continue;
                }
                $item = as_array($item);
                $when = (string) ($item['when'] ?? $item['if'] ?? $item['expr'] ?? $item['condition'] ?? '');
                $css = (string) ($item['css'] ?? $item['style'] ?? $item['styles'] ?? '');
                if ($when !== '' && $css !== '') {
                    $out[] = ['when' => $when, 'css' => $css];
                }
            }
            return $out;
        }
        // string: rule|rule  where rule = when:css  (css may contain :)
        // Prefer rules separated by | when when uses comparison ops
        $s = (string) $raw;
        $chunks = \preg_split('/\|/', $s) ?: [];
        // If no |, treat whole as one rule — but css has colons. Split when/css carefully.
        if (\count($chunks) === 1 && !\preg_match('/[<>!=]|contains/i', $chunks[0])) {
            // maybe comma-separated without comparisons — ignore
            return $out;
        }
        // Re-join incorrectly split CSS? Better: split on | that starts a new condition
        $rules = \preg_split('/\|(?=[A-Za-z_][\w.]*\s*(?:[<>!=]=?|contains|=))/', $s) ?: [$s];
        foreach ($rules as $rule) {
            $rule = \trim($rule);
            if ($rule === '') {
                continue;
            }
            if (\preg_match('/^(.+?):(.+)$/s', $rule, $m)) {
                // Find first colon after the comparison operator region
                if (\preg_match('/^([A-Za-z_][\w.]*\s*(?:[<>!=]=?|contains|=)\s*[^:]+):(.+)$/is', $rule, $m2)) {
                    $out[] = ['when' => \trim($m2[1]), 'css' => \trim($m2[2])];
                } else {
                    $out[] = ['when' => \trim($m[1]), 'css' => \trim($m[2])];
                }
            }
        }
        return $out;
    }

    /**
     * @param array<string,mixed> $row
     * @param list<array{when:string,css:string}> $rules
     */
    private static function rowStyleFor(array $row, array $rules): string
    {
        $css = [];
        foreach ($rules as $rule) {
            if (self::evalRowCondition($row, $rule['when'])) {
                $css[] = \rtrim($rule['css'], ';');
            }
        }
        return $css === [] ? '' : \implode(';', $css);
    }

    /** @param array<string,mixed> $row */
    private static function evalRowCondition(array $row, string $expr): bool
    {
        $expr = \trim($expr);
        if ($expr === '') {
            return false;
        }
        if (\preg_match('/^([A-Za-z_][\w.]*)\s*(>=|<=|!=|<>|>|<|=|==|contains)\s*(.+)$/i', $expr, $m)) {
            $field = $m[1];
            $op = \strtolower($m[2]);
            $rhs = \trim($m[3], " \t\"'");
            $ck = \strtolower($field);
            $lhs = $row[$ck] ?? $row[$field] ?? null;
            if ($op === 'contains') {
                return \str_contains(\strtolower((string) $lhs), \strtolower($rhs));
            }
            if ($op === '<>') {
                $op = '!=';
            }
            if ($op === '==') {
                $op = '=';
            }
            if (\is_numeric($lhs) && \is_numeric($rhs)) {
                $a = 0 + $lhs;
                $b = 0 + $rhs;
                return match ($op) {
                    '>' => $a > $b,
                    '<' => $a < $b,
                    '>=' => $a >= $b,
                    '<=' => $a <= $b,
                    '!=' => $a != $b,
                    default => $a == $b,
                };
            }
            $a = \strtolower((string) $lhs);
            $b = \strtolower($rhs);
            return match ($op) {
                '>' => $a > $b,
                '<' => $a < $b,
                '>=' => $a >= $b,
                '<=' => $a <= $b,
                '!=' => $a !== $b,
                default => $a === $b,
            };
        }
        // bare field truthiness
        $ck = \strtolower($expr);
        $v = $row[$ck] ?? $row[$expr] ?? null;
        return $v !== null && $v !== '' && $v !== false && $v !== 0 && $v !== '0';
    }
}
