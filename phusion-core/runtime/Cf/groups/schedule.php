<?php
/**
 * Cf runtime group: schedule — cfschedule + cron runner.
 *
 * Persist tasks under {app_root}/.phusion/schedule.json.
 * Run due work with: php Cf/cron.php   (crontab every minute is enough)
 *
 * Actions: update|delete|run|pause|resume|list|tick
 * Interval: daily|weekly|monthly|<seconds>
 * operation=HTTPRequest (default): hits url= or includes path/file.
 */
namespace Cf;

final class Schedule
{
    use Attrs;

    /** @param array<string,mixed> $attrs */
    public static function run(string $action = 'update', array $attrs = [])
    {
        $action = \strtolower(\trim($action !== '' ? $action : (string) self::atr($attrs, 'action', 'update')));
        return match ($action) {
            'update', 'create', 'add' => self::update($attrs),
            'delete', 'remove' => self::delete($attrs),
            'run', 'execute' => self::runNow($attrs),
            'pause' => self::setPaused($attrs, true),
            'resume' => self::setPaused($attrs, false),
            'list' => self::listTasks($attrs),
            'tick', 'cron' => self::tick($attrs),
            default => throw new ExpressionException('cfschedule: unsupported action "' . $action . '"'),
        };
    }

    /**
     * Execute every due task. Returns number of tasks started.
     *
     * @param array<string,mixed> $attrs
     */
    public static function tick(array $attrs = []): int
    {
        $store = self::load();
        $now = \time();
        $ran = 0;
        $changed = false;
        foreach ($store['tasks'] as $name => &$task) {
            if (!empty($task['paused'])) {
                continue;
            }
            if (!self::isDue($task, $now)) {
                continue;
            }
            try {
                self::executeTask($task);
                $task['lastrun'] = $now;
                $task['lasterror'] = null;
                $task['nextrun'] = self::computeNextRun($task, $now);
                $ran++;
                $changed = true;
            } catch (\Throwable $e) {
                $task['lasterror'] = $e->getMessage();
                $task['lastrun'] = $now;
                $task['nextrun'] = self::computeNextRun($task, $now);
                $changed = true;
            }
        }
        unset($task);
        if ($changed) {
            self::save($store);
        }
        return $ran;
    }

    /** @param array<string,mixed> $attrs */
    private static function update(array $attrs): bool
    {
        $name = \trim((string) self::atr($attrs, 'task', self::atr($attrs, 'name', '')));
        if ($name === '') {
            throw new ExpressionException('cfschedule: task name required');
        }
        $store = self::load();
        $existing = $store['tasks'][$name] ?? [];
        $interval = self::atr($attrs, 'interval', $existing['interval'] ?? 'daily');
        $task = [
            'name' => $name,
            'operation' => (string) self::atr($attrs, 'operation', $existing['operation'] ?? 'HTTPRequest'),
            'url' => (string) self::atr($attrs, 'url', $existing['url'] ?? ''),
            'path' => (string) self::atr($attrs, 'path', $existing['path'] ?? ''),
            'file' => (string) self::atr($attrs, 'file', $existing['file'] ?? ''),
            'interval' => \is_numeric($interval) ? (0 + $interval) : \strtolower((string) $interval),
            'startdate' => (string) self::atr($attrs, 'startdate', $existing['startdate'] ?? ''),
            'starttime' => (string) self::atr($attrs, 'starttime', $existing['starttime'] ?? ''),
            'enddate' => (string) self::atr($attrs, 'enddate', $existing['enddate'] ?? ''),
            'endtime' => (string) self::atr($attrs, 'endtime', $existing['endtime'] ?? ''),
            'requesttimeout' => (int) self::atr($attrs, 'requesttimeout', $existing['requesttimeout'] ?? 60),
            'username' => (string) self::atr($attrs, 'username', $existing['username'] ?? ''),
            'password' => (string) self::atr($attrs, 'password', $existing['password'] ?? ''),
            'resolveurl' => self::truthy(self::atr($attrs, 'resolveurl', $existing['resolveurl'] ?? false), false),
            'publish' => self::truthy(self::atr($attrs, 'publish', $existing['publish'] ?? false), false),
            'paused' => (bool) ($existing['paused'] ?? false),
            'lastrun' => $existing['lastrun'] ?? null,
            'lasterror' => $existing['lasterror'] ?? null,
            'nextrun' => null,
            'created' => $existing['created'] ?? \time(),
            'updated' => \time(),
        ];
        $task['nextrun'] = self::computeNextRun($task, \time());
        $store['tasks'][$name] = $task;
        self::save($store);
        return true;
    }

