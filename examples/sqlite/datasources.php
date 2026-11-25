<?php
/**
 * PDO datasource map for the SQLite demo.
 * Loaded automatically by cf2php runtime (app root / datasources.php).
 *
 * Swap `driver` / DSN fields to point the same CF name at MySQL, Postgres, etc.
 */
$root = $GLOBALS['__cf_app_root'] ?? __DIR__;

$GLOBALS['__cf_datasources'] = [
    // In-memory DB — one connection per request (cached by __cf_pdo).
    'demo' => [
        'driver' => 'sqlite',
        'path' => ':memory:',
    ],
    // File-backed alternative (uncomment to persist across runs under cfrun's temp tree):
    // 'demo' => [
    //     'driver' => 'sqlite',
    //     'path' => rtrim($root, '/\\') . '/data/demo.db',
    // ],
];

$GLOBALS['__cf_default_datasource'] = 'demo';
