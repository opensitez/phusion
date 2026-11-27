<?php
/**
 * Cf runtime group: search — cfcollection / cfindex / cfsearch (local SQLite FTS).
 *
 * Adobe uses Solr; we keep the same tag surface with a per-app store under
 * {app}/.phusion/search/ (no Solr/Lucene required). File extractors:
 *   txt/html/csv/xml/md — always
 *   docx/rtf — PhpWord when present
 *   xlsx/xls — PhpSpreadsheet when present
 *   pdf — smalot/pdfparser when present (Dompdf is write-only)
 *
 * @see specs/search.md
 */
namespace Cf;

final class Search
{
    use Attrs;

    /** @param array<string,mixed> $attrs */
    public static function run(string $action = '', array $attrs = [])
    {
        $action = \strtolower(\trim($action));
        // Tag emit uses action=collection|index|search; attrs.action is the CF action=
        if (\in_array($action, ['collection', 'index', 'search'], true)) {
            return match ($action) {
                'collection' => self::collection($attrs),
                'index' => self::index($attrs),
                'search' => self::search($attrs),
            };
        }
        // Script-style fallback: infer from attrs
        if (self::atr($attrs, 'criteria', null) !== null || self::atr($attrs, 'name', null) !== null
            && self::atr($attrs, 'collection', null) !== null
            && self::atr($attrs, 'action', null) === null) {
            // ambiguous — prefer explicit
        }
        $cfAction = \strtolower((string) self::atr($attrs, 'action', ''));
        if ($cfAction !== '' && self::atr($attrs, 'collection', null) !== null
            && self::atr($attrs, 'criteria', null) === null
            && self::atr($attrs, 'key', null) === null
            && self::atr($attrs, 'type', null) === null
            && !\in_array($cfAction, ['update', 'refresh', 'delete', 'purge'], true)) {
            return self::collection($attrs);
        }
        if (self::atr($attrs, 'criteria', null) !== null) {
            return self::search($attrs);
        }
        if (self::atr($attrs, 'key', null) !== null || self::atr($attrs, 'type', null) !== null
            || self::atr($attrs, 'query', null) !== null) {
            return self::index($attrs);
        }
        return self::collection($attrs);
    }

    // ─── cfcollection ───────────────────────────────────────────────────────

    /** @param array<string,mixed> $attrs */
    public static function collection(array $attrs = [])
    {
        $action = \strtolower((string) self::atr($attrs, 'action', 'list'));
        return match ($action) {
            'create' => self::collectionCreate($attrs),
            'delete' => self::collectionDelete($attrs),
            'list' => self::collectionList($attrs),
            'map' => self::collectionMap($attrs),
            'optimize' => self::collectionOptimize($attrs),
            'categorylist' => self::collectionCategoryList($attrs),
            'reload' => true,
            default => throw new ExpressionException('cfcollection: unsupported action "' . $action . '"'),
        };
    }

    /** @param array<string,mixed> $attrs */
    private static function collectionCreate(array $attrs): bool
    {
        $name = self::requireCollectionName($attrs);
        $reg = self::loadRegistry();
        $path = (string) self::atr($attrs, 'path', '');
        $dir = $path !== '' ? \rtrim($path, "/\\") : self::searchRoot();
        if (!\is_dir($dir)) {
            @\mkdir($dir, 0775, true);
        }
        $dbPath = $dir . DIRECTORY_SEPARATOR . self::safeName($name) . '.sqlite';
        $reg['collections'][$name] = [
            'name' => $name,
            'path' => $dir,
            'db' => $dbPath,
            'language' => (string) self::atr($attrs, 'language', 'english'),
            'categories' => self::truthy(self::atr($attrs, 'categories', false), false),
            'engine' => 'sqlite',
            'created' => $reg['collections'][$name]['created'] ?? \time(),
            'updated' => \time(),
        ];
        self::saveRegistry($reg);
        self::openDb($name); // create schema
        return true;
    }

    /** @param array<string,mixed> $attrs */
    private static function collectionDelete(array $attrs): bool
    {
        $name = self::requireCollectionName($attrs);
        $reg = self::loadRegistry();
        $meta = $reg['collections'][$name] ?? null;
        if ($meta !== null) {
            $db = (string) ($meta['db'] ?? '');
            if ($db !== '' && \is_file($db)) {
                @\unlink($db);
            }
            unset($reg['collections'][$name]);
            self::saveRegistry($reg);
        }
        return true;
    }

    /** @param array<string,mixed> $attrs @return mixed CF query */
    private static function collectionList(array $attrs)
    {
        $reg = self::loadRegistry();
        $rows = [];
        foreach ($reg['collections'] as $c) {
            $db = (string) ($c['db'] ?? '');
            $docCount = 0;
            if ($db !== '' && \is_file($db)) {
                try {
                    $pdo = new \PDO('sqlite:' . $db);
                    $docCount = (int) $pdo->query('SELECT COUNT(*) FROM docs')->fetchColumn();
                } catch (\Throwable $e) {
                }
            }
            $rows[] = [
                'name' => $c['name'] ?? '',
                'path' => $c['path'] ?? '',
                'language' => $c['language'] ?? 'english',
                'categories' => !empty($c['categories']) ? 'yes' : 'no',
                'engine' => $c['engine'] ?? 'sqlite',
                'doccount' => $docCount,
                'size' => ($db !== '' && \is_file($db)) ? \filesize($db) : 0,
                'registered' => true,
            ];
        }
        return query_from_rows($rows, [
            'NAME', 'PATH', 'LANGUAGE', 'CATEGORIES', 'ENGINE', 'DOCCOUNT', 'SIZE', 'REGISTERED',
        ]);
    }

    /** @param array<string,mixed> $attrs */
    private static function collectionMap(array $attrs): bool
    {
        // Map external path → registry entry (create-or-map)
        return self::collectionCreate($attrs);
    }

    /** @param array<string,mixed> $attrs */
    private static function collectionOptimize(array $attrs): bool
    {
        $name = self::requireCollectionName($attrs);
        $pdo = self::openDb($name);
        $pdo->exec('VACUUM');
        try {
            $pdo->exec('INSERT INTO docs_fts(docs_fts) VALUES(\'optimize\')');
        } catch (\Throwable $e) {
        }
        return true;
    }