    /** @param array<string,mixed> $attrs */
    private static function delete(array $attrs): bool
    {
        $name = \trim((string) self::atr($attrs, 'task', self::atr($attrs, 'name', '')));
        if ($name === '') {
            throw new ExpressionException('cfschedule: task name required');
        }
        $store = self::load();
        unset($store['tasks'][$name]);
        self::save($store);
        return true;
    }

    /** @param array<string,mixed> $attrs */
    private static function runNow(array $attrs): bool
    {
        $name = \trim((string) self::atr($attrs, 'task', self::atr($attrs, 'name', '')));
        if ($name === '') {
            throw new ExpressionException('cfschedule: task name required');
        }
        $store = self::load();
        if (!isset($store['tasks'][$name])) {
            throw new ExpressionException('cfschedule: unknown task "' . $name . '"');
        }
        $task = &$store['tasks'][$name];
        self::executeTask($task);
        $task['lastrun'] = \time();
        $task['lasterror'] = null;
        $task['nextrun'] = self::computeNextRun($task, \time());
        self::save($store);
        return true;
    }

    /** @param array<string,mixed> $attrs */
    private static function setPaused(array $attrs, bool $paused): bool
    {
        $name = \trim((string) self::atr($attrs, 'task', self::atr($attrs, 'name', '')));
        if ($name === '') {
            throw new ExpressionException('cfschedule: task name required');
        }
        $store = self::load();
        if (!isset($store['tasks'][$name])) {
            throw new ExpressionException('cfschedule: unknown task "' . $name . '"');
        }
        $store['tasks'][$name]['paused'] = $paused;
        if (!$paused) {
            $store['tasks'][$name]['nextrun'] = self::computeNextRun($store['tasks'][$name], \time());
        }
        self::save($store);
        return true;
    }

    /**
     * @param array<string,mixed> $attrs
     * @return list<array<string,mixed>>
     */
    private static function listTasks(array $attrs): array
    {
        $store = self::load();
        return \array_values($store['tasks']);
    }

    /** @param array<string,mixed> $task */
    private static function isDue(array $task, int $now): bool
    {
        if (!empty($task['enddate']) || !empty($task['endtime'])) {
            $end = self::combineDateTime($task['enddate'] ?? '', $task['endtime'] ?? '23:59:59');
            if ($end !== null && $now > $end) {
                return false;
            }
        }
        if (!empty($task['startdate']) || !empty($task['starttime'])) {
            $start = self::combineDateTime($task['startdate'] ?? '', $task['starttime'] ?? '00:00:00');
            if ($start !== null && $now < $start && empty($task['lastrun'])) {
                // first run not yet reached
            }
        }
        $next = $task['nextrun'] ?? null;
        if ($next === null) {
            $next = self::computeNextRun($task, $now - 1);
        }
        return $next !== null && $now >= (int) $next;
    }

