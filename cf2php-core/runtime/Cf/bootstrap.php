<?php
/**
 * Cf runtime bootstrap — require once from converted apps (shared mode).
 * $GLOBALS['cf_runtime_groups'] = list of groups to load; null loads all present.
 */
$cfGroups = $GLOBALS['cf_runtime_groups'] ?? $GLOBALS['__cf_runtime_groups'] ?? null;
$dir = __DIR__ . '/groups';
$all = ['core','struct','array','date','query','sql','app'];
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