    /**
     * Adobe `action=categorylist`: structure of structures —
     *   CATEGORIES     → flat category → doc count
     *   CATEGORYTREES  → path prefix → docs at or below that level
     *
     * Tree keys match Adobe/Solr: single segment `"food/"`, deeper `"food/fruit"`.
     *
     * @param array<string,mixed> $attrs
     * @return Struct
     */
    private static function collectionCategoryList(array $attrs)
    {
        $name = self::requireCollectionName($attrs);
        $pdo = self::openDb($name);
        $stmt = $pdo->query('SELECT category, categorytree FROM docs');
        $rows = $stmt ? ($stmt->fetchAll(\PDO::FETCH_ASSOC) ?: []) : [];

        $categories = [];
        $trees = [];
        foreach ($rows as $row) {
            $cat = \trim((string) ($row['category'] ?? ''));
            if ($cat !== '') {
                foreach (\preg_split('/\s*,\s*/', $cat) ?: [] as $part) {
                    if ($part === '') {
                        continue;
                    }
                    $categories[$part] = ($categories[$part] ?? 0) + 1;
                }
            }
            foreach (self::categoryTreePrefixes((string) ($row['categorytree'] ?? '')) as $prefix) {
                $trees[$prefix] = ($trees[$prefix] ?? 0) + 1;
            }
        }
        \ksort($categories, \SORT_NATURAL | \SORT_FLAG_CASE);
        \ksort($trees, \SORT_NATURAL | \SORT_FLAG_CASE);

        return new Struct([
            'CATEGORIES' => new Struct($categories),
            'CATEGORYTREES' => new Struct($trees),
        ]);
    }

    /**
     * Expand `food/fruit/citrus` → `food/`, `food/fruit`, `food/fruit/citrus`
     * (Adobe: top-level segment ends with `/`; deeper paths do not).
     *
     * @return list<string>
     */
    private static function categoryTreePrefixes(string $tree): array
    {
        $tree = \trim(\str_replace('\\', '/', $tree));
        $tree = \preg_replace('#/+#', '/', $tree) ?? $tree;
        $tree = \trim($tree, '/');
        if ($tree === '') {
            return [];
        }
        $parts = \explode('/', $tree);
        $out = [];
        $acc = '';
        foreach ($parts as $i => $part) {
            $part = \trim($part);
            if ($part === '') {
                continue;
            }
            if ($i === 0) {
                $acc = $part;
                $out[] = $acc . '/';
            } else {
                $acc .= '/' . $part;
                $out[] = $acc;
            }
        }
        return $out;
    }

    /** Normalize categoryTree for exact / descendant matching. */
    private static function categoryTreeNorm(string $tree): string
    {
        $tree = \trim(\str_replace('\\', '/', $tree));
        $tree = \preg_replace('#/+#', '/', $tree) ?? $tree;
        return \strtolower(\trim($tree, '/'));
    }

    // ─── cfindex ────────────────────────────────────────────────────────────

    /** @param array<string,mixed> $attrs */
    public static function index(array $attrs = [])
    {
        $action = \strtolower((string) self::atr($attrs, 'action', 'update'));
        $name = self::requireCollectionName($attrs);
        $pdo = self::openDb($name);
        $statusVar = (string) self::atr($attrs, 'status', '');

        $n = match ($action) {
            'update' => self::indexUpdate($pdo, $attrs),
            'refresh' => (self::indexPurge($pdo) >= 0 ? self::indexUpdate($pdo, $attrs) : 0),
            'delete' => self::indexDelete($pdo, $attrs),
            'purge' => self::indexPurge($pdo),
            default => throw new ExpressionException('cfindex: unsupported action "' . $action . '"'),
        };
        self::setIndexStatus($statusVar, $action, $n);
        return $n;
    }

    /** @param array<string,mixed> $attrs */
    private static function indexUpdate(\PDO $pdo, array $attrs): int
    {
        $type = \strtolower((string) self::atr($attrs, 'type', 'custom'));
        $query = self::atr($attrs, 'query', null);
        if (is_query($query) || (\is_array($query) && !empty($query['query']))) {
            return self::indexFromQuery($pdo, $attrs, $query);
        }

        return match ($type) {
            'file' => self::indexFile($pdo, $attrs, (string) self::atr($attrs, 'key', '')),
            'path' => self::indexPath($pdo, $attrs),
            'custom' => self::indexCustom($pdo, $attrs),
            default => self::indexCustom($pdo, $attrs),
        };
    }

    /** @param array<string,mixed> $attrs @param mixed $query */
    private static function indexFromQuery(\PDO $pdo, array $attrs, $query): int
    {
        $keyCol = (string) self::atr($attrs, 'key', '');
        $bodyCols = \preg_split('/\s*,\s*/', (string) self::atr($attrs, 'body', '')) ?: [];
        $titleCol = (string) self::atr($attrs, 'title', '');
        $urlCol = (string) self::atr($attrs, 'url', '');
        $catCol = (string) self::atr($attrs, 'category', '');
        $treeCol = (string) self::atr($attrs, 'categorytree', self::atr($attrs, 'categoryTree', ''));
        $c1 = (string) self::atr($attrs, 'custom1', '');
        $c2 = (string) self::atr($attrs, 'custom2', '');
        $c3 = (string) self::atr($attrs, 'custom3', '');
        $c4 = (string) self::atr($attrs, 'custom4', '');
        $n = 0;
        foreach (query_to_array($query) as $row) {
            $row = as_array($row);
            $key = $keyCol !== '' ? (string) self::rowGet($row, $keyCol) : (string) ($n + 1);
            $parts = [];
            foreach ($bodyCols as $col) {
                if ($col === '') {
                    continue;
                }
                $parts[] = (string) self::rowGet($row, $col);
            }
            self::upsertDoc($pdo, [
                'key' => $key,
                'title' => $titleCol !== '' ? (string) self::rowGet($row, $titleCol) : '',
                'body' => \implode("\n", $parts),
                'url' => $urlCol !== '' ? (string) self::rowGet($row, $urlCol) : '',
                'custom1' => $c1 !== '' ? (string) self::rowGet($row, $c1) : '',
                'custom2' => $c2 !== '' ? (string) self::rowGet($row, $c2) : '',
                'custom3' => $c3 !== '' ? (string) self::rowGet($row, $c3) : '',
                'custom4' => $c4 !== '' ? (string) self::rowGet($row, $c4) : '',
                'category' => $catCol !== '' ? (string) self::rowGet($row, $catCol) : (string) self::atr($attrs, 'category', ''),
                'categorytree' => $treeCol !== '' ? (string) self::rowGet($row, $treeCol) : (string) self::atr($attrs, 'categorytree', self::atr($attrs, 'categoryTree', '')),
                'type' => 'custom',
            ]);
            $n++;
        }
        return $n;
    }