    /** @param array<string,mixed> $task */
    private static function computeNextRun(array $task, int $from): ?int
    {
        $interval = $task['interval'] ?? 'daily';
        $start = self::combineDateTime($task['startdate'] ?? '', $task['starttime'] ?? '') ?? $from;
        if ($start > $from && empty($task['lastrun'])) {
            return $start;
        }
        $base = !empty($task['lastrun']) ? (int) $task['lastrun'] : $start;

        if (\is_int($interval) || (\is_string($interval) && \ctype_digit($interval))) {
            $secs = \max(1, (int) $interval);
            $next = $base + $secs;
            return $next < $from ? $from : $next;
        }

        $iv = \strtolower((string) $interval);
        $tod = self::timeOfDaySeconds($task['starttime'] ?? '00:00:00');
        $day = \strtotime('today', $from) + $tod;
        if ($iv === 'daily' || $iv === 'once') {
            if ($day <= $base || $day <= $from) {
                $day = \strtotime('tomorrow', $from) + $tod;
            }
            return $day;
        }
        if ($iv === 'weekly') {
            $day = \strtotime('next monday', $from) + $tod;
            // keep weekday of start if known
            if ($start > 0) {
                $w = (int) \date('N', $start);
                $cur = (int) \date('N', $from);
                $add = ($w - $cur + 7) % 7;
                if ($add === 0) {
                    $candidate = \strtotime('today', $from) + $tod;
                    $day = ($candidate > $base && $candidate > $from) ? $candidate : ($candidate + 7 * 86400);
                } else {
                    $day = \strtotime('today', $from) + $add * 86400 + $tod;
                }
            }
            return $day;
        }
        if ($iv === 'monthly') {
            $d = (int) \date('j', $start > 0 ? $start : $from);
            $candidate = \mktime(
                (int) \date('G', \strtotime('today') + $tod),
                (int) \date('i', \strtotime('today') + $tod),
                0,
                (int) \date('n', $from),
                \min($d, (int) \date('t', $from)),
                (int) \date('Y', $from)
            );
            if ($candidate <= $base || $candidate <= $from) {
                $n = (int) \date('n', $from) + 1;
                $y = (int) \date('Y', $from);
                if ($n > 12) {
                    $n = 1;
                    $y++;
                }
                $candidate = \mktime(
                    (int) \floor($tod / 3600),
                    (int) \floor(($tod % 3600) / 60),
                    0,
                    $n,
                    \min($d, (int) \date('t', \mktime(0, 0, 0, $n, 1, $y))),
                    $y
                );
            }
            return $candidate;
        }
        // unknown → treat as daily
        return \strtotime('tomorrow', $from) + $tod;
    }

    /** @param array<string,mixed> $task */
    private static function executeTask(array $task): void
    {
        $op = \strtolower((string) ($task['operation'] ?? 'httprequest'));
        $timeout = \max(1, (int) ($task['requesttimeout'] ?? 60));
        $url = (string) ($task['url'] ?? '');
        $path = (string) ($task['path'] ?? '');
        $file = (string) ($task['file'] ?? '');

        if ($file !== '' || $path !== '') {
            $script = \rtrim($path, "/\\");
            if ($file !== '') {
                $script = ($script !== '' ? $script . DIRECTORY_SEPARATOR : '') . $file;
            }
            if (!\is_file($script)) {
                // try app root relative
                $root = self::appRoot();
                $alt = $root . DIRECTORY_SEPARATOR . \ltrim($script, "/\\");
                if (\is_file($alt)) {
                    $script = $alt;
                }
            }
            if (!\is_file($script)) {
                throw new ExpressionException('cfschedule: script not found: ' . $script);
            }
            $prev = \getcwd();
            @\chdir(\dirname($script));
            try {
                (static function ($__cf_sched_script) {
                    include $__cf_sched_script;
                })($script);
            } finally {
                if ($prev) {
                    @\chdir($prev);
                }
            }
            return;
        }

        if ($url === '') {
            throw new ExpressionException('cfschedule: url or path/file required for task "' . ($task['name'] ?? '') . '"');
        }

        // Local PHP path disguised as url
        if (!\preg_match('#^https?://#i', $url) && \preg_match('/\\.php(\\?|$)/i', $url)) {
            $script = $url;
            $qpos = \strpos($script, '?');
            if ($qpos !== false) {
                \parse_str(\substr($script, $qpos + 1), $qs);
                foreach ($qs as $k => $v) {
                    $_GET[$k] = $v;
                }
                $script = \substr($script, 0, $qpos);
            }
            $root = self::appRoot();
            if (!\is_file($script)) {
                $alt = $root . DIRECTORY_SEPARATOR . \ltrim($script, "/\\");
                if (\is_file($alt)) {
                    $script = $alt;
                }
            }
            if (\is_file($script)) {
                include $script;
                return;
            }
        }

        if (!\preg_match('#^https?://#i', $url)) {
            throw new ExpressionException('cfschedule: invalid url: ' . $url);
        }

        if (\function_exists('curl_init')) {
            $ch = \curl_init($url);
            \curl_setopt_array($ch, [
                CURLOPT_RETURNTRANSFER => true,
                CURLOPT_FOLLOWLOCATION => true,
                CURLOPT_TIMEOUT => $timeout,
                CURLOPT_USERAGENT => 'phusion-schedule/1.0',
            ]);
            $user = (string) ($task['username'] ?? '');
            $pass = (string) ($task['password'] ?? '');
            if ($user !== '') {
                \curl_setopt($ch, CURLOPT_USERPWD, $user . ':' . $pass);
            }
            $body = \curl_exec($ch);
            $err = \curl_error($ch);
            $code = (int) \curl_getinfo($ch, CURLINFO_HTTP_CODE);
            \curl_close($ch);
            if ($body === false) {
                throw new ExpressionException('cfschedule: HTTP failed: ' . $err);
            }
            if ($code >= 400) {
                throw new ExpressionException('cfschedule: HTTP ' . $code . ' from ' . $url);
            }
            if (!empty($task['publish']) && $path !== '' && $file !== '') {
                $out = \rtrim($path, "/\\") . DIRECTORY_SEPARATOR . $file;
                $dir = \dirname($out);
                if (!\is_dir($dir)) {
                    @\mkdir($dir, 0775, true);
                }
                @\file_put_contents($out, $body);
            }
            return;
        }

        $ctx = \stream_context_create(['http' => ['timeout' => $timeout, 'ignore_errors' => true]]);
        $body = @\file_get_contents($url, false, $ctx);
        if ($body === false) {
            throw new ExpressionException('cfschedule: HTTP failed for ' . $url);
        }
    }

