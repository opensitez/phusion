<?php
/**
 * CF / Hibernate HQL → Doctrine DQL translator.
 *
 * Covers the Adobe ORMExecuteQuery surface that DQL can execute.
 * Unsupported Hibernate constructs throw ExpressionException with the fragment.
 *
 * @see specs/orm.md §5
 */
namespace Cf;

final class OrmHql
{
    /** @var list<string> */
    private const KEYWORDS = [
        'select', 'from', 'where', 'and', 'or', 'not', 'in', 'like', 'between', 'is', 'null',
        'order', 'by', 'group', 'having', 'join', 'left', 'right', 'inner', 'outer', 'fetch',
        'as', 'on', 'update', 'delete', 'set', 'distinct', 'all', 'any', 'some', 'exists',
        'case', 'when', 'then', 'else', 'end', 'asc', 'desc', 'true', 'false', 'member', 'of',
        'empty', 'both', 'leading', 'trailing', 'new', 'object', 'with', 'escape', 'into',
    ];

    /**
     * @param array<string,class-string|string> $aliases lowercased short/FQCN → FQCN
     * @param array{ignorecase?:bool} $options
     * @return array{dql:string,meta:array<string,mixed>}
     */
    public static function toDql(string $hql, array $aliases = [], array $options = []): array
    {
        $hql = self::normalize($hql);
        if ($hql === '') {
            throw new ExpressionException('ormExecuteQuery: empty query');
        }

        // Port Hibernate/CF idioms → Doctrine-shaped DQL (best-effort, not 1:1)
        $map = self::rewriteNewMap($hql);
        $hql = $map['hql'];
        // SELECT NEW list(a,b) → SELECT a, b (scalar rows; same shape as multi-select)
        $hql = self::rewriteNewList($hql);
        $hql = self::rewriteNewConstructor($hql, $aliases);
        // RIGHT JOIN → swapped LEFT JOIN (DQL has no RIGHT)
        $hql = self::rewriteRightJoin($hql);
        // Pull LIMIT/OFFSET before FULL split so both halves share meta paging
        $hql = self::rewriteHibernateIdioms($hql);
        $hql = self::rewriteIndices($hql);
        $limitMeta = self::extractLimitOffset($hql);
        $hql = $limitMeta['hql'];

        // FULL OUTER JOIN → dual LEFT JOIN (DQL has no FULL / UNION)
        $full = self::planFullJoin($hql);
        if ($full !== null) {
            $left = self::finishToDql($full['left'], $aliases, $options, $map, $limitMeta);
            $right = self::finishToDql($full['right'], $aliases, $options, $map, $limitMeta);
            $left['meta']['fulljoin_right'] = $right['dql'];
            return $left;
        }
        // Association FULL JOIN (can't invert root): degrade to LEFT JOIN
        $hql = self::pregReplaceOutside($hql, '/\\bFULL\\s+(?:OUTER\\s+)?JOIN\\b/i', 'LEFT JOIN');

        return self::finishToDql($hql, $aliases, $options, $map, $limitMeta);
    }

    /**
     * Tokenize / entity-resolve / ensureSelect tail (idioms already applied).
     *
     * @param array<string,class-string|string> $aliases
     * @param array{ignorecase?:bool} $options
     * @param array{map?:bool,keys?:list<string>} $map
     * @param array{maxresults?:int,offset?:int} $limitMeta
     * @return array{dql:string,meta:array<string,mixed>}
     */
    private static function finishToDql(
        string $hql,
        array $aliases,
        array $options,
        array $map,
        array $limitMeta
    ): array {
        self::rejectUnsupported($hql);

        [$hql, $fetchJoins] = self::rewriteFetchJoins($hql);
        $tokens = self::tokenize($hql);
        $tokens = self::rewriteEntities($tokens, $aliases);
        $tokens = self::rewritePositionalParams($tokens);
        $tokens = self::rewriteConcatTokens($tokens);
        $dql = self::joinTokens($tokens);

        $dql = self::pregReplaceOutside(
            $dql,
            '/\\bINSTANCE\\s+OF\\s+([A-Za-z_][\\w.\\\\]*)/i',
            static function ($m) use ($aliases) {
                return 'INSTANCE OF ' . self::resolveEntity($m[1], $aliases);
            }
        );

        $selectless = (bool) \preg_match('/^FROM\\b/i', \ltrim($dql));
        $dql = self::ensureSelect($dql);
        $dql = self::selectFetchAliases($dql, $fetchJoins);
        $dql = self::rewriteCountStar($dql);
        $dql = self::rewriteHibernateFunctions($dql);
        $dql = self::ensureUpdateDeleteAlias($dql);

        if (!empty($options['ignorecase'])) {
            $dql = self::applyIgnoreCaseOrderBy($dql);
        }

        $positional = 0;
        if (\preg_match_all('/\\?(\\d+)/', $dql, $m)) {
            $positional = (int) \max(\array_map('intval', $m[1]) ?: [0]);
        }
        $aggregate = (bool) \preg_match(
            '/\\b(COUNT|SUM|AVG|MIN|MAX)\\s*\\(/i',
            $dql
        );

        $meta = [
            'positional' => $positional,
            'selectless' => $selectless,
            'aggregate' => $aggregate,
            'map' => $map['map'] ?? false,
            'keys' => $map['keys'] ?? [],
            'entity_projections' => $map['entity_projections'] ?? [],
        ];
        if (isset($limitMeta['maxresults'])) {
            $meta['maxresults'] = $limitMeta['maxresults'];
        }
        if (isset($limitMeta['offset'])) {
            $meta['offset'] = $limitMeta['offset'];
        }

        return ['dql' => \trim($dql), 'meta' => $meta];
    }

    /** Doctrine fetches a joined relation when the joined alias is selected. */
    private static function rewriteFetchJoins(string $hql): array
    {
        $joins = [];
        $sequence = 0;
        $pattern = '/\bJOIN\s+FETCH\s+(([A-Za-z_]\w*)\.[A-Za-z_]\w*)(?:\s+(?:AS\s+)?'
            . '((?!(?:WHERE|WITH|ON|LEFT|RIGHT|JOIN|INNER|OUTER|GROUP|ORDER|HAVING)\b)[A-Za-z_]\w*))?/i';
        $hql = self::pregReplaceOutside($hql, $pattern, static function ($match) use (&$joins, &$sequence, $hql) {
            $alias = $match[3] ?? null;
            if ($alias === null) {
                do {
                    $alias = 'cfFetch' . ++$sequence;
                } while (\preg_match('/\b' . $alias . '\b/i', $hql));
            }
            $joins[$alias] = $match[2];
            return 'JOIN ' . $match[1] . ' ' . $alias;
        });
        return [$hql, $joins];
    }

    private static function selectFetchAliases(string $dql, array $joins): string
    {
        if ($joins === [] || !\preg_match('/^SELECT\s+(?:DISTINCT\s+)?([A-Za-z_]\w*(?:\s*,\s*[A-Za-z_]\w*)*)\s+FROM\b/i',
            $dql, $match, \PREG_OFFSET_CAPTURE)) {
            return $dql;
        }
        [$selection, $start] = $match[1];
        $selected = \preg_split('/\s*,\s*/', \strtolower($selection));
        $fetches = '';
        foreach ($joins as $alias => $parent) {
            $key = \strtolower($alias);
            if (\in_array(\strtolower($parent), $selected, true) && !\in_array($key, $selected, true)) {
                $selected[] = $key;
                $fetches .= ', ' . $alias;
            }
        }
        return \substr_replace($dql, $fetches, $start + \strlen($selection), 0);
    }

    private static function normalize(string $hql): string
    {
        $hql = \trim($hql);
        // Strip comments only outside string literals
        $hql = self::replaceOutsideStrings($hql, static function (string $chunk): string {
            $chunk = \preg_replace('/\\/\\*.*?\\*\\//s', ' ', $chunk) ?? $chunk;
            $chunk = \preg_replace('/--[^\\n]*/', ' ', $chunk) ?? $chunk;
            return $chunk;
        });
        $hql = \preg_replace('/\\s+/', ' ', $hql) ?? $hql;
        return \trim($hql);
    }

    /**
     * Apply $fn to each non-string segment (preserves quotes / doubled quotes).
     * @param callable(string):string $fn
     */
    public static function replaceOutsideStrings(string $sql, callable $fn): string
    {
        $out = '';
        $n = \strlen($sql);
        $i = 0;
        while ($i < $n) {
            $c = $sql[$i];
            if ($c === "'" || $c === '"') {
                $q = $c;
                $out .= $q;
                $i++;
                while ($i < $n) {
                    $ch = $sql[$i];
                    if ($ch === $q) {
                        if ($i + 1 < $n && $sql[$i + 1] === $q) {
                            $out .= $q . $q;
                            $i += 2;
                            continue;
                        }
                        $out .= $q;
                        $i++;
                        break;
                    }
                    $out .= $ch;
                    $i++;
                }
                continue;
            }
            $next = null;
            for ($j = $i; $j < $n; $j++) {
                if ($sql[$j] === "'" || $sql[$j] === '"') {
                    $next = $j;
                    break;
                }
            }
            $chunk = $next === null ? \substr($sql, $i) : \substr($sql, $i, $next - $i);
            $out .= $fn($chunk);
            if ($next === null) {
                break;
            }
            $i = $next;
        }
        return $out;
    }

    /** @param callable(array<int,string>):string|string $repl */
    private static function pregReplaceOutside(string $sql, string $pattern, $repl): string
    {
        return self::replaceOutsideStrings($sql, static function (string $chunk) use ($pattern, $repl): string {
            if (\is_callable($repl)) {
                return \preg_replace_callback($pattern, $repl, $chunk) ?? $chunk;
            }
            return \preg_replace($pattern, $repl, $chunk) ?? $chunk;
        });
    }

    private static function rejectUnsupported(string $hql): void
    {
        self::replaceOutsideStrings($hql, static function (string $chunk): string {
            // Remaining INDICES/ELEMENTS after ports
            if (\preg_match('/\\b(ELEMENTS|INDICES)\\s*\\(/i', $chunk, $m)) {
                throw new ExpressionException(
                    'ormExecuteQuery: HQL construct not supported (' . \strtoupper($m[1])
                    . '() — use MEMBER OF / SIZE / IS EMPTY / INDEX, or IN INDICES(path))'
                );
            }
            // KEY/VALUE/ENTRY/INDEX are valid DQL — do not reject
            if (\preg_match('/\\bTYPE\\s*\\(/i', $chunk)) {
                throw new ExpressionException(
                    'ormExecuteQuery: HQL TYPE() not rewritten — use INSTANCE OF Entity'
                );
            }
            // FULL/RIGHT JOIN should already be ported; leftover = unhandled shape
            if (\preg_match('/\\bFULL\\s+(OUTER\\s+)?JOIN\\b/i', $chunk)) {
                throw new ExpressionException(
                    'ormExecuteQuery: FULL JOIN needs Entity target + WITH/ON '
                    . '(association FULL JOIN is degraded to LEFT JOIN earlier)'
                );
            }
            if (\preg_match('/\\bRIGHT\\s+(OUTER\\s+)?JOIN\\b/i', $chunk)) {
                throw new ExpressionException(
                    'ormExecuteQuery: RIGHT JOIN needs Entity target + WITH/ON to swap into LEFT JOIN'
                );
            }
            return $chunk;
        });
    }