    /** @param array<string,mixed> $attrs */
    private static function indexCustom(\PDO $pdo, array $attrs): int
    {
        $key = (string) self::atr($attrs, 'key', '');
        if ($key === '') {
            throw new ExpressionException('cfindex: key required for type=custom');
        }
        self::upsertDoc($pdo, self::docFromAttrs($attrs, [
            'key' => $key,
            'title' => (string) self::atr($attrs, 'title', ''),
            'body' => (string) self::atr($attrs, 'body', ''),
            'url' => (string) self::atr($attrs, 'url', ''),
            'type' => 'custom',
        ]));
        return 1;
    }

    /** @param array<string,mixed> $attrs */
    private static function indexFile(\PDO $pdo, array $attrs, string $path): int
    {
        if ($path === '' || !\is_file($path)) {
            throw new ExpressionException('cfindex: file not found: ' . $path);
        }
        $body = self::extractFileText($path);
        $title = (string) self::atr($attrs, 'title', \basename($path));
        $urlpath = \rtrim((string) self::atr($attrs, 'urlpath', ''), '/');
        $url = (string) self::atr($attrs, 'url', '');
        if ($url === '') {
            $url = $urlpath !== '' ? $urlpath . '/' . \basename($path) : $path;
        }
        self::upsertDoc($pdo, self::docFromAttrs($attrs, [
            'key' => $path,
            'title' => $title !== '' ? $title : \basename($path),
            'body' => $body,
            'url' => $url,
            'type' => 'file',
        ]));
        return 1;
    }

    /** @param array<string,mixed> $attrs */
    private static function indexPath(\PDO $pdo, array $attrs): int
    {
        $root = (string) self::atr($attrs, 'key', '');
        if ($root === '' || !\is_dir($root)) {
            throw new ExpressionException('cfindex: path not found: ' . $root);
        }
        $exts = self::parseExtensions((string) self::atr($attrs, 'extensions', '.txt,.htm,.html,.xml,.pdf,.doc,.docx'));
        // Adobe default recurse=false
        $recurse = self::truthy(self::atr($attrs, 'recurse', false), false);
        $urlpath = \rtrim((string) self::atr($attrs, 'urlpath', ''), '/');
        $rootReal = \realpath($root) ?: $root;
        $n = 0;
        $iter = $recurse
            ? new \RecursiveIteratorIterator(new \RecursiveDirectoryIterator($root, \FilesystemIterator::SKIP_DOTS))
            : new \IteratorIterator(new \DirectoryIterator($root));
        foreach ($iter as $file) {
            /** @var \SplFileInfo $file */
            if (!$file->isFile()) {
                continue;
            }
            $ext = \strtolower($file->getExtension());
            $allowEmpty = \in_array('', $exts, true); // "*." → no extension
            if ($exts !== [] && !\in_array($ext, $exts, true) && !($allowEmpty && $ext === '')) {
                continue;
            }
            $path = $file->getPathname();
            $rel = $path;
            if (\str_starts_with($path, $rootReal)) {
                $rel = \ltrim(\substr($path, \strlen($rootReal)), '/\\');
            }
            $fileAttrs = \array_merge($attrs, [
                'key' => $path,
                'title' => $file->getFilename(),
                'url' => $urlpath !== '' ? $urlpath . '/' . \str_replace('\\', '/', $rel) : $path,
            ]);
            try {
                $n += self::indexFile($pdo, $fileAttrs, $path);
            } catch (\Throwable $e) {
                // skip unreadable files
            }
        }
        return $n;
    }

    /**
     * Merge category / categoryTree / custom* from attrs into a doc stub.
     * @param array<string,mixed> $attrs
     * @param array<string,string> $base
     * @return array{key:string,title:string,body:string,url:string,custom1:string,custom2:string,custom3:string,custom4:string,category:string,categorytree:string,type:string}
     */
    private static function docFromAttrs(array $attrs, array $base): array
    {
        return [
            'key' => $base['key'],
            'title' => $base['title'],
            'body' => $base['body'],
            'url' => $base['url'],
            'custom1' => (string) self::atr($attrs, 'custom1', ''),
            'custom2' => (string) self::atr($attrs, 'custom2', ''),
            'custom3' => (string) self::atr($attrs, 'custom3', ''),
            'custom4' => (string) self::atr($attrs, 'custom4', ''),
            'category' => (string) self::atr($attrs, 'category', ''),
            'categorytree' => (string) self::atr($attrs, 'categorytree', self::atr($attrs, 'categoryTree', '')),
            'type' => $base['type'],
        ];
    }

    /** @param array<string,mixed> $attrs */
    private static function indexDelete(\PDO $pdo, array $attrs): int
    {
        $key = (string) self::atr($attrs, 'key', '');
        if ($key === '') {
            return 0;
        }
        $keys = \preg_split('/\s*,\s*/', $key) ?: [$key];
        $n = 0;
        $stmt = $pdo->prepare('DELETE FROM docs WHERE key = ?');
        $fts = self::hasFts($pdo) ? $pdo->prepare('DELETE FROM docs_fts WHERE key = ?') : null;
        foreach ($keys as $k) {
            if ($k === '') {
                continue;
            }
            $stmt->execute([$k]);
            $n += $stmt->rowCount();
            if ($fts !== null) {
                $fts->execute([$k]);
            }
        }
        return $n;
    }

    private static function indexPurge(\PDO $pdo): int
    {
        $n = (int) $pdo->query('SELECT COUNT(*) FROM docs')->fetchColumn();
        $pdo->exec('DELETE FROM docs');
        if (self::hasFts($pdo)) {
            try {
                $pdo->exec('DELETE FROM docs_fts');
            } catch (\Throwable $e) {
            }
        }
        return $n;
    }

    // ─── cfsearch ───────────────────────────────────────────────────────────