    private static function timeOfDaySeconds(string $t): int
    {
        $t = \trim($t);
        if ($t === '') {
            return 0;
        }
        if (\preg_match('/^(\\d{1,2}):(\\d{2})(?::(\\d{2}))?\\s*(am|pm)?$/i', $t, $m)) {
            $h = (int) $m[1];
            $i = (int) $m[2];
            $s = (int) ($m[3] ?? 0);
            $ampm = \strtolower($m[4] ?? '');
            if ($ampm === 'pm' && $h < 12) {
                $h += 12;
            }
            if ($ampm === 'am' && $h === 12) {
                $h = 0;
            }
            return $h * 3600 + $i * 60 + $s;
        }
        $ts = \strtotime('1970-01-01 ' . $t);
        return $ts ? ((int) \date('G', $ts) * 3600 + (int) \date('i', $ts) * 60 + (int) \date('s', $ts)) : 0;
    }

    private static function combineDateTime(string $date, string $time): ?int
    {
        $date = \trim($date);
        $time = \trim($time);
        if ($date === '' && $time === '') {
            return null;
        }
        if ($date === '') {
            $date = \date('Y-m-d');
        }
        if ($time === '') {
            $time = '00:00:00';
        }
        $ts = \strtotime($date . ' ' . $time);
        return $ts !== false ? $ts : null;
    }

    private static function appRoot(): string
    {
        if (!empty($GLOBALS['app_root'])) {
            return (string) $GLOBALS['app_root'];
        }
        if (\defined('__CF_APP_ROOT__')) {
            return (string) __CF_APP_ROOT__;
        }
        return (string) (\getcwd() ?: \sys_get_temp_dir());
    }

    private static function storePath(): string
    {
        $dir = \rtrim(self::appRoot(), "/\\") . DIRECTORY_SEPARATOR . '.phusion';
        if (!\is_dir($dir)) {
            @\mkdir($dir, 0775, true);
        }
        return $dir . DIRECTORY_SEPARATOR . 'schedule.json';
    }

    /** @return array{tasks: array<string,array<string,mixed>>} */
    private static function load(): array
    {
        $path = self::storePath();
        if (!\is_file($path)) {
            return ['tasks' => []];
        }
        $data = \json_decode((string) \file_get_contents($path), true);
        if (!\is_array($data) || !isset($data['tasks']) || !\is_array($data['tasks'])) {
            return ['tasks' => []];
        }
        return ['tasks' => $data['tasks']];
    }

    /** @param array{tasks: array<string,array<string,mixed>>} $store */
    private static function save(array $store): void
    {
        $path = self::storePath();
        $json = \json_encode($store, JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES);
        if ($json === false) {
            throw new ExpressionException('cfschedule: failed to encode store');
        }
        if (\file_put_contents($path, $json . "\n", LOCK_EX) === false) {
            throw new ExpressionException('cfschedule: failed to write ' . $path);
        }
    }
}
