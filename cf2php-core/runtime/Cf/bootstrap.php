<?php
/**
 * Cf runtime bootstrap — safe to require from every generated file.
 * Loads once per request; further requires are no-ops (same or different path).
 *
 * $GLOBALS['cf_runtime_groups'] = list of groups to load; null loads all present.
 */
if (\defined('CF_RUNTIME_LOADED')) {
    return;
}
\define('CF_RUNTIME_LOADED', 1);

$cfGroups = $GLOBALS['cf_runtime_groups'] ?? $GLOBALS['__cf_runtime_groups'] ?? null;
$dir = __DIR__ . '/groups';
// Order matters: auth before rest; cache/async/net are independent of each other.
$all = [
    'core', 'struct', 'array', 'date', 'query', 'sql', 'xml',
    'io', 'media', 'cache', 'async', 'net', 'auth', 'crypto',
    'ui', 'app', 'meta', 'rest',
];
$want = $cfGroups === null ? $all : $cfGroups;
foreach ($all as $g) {
    if (!\in_array($g, $want, true)) {
        continue;
    }
    $path = $dir . '/' . $g . '.php';
    if (\is_file($path)) {
        require_once $path;
    }
}
