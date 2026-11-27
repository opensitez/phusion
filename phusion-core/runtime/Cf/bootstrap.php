<?php
/**
 * Cf runtime bootstrap — safe to require from every generated file.
 * Loads once per request; further requires are no-ops (same or different path).
 *
 * $GLOBALS['cf_runtime_groups'] = list of groups to load; null loads all present.
 *
 * Optional Composer libs (dompdf, …): loads the first existing
 *   Cf/vendor/autoload.php  or  app_root/vendor/autoload.php
 */
if (\defined('CF_RUNTIME_LOADED')) {
    return;
}
\define('CF_RUNTIME_LOADED', 1);

// Converted-app root (parent of Cf/). All root-relative includes use this.
if (!\defined('PHUSION_APP')) {
    \define('PHUSION_APP', \dirname(__DIR__));
}
if (empty($GLOBALS['app_root'])) {
    $GLOBALS['app_root'] = PHUSION_APP;
}

foreach ([
    __DIR__ . '/vendor/autoload.php',
    \dirname(__DIR__) . '/vendor/autoload.php',
] as $__cfAutoload) {
    if (\is_file($__cfAutoload)) {
        require_once $__cfAutoload;
        break;
    }
}
unset($__cfAutoload);

$cfGroups = $GLOBALS['cf_runtime_groups'] ?? $GLOBALS['__cf_runtime_groups'] ?? null;
$dir = __DIR__ . '/groups';
// Order matters: auth before rest; cache/async/net are independent of each other.
$all = [
    'core', 'struct', 'array', 'date', 'query', 'sql', 'xml',
    'io', 'media', 'cache', 'async', 'net', 'auth', 'crypto', 'pdf', 'spreadsheet', 'report',
    'schedule', 'search', 'orm', 'ui', 'app', 'meta', 'rest',
];
$want = $cfGroups === null ? $all : $cfGroups;
foreach ($all as $g) {
    if (!\in_array($g, $want, true)) {
        continue;
    }
    // ORM HQL translator ships beside orm.php (not a separate GROUP_ORDER entry)
    if ($g === 'orm') {
        $hql = $dir . '/orm_hql.php';
        if (\is_file($hql)) {
            require_once $hql;
        }
    }
    $path = $dir . '/' . $g . '.php';
    if (\is_file($path)) {
        require_once $path;
    }
}