    /** @param array<string,mixed> $attrs @return mixed CF query */
    public static function search(array $attrs = [])
    {
        $collections = self::collectionNameList($attrs);
        $criteria = \trim((string) self::atr($attrs, 'criteria', ''));
        $maxrows = (int) self::atr($attrs, 'maxrows', -1);
        $startrow = \max(1, (int) self::atr($attrs, 'startrow', 1));
        $statusVar = (string) self::atr($attrs, 'status', '');
        $categoryFilter = \trim((string) self::atr($attrs, 'category', ''));
        $categoryTree = \trim((string) self::atr($attrs, 'categorytree', self::atr($attrs, 'categoryTree', '')));
        $suggestionsMode = \strtolower((string) self::atr($attrs, 'suggestions', 'never'));
        $contextBytes = (int) self::atr($attrs, 'contextbytes', self::atr($attrs, 'contextBytes', 300));
        $contextPassages = (int) self::atr($attrs, 'contextpassages', self::atr($attrs, 'contextPassages', 3));
        $hlBegin = (string) self::atr($attrs, 'contexthighlightbegin', self::atr($attrs, 'contextHighlightBegin', '<b>'));
        $hlEnd = (string) self::atr($attrs, 'contexthighlightend', self::atr($attrs, 'contextHighlightEnd', '</b>'));
        $prevName = (string) self::atr($attrs, 'previouscriteria', self::atr($attrs, 'previousCriteria', ''));

        if ($categoryFilter !== '' || $categoryTree !== '') {
            foreach ($collections as $cname) {
                $meta = self::collectionMeta($cname);
                if (empty($meta['categories'])) {
                    throw new ExpressionException(
                        'cfsearch: category/categoryTree requires collection "' . $cname . '" with categories=yes'
                    );
                }
            }
        }

        $prevKeys = null;
        if ($prevName !== '') {
            $prevKeys = self::keysFromPrevious($prevName);
        }

        $raw = [];
        if ($criteria !== '' || $categoryFilter !== '' || $categoryTree !== '') {
            foreach ($collections as $cname) {
                $pdo = self::openDb($cname);
                $part = self::searchOneCollection($pdo, $criteria, $categoryFilter, $categoryTree, $prevKeys);
                foreach ($part as $r) {
                    $r['_collection'] = $cname;
                    $raw[] = $r;
                }
            }
        }

        // Rank by score descending
        \usort($raw, static function ($a, $b) use ($criteria) {
            return self::scoreRow($b, $criteria) <=> self::scoreRow($a, $criteria);
        });

        $total = \count($raw);
        $slice = \array_slice($raw, $startrow - 1, $maxrows > 0 ? $maxrows : null);
        $rows = [];
        $rank = $startrow;
        $bare = self::criteriaBare($criteria);
        foreach ($slice as $r) {
            $body = (string) ($r['body'] ?? '');
            $score = self::scoreRow($r, $criteria);
            $rows[] = [
                'key' => $r['key'] ?? '',
                'title' => $r['title'] ?? '',
                'score' => $score,
                'rank' => $rank++,
                'summary' => self::summary($body, 200),
                'url' => $r['url'] ?? '',
                'custom1' => $r['custom1'] ?? '',
                'custom2' => $r['custom2'] ?? '',
                'custom3' => $r['custom3'] ?? '',
                'custom4' => $r['custom4'] ?? '',
                'category' => $r['category'] ?? '',
                'categorytree' => $r['categorytree'] ?? '',
                'context' => self::contextSnippet(
                    $body,
                    $bare,
                    $contextBytes,
                    $contextPassages,
                    $hlBegin,
                    $hlEnd
                ),
                'recordssearched' => $total,
                'collection' => $r['_collection'] ?? ($collections[0] ?? ''),
            ];
        }

        $suggested = [];
        if ($suggestionsMode === 'always' || ($suggestionsMode !== 'never' && $total === 0 && $bare !== '')) {
            $suggested = self::suggestTerms($collections, $bare);
        }
        self::setStatus($statusVar, \count($rows), $total, $suggested, $criteria);
        return query_from_rows($rows, self::searchColumns());
    }

