<?php
/**
 * Cf runtime group: cache — fragment/key cache + named locks.
 */
namespace Cf;

final class Cache
{
    use Attrs;

    private const PREFIX = 'cf_cache:';

    /**
     * Echoes and returns the (possibly cached) HTML for cache/content actions.
     * `timespan` is days (CF style, may be fractional), a DateInterval, or "d,h,m,s";
     * `seconds`/`ttl` give an explicit TTL in seconds.
     *
     * @param array<string,mixed> $attrs
     * @return mixed
     */
    public static function run(string $action, array $attrs = [], ?callable $body = null)
    {
        $action = \strtolower($action);
        $sub = \strtolower((string) self::atr($attrs, 'action', ''));
        if (\in_array($action, ['cache', 'content'], true) && $sub !== '') {
            $action = $sub;
        }
        $id = self::atr($attrs, 'key', self::atr($attrs, 'id'));
        $ttl = self::ttl($attrs);

        switch ($action) {
            case 'cache':
            case 'content':
            case 'optimal':
            case 'clientcache':
                if ($action === 'clientcache' || $action === 'optimal') {
                    self::clientHeaders($ttl);
                }
                if ($body === null) {
                    return '';
                }
                if ($action === 'clientcache') {
                    return self::capture($body, true);
                }
                $key = $id !== null && $id !== '' ? (string) $id
                    : 'page:' . ($_SERVER['HTTP_HOST'] ?? 'cli') . ($_SERVER['REQUEST_URI'] ?? '/' . \md5(\serialize(\get_included_files())));
                $hit = self::get($key);
                if (\is_string($hit)) {
                    echo $hit;
                    return $hit;
                }
                $html = self::capture($body, false);
                self::put($key, $html, $ttl);
                echo $html;
                return $html;
            case 'flush':
            case 'clear':
                $pattern = self::atr($attrs, 'expireurl');
                if ($pattern !== null && $pattern !== '') {
                    foreach (self::getAllIds() as $i) {
                        if (\fnmatch((string) $pattern, $i)) {
                            self::remove($i);
                        }
                    }
                    return true;
                }
                if ($id !== null && $id !== '') {
                    return self::remove((string) $id);
                }
                return self::clear();
            case 'put':
                if ($id === null || $id === '') {
                    throw new ExpressionException('cfcache put: id required');
                }
                return self::put((string) $id, self::atr($attrs, 'value'), $ttl);
            case 'get':
                if ($id === null || $id === '') {
                    throw new ExpressionException('cfcache get: id required');
                }
                return self::get((string) $id, self::atr($attrs, 'default'));
            default:
                throw new ExpressionException('cfcache: unsupported action ' . $action);
        }
    }

    /** @return mixed */
    public static function get($id, $default = null)
    {
        $id = (string) $id;
        if (self::apcu()) {
            $v = \apcu_fetch(self::PREFIX . $id, $ok);
            return $ok ? $v : $default;
        }
        $rec = self::read(self::file($id));
        return $rec !== null && $rec['id'] === $id ? $rec['v'] : $default;
    }

    public static function put($id, $value, $ttlSeconds = 3600): bool
    {
        $id = (string) $id;
        $ttl = \max(0, (int) $ttlSeconds);
        if (self::apcu()) {
            return (bool) \apcu_store(self::PREFIX . $id, $value, $ttl);
        }
        $file = self::file($id);
        $tmp = $file . '.' . \getmypid() . '.tmp';
        $rec = ['id' => $id, 'exp' => $ttl > 0 ? \time() + $ttl : 0, 'v' => $value];
        if (@\file_put_contents($tmp, \serialize($rec), LOCK_EX) === false) {
            return false;
        }
        return @\rename($tmp, $file);
    }

    public static function remove($id): bool
    {
        $id = (string) $id;
        if (self::apcu()) {
            return (bool) \apcu_delete(self::PREFIX . $id);
        }
        $f = self::file($id);
        return \is_file($f) && @\unlink($f);
    }

    public static function clear(): bool
    {
        if (self::apcu() && \class_exists('APCUIterator')) {
            foreach (new \APCUIterator('/^' . \preg_quote(self::PREFIX, '/') . '/') as $item) {
                \apcu_delete($item['key']);
            }
            return true;
        }
        foreach (\glob(self::dir() . '/*.cache') ?: [] as $f) {
            @\unlink($f);
        }
        return true;
    }

    /** @return string[] */
    public static function getAllIds(): array
    {
        $ids = [];
        if (self::apcu() && \class_exists('APCUIterator')) {
            foreach (new \APCUIterator('/^' . \preg_quote(self::PREFIX, '/') . '/') as $item) {
                $ids[] = \substr((string) $item['key'], \strlen(self::PREFIX));
            }
            return $ids;
        }
        foreach (\glob(self::dir() . '/*.cache') ?: [] as $f) {
            $rec = self::read($f);
            if ($rec !== null) {
                $ids[] = $rec['id'];
            }
        }
        return $ids;
    }

    private static function apcu(): bool
    {
        return \function_exists('apcu_fetch')
            && \filter_var(\ini_get('apc.enabled'), FILTER_VALIDATE_BOOLEAN)
            && (PHP_SAPI !== 'cli' || \filter_var(\ini_get('apc.enable_cli'), FILTER_VALIDATE_BOOLEAN));
    }

    private static function dir(): string
    {
        $d = \sys_get_temp_dir() . '/cf_cache';
        if (!\is_dir($d)) {
            @\mkdir($d, 0700, true);
        }
        return $d;
    }

    private static function file(string $id): string
    {
        return self::dir() . '/' . \md5($id) . '.cache';
    }