    /**
     * Doctrine DQL has no RIGHT JOIN — swap into LEFT JOIN with inverted root.
     *   FROM A a RIGHT JOIN B b WITH cond → FROM B b LEFT JOIN A a WITH cond
     * Association RIGHT JOIN (b = a.coll) cannot invert → LEFT JOIN degrade.
     */
    public static function rewriteRightJoin(string $hql): string
    {
        if (!\preg_match('/\\bRIGHT\\s+(?:OUTER\\s+)?JOIN\\b/i', $hql)) {
            return $hql;
        }
        $parsed = self::parseOuterJoin($hql, 'RIGHT');
        if ($parsed === null) {
            return self::pregReplaceOutside($hql, '/\\bRIGHT\\s+(?:OUTER\\s+)?JOIN\\b/i', 'LEFT JOIN');
        }
        if (self::isAssocJoinTarget($parsed['target'])) {
            return self::pregReplaceOutside($hql, '/\\bRIGHT\\s+(?:OUTER\\s+)?JOIN\\b/i', 'LEFT JOIN');
        }
        $select = $parsed['select'];
        $prefix = $select !== '' ? $select . ' ' : '';
        return self::normalize(
            $prefix . 'FROM ' . $parsed['target'] . ' ' . $parsed['targetAlias']
            . ' LEFT JOIN ' . $parsed['root'] . ' ' . $parsed['rootAlias']
            . ' WITH ' . $parsed['cond'] . $parsed['after']
        );
    }

    /**
     * Doctrine DQL has no FULL JOIN / UNION. Port entity FULL OUTER JOIN as:
     *   left:  FROM A a LEFT JOIN B b WITH cond …
     *   right: FROM B b LEFT JOIN A a WITH cond WHERE IDENTITY(a) IS NULL …
     * Caller runs both DQL queries and merges rows.
     *
     * @return null|array{left:string,right:string}
     */
    public static function planFullJoin(string $hql): ?array
    {
        if (!\preg_match('/\\bFULL\\s+(?:OUTER\\s+)?JOIN\\b/i', $hql)) {
            return null;
        }
        $parsed = self::parseOuterJoin($hql, 'FULL');
        if ($parsed === null || self::isAssocJoinTarget($parsed['target'])) {
            return null; // caller degrades FULL → LEFT
        }
        $select = $parsed['select'];
        $prefix = $select !== '' ? $select . ' ' : '';
        $left = self::normalize(
            $prefix . 'FROM ' . $parsed['root'] . ' ' . $parsed['rootAlias']
            . $parsed['between']
            . ' LEFT JOIN ' . $parsed['target'] . ' ' . $parsed['targetAlias']
            . ' WITH ' . $parsed['cond'] . $parsed['after']
        );
        $rightCore = $prefix . 'FROM ' . $parsed['target'] . ' ' . $parsed['targetAlias']
            . ' LEFT JOIN ' . $parsed['root'] . ' ' . $parsed['rootAlias']
            . ' WITH ' . $parsed['cond'];
        $after = $parsed['after'];
        if (\preg_match('/^\\s*WHERE\\s+/i', $after)) {
            $rest = \preg_replace('/^\\s*WHERE\\s+/i', '', $after, 1) ?? $after;
            // Split trailing ORDER/GROUP/HAVING out of WHERE body
            if (\preg_match('/^(.*?)(\\s+(?:ORDER\\s+BY|GROUP\\s+BY|HAVING)\\b.*)$/is', $rest, $sm)) {
                $right = $rightCore . ' WHERE IDENTITY(' . $parsed['rootAlias'] . ') IS NULL AND ('
                    . \trim($sm[1]) . ')' . $sm[2];
            } else {
                $right = $rightCore . ' WHERE IDENTITY(' . $parsed['rootAlias'] . ') IS NULL AND ('
                    . \trim($rest) . ')';
            }
        } elseif (\preg_match('/^\\s*(ORDER\\s+BY|GROUP\\s+BY|HAVING)\\b/i', $after)) {
            $right = $rightCore . ' WHERE IDENTITY(' . $parsed['rootAlias'] . ') IS NULL' . $after;
        } else {
            $right = $rightCore . ' WHERE IDENTITY(' . $parsed['rootAlias'] . ') IS NULL' . $after;
        }
        return ['left' => self::normalize($left), 'right' => self::normalize($right)];
    }

    /**
     * Parse FROM root … {FULL|RIGHT} [OUTER] JOIN target [alias] WITH|ON cond …
     *
     * @return null|array{
     *   select:string,root:string,rootAlias:string,between:string,
     *   target:string,targetAlias:string,cond:string,after:string
     * }
     */
    private static function parseOuterJoin(string $hql, string $kind): ?array
    {
        $kind = \strtoupper($kind);
        if (!\preg_match('/^(.*?)\\bFROM\\s+(\\S+)\\s+(?:AS\\s+)?([A-Za-z_]\\w*)\\b/i', $hql, $fm)) {
            return null;
        }
        $select = \trim($fm[1]);
        $root = $fm[2];
        $rootAlias = $fm[3];
        $fromMatchEnd = \strlen($fm[0]);

        $re = '/\\b' . $kind . '\\s+(?:OUTER\\s+)?JOIN\\s+(?:FETCH\\s+)?(\\S+)(?:\\s+(?:AS\\s+)?([A-Za-z_]\\w*))?\\s+(WITH|ON)\\s+/i';
        if (!\preg_match($re, $hql, $jm, \PREG_OFFSET_CAPTURE)) {
            return null;
        }
        $joinPos = (int) $jm[0][1];
        if ($joinPos < $fromMatchEnd) {
            return null;
        }
        $target = $jm[1][0];
        $targetAlias = $jm[2][0] !== '' ? $jm[2][0] : '_fj';
        $condStart = $joinPos + \strlen($jm[0][0]);
        $cond = self::scanJoinCondition($hql, $condStart, $condEnd);
        if ($cond === null) {
            return null;
        }
        $between = \substr($hql, $fromMatchEnd, $joinPos - $fromMatchEnd);
        // Drop a trailing comma-ish junk; keep prior joins as-is
        $after = \substr($hql, $condEnd);
        return [
            'select' => $select,
            'root' => $root,
            'rootAlias' => $rootAlias,
            'between' => $between,
            'target' => $target,
            'targetAlias' => $targetAlias,
            'cond' => \trim($cond),
            'after' => $after,
        ];
    }

    /** @param-out int $end */
    private static function scanJoinCondition(string $hql, int $start, ?int &$end = null): ?string
    {
        $n = \strlen($hql);
        $depth = 0;
        $inStr = null;
        $i = $start;
        $stop = '/\\s+(?:WHERE|ORDER\\s+BY|GROUP\\s+BY|HAVING|LEFT|RIGHT|FULL|INNER|JOIN|UNION)\\b/i';
        while ($i < $n) {
            $c = $hql[$i];
            if ($inStr !== null) {
                if ($c === $inStr) {
                    $inStr = null;
                } elseif ($c === '\\') {
                    $i++;
                }
                $i++;
                continue;
            }
            if ($c === "'" || $c === '"') {
                $inStr = $c;
                $i++;
                continue;
            }
            if ($c === '(') {
                $depth++;
                $i++;
                continue;
            }
            if ($c === ')') {
                $depth--;
                $i++;
                continue;
            }
            if ($depth === 0 && \preg_match($stop, \substr($hql, $i), $m, \PREG_OFFSET_CAPTURE)) {
                if ((int) $m[0][1] === 0) {
                    $end = $i;
                    return \substr($hql, $start, $i - $start);
                }
            }
            $i++;
        }
        $end = $n;
        return \substr($hql, $start);
    }

    private static function isAssocJoinTarget(string $target): bool
    {
        if (!\str_contains($target, '.') || \str_contains($target, '\\')) {
            return false;
        }
        $first = \strstr($target, '.', true) ?: '';
        return $first !== '' && $first[0] === \strtolower($first[0]);
    }

    /**
     * Doctrine supports SELECT NEW Fqcn(...). Resolve CF short names → FQCN.
     * (NEW Map already handled separately.)
     * @param array<string,string> $aliases
     */
    public static function rewriteNewConstructor(string $hql, array $aliases): string
    {
        return self::pregReplaceOutside(
            $hql,
            '/\\bNEW\\s+(?!MAP\\b)([A-Za-z_][\\w.\\\\]*)\\s*\\(/i',
            static function ($m) use ($aliases) {
                $cls = self::resolveEntity($m[1], $aliases);
                // Prefer leading backslash for global PHP class in DQL NEW
                if ($cls[0] !== '\\' && \str_contains($cls, '\\')) {
                    $cls = '\\' . $cls;
                }
                return 'NEW ' . $cls . '(';
            }
        );
    }