    /**
     * @param list<string>|null $prevKeys
     * @return list<array<string,mixed>>
     */
    private static function searchOneCollection(
        \PDO $pdo,
        string $criteria,
        string $categoryFilter,
        string $categoryTree,
        ?array $prevKeys
    ): array {
        $whereExtra = [];
        $params = [];
        if ($categoryFilter !== '') {
            $cats = \preg_split('/\s*,\s*/', $categoryFilter) ?: [];
            $ors = [];
            foreach ($cats as $c) {
                if ($c === '') {
                    continue;
                }
                // category may be multi-value comma list on the doc
                $ors[] = "(',' || lower(category) || ',' LIKE ?)";
                $params[] = '%,' . \strtolower($c) . ',%';
            }
            if ($ors !== []) {
                $whereExtra[] = '(' . \implode(' OR ', $ors) . ')';
            }
        }
        if ($categoryTree !== '') {
            // Exact node or descendants (avoid `tools` matching `toolshed`)
            $norm = self::categoryTreeNorm($categoryTree);
            if ($norm !== '') {
                // {TREE} placeholder → rewritten for docs_fts join as d.categorytree
                $whereExtra[] = '(lower(trim(replace({TREE}, \'\\\', \'/\'), \'/\')) = ?'
                    . ' OR lower(trim(replace({TREE}, \'\\\', \'/\'), \'/\')) LIKE ?)';
                $params[] = $norm;
                $params[] = $norm . '/%';
            }
        }
        if ($prevKeys !== null) {
            if ($prevKeys === []) {
                return [];
            }
            $ph = \implode(',', \array_fill(0, \count($prevKeys), '?'));
            $whereExtra[] = 'key IN (' . $ph . ')';
            foreach ($prevKeys as $k) {
                $params[] = $k;
            }
        }
        $extraSql = $whereExtra !== [] ? ' AND ' . \implode(' AND ', $whereExtra) : '';
        $extraSqlDocs = \str_replace('{TREE}', 'categorytree', $extraSql);

        $raw = [];
        $useFts = $criteria !== '' && self::hasFts($pdo);
        if ($useFts) {
            try {
                $ftsQuery = self::criteriaToFts($criteria);
                $ftsExtra = \str_replace('{TREE}', 'd.categorytree', $extraSql);
                $ftsExtra = \str_replace('lower(category)', 'lower(d.category)', $ftsExtra);
                $ftsExtra = \preg_replace('/\\bkey IN\\b/', 'd.key IN', $ftsExtra) ?? $ftsExtra;
                $sql = 'SELECT d.key, d.title, d.body, d.url, d.custom1, d.custom2, d.custom3, d.custom4,
                               d.category, d.categorytree, bm25(docs_fts) AS rank
                        FROM docs_fts
                        JOIN docs d ON d.key = docs_fts.key
                        WHERE docs_fts MATCH ?' . $ftsExtra;
                $stmt = $pdo->prepare($sql);
                $stmt->execute(\array_merge([$ftsQuery], $params));
                $raw = $stmt->fetchAll(\PDO::FETCH_ASSOC) ?: [];
            } catch (\Throwable $e) {
                $useFts = false;
                $raw = [];
            }
        }

        if (!$useFts) {
            $sql = 'SELECT key, title, body, url, custom1, custom2, custom3, custom4, category, categorytree, 0 AS rank FROM docs WHERE 1=1';
            $likeParams = [];
            if ($criteria !== '') {
                $terms = self::criteriaTerms($criteria);
                if ($terms === []) {
                    $terms = [['op' => 'and', 'term' => self::criteriaBare($criteria)]];
                }
                $termSql = [];
                foreach ($terms as $t) {
                    if ($t['term'] === '') {
                        continue;
                    }
                    $like = '%' . \str_replace(['%', '_'], ['\\%', '\\_'], $t['term']) . '%';
                    $clause = "(lower(title) LIKE lower(?) ESCAPE '\\' OR lower(body) LIKE lower(?) ESCAPE '\\'"
                        . " OR lower(custom1) LIKE lower(?) ESCAPE '\\' OR lower(custom2) LIKE lower(?) ESCAPE '\\'"
                        . " OR lower(custom3) LIKE lower(?) ESCAPE '\\' OR lower(custom4) LIKE lower(?) ESCAPE '\\')";
                    if (($t['op'] ?? 'and') === 'not') {
                        $clause = 'NOT ' . $clause;
                    }
                    $termSql[] = ['op' => $t['op'] ?? 'and', 'sql' => $clause, 'like' => $like];
                }
                if ($termSql !== []) {
                    $combined = '';
                    foreach ($termSql as $i => $ts) {
                        if ($i === 0) {
                            $combined = $ts['sql'];
                        } elseif (($ts['op'] ?? 'and') === 'or') {
                            $combined = '(' . $combined . ' OR ' . $ts['sql'] . ')';
                        } else {
                            $combined = '(' . $combined . ' AND ' . $ts['sql'] . ')';
                        }
                        for ($j = 0; $j < 6; $j++) {
                            $likeParams[] = $ts['like'];
                        }
                    }
                    $sql .= ' AND ' . $combined;
                }
            }
            $sql .= $extraSqlDocs;
            $stmt = $pdo->prepare($sql);
            $stmt->execute(\array_merge($likeParams, $params));
            $raw = $stmt->fetchAll(\PDO::FETCH_ASSOC) ?: [];
        }
        return $raw;
    }

    /** @return list<string> */
    private static function searchColumns(): array
    {
        return [
            'KEY', 'TITLE', 'SCORE', 'RANK', 'SUMMARY', 'URL',
            'CUSTOM1', 'CUSTOM2', 'CUSTOM3', 'CUSTOM4',
            'CATEGORY', 'CATEGORYTREE', 'CONTEXT', 'RECORDSSEARCHED', 'COLLECTION',
        ];
    }

    // ─── File text extraction ───────────────────────────────────────────────

    public static function extractFileText(string $path): string
    {
        if (!\is_file($path) || !\is_readable($path)) {
            return '';
        }
        $ext = \strtolower(\pathinfo($path, \PATHINFO_EXTENSION));
        try {
            return match ($ext) {
                'txt', 'md', 'csv', 'log', 'json' => (string) \file_get_contents($path),
                'html', 'htm', 'xml', 'xhtml' => self::stripTags((string) \file_get_contents($path)),
                'docx', 'doc', 'rtf', 'odt' => self::extractWord($path),
                'xlsx', 'xls', 'ods' => self::extractSpreadsheet($path),
                'pdf' => self::extractPdf($path),
                default => self::extractPlainFallback($path),
            };
        } catch (\Throwable $e) {
            return '';
        }
    }

    private static function extractPlainFallback(string $path): string
    {
        $data = (string) @\file_get_contents($path, false, null, 0, 512);
        if ($data === '' || \preg_match('/[\\x00-\\x08\\x0B\\x0C\\x0E-\\x1F]/', $data)) {
            return ''; // binary
        }
        $full = (string) @\file_get_contents($path);
        return \mb_check_encoding($full, 'UTF-8') ? $full : '';
    }

    private static function stripTags(string $html): string
    {
        $html = \preg_replace('/<script\\b[^>]*>.*?<\\/script>/is', ' ', $html) ?? $html;
        $html = \preg_replace('/<style\\b[^>]*>.*?<\\/style>/is', ' ', $html) ?? $html;
        return \trim(\html_entity_decode(\strip_tags($html), \ENT_QUOTES | \ENT_HTML5, 'UTF-8'));
    }

    private static function extractWord(string $path): string
    {
        if (!\class_exists(\PhpOffice\PhpWord\IOFactory::class, true)) {
            return '';
        }
        $phpWord = \PhpOffice\PhpWord\IOFactory::load($path);
        $parts = [];
        foreach ($phpWord->getSections() as $section) {
            foreach ($section->getElements() as $el) {
                $parts[] = self::wordElementText($el);
            }
        }
        return \trim(\implode("\n", \array_filter($parts)));
    }

    /** @param mixed $el */
    private static function wordElementText($el): string
    {
        if (\method_exists($el, 'getText')) {
            $t = $el->getText();
            return \is_string($t) ? $t : '';
        }
        if (\method_exists($el, 'getElements')) {
            $bits = [];
            foreach ($el->getElements() as $child) {
                $bits[] = self::wordElementText($child);
            }
            return \implode(' ', \array_filter($bits));
        }
        return '';
    }