    /** @return array{id:string,exp:int,v:mixed}|null */
    private static function read(string $file): ?array
    {
        $raw = @\file_get_contents($file);
        if ($raw === false) {
            return null;
        }
        $rec = @\unserialize($raw, ['allowed_classes' => [ArrayValue::class, \stdClass::class]]);
        if (!\is_array($rec) || !isset($rec['id'], $rec['exp']) || !\array_key_exists('v', $rec)) {
            return null;
        }
        if ($rec['exp'] > 0 && $rec['exp'] < \time()) {
            @\unlink($file);
            return null;
        }
        return $rec;
    }

    /** @param array<string,mixed> $attrs */
    private static function ttl(array $attrs): int
    {
        foreach (['seconds', 'ttl'] as $k) {
            $v = self::atr($attrs, $k);
            if ($v !== null && $v !== '') {
                return \max(0, (int) $v);
            }
        }
        $ts = self::atr($attrs, 'timespan');
        if ($ts === null || $ts === '') {
            return 3600;
        }
        if ($ts instanceof \DateInterval) {
            return \max(0, (new \DateTimeImmutable('@0'))->add($ts)->getTimestamp());
        }
        if (\is_string($ts) && \str_contains($ts, ',')) {
            $p = \array_map('floatval', \explode(',', $ts) + [0, 0, 0, 0]);
            return \max(0, (int) \round($p[0] * 86400 + $p[1] * 3600 + $p[2] * 60 + $p[3]));
        }
        return \max(0, (int) \round((float) $ts * 86400));
    }

    private static function clientHeaders(int $ttl): void
    {
        if (PHP_SAPI !== 'cli' && !\headers_sent()) {
            \header('Cache-Control: private, max-age=' . $ttl);
            \header('Expires: ' . \gmdate('D, d M Y H:i:s', \time() + $ttl) . ' GMT');
        }
    }

    private static function capture(callable $body, bool $echo): string
    {
        \ob_start();
        try {
            $body();
            $html = (string) \ob_get_contents();
        } finally {
            \ob_end_clean();
        }
        if ($echo) {
            echo $html;
        }
        return $html;
    }
}

/** `<cflock>` — flock()-backed exclusive / readonly (shared) locks. */
final class Lock
{
    use Attrs;

    /** @var array<string,bool> locks held by this process (re-entrant) */
    private static array $held = [];

    /**
     * @param int|float|string|null $timeoutSeconds
     * @return mixed body result
     */
    public static function run(string $name, $timeoutSeconds, string $type, callable $body, string $scope = '')
    {
        $release = self::acquire($name, $timeoutSeconds, $type, $scope);
        try {
            return $body();
        } finally {
            $release();
        }
    }

    public static function acquire(string $name, $timeoutSeconds, string $type, string $scope = ''): \Closure
    {
        $type = \strtolower($type !== '' ? $type : 'exclusive');
        if (!\in_array($type, ['exclusive', 'readonly'], true)) {
            throw new ExpressionException('cflock: invalid type ' . $type);
        }
        $scope = \strtolower($scope);
        $key = $scope . ':' . $name;
        if ($scope === 'session' && \function_exists('session_id')) {
            $key .= ':' . \session_id();
        }
        if (isset(self::$held[$key])) {
            return static function (): void {};
        }
        $dir = \sys_get_temp_dir() . '/cf_locks';
        if (!\is_dir($dir)) {
            @\mkdir($dir, 0777, true);
        }
        $fh = @\fopen($dir . '/' . \md5($key) . '.lock', 'c');
        if ($fh === false) {
            throw new ExpressionException('cflock: unable to open lock file for ' . $name);
        }
        $timeout = $timeoutSeconds === null || $timeoutSeconds === '' ? 30.0 : (float) $timeoutSeconds;
        $deadline = \microtime(true) + $timeout;
        $op = ($type === 'readonly' ? LOCK_SH : LOCK_EX) | LOCK_NB;
        while (!\flock($fh, $op)) {
            if (\microtime(true) >= $deadline) {
                \fclose($fh);
                throw new ExpressionException('cflock: timeout of ' . $timeout . ' seconds expired waiting for lock "' . $name . '"');
            }
            \usleep(5000);
        }
        self::$held[$key] = true;
        return static function () use ($key, $fh): void {
            unset(self::$held[$key]);
            \flock($fh, LOCK_UN);
            \fclose($fh);
        };
    }

    /** @param int|float|string|null $timeout @return mixed */
    public static function with(string $name, $timeout, string $type, callable $body, string $scope = '')
    {
        return self::run($name, $timeout, $type, $body, $scope);
    }
}

/** `<cfhttp>` — cURL wrapper returning a CF-like result struct. */

function cache_get($id, $default = null)
{
    return Cache::get($id, $default);
}

function cache_put($id, $value, $ttlSeconds = 3600): bool
{
    return Cache::put($id, $value, $ttlSeconds);
}

function cache_remove($id): bool
{
    return Cache::remove($id);
}

function cache_clear(): bool
{
    return Cache::clear();
}

function cache_get_metadata($id): Struct
{
    $ids = Cache::getAllIds();
    $hit = \in_array((string) $id, $ids, true) || Cache::get($id, '__cf_miss__') !== '__cf_miss__';
    return new Struct([
        'id' => (string) $id,
        'hitcount' => $hit ? 1 : 0,
        'misscount' => $hit ? 0 : 1,
        'createdtime' => null,
        'lasthit' => null,
        'size' => 0,
        'cache_type' => 'phusion',
    ]);
}

function cache_get_properties($region = null): Struct
{
    return new Struct([
        'name' => (string) ($region ?? 'default'),
        'type' => 'phusion',
        'ids' => Cache::getAllIds(),
    ]);
}

function cache_set_properties($props, $region = null): bool
{
    // Accepted for Adobe parity; local cache has no durable region config.
    unset($props, $region);
    return true;
}