    /**
     * Hibernate INDICES / index helpers → DQL (same idea as Hibernate SQL:
     * subquery on the collection index/order column).
     *
     *   :i IN INDICES(p.items)
     *     → :i IN (SELECT INDEX(_cf_ix) FROM p.items _cf_ix)
     *   SELECT INDICES(p.items) FROM Product p
     *     → SELECT INDEX(_cf_ix) FROM Product p JOIN p.items _cf_ix
     *   maxindex(p.items) → (SELECT MAX(INDEX(_x)) FROM p.items _x)
     */
    public static function rewriteIndices(string $hql): string
    {
        static $ix = 0;

        // SIZE(INDICES(path)) → SIZE(path)
        $hql = self::pregReplaceOutside(
            $hql,
            '/\\bSIZE\\s*\\(\\s*INDICES\\s*\\(([^()]+)\\)\\s*\\)/i',
            'SIZE($1)'
        );
        // INDICES(path) IS [NOT] EMPTY → path IS [NOT] EMPTY
        $hql = self::pregReplaceOutside(
            $hql,
            '/\\bINDICES\\s*\\(([^()]+)\\)\\s+IS\\s+(NOT\\s+)?EMPTY\\b/i',
            '$1 IS $2EMPTY'
        );
        $hql = self::pregReplaceOutside(
            $hql,
            '/\\bEMPTY\\s*\\(\\s*INDICES\\s*\\(([^()]+)\\)\\s*\\)/i',
            '$1 IS EMPTY'
        );

        // EXISTS INDICES(path) / EXISTS ELEMENTS(path)
        $hql = self::pregReplaceOutside(
            $hql,
            '/\\bEXISTS\\s+INDICES\\s*\\(([^()]+)\\)/i',
            'EXISTS (SELECT 1 FROM $1 _cf_ix)'
        );
        $hql = self::pregReplaceOutside(
            $hql,
            '/\\bEXISTS\\s+ELEMENTS\\s*\\(([^()]+)\\)/i',
            '$1 IS NOT EMPTY'
        );

        // minindex / maxindex / minelement / maxelement (Hibernate WHERE helpers)
        $hql = self::pregReplaceOutside(
            $hql,
            '/\\bMININDEX\\s*\\(([^()]+)\\)/i',
            '(SELECT MIN(INDEX(_cf_ix)) FROM $1 _cf_ix)'
        );
        $hql = self::pregReplaceOutside(
            $hql,
            '/\\bMAXINDEX\\s*\\(([^()]+)\\)/i',
            '(SELECT MAX(INDEX(_cf_ix)) FROM $1 _cf_ix)'
        );
        $hql = self::pregReplaceOutside(
            $hql,
            '/\\bMINELEMENT\\s*\\(([^()]+)\\)/i',
            '(SELECT MIN(_cf_el) FROM $1 _cf_el)'
        );
        $hql = self::pregReplaceOutside(
            $hql,
            '/\\bMAXELEMENT\\s*\\(([^()]+)\\)/i',
            '(SELECT MAX(_cf_el) FROM $1 _cf_el)'
        );

        // Mirror Hibernate SQL: x IN (SELECT index_col FROM coll …)
        // (?<![\w.]) so ":k IN INDICES" keeps the colon ( \b would split on it ).
        $expr = '(?:\\:[A-Za-z_]\\w*|\\?\\d*|[A-Za-z_][\\w.]*)';
        $hql = self::pregReplaceOutside(
            $hql,
            '/(?<![\\w.])(' . $expr . ')\\s+NOT\\s+IN\\s+INDICES\\s*\\(([^()]+)\\)/i',
            '$1 NOT IN (SELECT INDEX(_cf_ix) FROM $2 _cf_ix)'
        );
        $hql = self::pregReplaceOutside(
            $hql,
            '/(?<![\\w.])(' . $expr . ')\\s+IN\\s+INDICES\\s*\\(([^()]+)\\)/i',
            '$1 IN (SELECT INDEX(_cf_ix) FROM $2 _cf_ix)'
        );

        // SOME/ANY/ALL INDICES(path) → quantifier (SELECT INDEX…)
        $hql = self::pregReplaceOutside(
            $hql,
            '/\\b(SOME|ANY|ALL)\\s+INDICES\\s*\\(([^()]+)\\)/i',
            '$1 (SELECT INDEX(_cf_ix) FROM $2 _cf_ix)'
        );
        $hql = self::pregReplaceOutside(
            $hql,
            '/\\b(SOME|ANY|ALL)\\s+ELEMENTS\\s*\\(([^()]+)\\)/i',
            '$1 (SELECT _cf_el FROM $2 _cf_el)'
        );

        // SELECT INDICES(path) [AS alias] → JOIN path + SELECT INDEX(alias)
        // (Hibernate docs put indices() mainly in WHERE; SELECT still appears in apps)
        $hql = self::pregReplaceOutside(
            $hql,
            '/\\bSELECT\\s+(DISTINCT\\s+)?INDICES\\s*\\(([^()]+)\\)(?:\\s+(?:AS\\s+)?([A-Za-z_]\\w*))?/i',
            static function ($m) use (&$ix) {
                $distinct = $m[1] ?? '';
                $path = \trim($m[2]);
                $as = isset($m[3]) && $m[3] !== '' ? ' AS ' . $m[3] : '';
                $alias = '_cf_ix' . ($ix++);
                // Mark join for a later pass via sentinel comment stripped after inject
                return 'SELECT ' . $distinct . 'INDEX(' . $alias . ')' . $as
                    . ' /*CF_IX_JOIN ' . $path . ' ' . $alias . '*/';
            }
        );
        // Inject JOINs just after the root FROM … alias
        if (\str_contains($hql, '/*CF_IX_JOIN')) {
            $hql = self::injectIndicesJoins($hql);
        }

        // Fallback: remaining INDICES(path) as index-column subquery (WHERE-shaped)
        $hql = self::pregReplaceOutside(
            $hql,
            '/\\bINDICES\\s*\\(([^()]+)\\)/i',
            '(SELECT INDEX(_cf_ix) FROM $1 _cf_ix)'
        );

        return $hql;
    }

    /** Expand /*CF_IX_JOIN path alias*\/ markers into JOIN clauses after FROM root. */
    private static function injectIndicesJoins(string $hql): string
    {
        $joins = [];
        $hql = \preg_replace_callback(
            '/\\s*\\/\\*CF_IX_JOIN\\s+(\\S+)\\s+(\\S+)\\s*\\*\\//',
            static function ($m) use (&$joins) {
                $joins[] = ' JOIN ' . $m[1] . ' ' . $m[2];
                return '';
            },
            $hql
        ) ?? $hql;
        if ($joins === []) {
            return $hql;
        }
        $joinSql = \implode('', $joins);
        // Insert after FROM Entity [AS] alias (first root only)
        $injected = \preg_replace(
            '/\\bFROM\\s+\\S+\\s+(?:AS\\s+)?[A-Za-z_]\\w*/i',
            '$0' . $joinSql,
            $hql,
            1,
            $count
        );
        return $count > 0 ? ($injected ?? $hql) : ($hql . $joinSql);
    }

    /**
     * Best-effort Hibernate/CF → Doctrine ports (semantic approx OK).
     * All pattern work is string-literal safe.
     */
    public static function rewriteHibernateIdioms(string $hql): string
    {
        // FETCH JOIN variants before plain JOIN rewrites
        $hql = self::pregReplaceOutside($hql, '/\\bINNER\\s+JOIN\\s+FETCH\\b/i', 'JOIN FETCH');
        $hql = self::pregReplaceOutside(
            $hql,
            '/\\b(LEFT|RIGHT)\\s+OUTER\\s+JOIN\\s+FETCH\\b/i',
            '$1 JOIN FETCH'
        );
        $hql = self::pregReplaceOutside($hql, '/\\bINNER\\s+JOIN\\b/i', 'JOIN');
        $hql = self::pregReplaceOutside(
            $hql,
            '/\\b(LEFT|RIGHT)\\s+OUTER\\s+JOIN\\b/i',
            '$1 JOIN'
        );
        // CROSS JOIN Entity → comma join (DQL has no CROSS JOIN keyword)
        $hql = self::pregReplaceOutside($hql, '/\\bCROSS\\s+JOIN\\b/i', ',');

        // Hibernate `FROM x, IN(x.coll) alias` → `FROM x JOIN x.coll alias`
        $hql = self::pregReplaceOutside(
            $hql,
            '/,\\s*IN\\s*\\(([^()]+)\\)\\s+([A-Za-z_]\\w*)\\b/i',
            ' JOIN $1 $2'
        );
        // Also: `FROM IN(x.coll) alias` (rare root) → `FROM …` not valid; leave for DQL error.
        // Leading form without comma: `IN(x.coll) alias` after FROM entity handled above.

        // SQL-ish JOIN … ON → DQL JOIN … WITH
        $hql = self::pregReplaceOutside(
            $hql,
            '/\\b((?:LEFT|RIGHT)\\s+)?(?:INNER\\s+)?JOIN\\s+(FETCH\\s+)?(\\S+)(?:\\s+(?:AS\\s+)?([A-Za-z_]\\w*))?\\s+ON\\b/i',
            static function ($m) {
                $side = $m[1] ?? '';
                $fetch = $m[2] ?? '';
                $target = $m[3];
                $alias = isset($m[4]) && $m[4] !== '' ? ' ' . $m[4] : '';
                return \trim($side . 'JOIN ' . $fetch . $target . $alias) . ' WITH';
            }
        );

        $hql = self::pregReplaceOutside(
            $hql,
            '/\\bSIZE\\s*\\(\\s*ELEMENTS\\s*\\(([^()]+)\\)\\s*\\)/i',
            'SIZE($1)'
        );
        $hql = self::pregReplaceOutside(
            $hql,
            '/\\b(NOT\\s+)?IN\\s+ELEMENTS\\s*\\(([^()]+)\\)/i',
            '$1MEMBER OF $2'
        );
        $hql = self::pregReplaceOutside($hql, '/\\bNOT\\s+MEMBER\\s+OF\\b/i', 'NOT MEMBER OF');
        $hql = self::pregReplaceOutside(
            $hql,
            '/\\bELEMENTS\\s*\\(([^()]+)\\)\\s+IS\\s+(NOT\\s+)?EMPTY\\b/i',
            '$1 IS $2EMPTY'
        );
        $hql = self::pregReplaceOutside(
            $hql,
            '/\\bEMPTY\\s*\\(\\s*ELEMENTS\\s*\\(([^()]+)\\)\\s*\\)/i',
            '$1 IS EMPTY'
        );
        $hql = self::pregReplaceOutside($hql, '/\\bEMPTY\\s*\\(([^()]+)\\)/i', '$1 IS EMPTY');
        // Quantified ELEMENTS before bare strip (Hibernate WHERE forms)
        $hql = self::pregReplaceOutside(
            $hql,
            '/\\bEXISTS\\s+ELEMENTS\\s*\\(([^()]+)\\)/i',
            '$1 IS NOT EMPTY'
        );
        $hql = self::pregReplaceOutside(
            $hql,
            '/\\b(SOME|ANY|ALL)\\s+ELEMENTS\\s*\\(([^()]+)\\)/i',
            '$1 (SELECT _cf_el FROM $2 _cf_el)'
        );
        $hql = self::pregReplaceOutside($hql, '/\\bELEMENTS\\s*\\(([^()]+)\\)/i', '$1');

        // CF / Hibernate boolean words in predicates (not inside strings — already safe)
        $hql = self::pregReplaceOutside($hql, '/\\bYES\\b/i', 'true');
        $hql = self::pregReplaceOutside($hql, '/\\bNO\\b/i', 'false');

        // str(x) → CONCAT(x, '')
        $hql = self::pregReplaceOutside($hql, '/\\bSTR\\s*\\(([^()]+)\\)/i', "CONCAT($1, '')");

        // FETCH FIRST n ROW[S] ONLY → LIMIT n (DB2/SQL:2008 style)
        $hql = self::pregReplaceOutside(
            $hql,
            '/\\bFETCH\\s+FIRST\\s+(\\d+)\\s+ROWS?\\s+ONLY\\b/i',
            'LIMIT $1'
        );

        // cast(x as string/integer/…) — normalize type aliases for custom CAST fn
        $hql = self::pregReplaceOutside(
            $hql,
            '/\\bCAST\\s*\\(\\s*([^()]+?)\\s+AS\\s+(string|text|char|varchar|integer|int|long|bigint|float|double|boolean|bool|date|datetime|timestamp)\\s*\\)/i',
            static function ($m) {
                $type = \strtolower($m[2]);
                $map = [
                    'string' => 'string', 'text' => 'string', 'char' => 'string', 'varchar' => 'string',
                    'integer' => 'integer', 'int' => 'integer', 'long' => 'bigint', 'bigint' => 'bigint',
                    'float' => 'float', 'double' => 'double',
                    'boolean' => 'boolean', 'bool' => 'boolean',
                    'date' => 'date', 'datetime' => 'datetime', 'timestamp' => 'datetime',
                ];
                $t = $map[$type] ?? $type;
                return 'CAST(' . \trim($m[1]) . ' AS ' . $t . ')';
            }
        );

        // TYPE(alias) / CLASS(alias) [=|<>|!=] Entity → alias INSTANCE OF Entity
        // (inequality ≈ NOT INSTANCE OF — best-effort Hibernate port)
        // Full-string replace: entity name is often a quoted literal, which
        // pregReplaceOutside would split away from TYPE(...)=.
        $hql = \preg_replace(
            '/\\b(?:TYPE|CLASS)\\s*\\(\\s*([^()]+)\\s*\\)\\s*(<>|!=)\\s*[\'"]?([A-Za-z_][\\w.]*)[\'"]?/i',
            'NOT ($1 INSTANCE OF $3)',
            $hql
        ) ?? $hql;
        $hql = \preg_replace(
            '/\\b(?:TYPE|CLASS)\\s*\\(\\s*([^()]+)\\s*\\)\\s*=\\s*[\'"]?([A-Za-z_][\\w.]*)[\'"]?/i',
            '$1 INSTANCE OF $2',
            $hql
        ) ?? $hql;

        // NULLS FIRST/LAST — strip (DQL has no equivalent; better than failing)
        $hql = self::pregReplaceOutside($hql, '/\\s+NULLS\\s+(FIRST|LAST)\\b/i', '');

        // Normalize index() → INDEX() for DQL list index function
        $hql = self::pregReplaceOutside($hql, '/\\bindex\\s*\\(/i', 'INDEX(');

        // ILIKE → LIKE (case folding via LOWER when ignorecase option set separately)
        $hql = self::pregReplaceOutside($hql, '/\\bILIKE\\b/i', 'LIKE');

        // SELECT [DISTINCT] OBJECT(alias) → SELECT [DISTINCT] alias (Hibernate)
        $hql = self::pregReplaceOutside(
            $hql,
            '/\\bOBJECT\\s*\\(\\s*([A-Za-z_]\\w*)\\s*\\)/i',
            '$1'
        );

        // ORDER BY … ASCENDING/DESCENDING → ASC/DESC
        $hql = self::pregReplaceOutside($hql, '/\\bASCENDING\\b/i', 'ASC');
        $hql = self::pregReplaceOutside($hql, '/\\bDESCENDING\\b/i', 'DESC');

        // alias.class = Entity / alias IS OF Entity → INSTANCE OF (Hibernate)
        $hql = \preg_replace(
            '/\\b([A-Za-z_]\\w*)\\.class\\s*(<>|!=)\\s*[\'"]?([A-Za-z_][\\w.]*)[\'"]?/i',
            'NOT ($1 INSTANCE OF $3)',
            $hql
        ) ?? $hql;
        $hql = \preg_replace(
            '/\\b([A-Za-z_]\\w*)\\.class\\s*=\\s*[\'"]?([A-Za-z_][\\w.]*)[\'"]?/i',
            '$1 INSTANCE OF $2',
            $hql
        ) ?? $hql;
        $hql = \preg_replace(
            '/\\b([A-Za-z_]\\w*)\\s+IS\\s+OF\\s+(?:TYPE\\s+)?[\'"]?([A-Za-z_][\\w.]*)[\'"]?/i',
            '$1 INSTANCE OF $2',
            $hql
        ) ?? $hql;

        // SELECT [DISTINCT] TOP n … / FIRST n … → SELECT … LIMIT n
        $hql = self::pregReplaceOutside(
            $hql,
            '/\\bSELECT\\s+(DISTINCT\\s+)?TOP\\s+(\\d+)\\b/i',
            'SELECT $1/*CF_TOP $2*/'
        );
        $hql = self::pregReplaceOutside(
            $hql,
            '/\\bSELECT\\s+(DISTINCT\\s+)?FIRST\\s+(\\d+)\\b/i',
            'SELECT $1/*CF_TOP $2*/'
        );
        if (\str_contains($hql, '/*CF_TOP')) {
            if (\preg_match('/\\/\\*CF_TOP\\s+(\\d+)\\s*\\*\\//', $hql, $tm)) {
                $n = $tm[1];
                $hql = \preg_replace('/\\s*\\/\\*CF_TOP\\s+\\d+\\s*\\*\\//', '', $hql, 1) ?? $hql;
                if (!\preg_match('/\\bLIMIT\\s+\\d+\\b/i', $hql)) {
                    $hql .= ' LIMIT ' . $n;
                }
            }
        }

        return $hql;
    }