    private static function extractSpreadsheet(string $path): string
    {
        if (!\class_exists(\PhpOffice\PhpSpreadsheet\IOFactory::class, true)) {
            return '';
        }
        $ss = \PhpOffice\PhpSpreadsheet\IOFactory::load($path);
        $parts = [];
        foreach ($ss->getAllSheets() as $sheet) {
            foreach ($sheet->toArray(null, true, true, false) as $row) {
                $cells = [];
                foreach ($row as $cell) {
                    if ($cell !== null && $cell !== '') {
                        $cells[] = (string) $cell;
                    }
                }
                if ($cells !== []) {
                    $parts[] = \implode(' ', $cells);
                }
            }
        }
        return \trim(\implode("\n", $parts));
    }

    private static function extractPdf(string $path): string
    {
        if (!\class_exists(\Smalot\PdfParser\Parser::class, true)) {
            return '';
        }
        $parser = new \Smalot\PdfParser\Parser();
        $pdf = $parser->parseFile($path);
        return \trim($pdf->getText());
    }

    // ─── Storage helpers ────────────────────────────────────────────────────

    /** @param array{key:string,title:string,body:string,url:string,custom1:string,custom2:string,custom3:string,custom4:string,category:string,categorytree?:string,type:string} $doc */
    private static function upsertDoc(\PDO $pdo, array $doc): void
    {
        $tree = (string) ($doc['categorytree'] ?? '');
        $stmt = $pdo->prepare(
            'INSERT INTO docs(key, title, body, url, custom1, custom2, custom3, custom4, category, categorytree, type, updated)
             VALUES(?,?,?,?,?,?,?,?,?,?,?,?)
             ON CONFLICT(key) DO UPDATE SET
               title=excluded.title, body=excluded.body, url=excluded.url,
               custom1=excluded.custom1, custom2=excluded.custom2,
               custom3=excluded.custom3, custom4=excluded.custom4,
               category=excluded.category, categorytree=excluded.categorytree,
               type=excluded.type, updated=excluded.updated'
        );
        $stmt->execute([
            $doc['key'], $doc['title'], $doc['body'], $doc['url'],
            $doc['custom1'], $doc['custom2'], $doc['custom3'], $doc['custom4'],
            $doc['category'], $tree, $doc['type'], \time(),
        ]);
        if (self::hasFts($pdo)) {
            try {
                $pdo->prepare('DELETE FROM docs_fts WHERE key = ?')->execute([$doc['key']]);
                $pdo->prepare(
                    'INSERT INTO docs_fts(key, title, body, custom1, custom2, custom3, custom4)
                     VALUES(?,?,?,?,?,?,?)'
                )->execute([
                    $doc['key'], $doc['title'], $doc['body'],
                    $doc['custom1'], $doc['custom2'], $doc['custom3'], $doc['custom4'],
                ]);
            } catch (\Throwable $e) {
                self::rebuildFts($pdo);
            }
        }
    }

    private static function rebuildFts(\PDO $pdo): void
    {
        if (!self::hasFts($pdo)) {
            return;
        }
        try {
            $pdo->exec('DELETE FROM docs_fts');
            $pdo->exec(
                'INSERT INTO docs_fts(key, title, body, custom1, custom2, custom3, custom4)
                 SELECT key, title, body, custom1, custom2, custom3, custom4 FROM docs'
            );
        } catch (\Throwable $e) {
        }
    }

