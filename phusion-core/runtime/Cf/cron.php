#!/usr/bin/env php
<?php
/**
 * phusion schedule runner — invoke from system cron, e.g.:
 *
 *   * * * * * php /path/to/app/Cf/cron.php >> /var/log/cf-cron.log 2>&1
 *
 * Or with an explicit app root:
 *
 *   php Cf/cron.php --app=/var/www/myapp
 *
 * Loads `.phusion/schedule.json` (written by <cfschedule action="update">) and
 * executes every due task (HTTP url or local path/file).
 */
$app = null;
foreach ($argv ?? [] as $i => $arg) {
    if ($i === 0) {
        continue;
    }
    if (\str_starts_with($arg, '--app=')) {
        $app = \substr($arg, 6);
    } elseif ($arg === '--app' && isset($argv[$i + 1])) {
        $app = $argv[$i + 1];
    } elseif ($arg === '-h' || $arg === '--help') {
        echo "Usage: php cron.php [--app=/path/to/app]\n";
        exit(0);
    }
}

if ($app !== null && $app !== '') {
    $GLOBALS['app_root'] = \rtrim($app, "/\\");
    if (!\defined('__CF_APP_ROOT__')) {
        \define('__CF_APP_ROOT__', $GLOBALS['app_root']);
    }
} elseif (empty($GLOBALS['app_root'])) {
    // Prefer parent of Cf/ when this file lives at app/Cf/cron.php
    $here = \dirname(__FILE__);
    $parent = \dirname($here);
    $GLOBALS['app_root'] = \is_dir($parent) ? $parent : $here;
}

require_once __DIR__ . '/bootstrap.php';

$n = \Cf\Schedule::tick();
if (\PHP_SAPI === 'cli') {
    echo \date('c') . " cfschedule: ran {$n} task(s)\n";
}
exit(0);