    /**
     * Hibernate `SELECT NEW list(a, b, …)` → `SELECT a, b, …` (scalar multi-select).
     */
    public static function rewriteNewList(string $hql): string
    {
        if (!\preg_match('/\\bnew\\s+list\\s*\\(/i', $hql, $mm, \PREG_OFFSET_CAPTURE)) {
            return $hql;
        }
        $openParen = (int) $mm[0][1] + \strlen($mm[0][0]) - 1;
        $close = self::matchingParen($hql, $openParen);
        if ($close === null) {
            return $hql;
        }
        $inner = \substr($hql, $openParen + 1, $close - $openParen - 1);
        $parts = self::splitMapArgs($inner);
        if ($parts === []) {
            return $hql;
        }
        if (!\preg_match('/^(\\s*SELECT\\s+)(DISTINCT\\s+)?/i', $hql, $sm)) {
            return $hql;
        }
        $selectPrefix = $sm[1] . ($sm[2] ?? '');
        $afterClose = \substr($hql, $close + 1);
        return self::normalize($selectPrefix . \implode(', ', \array_map('trim', $parts)) . $afterClose);
    }

    /**
     * Pull trailing LIMIT/OFFSET out of HQL (not valid DQL) into meta for Query::setMaxResults.
     * @return array{hql:string,maxresults?:int,offset?:int}
     */
    public static function extractLimitOffset(string $hql): array
    {
        $out = ['hql' => $hql];
        $hql = self::replaceOutsideStrings($hql, static function (string $chunk) use (&$out): string {
            if (\preg_match('/\\bLIMIT\\s+(\\d+)\\b/i', $chunk, $m)) {
                $out['maxresults'] = (int) $m[1];
                $chunk = \preg_replace('/\\bLIMIT\\s+\\d+\\b/i', '', $chunk, 1) ?? $chunk;
            }
            if (\preg_match('/\\bOFFSET\\s+(\\d+)\\b/i', $chunk, $m)) {
                $out['offset'] = (int) $m[1];
                $chunk = \preg_replace('/\\bOFFSET\\s+\\d+\\b/i', '', $chunk, 1) ?? $chunk;
            }
            return $chunk;
        });
        $out['hql'] = self::normalize($hql);
        return $out;
    }

    /** UPDATE Entity SET / DELETE FROM Entity → ensure alias for DQL. */
    public static function ensureUpdateDeleteAlias(string $dql): string
    {
        // UPDATE FQCN SET → UPDATE FQCN e SET (skip if alias already present)
        if (\preg_match('/^UPDATE\\s+(\\S+)\\s+SET\\b/i', $dql)) {
            $dql = \preg_replace(
                '/^UPDATE\\s+(\\S+)\\s+SET\\b/i',
                'UPDATE $1 e SET',
                $dql,
                1
            ) ?? $dql;
            $dql = self::qualifyBareProps($dql, 'e');
        } elseif (\preg_match('/^UPDATE\\s+(\\S+)\\s+([A-Za-z_]\\w*)\\s+SET\\b/i', $dql, $m)
            && !\preg_match('/^(SET|WHERE)$/i', $m[2])) {
            $dql = self::qualifyBareProps($dql, $m[2]);
        }
        // DELETE FROM FQCN WHERE → DELETE FQCN e WHERE (DQL form)
        if (\preg_match('/^DELETE\\s+FROM\\s+(\\S+)\\b/i', $dql, $m)) {
            $ent = $m[1];
            $rest = \preg_replace('/^DELETE\\s+FROM\\s+\\S+/i', '', $dql, 1) ?? '';
            if (!\preg_match('/^\\s+[A-Za-z_]\\w*\\b/', $rest)
                || \preg_match('/^\\s+(WHERE|SET)\\b/i', $rest)) {
                $dql = 'DELETE ' . $ent . ' e' . $rest;
                $dql = self::qualifyBareProps($dql, 'e');
            } else {
                $dql = 'DELETE ' . $ent . $rest;
            }
        } elseif (\preg_match('/^DELETE\\s+(\\S+)\\s+([A-Za-z_]\\w*)\\b/i', $dql, $m)
            && !\preg_match('/^(FROM|WHERE)$/i', $m[2])) {
            $dql = self::qualifyBareProps($dql, $m[2]);
        }
        return $dql;
    }

    /**
     * `SELECT [DISTINCT] NEW Map(expr [AS alias], …) FROM …`
     * → `SELECT [DISTINCT] expr AS alias, … FROM …` with meta.map for struct hydration.
     *
     * @return array{hql:string,map:bool,keys:list<string>}
     */
    public static function rewriteNewMap(string $hql): array
    {
        if (!\preg_match('/\\bnew\\s+map\\s*\\(/i', $hql, $mm, \PREG_OFFSET_CAPTURE)) {
            return ['hql' => $hql, 'map' => false, 'keys' => []];
        }
        $openParen = (int) $mm[0][1] + \strlen($mm[0][0]) - 1; // position of '('
        $innerStart = $openParen + 1;
        $depth = 0;
        $n = \strlen($hql);
        $close = null;
        $inStr = null;
        for ($i = $openParen; $i < $n; $i++) {
            $c = $hql[$i];
            if ($inStr !== null) {
                if ($c === $inStr) {
                    $inStr = null;
                } elseif ($c === '\\') {
                    $i++;
                }
                continue;
            }
            if ($c === "'" || $c === '"') {
                $inStr = $c;
                continue;
            }
            if ($c === '(') {
                $depth++;
            } elseif ($c === ')') {
                $depth--;
                if ($depth === 0) {
                    $close = $i;
                    break;
                }
            }
        }
        if ($close === null) {
            throw new ExpressionException('ormExecuteQuery: unclosed NEW Map(…)');
        }
        $inner = \substr($hql, $innerStart, $close - $innerStart);
        $parts = self::splitMapArgs($inner);
        if ($parts === []) {
            throw new ExpressionException('ormExecuteQuery: empty NEW Map(…)');
        }
        $selectParts = [];
        $keys = [];
        $entityProjections = [];
        foreach ($parts as $idx => $part) {
            $part = \trim($part);
            $alias = null;
            $expr = $part;
            if (\preg_match('/^(.+?)\\s+AS\\s+([A-Za-z_]\\w*)\\s*$/is', $part, $am)) {
                $expr = \trim($am[1]);
                $alias = $am[2];
            } elseif (\preg_match('/([A-Za-z_]\\w*)\\s*$/', $part, $am)
                && !\preg_match('/\\)$/', \trim($part))) {
                // trailing ident as implicit alias when not a bare function call ending
                $alias = $am[1];
            }
            if ($alias === null || $alias === '') {
                $alias = 'col' . $idx;
            }
            $keys[] = $alias;
            $selectParts[] = $expr . ' AS ' . $alias;
            if (\preg_match('/^[a-z_]\w*$/iD', $expr)) {
                $entityProjections[$alias] = $expr;
            }
        }

        // Replace from start of SELECT … NEW Map(…) through closing paren
        if (!\preg_match('/^(\\s*SELECT\\s+)(DISTINCT\\s+)?/i', $hql, $sm, \PREG_OFFSET_CAPTURE)) {
            throw new ExpressionException('ormExecuteQuery: NEW Map requires SELECT');
        }
        $selectPrefix = $sm[1][0] . ($sm[2][0] ?? '');
        $afterClose = \substr($hql, $close + 1);
        $hql = $selectPrefix . \implode(', ', $selectParts) . $afterClose;
        $hql = self::normalize($hql);
        return ['hql' => $hql, 'map' => true, 'keys' => $keys, 'entity_projections' => $entityProjections];
    }

    /** @return list<string> */
    private static function splitMapArgs(string $inner): array
    {
        $parts = [];
        $buf = '';
        $depth = 0;
        $inStr = null;
        $n = \strlen($inner);
        for ($i = 0; $i < $n; $i++) {
            $c = $inner[$i];
            if ($inStr !== null) {
                $buf .= $c;
                if ($c === $inStr) {
                    $inStr = null;
                } elseif ($c === '\\' && $i + 1 < $n) {
                    $buf .= $inner[++$i];
                }
                continue;
            }
            if ($c === "'" || $c === '"') {
                $inStr = $c;
                $buf .= $c;
                continue;
            }
            if ($c === '(') {
                $depth++;
                $buf .= $c;
                continue;
            }
            if ($c === ')') {
                $depth--;
                $buf .= $c;
                continue;
            }
            if ($c === ',' && $depth === 0) {
                $parts[] = \trim($buf);
                $buf = '';
                continue;
            }
            $buf .= $c;
        }
        if (\trim($buf) !== '') {
            $parts[] = \trim($buf);
        }
        return $parts;
    }