    private static function openDb(string $collection): \PDO
    {
        $meta = self::collectionMeta($collection);
        $dbPath = (string) ($meta['db'] ?? '');
        if ($dbPath === '') {
            throw new ExpressionException('cfsearch: collection "' . $collection . '" not found — cfcollection action=create first');
        }
        $dir = \dirname($dbPath);
        if (!\is_dir($dir)) {
            @\mkdir($dir, 0775, true);
        }
        $pdo = new \PDO('sqlite:' . $dbPath);
        $pdo->setAttribute(\PDO::ATTR_ERRMODE, \PDO::ERRMODE_EXCEPTION);
        $pdo->exec(
            'CREATE TABLE IF NOT EXISTS docs (
                key TEXT PRIMARY KEY,
                title TEXT NOT NULL DEFAULT \'\',
                body TEXT NOT NULL DEFAULT \'\',
                url TEXT NOT NULL DEFAULT \'\',
                custom1 TEXT NOT NULL DEFAULT \'\',
                custom2 TEXT NOT NULL DEFAULT \'\',
                custom3 TEXT NOT NULL DEFAULT \'\',
                custom4 TEXT NOT NULL DEFAULT \'\',
                category TEXT NOT NULL DEFAULT \'\',
                categorytree TEXT NOT NULL DEFAULT \'\',
                type TEXT NOT NULL DEFAULT \'custom\',
                updated INTEGER NOT NULL DEFAULT 0
            )'
        );
        try {
            $pdo->exec('ALTER TABLE docs ADD COLUMN categorytree TEXT NOT NULL DEFAULT \'\'');
        } catch (\Throwable $e) {
            // already present
        }
        // Standalone FTS5 mirror (no content=) — dual-written on upsert
        try {
            $pdo->exec(
                'CREATE VIRTUAL TABLE IF NOT EXISTS docs_fts USING fts5(
                    key UNINDEXED, title, body, custom1, custom2, custom3, custom4
                )'
            );
            $cnt = (int) $pdo->query('SELECT COUNT(*) FROM docs_fts')->fetchColumn();
            $docs = (int) $pdo->query('SELECT COUNT(*) FROM docs')->fetchColumn();
            if ($cnt === 0 && $docs > 0) {
                self::rebuildFts($pdo);
            }
        } catch (\Throwable $e) {
            // no FTS5 — LIKE fallback
        }
        return $pdo;
    }

    private static function hasFts(\PDO $pdo): bool
    {
        try {
            $pdo->query('SELECT * FROM docs_fts LIMIT 0');
            return true;
        } catch (\Throwable $e) {
            return false;
        }
    }

    /** @return array<string,mixed> */
    private static function collectionMeta(string $name): array
    {
        $reg = self::loadRegistry();
        if (!isset($reg['collections'][$name])) {
            // auto-create so index/search after create path races still work
            self::collectionCreate(['collection' => $name, 'action' => 'create']);
            $reg = self::loadRegistry();
        }
        return $reg['collections'][$name] ?? [];
    }

    /** @param array<string,mixed> $attrs */
    private static function requireCollectionName(array $attrs): string
    {
        $name = \trim((string) self::atr($attrs, 'collection', ''));
        if ($name === '') {
            throw new ExpressionException('cfcollection/cfindex/cfsearch: collection name required');
        }
        // Index/collection ops use a single name (first if list)
        $parts = \preg_split('/\s*,\s*/', $name) ?: [$name];
        return (string) ($parts[0] ?? $name);
    }

    /**
     * @param array<string,mixed> $attrs
     * @return list<string>
     */
    private static function collectionNameList(array $attrs): array
    {
        $raw = \trim((string) self::atr($attrs, 'collection', ''));
        if ($raw === '') {
            throw new ExpressionException('cfsearch: collection name required');
        }
        $out = [];
        foreach (\preg_split('/\s*,\s*/', $raw) ?: [] as $n) {
            if ($n !== '') {
                $out[] = $n;
            }
        }
        if ($out === []) {
            throw new ExpressionException('cfsearch: collection name required');
        }
        return $out;
    }

    private static function safeName(string $name): string
    {
        $s = \preg_replace('/[^A-Za-z0-9._-]+/', '_', $name) ?? 'collection';
        return $s !== '' ? $s : 'collection';
    }

    private static function searchRoot(): string
    {
        $dir = \rtrim(self::appRoot(), "/\\") . DIRECTORY_SEPARATOR . '.phusion' . DIRECTORY_SEPARATOR . 'search';
        if (!\is_dir($dir)) {
            @\mkdir($dir, 0775, true);
        }
        return $dir;
    }

    private static function registryPath(): string
    {
        return self::searchRoot() . DIRECTORY_SEPARATOR . 'collections.json';
    }

    /** @return array{collections: array<string,array<string,mixed>>} */
    private static function loadRegistry(): array
    {
        $path = self::registryPath();
        if (!\is_file($path)) {
            return ['collections' => []];
        }
        $data = \json_decode((string) \file_get_contents($path), true);
        if (!\is_array($data) || !isset($data['collections']) || !\is_array($data['collections'])) {
            return ['collections' => []];
        }
        return ['collections' => $data['collections']];
    }

    /** @param array{collections: array<string,array<string,mixed>>} $reg */
    private static function saveRegistry(array $reg): void
    {
        \file_put_contents(
            self::registryPath(),
            \json_encode($reg, \JSON_PRETTY_PRINT | \JSON_UNESCAPED_SLASHES)
        );
    }

    private static function appRoot(): string
    {
        if (!empty($GLOBALS['app_root'])) {
            return (string) $GLOBALS['app_root'];
        }
        if (\defined('__CF_APP_ROOT__')) {
            return (string) __CF_APP_ROOT__;
        }
        if (\class_exists(Kernel::class, false) && \method_exists(Kernel::class, 'appRoot')) {
            $r = Kernel::appRoot();
            if ($r) {
                return (string) $r;
            }
        }
        return (string) (\getcwd() ?: \sys_get_temp_dir());
    }

    /** @return list<string> */
    private static function parseExtensions(string $ext): array
    {
        $out = [];
        foreach (\preg_split('/\s*,\s*/', $ext) ?: [] as $e) {
            $e = \trim($e);
            if ($e === '*.' || $e === '*') {
                $out[] = ''; // files with no extension
                continue;
            }
            $e = \strtolower(\ltrim($e, '.'));
            if ($e !== '') {
                $out[] = $e;
            }
        }
        return $out;
    }

    /** @param array<string,mixed> $row */
    private static function rowGet(array $row, string $col)
    {
        foreach ($row as $k => $v) {
            if (\strcasecmp((string) $k, $col) === 0) {
                return $v;
            }
        }
        return null;
    }

    private static function criteriaBare(string $criteria): string
    {
        $c = \preg_replace('/\b(AND|OR|NOT)\b/i', ' ', $criteria) ?? $criteria;
        $c = \preg_replace('/\b[A-Za-z_]\\w*\\s*:/', ' ', $c) ?? $c;
        $c = \str_replace(['*', '?', '"', '(', ')'], ' ', $c);
        return \trim(\preg_replace('/\\s+/', ' ', $c) ?? $c);
    }

    /**
     * Split criteria into AND/OR/NOT terms for LIKE fallback.
     * @return list<array{op:string,term:string}>
     */
    private static function criteriaTerms(string $criteria): array
    {
        $c = \trim($criteria);
        if ($c === '') {
            return [];
        }
        // Tokenize on AND/OR/NOT while keeping operators
        $parts = \preg_split('/\s+(AND|OR|NOT)\s+/i', $c, -1, \PREG_SPLIT_DELIM_CAPTURE) ?: [$c];
        $out = [];
        $op = 'and';
        foreach ($parts as $p) {
            $p = \trim($p);
            if ($p === '') {
                continue;
            }
            if (\preg_match('/^(AND|OR|NOT)$/i', $p)) {
                $op = \strtolower($p);
                continue;
            }
            $term = \preg_replace('/\b[A-Za-z_]\\w*\\s*:/', '', $p) ?? $p;
            $term = \trim(\str_replace(['*', '?', '"', '(', ')'], '', $term));
            if ($term !== '') {
                $out[] = ['op' => $op === 'not' ? 'not' : ($op === 'or' ? 'or' : 'and'), 'term' => $term];
            }
            $op = 'and';
        }
        return $out;
    }

    private static function criteriaToFts(string $criteria): string
    {
        $c = \trim($criteria);
        $c = \preg_replace_callback(
            '/\\b(title|body|custom1|custom2|custom3|custom4)\\s*:\\s*(\\S+)/i',
            static function ($m) {
                return \strtolower($m[1]) . ':' . $m[2];
            },
            $c
        ) ?? $c;
        // Map AND/OR/NOT to FTS5
        $c = \preg_replace('/\bAND\b/i', 'AND', $c) ?? $c;
        $c = \preg_replace('/\bOR\b/i', 'OR', $c) ?? $c;
        $c = \preg_replace('/\bNOT\b/i', 'NOT', $c) ?? $c;
        if (!\str_contains($c, ':') && !\preg_match('/\b(AND|OR|NOT)\b/', $c)) {
            $parts = \preg_split('/\\s+/', $c) ?: [];
            $out = [];
            foreach ($parts as $p) {
                if ($p === '') {
                    continue;
                }
                if (\str_ends_with($p, '*')) {
                    $out[] = \substr($p, 0, -1) . '*';
                } else {
                    $out[] = '"' . \str_replace('"', '""', $p) . '"';
                }
            }
            return \implode(' ', $out);
        }
        return $c;
    }

    /** @return list<string>|null */
    private static function keysFromPrevious(string $var): ?array
    {
        $q = null;
        if (\class_exists(Scopes::class, false)) {
            try {
                $q = Scopes::get($var);
            } catch (\Throwable $e) {
            }
        }
        if ($q === null && isset($GLOBALS[$var])) {
            $q = $GLOBALS[$var];
        }
        if (!is_query($q)) {
            return null;
        }
        $keys = [];
        foreach (query_to_array($q) as $row) {
            $row = as_array($row);
            $k = self::rowGet($row, 'key') ?? self::rowGet($row, 'KEY');
            if ($k !== null && $k !== '') {
                $keys[] = (string) $k;
            }
        }
        return $keys;
    }

    /**
     * Best-effort spelling suggestions from indexed vocabulary.
     * @param list<string> $collections
     * @return list<string>
     */
    private static function suggestTerms(array $collections, string $term): array
    {
        $term = \strtolower(\trim($term));
        if ($term === '' || \mb_strlen($term) < 3) {
            return [];
        }
        $vocab = [];
        foreach ($collections as $cname) {
            try {
                $pdo = self::openDb($cname);
                $stmt = $pdo->query('SELECT title, body FROM docs LIMIT 500');
                while ($stmt && ($r = $stmt->fetch(\PDO::FETCH_ASSOC))) {
                    $text = \strtolower(($r['title'] ?? '') . ' ' . ($r['body'] ?? ''));
                    foreach (\preg_split('/[^a-z0-9]+/i', $text) ?: [] as $w) {
                        if (\strlen($w) >= 3) {
                            $vocab[$w] = true;
                        }
                    }
                }
            } catch (\Throwable $e) {
            }
        }
        $suggestions = [];
        foreach (\array_keys($vocab) as $w) {
            $dist = \levenshtein($term, $w);
            if ($dist > 0 && $dist <= 2) {
                $suggestions[] = ['w' => $w, 'd' => $dist];
            }
        }
        \usort($suggestions, static fn ($a, $b) => $a['d'] <=> $b['d']);
        return \array_values(\array_map(static fn ($s) => $s['w'], \array_slice($suggestions, 0, 5)));
    }

    /** @param array<string,mixed> $r */
    private static function scoreRow(array $r, string $criteria): float
    {
        $bare = \strtolower(self::criteriaBare($criteria));
        if ($bare === '') {
            return 0.1;
        }
        $hay = \strtolower(
            ($r['title'] ?? '') . ' ' . ($r['body'] ?? '') . ' '
            . ($r['custom1'] ?? '') . ' ' . ($r['custom2'] ?? '')
        );
        if ($hay === $bare) {
            return 1.0;
        }
        if (\str_starts_with($hay, $bare) || \str_contains(\strtolower((string) ($r['title'] ?? '')), $bare)) {
            return 0.85;
        }
        if (\str_contains($hay, $bare)) {
            return 0.6;
        }
        return 0.3;
    }

    private static function summary(string $body, int $len): string
    {
        $body = \preg_replace('/\\s+/', ' ', \trim($body)) ?? $body;
        if (\mb_strlen($body) <= $len) {
            return $body;
        }
        return \mb_substr($body, 0, $len - 1) . '…';
    }

    private static function contextSnippet(
        string $body,
        string $term,
        int $bytes = 300,
        int $passages = 3,
        string $hlBegin = '<b>',
        string $hlEnd = '</b>'
    ): string {
        $bytes = \max(40, $bytes);
        $passages = \max(1, $passages);
        if ($body === '') {
            return '';
        }
        if ($term === '') {
            return self::summary($body, $bytes);
        }
        $terms = \preg_split('/\s+/', $term) ?: [$term];
        $snippets = [];
        $used = [];
        foreach ($terms as $t) {
            if ($t === '' || \count($snippets) >= $passages) {
                break;
            }
            $pos = \mb_stripos($body, $t);
            if ($pos === false) {
                continue;
            }
            $bucket = (int) ($pos / \max(1, (int) ($bytes / 2)));
            if (isset($used[$bucket])) {
                continue;
            }
            $used[$bucket] = true;
            $start = \max(0, $pos - (int) ($bytes / 3));
            $snip = \mb_substr($body, $start, $bytes);
            // Highlight all criteria terms in snippet
            foreach ($terms as $ht) {
                if ($ht === '') {
                    continue;
                }
                $snip = \preg_replace(
                    '/' . \preg_quote($ht, '/') . '/iu',
                    $hlBegin . '$0' . $hlEnd,
                    $snip
                ) ?? $snip;
            }
            $snippets[] = ($start > 0 ? '…' : '') . $snip
                . (\mb_strlen($body) > $start + $bytes ? '…' : '');
        }
        if ($snippets === []) {
            return self::summary($body, $bytes);
        }
        return \implode(' … ', $snippets);
    }

    /**
     * @param list<string> $suggested
     */
    private static function setStatus(
        string $var,
        int $found,
        int $searched,
        array $suggested = [],
        string $criteria = ''
    ): void {
        if ($var === '') {
            return;
        }
        $status = [
            'found' => $found,
            'searched' => $searched,
            'time' => 0,
            'suggestedQuery' => $suggested !== [] ? \implode(' ', $suggested) : '',
            'suggestions' => $suggested,
            'keywords' => self::criteriaBare($criteria),
        ];
        self::assignVar($var, $status);
    }

    private static function setIndexStatus(string $var, string $action, int $count): void
    {
        if ($var === '') {
            return;
        }
        self::assignVar($var, [
            'action' => $action,
            'count' => $count,
            'inserted' => \in_array($action, ['update', 'refresh'], true) ? $count : 0,
            'deleted' => \in_array($action, ['delete', 'purge'], true) ? $count : 0,
        ]);
    }

    /** @param mixed $value */
    private static function assignVar(string $var, $value): void
    {
        if (\class_exists(Scopes::class, false)) {
            try {
                Scopes::set($var, $value);
                return;
            } catch (\Throwable $e) {
            }
        }
        $GLOBALS[$var] = $value;
    }
}