    /**
     * Rewrite `a || b` token sequences to `CONCAT(a, b)` (DQL has no ||).
     * @param list<array{t:string,v:string}> $tokens
     * @return list<array{t:string,v:string}>
     */
    private static function rewriteConcatTokens(array $tokens): array
    {
        // Iteratively fold || until none remain
        $guard = 0;
        while ($guard++ < 64) {
            $idx = null;
            foreach ($tokens as $i => $tok) {
                if ($tok['t'] === 'op' && $tok['v'] === '||') {
                    $idx = $i;
                    break;
                }
            }
            if ($idx === null) {
                break;
            }
            // left expr: walk back skipping ws
            $l = $idx - 1;
            while ($l >= 0 && $tokens[$l]['t'] === 'ws') {
                $l--;
            }
            $r = $idx + 1;
            $n = \count($tokens);
            while ($r < $n && $tokens[$r]['t'] === 'ws') {
                $r++;
            }
            if ($l < 0 || $r >= $n) {
                throw new ExpressionException('ormExecuteQuery: invalid || concatenation');
            }
            // Expand left/right if parenthesized groups or dotted idents / strings / numbers
            [$lStart, $lEnd] = self::exprSpan($tokens, $l, true);
            [$rStart, $rEnd] = self::exprSpan($tokens, $r, false);
            $left = \array_slice($tokens, $lStart, $lEnd - $lStart + 1);
            $right = \array_slice($tokens, $rStart, $rEnd - $rStart + 1);
            $repl = \array_merge(
                [['t' => 'ident', 'v' => 'CONCAT'], ['t' => 'op', 'v' => '(']],
                $left,
                [['t' => 'op', 'v' => ','], ['t' => 'ws', 'v' => ' ']],
                $right,
                [['t' => 'op', 'v' => ')']]
            );
            \array_splice($tokens, $lStart, $rEnd - $lStart + 1, $repl);
        }
        return $tokens;
    }

    /**
     * @param list<array{t:string,v:string}> $tokens
     * @return array{0:int,1:int} start,end inclusive
     */
    private static function exprSpan(array $tokens, int $at, bool $leftward): array
    {
        if ($leftward) {
            if ($tokens[$at]['t'] === 'op' && $tokens[$at]['v'] === ')') {
                $depth = 0;
                for ($i = $at; $i >= 0; $i--) {
                    $v = $tokens[$i]['v'];
                    if ($tokens[$i]['t'] === 'op') {
                        if ($v === ')') {
                            $depth++;
                        } elseif ($v === '(') {
                            $depth--;
                            if ($depth === 0) {
                                // Include leading function/ident: CONCAT(…) not just (…)
                                $start = $i;
                                $k = $i - 1;
                                while ($k >= 0 && $tokens[$k]['t'] === 'ws') {
                                    $k--;
                                }
                                if ($k >= 0 && $tokens[$k]['t'] === 'ident') {
                                    $start = $k;
                                }
                                return [$start, $at];
                            }
                        }
                    }
                }
            }
            return [$at, $at];
        }
        if ($tokens[$at]['t'] === 'op' && $tokens[$at]['v'] === '(') {
            $depth = 0;
            $n = \count($tokens);
            for ($i = $at; $i < $n; $i++) {
                $v = $tokens[$i]['v'];
                if ($tokens[$i]['t'] === 'op') {
                    if ($v === '(') {
                        $depth++;
                    } elseif ($v === ')') {
                        $depth--;
                        if ($depth === 0) {
                            return [$at, $i];
                        }
                    }
                }
            }
        }
        // function call IDENT (
        if ($tokens[$at]['t'] === 'ident' && isset($tokens[$at + 1]) && $tokens[$at + 1]['v'] === '(') {
            return self::exprSpan($tokens, $at + 1, false);
        }
        // allow IDENT then ( already handled; dotted idents are one token
        return [$at, $at];
    }

    /** Map common Hibernate / CF / SQL dialect function names onto DQL. */
    public static function rewriteHibernateFunctions(string $dql): string
    {
        $dql = self::pregReplaceOutside($dql, '/\\bBIT_LENGTH\\s*\\(/i', 'LENGTH(');
        $dql = self::pregReplaceOutside($dql, '/\\bLEN\\s*\\(/i', 'LENGTH(');
        $dql = self::pregReplaceOutside($dql, '/\\bSUBSTR\\s*\\(/i', 'SUBSTRING(');
        $dql = self::pregReplaceOutside($dql, '/\\bUCASE\\s*\\(/i', 'UPPER(');
        $dql = self::pregReplaceOutside($dql, '/\\bLCASE\\s*\\(/i', 'LOWER(');
        $dql = self::pregReplaceOutside($dql, '/\\bILIKE\\b/i', 'LIKE');
        $dql = self::pregReplaceOutside($dql, '/\\bCURRENT_DATE\\b(?!\\s*\\()/i', 'CURRENT_DATE()');
        $dql = self::pregReplaceOutside($dql, '/\\bCURRENT_TIME\\b(?!\\s*\\()/i', 'CURRENT_TIME()');
        $dql = self::pregReplaceOutside(
            $dql,
            '/\\bCURRENT_TIMESTAMP\\b(?!\\s*\\()/i',
            'CURRENT_TIMESTAMP()'
        );
        $dql = self::pregReplaceOutside($dql, '/\\bGETDATE\\s*\\(\\s*\\)/i', 'CURRENT_TIMESTAMP()');
        $dql = self::pregReplaceOutside($dql, '/\\bNOW\\s*\\(\\s*\\)/i', 'CURRENT_TIMESTAMP()');
        // nvl / ifnull / isnull(a,b) → COALESCE
        $dql = self::pregReplaceOutside($dql, '/\\bNVL\\s*\\(/i', 'COALESCE(');
        $dql = self::pregReplaceOutside($dql, '/\\bIFNULL\\s*\\(/i', 'COALESCE(');
        $dql = self::pregReplaceOutside($dql, '/\\bISNULL\\s*\\(/i', 'COALESCE(');
        // SQL Server CHARINDEX(substr, str[, start]) ≈ LOCATE(substr, str)
        $dql = self::pregReplaceOutside($dql, '/\\bCHARINDEX\\s*\\(/i', 'LOCATE(');
        // MySQL/Oracle INSTR(str, substr) → LOCATE(substr, str) (arg flip)
        $dql = self::rewriteInstrToLocate($dql);
        // IIF(cond,a,b) / IF(cond,a,b) → CASE WHEN … THEN … ELSE … END
        $dql = self::rewriteIifIf($dql);
        return $dql;
    }

    /**
     * INSTR(haystack, needle) → LOCATE(needle, haystack).
     * Full-string scan (args often contain quotes that split replaceOutsideStrings).
     */
    private static function rewriteInstrToLocate(string $dql): string
    {
        $offset = 0;
        while (\preg_match('/\\bINSTR\\s*\\(/i', $dql, $m, \PREG_OFFSET_CAPTURE, $offset)) {
            $start = (int) $m[0][1];
            // Skip if inside a string literal
            if (self::offsetInString($dql, $start)) {
                $offset = $start + \strlen($m[0][0]);
                continue;
            }
            $open = $start + \strlen($m[0][0]) - 1;
            $close = self::matchingParen($dql, $open);
            if ($close === null) {
                break;
            }
            $inner = \substr($dql, $open + 1, $close - $open - 1);
            $args = self::splitMapArgs($inner);
            if (\count($args) >= 2) {
                $repl = 'LOCATE(' . \trim($args[1]) . ', ' . \trim($args[0]) . ')';
                $dql = \substr($dql, 0, $start) . $repl . \substr($dql, $close + 1);
                $offset = $start + \strlen($repl);
                continue;
            }
            $offset = $close + 1;
        }
        return $dql;
    }

    /** True if byte offset sits inside a quoted string. */
    private static function offsetInString(string $s, int $offset): bool
    {
        $inStr = null;
        $n = \min($offset, \strlen($s));
        for ($i = 0; $i < $n; $i++) {
            $c = $s[$i];
            if ($inStr !== null) {
                if ($c === $inStr) {
                    if ($i + 1 < $n && $s[$i + 1] === $inStr) {
                        $i++; // doubled quote
                        continue;
                    }
                    $inStr = null;
                } elseif ($c === '\\') {
                    $i++;
                }
                continue;
            }
            if ($c === "'" || $c === '"') {
                $inStr = $c;
            }
        }
        return $inStr !== null;
    }

    /** IIF(c,a,b) / IF(c,a,b) → CASE WHEN c THEN a ELSE b END (depth-0 commas). */
    private static function rewriteIifIf(string $dql): string
    {
        return self::replaceOutsideStrings($dql, static function (string $chunk): string {
            foreach (['IIF', 'IF'] as $fn) {
                $offset = 0;
                while (\preg_match('/\\b' . $fn . '\\s*\\(/i', $chunk, $m, \PREG_OFFSET_CAPTURE, $offset)) {
                    $start = (int) $m[0][1];
                    $open = $start + \strlen($m[0][0]) - 1;
                    $close = self::matchingParen($chunk, $open);
                    if ($close === null) {
                        break;
                    }
                    $inner = \substr($chunk, $open + 1, $close - $open - 1);
                    $args = self::splitMapArgs($inner);
                    if (\count($args) === 3) {
                        $repl = 'CASE WHEN ' . \trim($args[0]) . ' THEN ' . \trim($args[1])
                            . ' ELSE ' . \trim($args[2]) . ' END';
                        $chunk = \substr($chunk, 0, $start) . $repl . \substr($chunk, $close + 1);
                        $offset = $start + \strlen($repl);
                        continue;
                    }
                    $offset = $close + 1;
                }
            }
            return $chunk;
        });
    }

    /** @return int|null index of matching ')' for '(' at $open */
    private static function matchingParen(string $s, int $open): ?int
    {
        $n = \strlen($s);
        $depth = 0;
        $inStr = null;
        for ($i = $open; $i < $n; $i++) {
            $c = $s[$i];
            if ($inStr !== null) {
                if ($c === $inStr) {
                    $inStr = null;
                } elseif ($c === '\\') {
                    $i++;
                }
                continue;
            }
            if ($c === "'" || $c === '"') {
                $inStr = $c;
                continue;
            }
            if ($c === '(') {
                $depth++;
            } elseif ($c === ')') {
                $depth--;
                if ($depth === 0) {
                    return $i;
                }
            }
        }
        return null;
    }

    /**
     * Register YEAR/MONTH/DAY/… and CAST custom DQL functions on a Doctrine Configuration.
     */
    public static function registerDoctrineFunctions(object $config): void
    {
        if (!\is_object($config) || !\method_exists($config, 'addCustomDatetimeFunction')) {
            return;
        }
        if (!\class_exists(\Doctrine\ORM\Query\AST\Functions\FunctionNode::class, true)) {
            return;
        }
        foreach (['year', 'month', 'day', 'hour', 'minute', 'second'] as $name) {
            try {
                $config->addCustomDatetimeFunction($name, OrmHqlDateExtractFn::class);
            } catch (\Throwable $e) {
            }
        }
        OrmHqlDateExtractFn::$sqlNames = [
            'year' => 'YEAR', 'month' => 'MONTH', 'day' => 'DAY',
            'hour' => 'HOUR', 'minute' => 'MINUTE', 'second' => 'SECOND',
        ];
        if (\method_exists($config, 'addCustomStringFunction')
            && \class_exists(OrmHqlCastFn::class, false)) {
            try {
                $config->addCustomStringFunction('cast', OrmHqlCastFn::class);
            } catch (\Throwable $e) {
            }
        }
    }

    /**
     * @return list<array{t:string,v:string}>
     */
    private static function tokenize(string $hql): array
    {
        $out = [];
        $i = 0;
        $n = \strlen($hql);
        while ($i < $n) {
            $c = $hql[$i];
            if (\ctype_space($c)) {
                $j = $i + 1;
                while ($j < $n && \ctype_space($hql[$j])) {
                    $j++;
                }
                $out[] = ['t' => 'ws', 'v' => ' '];
                $i = $j;
                continue;
            }
            if ($c === "'" || $c === '"') {
                $q = $c;
                $j = $i + 1;
                $buf = $q;
                while ($j < $n) {
                    $ch = $hql[$j];
                    $buf .= $ch;
                    if ($ch === $q) {
                        // doubled quote escape
                        if ($j + 1 < $n && $hql[$j + 1] === $q) {
                            $buf .= $q;
                            $j += 2;
                            continue;
                        }
                        $j++;
                        break;
                    }
                    if ($ch === '\\' && $j + 1 < $n) {
                        $buf .= $hql[$j + 1];
                        $j += 2;
                        continue;
                    }
                    $j++;
                }
                $out[] = ['t' => 'string', 'v' => $buf];
                $i = $j;
                continue;
            }
            if ($c === '?') {
                $j = $i + 1;
                while ($j < $n && \ctype_digit($hql[$j])) {
                    $j++;
                }
                $out[] = ['t' => 'param', 'v' => \substr($hql, $i, $j - $i)];
                $i = $j;
                continue;
            }
            if ($c === ':' && $i + 1 < $n && (\ctype_alpha($hql[$i + 1]) || $hql[$i + 1] === '_')) {
                $j = $i + 1;
                while ($j < $n && (\ctype_alnum($hql[$j]) || $hql[$j] === '_')) {
                    $j++;
                }
                $out[] = ['t' => 'named', 'v' => \strtolower(\substr($hql, $i, $j - $i))];
                $i = $j;
                continue;
            }
            if (\ctype_digit($c) || ($c === '.' && $i + 1 < $n && \ctype_digit($hql[$i + 1]))) {
                $j = $i;
                while ($j < $n && (\ctype_digit($hql[$j]) || $hql[$j] === '.')) {
                    $j++;
                }
                $out[] = ['t' => 'number', 'v' => \substr($hql, $i, $j - $i)];
                $i = $j;
                continue;
            }
            if (\ctype_alpha($c) || $c === '_' || $c === '\\') {
                $j = $i;
                while ($j < $n) {
                    $ch = $hql[$j];
                    if (\ctype_alnum($ch) || $ch === '_' || $ch === '.' || $ch === '\\') {
                        $j++;
                        continue;
                    }
                    break;
                }
                $v = \substr($hql, $i, $j - $i);
                $out[] = ['t' => 'ident', 'v' => $v];
                $i = $j;
                continue;
            }
            // operators / punct (multi-char first)
            $two = $i + 1 < $n ? $c . $hql[$i + 1] : $c;
            if (\in_array($two, ['<=', '>=', '<>', '!=', '||'], true)) {
                $out[] = ['t' => 'op', 'v' => $two === '!=' ? '<>' : $two];
                $i += 2;
                continue;
            }
            $out[] = ['t' => 'op', 'v' => $c];
            $i++;
        }
        return $out;
    }

    /**
     * @param list<array{t:string,v:string}> $tokens
     * @param array<string,string> $aliases
     * @return list<array{t:string,v:string}>
     */
    private static function rewriteEntities(array $tokens, array $aliases): array
    {
        $out = [];
        $n = \count($tokens);
        $fromStop = ['where', 'join', 'left', 'right', 'inner', 'outer', 'order', 'group', 'having', 'set', 'union'];
        for ($i = 0; $i < $n; $i++) {
            $tok = $tokens[$i];
            if ($tok['t'] !== 'ident') {
                $out[] = $tok;
                continue;
            }
            $kw = \strtolower($tok['v']);
            // JOIN [FETCH] entity|assocPath
            if ($kw === 'join') {
                $out[] = $tok;
                $j = $i + 1;
                while ($j < $n && $tokens[$j]['t'] === 'ws') {
                    $out[] = $tokens[$j];
                    $j++;
                }
                if ($j < $n && $tokens[$j]['t'] === 'ident' && \strcasecmp($tokens[$j]['v'], 'fetch') === 0) {
                    $out[] = $tokens[$j];
                    $j++;
                    while ($j < $n && $tokens[$j]['t'] === 'ws') {
                        $out[] = $tokens[$j];
                        $j++;
                    }
                }
                // optional AS before target (rare) or after — resolve entity/assoc target only
                if ($j < $n && $tokens[$j]['t'] === 'ident' && \strcasecmp($tokens[$j]['v'], 'as') === 0) {
                    $out[] = $tokens[$j];
                    $j++;
                    while ($j < $n && $tokens[$j]['t'] === 'ws') {
                        $out[] = $tokens[$j];
                        $j++;
                    }
                }
                if ($j < $n && $tokens[$j]['t'] === 'ident') {
                    $tokens[$j]['v'] = self::resolveJoinTarget($tokens[$j]['v'], $aliases);
                    $out[] = $tokens[$j];
                    $j++;
                    // optional AS alias
                    while ($j < $n && $tokens[$j]['t'] === 'ws') {
                        $out[] = $tokens[$j];
                        $j++;
                    }
                    if ($j < $n && $tokens[$j]['t'] === 'ident' && \strcasecmp($tokens[$j]['v'], 'as') === 0) {
                        $out[] = $tokens[$j];
                        $j++;
                        while ($j < $n && $tokens[$j]['t'] === 'ws') {
                            $out[] = $tokens[$j];
                            $j++;
                        }
                    }
                    if ($j < $n && $tokens[$j]['t'] === 'ident'
                        && !\in_array(\strtolower($tokens[$j]['v']), ['where', 'join', 'left', 'right', 'inner', 'outer', 'order', 'group', 'having', 'with', 'on', 'set', 'and', 'or'], true)
                        && \strcasecmp($tokens[$j]['v'], 'index') !== 0
                        && \strcasecmp($tokens[$j]['v'], 'fetch') !== 0) {
                        // join alias — do not resolve
                        $out[] = $tokens[$j];
                        $j++;
                    }
                    // INDEX BY prop (Hibernate list index join)
                    while ($j < $n && $tokens[$j]['t'] === 'ws') {
                        $out[] = $tokens[$j];
                        $j++;
                    }
                    if ($j < $n && $tokens[$j]['t'] === 'ident' && \strcasecmp($tokens[$j]['v'], 'index') === 0) {
                        $out[] = $tokens[$j];
                        $j++;
                        while ($j < $n) {
                            if ($tokens[$j]['t'] === 'ident'
                                && \in_array(\strtolower($tokens[$j]['v']), ['where', 'join', 'left', 'right', 'inner', 'outer', 'order', 'group', 'having', 'with', 'on', 'set'], true)) {
                                break;
                            }
                            $out[] = $tokens[$j];
                            $j++;
                        }
                    }
                    $i = $j - 1;
                    continue;
                }
                $i = $j - 1;
                continue;
            }
            if ($kw === 'from' || $kw === 'update' || $kw === 'delete') {
                $out[] = $tok;
                $j = $i + 1;
                while ($j < $n && $tokens[$j]['t'] === 'ws') {
                    $out[] = $tokens[$j];
                    $j++;
                }
                if ($kw === 'delete' && $j < $n && $tokens[$j]['t'] === 'ident'
                    && \strcasecmp($tokens[$j]['v'], 'from') === 0) {
                    $i = $j - 1;
                    continue;
                }
                // FROM / UPDATE entity list: Entity [AS] alias {, Entity [AS] alias}*
                if ($kw === 'from') {
                    while ($j < $n) {
                        if ($tokens[$j]['t'] === 'ident'
                            && \in_array(\strtolower($tokens[$j]['v']), $fromStop, true)) {
                            break;
                        }
                        if ($tokens[$j]['t'] === 'ident') {
                            $name = $tokens[$j]['v'];
                            // skip AS keyword
                            if (\strcasecmp($name, 'as') === 0) {
                                $out[] = $tokens[$j];
                                $j++;
                                continue;
                            }
                            // Entity or assoc path (Hibernate `FROM Product p, p.category c`)
                            $tokens[$j]['v'] = self::resolveJoinTarget($name, $aliases);
                            $out[] = $tokens[$j];
                            $j++;
                            // optional alias
                            while ($j < $n && $tokens[$j]['t'] === 'ws') {
                                $out[] = $tokens[$j];
                                $j++;
                            }
                            if ($j < $n && $tokens[$j]['t'] === 'ident'
                                && \strcasecmp($tokens[$j]['v'], 'as') === 0) {
                                $out[] = $tokens[$j];
                                $j++;
                                while ($j < $n && $tokens[$j]['t'] === 'ws') {
                                    $out[] = $tokens[$j];
                                    $j++;
                                }
                            }
                            if ($j < $n && $tokens[$j]['t'] === 'ident'
                                && !\in_array(\strtolower($tokens[$j]['v']), $fromStop, true)
                                && \strcasecmp($tokens[$j]['v'], 'index') !== 0) {
                                // alias — do not resolve
                                $out[] = $tokens[$j];
                                $j++;
                            }
                            // INDEX BY …
                            while ($j < $n && $tokens[$j]['t'] === 'ws') {
                                $out[] = $tokens[$j];
                                $j++;
                            }
                            if ($j < $n && $tokens[$j]['t'] === 'ident'
                                && \strcasecmp($tokens[$j]['v'], 'index') === 0) {
                                $out[] = $tokens[$j];
                                $j++;
                                // copy through until comma or stop
                                while ($j < $n) {
                                    if ($tokens[$j]['t'] === 'op' && $tokens[$j]['v'] === ',') {
                                        break;
                                    }
                                    if ($tokens[$j]['t'] === 'ident'
                                        && \in_array(\strtolower($tokens[$j]['v']), $fromStop, true)) {
                                        break 2;
                                    }
                                    $out[] = $tokens[$j];
                                    $j++;
                                }
                            }
                            // comma → another entity
                            while ($j < $n && $tokens[$j]['t'] === 'ws') {
                                $out[] = $tokens[$j];
                                $j++;
                            }
                            if ($j < $n && $tokens[$j]['t'] === 'op' && $tokens[$j]['v'] === ',') {
                                $out[] = $tokens[$j];
                                $j++;
                                while ($j < $n && $tokens[$j]['t'] === 'ws') {
                                    $out[] = $tokens[$j];
                                    $j++;
                                }
                                continue; // next entity
                            }
                            break;
                        }
                        if ($tokens[$j]['t'] === 'op' && $tokens[$j]['v'] === ',') {
                            $out[] = $tokens[$j];
                            $j++;
                            while ($j < $n && $tokens[$j]['t'] === 'ws') {
                                $out[] = $tokens[$j];
                                $j++;
                            }
                            continue;
                        }
                        break;
                    }
                    $i = $j - 1;
                    continue;
                }
                // UPDATE / DELETE single entity
                if ($j < $n && $tokens[$j]['t'] === 'ident') {
                    $tokens[$j]['v'] = self::resolveEntity($tokens[$j]['v'], $aliases);
                    $out[] = $tokens[$j];
                    $i = $j;
                    continue;
                }
                $i = $j - 1;
                continue;
            }
            $out[] = $tok;
        }
        return $out;
    }

    /** @param array<string,string> $aliases */
    private static function resolveEntity(string $name, array $aliases): string
    {
        $key = \strtolower($name);
        if (isset($aliases[$key])) {
            return $aliases[$key];
        }
        if (\str_contains($name, '.')) {
            $fq = \str_replace('.', '\\', $name);
            $fk = \strtolower($fq);
            if (isset($aliases[$fk])) {
                return $aliases[$fk];
            }
            if (\class_exists($fq)) {
                return $fq;
            }
            $short = \strtolower(self::shortName($fq));
            if (isset($aliases[$short])) {
                return $aliases[$short];
            }
        }
        $short = \strtolower(self::shortName($name));
        if (isset($aliases[$short])) {
            return $aliases[$short];
        }
        return $name;
    }

    /**
     * JOIN/FROM target: association path `p.category` stays; bare/`Package.Entity` resolves.
     * Must not resolve `alias.prop` via shortName(prop) — prop often equals an entity name.
     * @param array<string,string> $aliases
     */
    private static function resolveJoinTarget(string $name, array $aliases): string
    {
        if (!\str_contains($name, '.') || \str_contains($name, '\\')) {
            return self::resolveEntity($name, $aliases);
        }
        $key = \strtolower($name);
        if (isset($aliases[$key])) {
            return $aliases[$key];
        }
        $fq = \str_replace('.', '\\', $name);
        if (isset($aliases[\strtolower($fq)])) {
            return $aliases[\strtolower($fq)];
        }
        $first = \strstr($name, '.', true) ?: '';
        // lowercase first segment → association (alias.prop); keep path
        if ($first !== '' && $first[0] === \strtolower($first[0])) {
            return $name;
        }
        // PascalCase Package.Entity
        return self::resolveEntity($name, $aliases);
    }

    /**
     * @param list<array{t:string,v:string}> $tokens
     * @return list<array{t:string,v:string}>
     */
    private static function rewritePositionalParams(array $tokens): array
    {
        $n = 0;
        foreach ($tokens as &$tok) {
            if ($tok['t'] !== 'param') {
                continue;
            }
            if ($tok['v'] === '?') {
                $n++;
                $tok['v'] = '?' . $n;
            } elseif (\preg_match('/^\\?(\\d+)$/', $tok['v'], $m)) {
                $n = \max($n, (int) $m[1]);
            }
        }
        unset($tok);
        return $tokens;
    }

    /** @param list<array{t:string,v:string}> $tokens */
    private static function joinTokens(array $tokens): string
    {
        $s = '';
        foreach ($tokens as $tok) {
            $s .= $tok['v'];
        }
        return \trim(\preg_replace('/\\s+/', ' ', $s) ?? $s);
    }

    /** A Hibernate path to a related identifier can read the owning foreign key directly. */
    public static function rewriteAssociationIdentifiers(string $dql, \Doctrine\ORM\EntityManagerInterface $em): string
    {
        $dql = self::rewriteImplicitAssociationQueries($dql, $em);
        $tokens = self::tokenize($dql);
        $paths = [];
        foreach ($tokens as $index => $token) {
            if ($token['t'] === 'ident' && \preg_match('/^(\w+)\.(\w+)\.(\w+)$/D', $token['v'], $path)) {
                $paths[$index] = \array_slice($path, 1);
            }
        }
        if ($paths === []) {
            return $dql;
        }

        $classes = self::aliasMetadata($tokens, $em);
        foreach ($paths as $index => [$alias, $field, $identifier]) {
            $owner = $classes[$alias] ?? null;
            if ($owner === null || !$owner->hasAssociation($field)) {
                continue;
            }
            $association = $owner->getAssociationMapping($field);
            if (!$association->isToOneOwningSide()) {
                continue;
            }
            $target = $em->getClassMetadata($association->targetEntity);
            if ($target->hasField($identifier) && $target->isIdentifier($identifier)) {
                $tokens[$index]['v'] = "IDENTITY($alias.$field, '$identifier')";
            }
        }
        return self::joinTokens($tokens);
    }

    private static function aliasMetadata(array $tokens, \Doctrine\ORM\EntityManagerInterface $em): array
    {
        $significant = \array_values(\array_filter($tokens, static fn ($token) => $token['t'] !== 'ws'));
        $classes = [];
        foreach ($significant as $index => $token) {
            if ($token['t'] !== 'ident' || !\in_array(\strtolower($token['v']), ['from', 'join', 'update'], true)) {
                continue;
            }
            $target = $significant[$index + 1] ?? null;
            $alias = $significant[$index + 2] ?? null;
            if ($alias !== null && \strcasecmp($alias['v'], 'as') === 0) {
                $alias = $significant[$index + 3] ?? null;
            }
            if (($target['t'] ?? null) !== 'ident' || ($alias['t'] ?? null) !== 'ident'
                || \in_array(\strtolower($alias['v']), self::KEYWORDS, true)) {
                continue;
            }
            $class = \ltrim($target['v'], '\\');
            if (\str_contains($class, '.')) {
                [$owner, $field] = \explode('.', $class, 2);
                $parent = $classes[$owner] ?? null;
                $class = $parent?->hasAssociation($field) ? $parent->getAssociationTargetClass($field) : '';
            }
            $name = $alias['v'];
            $metadata = $class !== '' && \class_exists($class, false) ? $em->getClassMetadata($class) : null;
            $classes[$name] = \array_key_exists($name, $classes) && $classes[$name] !== $metadata ? null : $metadata;
        }
        return $classes;
    }

    /** Project entity identifiers as scalars so each NEW MAP row can carry a managed reference. */
    public static function rewriteMapEntityProjections(
        string $dql,
        array $projections,
        \Doctrine\ORM\EntityManagerInterface $em
    ): array {
        if ($projections === []) {
            return [$dql, []];
        }
        $classes = self::aliasMetadata(self::tokenize($dql), $em);
        $entityColumns = [];
        $sequence = 0;
        foreach ($projections as $key => $alias) {
            $metadata = $classes[$alias] ?? null;
            if ($metadata === null) {
                continue;
            }
            $fields = [];
            $columns = [];
            foreach ($metadata->getIdentifierFieldNames() as $field) {
                do {
                    $column = 'cfMapId' . ++$sequence;
                } while (\stripos($dql, $column) !== false);
                $fields[$field] = $column;
                $expression = $metadata->hasAssociation($field) ? "IDENTITY($alias.$field)" : "$alias.$field";
                $columns[] = "$expression AS $column";
            }
            $match = '/\b' . \preg_quote($alias, '/') . '\s+AS\s+' . \preg_quote($key, '/') . '\b/i';
            $replaced = false;
            $dql = self::pregReplaceOutside($dql, $match, static function (array $part) use (&$replaced, $columns): string {
                if ($replaced) {
                    return $part[0];
                }
                $replaced = true;
                return \implode(', ', $columns);
            });
            if ($replaced) {
                $entityColumns[$key] = [$metadata->getName(), $fields];
            }
        }
        return [$dql, $entityColumns];
    }

    private static function rewriteImplicitAssociationQueries(string $dql, \Doctrine\ORM\EntityManagerInterface $em): string
    {
        if (!\str_contains($dql, '.') && \stripos($dql, 'exists') === false) {
            return $dql;
        }
        $tokens = self::tokenize($dql);
        $declaredAliases = [];
        self::replaceOutsideStrings($dql, static function (string $chunk) use (&$declaredAliases): string {
            \preg_match_all('~\b(?:FROM|JOIN)\s+[\w.\\\\]+\s+(?:AS\s+)?([a-z_]\w*)~i', $chunk, $matches);
            foreach ($matches[1] as $alias) {
                $declaredAliases[\strtolower($alias)] = true;
            }
            return $chunk;
        });
        $scopes = [];
        $previous = '';
        $sequence = 0;
        $allocateAlias = static function () use ($dql, &$sequence): string {
            do {
                $alias = 'cfAssociation' . ++$sequence;
            } while (\stripos($dql, $alias) !== false);
            return $alias;
        };

        foreach ($tokens as $index => $token) {
            if ($token['t'] === 'ws') {
                continue;
            }
            $word = \strtolower($token['v']);
            if ($word === '(') {
                $scopes[] = $previous === 'exists' ? $index + 1 : null;
            } elseif ($word === ')' && ($start = \array_pop($scopes)) !== null) {
                $query = self::joinTokens(\array_slice($tokens, $start, $index - $start));
                $lowered = self::rewriteSingleRootQuery($query, $em, $allocateAlias, $declaredAliases, true);
                if ($lowered !== $query) {
                    $tokens[$start]['v'] = $lowered;
                    for ($i = $start + 1; $i < $index; $i++) {
                        $tokens[$i]['v'] = '';
                    }
                }
            }
            $previous = $word;
        }
        return self::rewriteSingleRootQuery(self::joinTokens($tokens), $em, $allocateAlias, $declaredAliases, false);
    }

    /** Lower implicit association joins in a single-root SELECT with an optional WHERE clause. */
    private static function rewriteSingleRootQuery(
        string $query,
        \Doctrine\ORM\EntityManagerInterface $em,
        callable $allocateAlias,
        array $declaredAliases,
        bool $exists
    ): string {
        if (!\preg_match(
            '~^SELECT\s+(?<projection>(?:DISTINCT\s+)?[\w.]+)(?<resultAlias>\s+AS\s+\w+)?\s+FROM\s+(?<class>[\w\\\\]+)\s+(?:AS\s+)?(?<alias>[a-z_]\w*)(?<condition>\s+WHERE\b.*)?$~is',
            $query,
            $parts,
            PREG_UNMATCHED_AS_NULL
        ) || !\class_exists($parts['class'], false)) {
            return $query;
        }
        if (!$exists && \preg_match('/\(\s*SELECT\b/i', $parts['condition'] ?? '')) {
            return $query;
        }

        $class = $parts['class'];
        $sourceAlias = $parts['alias'];
        $root = $em->getClassMetadata($class);
        // Doctrine's parser uses a single alias registry even for sibling subqueries.
        $alias = $exists ? $allocateAlias() : $sourceAlias;
        $joins = [];
        $lowerPaths = static function (string $expression) use ($em, $sourceAlias, $alias, $root, &$joins, $allocateAlias, $declaredAliases): string {
            $tokens = self::tokenize($expression);
            foreach ($tokens as &$token) {
                if ($token['t'] !== 'ident' || \in_array(\strtolower($token['v']), self::KEYWORDS, true)) {
                    continue;
                }
                $path = \explode('.', $token['v']);
                if (\strcasecmp($path[0], $sourceAlias) === 0) {
                    \array_shift($path);
                } elseif (isset($declaredAliases[\strtolower($path[0])])) {
                    continue;
                }
                $owner = $alias;
                $type = $root;
                while (\count($path) > 1 && $type->hasAssociation($path[0])) {
                    $field = \array_shift($path);
                    $association = $type->getAssociationMapping($field);
                    $type = $em->getClassMetadata($association->targetEntity);
                    $associationPath = $owner . '.' . $field;
                    if (\count($path) === 1 && $association->isToOneOwningSide()
                        && $type->hasField($path[0]) && $type->isIdentifier($path[0])) {
                        $token['v'] = "IDENTITY($associationPath, '$path[0]')";
                        continue 2;
                    }
                    $joins[$associationPath] ??= $allocateAlias();
                    $owner = $joins[$associationPath];
                }
                if ($path === []) {
                    $token['v'] = $alias;
                } elseif (\count($path) === 1 && ($type->hasField($path[0]) || $type->hasAssociation($path[0]))) {
                    $token['v'] = $owner . '.' . $path[0];
                }
            }
            unset($token);
            return self::joinTokens($tokens);
        };

        $select = $lowerPaths($parts['projection']);
        if (!$exists) {
            $select .= $parts['resultAlias'] ?? '';
        }
        $condition = $lowerPaths($parts['condition'] ?? '');
        $from = ' FROM ' . $class . ' ' . $alias;
        foreach ($joins as $path => $joinAlias) {
            $from .= ' JOIN ' . $path . ' ' . $joinAlias;
        }
        // A projection alias has no effect on EXISTS. Doctrine rejects AS on a simple path here.
        return 'SELECT ' . $select . $from . ($condition === '' ? '' : ' ' . $condition);
    }

    public static function ensureSelect(string $dql): string
    {
        $dql = \ltrim($dql);
        if (!\preg_match('/^FROM\\b/i', $dql)) {
            return $dql;
        }
        if (
            \preg_match('/^FROM\\s+(\\S+)\\s+(?:AS\\s+)?([A-Za-z_]\\w*)\\b/i', $dql, $m)
            && !\preg_match(
                '/^(WHERE|JOIN|LEFT|RIGHT|INNER|OUTER|FETCH|ORDER|GROUP|HAVING|SET|ON)$/i',
                $m[2]
            )
        ) {
            return 'SELECT ' . $m[2] . ' ' . $dql;
        }
        $out = \preg_replace('/^FROM\\s+(\\S+)/i', 'SELECT e FROM $1 e', $dql, 1) ?? $dql;
        return self::qualifyBareProps($out, 'e');
    }

    public static function qualifyBareProps(string $dql, string $alias): string
    {
        $kw = 'WHERE|AND|OR|ORDER\\s+BY|GROUP\\s+BY|HAVING|SET|,';
        $skip = 'ASC|DESC|NULL|TRUE|FALSE|NOT|IN|LIKE|BETWEEN|IS|EXISTS|SELECT|FROM|JOIN|'
            . 'LEFT|RIGHT|INNER|OUTER|FETCH|AS|ON|WITH|CASE|WHEN|THEN|ELSE|END|DISTINCT|NEW|OBJECT|'
            . 'ALL|ANY|SOME|MEMBER|OF|EMPTY|BOTH|LEADING|TRAILING|INDEX|BY|ESCAPE|CONCAT|'
            . 'COUNT|SUM|AVG|MIN|MAX|SIZE|LENGTH|LOWER|UPPER|ABS|MOD|SQRT|COALESCE|NULLIF|'
            . 'CURRENT_DATE|CURRENT_TIME|CURRENT_TIMESTAMP|CAST|IDENTITY|TRIM|SUBSTRING|LOCATE|'
            . 'YEAR|MONTH|DAY|HOUR|MINUTE|SECOND|BIT_AND|BIT_OR|DATE_ADD|DATE_SUB|DATE_DIFF';
        return self::replaceOutsideStrings($dql, static function (string $chunk) use ($alias, $kw, $skip): string {
            return \preg_replace_callback(
                '/\\b(' . $kw . ')\\s+([A-Za-z_]\\w*)\\b(?!\\s*\\()(?!\\.)/i',
                static function ($m) use ($alias, $skip) {
                    if (\preg_match('/^(' . $skip . ')$/i', $m[2])) {
                        return $m[0];
                    }
                    return $m[1] . ' ' . $alias . '.' . $m[2];
                },
                $chunk
            ) ?? $chunk;
        });
    }

    /**
     * Hibernate/CF `COUNT(*)` / `COUNT(DISTINCT *)` → DQL `COUNT([DISTINCT ]alias)`.
     */
    public static function rewriteCountStar(string $dql): string
    {
        if (!\preg_match('/\\bCOUNT\\s*\\(\\s*(DISTINCT\\s+)?\\*\\s*\\)/i', $dql)) {
            return $dql;
        }
        $dql = self::ensureFromAlias($dql);
        $alias = self::rootAlias($dql) ?? 'e';
        return self::pregReplaceOutside(
            $dql,
            '/\\bCOUNT\\s*\\(\\s*(DISTINCT\\s+)?\\*\\s*\\)/i',
            'COUNT($1' . $alias . ')'
        );
    }

    /** FROM Entity WHERE… → FROM Entity e WHERE… when no alias present. */
    public static function ensureFromAlias(string $dql): string
    {
        return \preg_replace_callback(
            '/\\bFROM\\s+(\\S+)(?=\\s+(WHERE|JOIN|LEFT|RIGHT|INNER|OUTER|FETCH|ORDER|GROUP|HAVING|SET)\\b|\\s*$)/i',
            static function ($m) {
                return 'FROM ' . $m[1] . ' e';
            },
            $dql,
            1
        ) ?? $dql;
    }

    public static function rootAlias(string $dql): ?string
    {
        if (
            \preg_match(
                '/\\bFROM\\s+\\S+\\s+(?:AS\\s+)?([A-Za-z_]\\w*)\\b/i',
                $dql,
                $m
            )
            && !\preg_match(
                '/^(WHERE|JOIN|LEFT|RIGHT|INNER|OUTER|FETCH|ORDER|GROUP|HAVING|SET|ON)$/i',
                $m[1]
            )
        ) {
            return $m[1];
        }
        return null;
    }

    /** Wrap ORDER BY identifiers with LOWER() when ignorecase option is set. */
    public static function applyIgnoreCaseOrderBy(string $dql): string
    {
        if (!\preg_match('/\\bORDER\\s+BY\\b/i', $dql)) {
            return $dql;
        }
        return \preg_replace_callback(
            '/\\bORDER\\s+BY\\s+(.+?)(?=\\s*$|\\s+LIMIT\\b)/is',
            static function ($m) {
                $parts = \preg_split('/\\s*,\\s*/', \trim($m[1])) ?: [];
                $out = [];
                foreach ($parts as $p) {
                    if (\preg_match('/^(.+?)(\\s+(?:ASC|DESC))?$/i', \trim($p), $pm)) {
                        $expr = \trim($pm[1]);
                        $dir = $pm[2] ?? '';
                        if (!\preg_match('/^LOWER\\s*\\(/i', $expr)) {
                            $expr = 'LOWER(' . $expr . ')';
                        }
                        $out[] = $expr . $dir;
                    } else {
                        $out[] = $p;
                    }
                }
                return 'ORDER BY ' . \implode(', ', $out);
            },
            $dql,
            1
        ) ?? $dql;
    }

    private static function shortName(string $class): string
    {
        $class = \str_replace('.', '\\', $class);
        $p = \strrpos($class, '\\');
        return $p === false ? $class : \substr($class, $p + 1);
    }
}

// Only when Doctrine is present (optional catalog dep)
if (\class_exists(\Doctrine\ORM\Query\AST\Functions\FunctionNode::class, true)) {

/**
 * Custom DQL date extract (YEAR/MONTH/…) for Hibernate ports.
 * SQLite uses strftime; other platforms use YEAR()/MONTH()/….
 */
class OrmHqlDateExtractFn extends \Doctrine\ORM\Query\AST\Functions\FunctionNode
{
    /** @var array<string,string> */
    public static array $sqlNames = [];

    /** @var mixed */
    public $dateExpression = null;

    private string $fn = 'year';

    public function parse(\Doctrine\ORM\Query\Parser $parser): void
    {
        $lexer = $parser->getLexer();
        $this->fn = \strtolower((string) ($lexer->lookahead->value ?? 'year'));
        $parser->match(\Doctrine\ORM\Query\TokenType::T_IDENTIFIER);
        $parser->match(\Doctrine\ORM\Query\TokenType::T_OPEN_PARENTHESIS);
        $this->dateExpression = $parser->ArithmeticPrimary();
        $parser->match(\Doctrine\ORM\Query\TokenType::T_CLOSE_PARENTHESIS);
    }

    public function getSql(\Doctrine\ORM\Query\SqlWalker $sqlWalker): string
    {
        $expr = $this->dateExpression->dispatch($sqlWalker);
        $sqlFn = self::$sqlNames[$this->fn] ?? \strtoupper($this->fn);
        $platform = $sqlWalker->getConnection()->getDatabasePlatform();
        if (\str_contains($platform::class, 'SQLite')) {
            $fmt = match ($this->fn) {
                'month' => '%m',
                'day' => '%d',
                'hour' => '%H',
                'minute' => '%M',
                'second' => '%S',
                default => '%Y',
            };
            return 'CAST(strftime(\'' . $fmt . '\', ' . $expr . ') AS INTEGER)';
        }
        return $sqlFn . '(' . $expr . ')';
    }
}

/**
 * CAST(expr AS type) for Hibernate/CF ports — emits SQL CAST.
 */
class OrmHqlCastFn extends \Doctrine\ORM\Query\AST\Functions\FunctionNode
{
    /** @var mixed */
    public $expression = null;
    public string $type = 'string';

    public function parse(\Doctrine\ORM\Query\Parser $parser): void
    {
        $parser->match(\Doctrine\ORM\Query\TokenType::T_IDENTIFIER);
        $parser->match(\Doctrine\ORM\Query\TokenType::T_OPEN_PARENTHESIS);
        $this->expression = $parser->ArithmeticPrimary();
        $parser->match(\Doctrine\ORM\Query\TokenType::T_AS);
        $lexer = $parser->getLexer();
        $this->type = \strtolower((string) ($lexer->lookahead->value ?? 'string'));
        $parser->match(\Doctrine\ORM\Query\TokenType::T_IDENTIFIER);
        // optional (len)
        if ($lexer->isNextToken(\Doctrine\ORM\Query\TokenType::T_OPEN_PARENTHESIS)) {
            $parser->match(\Doctrine\ORM\Query\TokenType::T_OPEN_PARENTHESIS);
            $parser->ArithmeticPrimary();
            $parser->match(\Doctrine\ORM\Query\TokenType::T_CLOSE_PARENTHESIS);
        }
        $parser->match(\Doctrine\ORM\Query\TokenType::T_CLOSE_PARENTHESIS);
    }

    public function getSql(\Doctrine\ORM\Query\SqlWalker $sqlWalker): string
    {
        $expr = $this->expression->dispatch($sqlWalker);
        $sqlType = match ($this->type) {
            'integer', 'int' => 'INTEGER',
            'bigint', 'long' => 'BIGINT',
            'float', 'double' => 'DOUBLE',
            'boolean', 'bool' => 'BOOLEAN',
            'date' => 'DATE',
            'datetime', 'timestamp' => 'DATETIME',
            default => 'CHAR',
        };
        $platform = $sqlWalker->getConnection()->getDatabasePlatform();
        if (\str_contains($platform::class, 'SQLite') && $sqlType === 'DATETIME') {
            $sqlType = 'TEXT';
        }
        if (\str_contains($platform::class, 'SQLite') && $sqlType === 'BOOLEAN') {
            $sqlType = 'INTEGER';
        }
        return 'CAST(' . $expr . ' AS ' . $sqlType . ')';
    }
}

} // end Doctrine-gated classes
