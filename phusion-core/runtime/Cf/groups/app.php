<?php
/**
 * Cf runtime group: app — Kernel, Config, ApplicationScope, Request, component loading.
 * Source of truth; embedded into phusion.
 */
namespace Cf;

/* ─── Config (Application.cfc this.* / cfapplication) ─────────────────────── */

final class Config
{
    /** @var array<string,mixed> */
    private static $data = [
        'name' => '',
        'sessionManagement' => false,
        'sessionTimeout' => null,
        'applicationTimeout' => null,
        'datasource' => null,
        'datasources' => [],
    ];

    public static function all(): array
    {
        return self::$data;
    }

    /**
     * Application root directory (the supported API; prefer this over reading globals).
     * Resolution: Kernel::appRoot() → $GLOBALS['app_root'] → __CF_APP_ROOT__ → getcwd().
     * The $GLOBALS['app_root'] / __CF_APP_ROOT__ fallbacks are kept for backward compatibility only.
     */
    public static function appRoot(): string
    {
        $root = Kernel::appRoot();
        if ($root !== null && $root !== '') {
            return (string) $root;
        }
        if (!empty($GLOBALS['app_root'])) {
            return (string) $GLOBALS['app_root'];
        }
        if (\defined('__CF_APP_ROOT__') && __CF_APP_ROOT__ !== '') {
            return (string) __CF_APP_ROOT__;
        }
        $cwd = \getcwd();
        return $cwd !== false ? $cwd : '.';
    }

    public static function get(string $key, $default = null)
    {
        foreach (self::$data as $k => $v) {
            if (\strcasecmp((string) $k, $key) === 0) {
                return $v;
            }
        }
        return $default;
    }

    public static function set(string $key, $value): void
    {
        self::$data[$key] = $value;
    }

    /** Apply CF application settings (this.* / cfapplication). */
    public static function apply($opts): array
    {
        $opts = as_array($opts);
        if (!\is_array($opts)) {
            $opts = [];
        }
        foreach ($opts as $k => $v) {
            $lk = \strtolower((string) $k);
            if ($lk === 'name' || $lk === 'applicationname') {
                self::$data['name'] = (string) $v;
            } elseif ($lk === 'sessionmanagement') {
                self::$data['sessionManagement'] = to_bool($v);
            } elseif ($lk === 'sessiontimeout') {
                self::$data['sessionTimeout'] = $v;
            } elseif ($lk === 'applicationtimeout') {
                self::$data['applicationTimeout'] = $v;
            } elseif ($lk === 'datasource') {
                self::$data['datasource'] = $v;
            } elseif ($lk === 'datasources') {
                self::$data['datasources'] = $v;
            } elseif ($lk === 'clientmanagement') {
                self::$data['clientManagement'] = to_bool($v);
            } elseif ($lk === 'setclientcookies') {
                self::$data['setClientCookies'] = to_bool($v);
            } elseif ($lk === 'setdomaincookies') {
                self::$data['setDomainCookies'] = to_bool($v);
            } elseif ($lk === 'scriptprotect') {
                self::$data['scriptProtect'] = $v;
            } elseif ($lk === 'loginstorage') {
                self::$data['loginStorage'] = $v;
            } elseif ($lk === 'mappings') {
                self::$data['mappings'] = $v;
            } elseif ($lk === 'customtagpaths') {
                self::$data['customTagPaths'] = $v;
            } elseif ($lk === 'ormenabled') {
                self::$data['ormEnabled'] = to_bool($v);
            } elseif ($lk === 'ormsettings') {
                self::$data['ormSettings'] = $v;
            } elseif ($lk === 'serialization') {
                self::$data['serialization'] = $v;
            } elseif ($lk === 'enablenullsupport' || $lk === 'nullsupport') {
                self::$data['enableNullSupport'] = to_bool($v);
            } else {
                self::$data[(string) $k] = $v;
            }
        }

        // Apply scriptProtect scrubbing once settings are in.
        if (\array_key_exists('scriptProtect', self::$data) || \array_key_exists('scriptprotect', self::$data)) {
            script_protect_apply(self::$data['scriptProtect'] ?? self::$data['scriptprotect'] ?? null);
        }

        $name = (string) (self::$data['name'] ?? '');
        if ($name !== '') {
            if (!\defined('APP_NAME')) {
                \define('APP_NAME', $name);
            }
            if (\session_status() !== \PHP_SESSION_ACTIVE) {
                @\session_name('CFAPP_' . \preg_replace('/[^A-Za-z0-9]+/', '_', $name));
            }
        }

        ApplicationScope::bind($name !== '' ? $name : (Kernel::appName() ?: 'default'));

        if (!empty(self::$data['sessionManagement'])) {
            $timeout = self::$data['sessionTimeout'] ?? null;
            if ($timeout !== null && \is_numeric($timeout)) {
                @\ini_set('session.gc_maxlifetime', (string) (int) $timeout);
            }
            if (isset(self::$data['setClientCookies'])) {
                @\ini_set('session.use_cookies', to_bool(self::$data['setClientCookies']) ? '1' : '0');
            }
            if (!empty(self::$data['setDomainCookies']) && !empty($_SERVER['HTTP_HOST'])) {
                @\ini_set('session.cookie_domain', (string) $_SERVER['HTTP_HOST']);
            }
            if (\session_status() !== \PHP_SESSION_ACTIVE) {
                \session_start();
            }
        }

        if (isset(self::$data['sessionTimeout']) && self::$data['sessionTimeout'] !== null && !\defined('SESSION_TIMEOUT')) {
            \define('SESSION_TIMEOUT', self::$data['sessionTimeout']);
        }
        if (isset(self::$data['applicationTimeout']) && self::$data['applicationTimeout'] !== null && !\defined('APP_TIMEOUT')) {
            \define('APP_TIMEOUT', self::$data['applicationTimeout']);
        }

        $dss = self::$data['datasources'] ?? null;
        if ($dss !== null) {
            $map = as_array($dss);
            if (\is_array($map)) {
                foreach ($map as $dsnName => $cfg) {
                    Datasources::register((string) $dsnName, normalize_app_dsn($cfg));
                }
            }
        }
        $ds = self::$data['datasource'] ?? null;
        if ($ds !== null) {
            if (\is_string($ds) || \is_numeric($ds)) {
                Datasources::setDefault((string) $ds);
            } else {
                $cfg = as_array($ds);
                $n = map_get($cfg, ['name', 'datasource'], null);
                if ($n !== null) {
                    Datasources::setDefault((string) $n);
                    Datasources::register((string) $n, resolve_app_dsn($cfg));
                }
            }
        }

        // ORM bootstrap (optional Doctrine)
        $ormOn = !empty(self::$data['ormEnabled'])
            || isset(self::$data['ormSettings'])
            || isset(self::$data['ormsettings']);
        if ($ormOn && \class_exists(Orm::class, false)) {
            $ormCfg = as_array(self::$data['ormSettings'] ?? self::$data['ormsettings'] ?? []);
            if (!isset($ormCfg['datasource']) && isset(self::$data['datasource'])) {
                $ormCfg['datasource'] = self::$data['datasource'];
            }
            Orm::configure($ormCfg);
        }

        // Keep legacy bag in sync for get_application_settings during migration.
        $GLOBALS['app_settings'] = self::$data;
        return self::$data;
    }
}

/* ─── ApplicationScope (CF application scope — shared state) ──────────────── */

final class ApplicationScope implements \ArrayAccess, \IteratorAggregate, \Countable
{
    /** @var array<string,array<string,mixed>> */
    private static $scopes = [];
    /** @var string */
    private static $current = 'default';
    /** @var self|null */
    private static $instance = null;
    /** @var array<string,bool> */
    private static array $incompleteSnapshots = [];

    public static function bind(string $appName): void
    {
        $appName = $appName !== '' ? $appName : 'default';
        self::$current = $appName;
        Kernel::setAppName($appName);
        if (!isset(self::$scopes[$appName])) {
            self::$scopes[$appName] = self::loadPersisted($appName);
        }
        self::$instance = null;
    }

    public static function bag(): self
    {
        if (self::$instance === null) {
            self::$instance = new self();
        }
        return self::$instance;
    }

    /** CF application scope keys are case-insensitive. */
    private static function resolveKey(string $key): string
    {
        $data = self::$scopes[self::$current] ?? [];
        if (\array_key_exists($key, $data)) {
            return $key;
        }
        foreach ($data as $k => $_) {
            if (\is_string($k) && \strcasecmp($k, $key) === 0) {
                return $k;
            }
        }
        return $key;
    }

    public static function get(string $key, $default = null)
    {
        $data = &self::$scopes[self::$current];
        $k = self::resolveKey($key);
        return \array_key_exists($k, $data) ? $data[$k] : $default;
    }

    public static function set(string $key, $value): void
    {
        $k = self::resolveKey($key);
        self::$scopes[self::$current][$k] = $value;
        self::persist();
    }

    private static function storagePath(string $appName): string
    {
        $root = Kernel::appRoot() ?: \sys_get_temp_dir();
        $safe = \preg_replace('/[^A-Za-z0-9_\-]+/', '_', $appName);
        $dir = \rtrim((string) $root, "/\\") . DIRECTORY_SEPARATOR . '.phusion';
        if (!\is_dir($dir)) {
            @\mkdir($dir, 0777, true);
        }
        return $dir . DIRECTORY_SEPARATOR . 'appscope_' . $safe . '.json';
    }

    private static function loadPersisted(string $appName): array
    {
        if (\function_exists('apcu_fetch')) {
            $ok = false;
            $v = \apcu_fetch('cf_appscope_' . $appName, $ok);
            if ($ok && \is_array($v)) {
                return $v;
            }
        }
        $path = self::storagePath($appName);
        $file = @\fopen($path, 'rb');
        if ($file !== false) {
            try {
                $raw = \flock($file, LOCK_SH) ? \stream_get_contents($file) : false;
            } finally {
                \fclose($file);
            }
            $data = $raw !== false ? \json_decode($raw, true) : null;
            if (\is_array($data)) {
                if (($data['__phusion_appscope'] ?? null) === 1 && \is_array($data['values'] ?? null)) {
                    self::$incompleteSnapshots[$appName] = !($data['complete'] ?? false);
                    return $data['values'];
                }
                // Snapshots written before the completeness marker may have dropped application objects.
                self::$incompleteSnapshots[$appName] = !empty($data['onApplicationStart']);
                return $data;
            }
        }
        // A start flag alone cannot restore the application values it promised.
        self::$incompleteSnapshots[$appName] = true;
        return [];
    }

    private static function persist(): void
    {
        $appName = self::$current;
        $data = self::$scopes[$appName] ?? [];
        if (\function_exists('apcu_store')) {
            try {
                \apcu_store('cf_appscope_' . $appName, $data);
            } catch (\Throwable $e) {
                // PHP closures and other request-bound values cannot be serialized.
            }
        }
        // The JSON fallback must not turn a controller or bean factory into an array.
        $snapshot = \array_filter($data, self::canPersistJson(...));
        $encoded = \json_encode([
            '__phusion_appscope' => 1,
            'complete' => \count($snapshot) === \count($data),
            'values' => $snapshot,
        ]);
        if ($encoded !== false) {
            @\file_put_contents(self::storagePath($appName), $encoded, LOCK_EX);
        }
    }

    public static function requiresStartup(): bool
    {
        return self::$incompleteSnapshots[self::$current] ?? false;
    }

    public static function markStartupRestored(): void
    {
        unset(self::$incompleteSnapshots[self::$current]);
    }

    private static function canPersistJson(mixed $value, int $depth = 0): bool
    {
        if ($depth >= 128) {
            return false;
        }
        if ($value instanceof Struct || $value instanceof ArrayValue) {
            $value = $value->getArrayCopy();
        }
        if (!\is_array($value)) {
            return $value === null || \is_scalar($value);
        }
        foreach ($value as $entry) {
            if (!self::canPersistJson($entry, $depth + 1)) {
                return false;
            }
        }
        return true;
    }

    public function offsetExists($offset): bool
    {
        $data = self::$scopes[self::$current] ?? [];
        $k = self::resolveKey((string) $offset);
        return \array_key_exists($k, $data);
    }

    #[\ReturnTypeWillChange]
    public function &offsetGet($offset)
    {
        if (!isset(self::$scopes[self::$current])) {
            self::$scopes[self::$current] = [];
        }
        $k = self::resolveKey((string) $offset);
        if (!\array_key_exists($k, self::$scopes[self::$current])) {
            self::$scopes[self::$current][$k] = null;
        }
        return self::$scopes[self::$current][$k];
    }

    public function offsetSet($offset, $value): void
    {
        $k = self::resolveKey((string) $offset);
        self::$scopes[self::$current][$k] = $value;
        self::persist();
    }

    public function offsetUnset($offset): void
    {
        $k = self::resolveKey((string) $offset);
        unset(self::$scopes[self::$current][$k]);
        self::persist();
    }

    public function getIterator(): \Traversable
    {
        return new \ArrayIterator(self::$scopes[self::$current] ?? []);
    }

    public function count(): int
    {
        return \count(self::$scopes[self::$current] ?? []);
    }
}

/* ─── ClientScope (CF client scope — cookie id + file/APCu store) ─────────── */

final class ClientScope implements \ArrayAccess, \IteratorAggregate, \Countable
{
    private static ?self $instance = null;
    /** @var array<string,mixed> */
    private static array $data = [];
    private static string $id = '';
    private static bool $booted = false;
    private static bool $dirty = false;

    public static function bag(): self
    {
        self::boot();
        if (self::$instance === null) {
            self::$instance = new self();
        }
        return self::$instance;
    }

    public static function boot(): void
    {
        if (self::$booted) {
            return;
        }
        self::$booted = true;
        self::$id = self::resolveId();
        self::$data = self::load(self::$id);
        \register_shutdown_function(static function (): void {
            self::persist();
        });
    }

    private static function resolveId(): string
    {
        $cookie = $_COOKIE['cfid'] ?? $_COOKIE['CFID'] ?? $_COOKIE['cfclientid'] ?? '';
        if (\is_string($cookie) && \preg_match('/^[A-Za-z0-9_-]{8,64}$/', $cookie)) {
            return $cookie;
        }
        $id = \bin2hex(\random_bytes(16));
        if (!\headers_sent()) {
            $secure = request_is_secure();
            \setcookie('cfid', $id, [
                'expires' => \time() + 86400 * 90,
                'path' => '/',
                'secure' => $secure,
                'httponly' => true,
                'samesite' => 'Lax',
            ]);
        }
        $_COOKIE['cfid'] = $id;
        return $id;
    }

    /** @return array<string,mixed> */
    private static function load(string $id): array
    {
        if (\function_exists('apcu_fetch')) {
            $ok = false;
            $v = \apcu_fetch('cf_client_' . $id, $ok);
            if ($ok && \is_array($v)) {
                return $v;
            }
        }
        $path = self::storagePath($id);
        if (\is_file($path)) {
            $raw = @\file_get_contents($path);
            $data = $raw !== false ? \json_decode($raw, true) : null;
            if (\is_array($data)) {
                return $data;
            }
        }
        return [];
    }

    public static function persist(): void
    {
        if (!self::$booted || !self::$dirty) {
            return;
        }
        $id = self::$id;
        $data = self::$data;
        if (\function_exists('apcu_store')) {
            \apcu_store('cf_client_' . $id, $data, 86400 * 90);
        }
        $path = self::storagePath($id);
        @\file_put_contents($path, \json_encode($data), LOCK_EX);
        self::$dirty = false;
    }

    private static function storagePath(string $id): string
    {
        $root = Kernel::appRoot() ?: ($GLOBALS['app_root'] ?? \sys_get_temp_dir());
        $dir = \rtrim((string) $root, "/\\") . DIRECTORY_SEPARATOR . '.phusion'
            . DIRECTORY_SEPARATOR . 'client';
        if (!\is_dir($dir)) {
            @\mkdir($dir, 0775, true);
        }
        return $dir . DIRECTORY_SEPARATOR . $id . '.json';
    }

    public function offsetExists($offset): bool
    {
        self::boot();
        return \array_key_exists(\strtolower((string) $offset), self::$data);
    }

    #[\ReturnTypeWillChange]
    public function &offsetGet($offset)
    {
        self::boot();
        $key = \strtolower((string) $offset);
        if (!\array_key_exists($key, self::$data)) {
            self::$data[$key] = null;
        }
        return self::$data[$key];
    }

    public function offsetSet($offset, $value): void
    {
        self::boot();
        self::$data[\strtolower((string) $offset)] = $value;
        self::$dirty = true;
    }

    public function offsetUnset($offset): void
    {
        self::boot();
        unset(self::$data[\strtolower((string) $offset)]);
        self::$dirty = true;
    }

    public function getIterator(): \Traversable
    {
        self::boot();
        return new \ArrayIterator(self::$data);
    }

    public function count(): int
    {
        self::boot();
        return \count(self::$data);
    }
}

/* ─── Request (CF request scope — per-request stash, not HTTP) ────────────── */

final class Request implements \ArrayAccess, \IteratorAggregate, \Countable
{
    /** @var array<string,mixed> */
    private static $data = [];
    /** @var self|null */
    private static $instance = null;

    public static function bag(): self
    {
        if (self::$instance === null) {
            self::$instance = new self();
        }
        return self::$instance;
    }

    public static function reset(): void
    {
        self::$data = [];
        self::$instance = null;
    }

    /** CF request scope keys are case-insensitive. */
    private static function resolveKey(string $key): string
    {
        if (\array_key_exists($key, self::$data)) {
            return $key;
        }
        foreach (self::$data as $k => $_) {
            if (\is_string($k) && \strcasecmp($k, $key) === 0) {
                return $k;
            }
        }
        return $key;
    }

    public static function get(string $key, $default = null)
    {
        $k = self::resolveKey($key);
        return \array_key_exists($k, self::$data) ? self::$data[$k] : $default;
    }

    public static function set(string $key, $value): void
    {
        $k = self::resolveKey($key);
        self::$data[$k] = $value;
    }

    public function offsetExists($offset): bool
    {
        $k = self::resolveKey((string) $offset);
        return \array_key_exists($k, self::$data);
    }

    #[\ReturnTypeWillChange]
    public function &offsetGet($offset)
    {
        $k = self::resolveKey((string) $offset);
        if (!\array_key_exists($k, self::$data)) {
            self::$data[$k] = null;
        }
        return self::$data[$k];
    }

    public function offsetSet($offset, $value): void
    {
        $k = self::resolveKey((string) $offset);
        self::$data[$k] = $value;
    }

    public function offsetUnset($offset): void
    {
        $k = self::resolveKey((string) $offset);
        unset(self::$data[$k]);
    }

    public function getIterator(): \Traversable
    {
        return new \ArrayIterator(self::$data);
    }

    public function count(): int
    {
        return \count(self::$data);
    }
}

/* ─── SuperBag (case-insensitive url / form / cookie over $_GET/$_POST/$_COOKIE) ─ */

final class SuperBag implements \ArrayAccess, \IteratorAggregate, \Countable
{
    /** @var array<string,self> */
    private static array $bags = [];
    private string $kind;

    private function __construct(string $kind)
    {
        $this->kind = $kind;
    }

    /** @param string $kind get|post|cookie */
    public static function bag(string $kind): self
    {
        $k = \strtolower($kind);
        if ($k === 'url') {
            $k = 'get';
        }
        if ($k === 'form') {
            $k = 'post';
        }
        if (!isset(self::$bags[$k])) {
            self::$bags[$k] = new self($k);
        }
        return self::$bags[$k];
    }

    /** @return array<string|int,mixed> */
    private function &store(): array
    {
        if ($this->kind === 'get') {
            return $_GET;
        }
        if ($this->kind === 'post') {
            return $_POST;
        }
        return $_COOKIE;
    }

    private function resolveKey($offset): string
    {
        $want = (string) $offset;
        $store = &$this->store();
        if (\array_key_exists($want, $store)) {
            return $want;
        }
        foreach ($store as $k => $_) {
            if (\is_string($k) && \strcasecmp($k, $want) === 0) {
                return $k;
            }
        }
        return \strtolower($want);
    }

    public function offsetExists($offset): bool
    {
        $store = &$this->store();
        $key = $this->resolveKey($offset);
        return \array_key_exists($key, $store);
    }

    #[\ReturnTypeWillChange]
    public function &offsetGet($offset)
    {
        $store = &$this->store();
        $key = $this->resolveKey($offset);
        if (!\array_key_exists($key, $store)) {
            $store[$key] = null;
        }
        return $store[$key];
    }

    public function offsetSet($offset, $value): void
    {
        $store = &$this->store();
        $key = $this->resolveKey($offset);
        $store[$key] = $value;
    }

    public function offsetUnset($offset): void
    {
        $store = &$this->store();
        $key = $this->resolveKey($offset);
        unset($store[$key]);
    }

    public function getIterator(): \Traversable
    {
        return new \ArrayIterator($this->store());
    }

    public function count(): int
    {
        return \count($this->store());
    }
}

/* ─── Kernel (boot / run / find Application) ──────────────────────────────── */

final class Kernel
{
    private static $booted = false;
    /** True while constructing App\Application — nested ensure() must no-op. */
    private static $booting = false;
    /** Per-request CF lifecycle (onApplicationStart / onRequestStart) already fired. */
    private static $lifecycleDone = false;
    private static bool $requestAllowed = true;
    private static $appRoot = null;
    private static $webRoot = null;
    private static $appName = 'default';
    /** @var object|null User App\Application (hooks), not ApplicationScope */
    private static $hooks = null;

    public static function booted(): bool
    {
        return self::$booted;
    }

    /** Let an onRequest hook handle a directly requested template. */
    public static function enterTemplate(string $template, ?string $sourceName = null): bool
    {
        if (self::$lifecycleDone || self::$booting || !empty($GLOBALS['PHUSION_SKIP_KERNEL_ENSURE'])) {
            return true;
        }

        $startDir = \dirname($template);
        $root = self::$appRoot ?? (\defined('PHUSION_APP') ? PHUSION_APP : $startDir);
        $prefix = \rtrim(\realpath($root) ?: $root, '/\\') . DIRECTORY_SEPARATOR;
        $relative = \str_starts_with($template, $prefix) ? \substr($template, \strlen($prefix)) : \basename($template);
        $dir = \dirname($relative);
        $logicalName = ($dir === '.' ? '' : $dir . '/') . ($sourceName ?: \basename($relative));
        if (\realpath($_SERVER['SCRIPT_FILENAME'] ?? '') === $template) {
            $app = self::boot($root, $startDir);
            if ($app && \method_exists($app, 'onRequest')) {
                self::run($root, $relative, $logicalName);
                return false;
            }
        }

        self::ensure($startDir, $logicalName);
        return self::$requestAllowed;
    }

    /** Idempotent boot from a page/script — generated files call this once after bootstrap. */
    public static function ensure($startDir = null, string $target = 'index.php')
    {
        // dbUpdates/*.php call ensure() after require bootstrap — no-op while applying schema.
        if (!empty($GLOBALS['PHUSION_SKIP_KERNEL_ENSURE'])) {
            return self::$hooks;
        }
        if (self::$booting) {
            return self::$hooks;
        }
        if (!self::$booted) {
            $root = \defined('PHUSION_APP') ? PHUSION_APP : ($startDir ?: \dirname(__DIR__, 2));
            self::boot($root, $startDir ?: $root);
        }
        // CF runs Application.cfc hooks on every request; pages only call ensure().
        if (self::$booted && !self::$lifecycleDone) {
            self::$lifecycleDone = true;
            self::$requestAllowed = self::fireRequestLifecycle($target);
        }
        return self::$hooks;
    }

    /** onApplicationStart / onSessionStart / onRequestStart (shared by ensure + run). */
    private static function fireRequestLifecycle(string $target): bool
    {
        $app = self::$hooks;
        $appRoot = (string) (self::$appRoot ?: ($GLOBALS['app_root'] ?? ''));
        $appName = (string) (self::$appName ?: ($GLOBALS['app_name'] ?? 'default'));
        ensure_component_autoload();
        if ($app && \method_exists($app, 'onApplicationEnd') && app_has_started($appRoot, $appName) && app_is_expired($appRoot, $appName)) {
            try {
                $app->onApplicationEnd(ApplicationScope::bag());
            } catch (\Throwable $e) { /* ignore */ }
            app_clear_started($appRoot, $appName);
        }
        if ($app && \method_exists($app, 'onApplicationStart') && !app_has_started($appRoot, $appName)) {
            $ok = $app->onApplicationStart();
            if (app_is_falsey($ok)) {
                return false;
            }
            app_mark_started($appRoot, $appName);
        }
        if (\session_status() !== \PHP_SESSION_ACTIVE && !empty(Config::get('sessionManagement'))) {
            if (!\headers_sent()) {
                \session_start();
            }
        }
        if ($app && \method_exists($app, 'onSessionStart')) {
            if (\session_status() !== \PHP_SESSION_ACTIVE && !\headers_sent()) {
                \session_start();
            }
            if (\session_status() === \PHP_SESSION_ACTIVE) {
                if (session_is_expired()) {
                    session_fire_end($app);
                }
                if (empty($_SESSION['onSessionStart'])) {
                    $_SESSION['onSessionStart'] = true;
                    $_SESSION['__cf_session_started'] = \time();
                    $app->onSessionStart();
                } else {
                    $_SESSION['__cf_session_started'] = $_SESSION['__cf_session_started'] ?? \time();
                }
            }
        }
        if ($app && \method_exists($app, 'onRequestStart')) {
            return !app_is_falsey($app->onRequestStart($target));
        }
        return true;
    }

    public static function appRoot(): ?string
    {
        return self::$appRoot;
    }

    public static function appName(): string
    {
        return self::$appName;
    }

    public static function setAppName(string $name): void
    {
        self::$appName = $name !== '' ? $name : 'default';
        $GLOBALS['app_name'] = self::$appName;
    }

    public static function hooks()
    {
        return self::$hooks;
    }

    public static function boot($appRoot = null, $startDir = null)
    {
        if (self::$booted || self::$booting) {
            return self::$hooks;
        }
        self::$booting = true;
        try {
            Request::reset();
            // Explicit arg wins; $GLOBALS['app_root'] / __CF_APP_ROOT__ are BC fallbacks (Config::appRoot() is the read API).
            $root = $appRoot ?: ($GLOBALS['app_root'] ?? (\defined('__CF_APP_ROOT__') ? __CF_APP_ROOT__ : __DIR__));
            self::$appRoot = $root;
            $GLOBALS['app_root'] = $root;
            if (empty($GLOBALS['web_root'])) {
                $GLOBALS['web_root'] = \defined('__CF_WEB_ROOT__') ? __CF_WEB_ROOT__ : $root;
            }
            self::$webRoot = $GLOBALS['web_root'];
            $web = self::$webRoot;
            $start = $startDir ?: $root;
            // CF: Application.cfc nearest the requested template wins (admin/ vs site root).
            // Walk up from startDir first; fall back to app-root Application.php.
            $path = find_application($start, $web);
            if ($path === null && \strcasecmp(norm_path($start), norm_path($root)) !== 0) {
                foreach (['Application.php', 'application.php'] as $f) {
                    $cand = \rtrim((string) $root, '/\\') . DIRECTORY_SEPARATOR . $f;
                    if (\is_file($cand)) {
                        $path = $cand;
                        break;
                    }
                }
            }
            // CF cgi.* is always defined; normalize before Application::__construct
            // reads PATH_INFO / HTTP_USER_AGENT / HTTPS.
            normalize_request_cf_extensions();
            $app = null;
            if ($path) {
                require_once $path;
                $GLOBALS['application_path'] = $path;
                $cls = resolve_application_class($path);
                if ($cls !== null && \class_exists($cls, false)) {
                    $app = new $cls();
                    self::$hooks = $app;
                    app_apply_settings($app);
                }
            } else {
                ApplicationScope::bind($GLOBALS['app_name'] ?? 'default');
            }
            self::$booted = true;
            $GLOBALS['app_booted'] = true;
            return $app;
        } finally {
            self::$booting = false;
        }
    }

    public static function run($appRoot, $target, ?string $logicalTarget = null): void
    {
        $target = \ltrim(\str_replace('\\', '/', (string) $target), '/');
        $logicalTarget ??= $target;
        $targetPath = \rtrim($appRoot, "/\\") . DIRECTORY_SEPARATOR . \str_replace('/', DIRECTORY_SEPARATOR, $target);
        $startDir = \is_file($targetPath) ? \dirname($targetPath) : (\is_dir(\dirname($targetPath)) ? \dirname($targetPath) : $appRoot);
        $GLOBALS['web_root'] = $GLOBALS['web_root'] ?? $appRoot;
        $app = self::boot($appRoot, $startDir);
        // The entry template can call ensure() while a hook is still running.
        self::$lifecycleDone = true;
        ensure_component_autoload();
        $appName = (string) (self::$appName ?: ($GLOBALS['app_name'] ?? 'default'));
        try {
            // Expired application → onApplicationEnd then clear start flag.
            if ($app && \method_exists($app, 'onApplicationEnd') && app_has_started($appRoot, $appName) && app_is_expired($appRoot, $appName)) {
                try {
                    $app->onApplicationEnd(ApplicationScope::bag());
                } catch (\Throwable $e) { /* ignore end-hook errors */ }
                app_clear_started($appRoot, $appName);
            }
            if ($app && \method_exists($app, 'onApplicationStart') && !app_has_started($appRoot, $appName)) {
                $ok = $app->onApplicationStart();
                if (app_is_falsey($ok)) {
                    return;
                }
                app_mark_started($appRoot, $appName);
            }
            if (\session_status() !== \PHP_SESSION_ACTIVE && !empty(Config::get('sessionManagement'))) {
                \session_start();
            }
            // Expired / invalidated session → onSessionEnd before a fresh onSessionStart.
            if ($app && \method_exists($app, 'onSessionStart')) {
                if (\session_status() !== \PHP_SESSION_ACTIVE) {
                    \session_start();
                }
                if (session_is_expired()) {
                    session_fire_end($app);
                }
                if (empty($_SESSION['onSessionStart'])) {
                    $_SESSION['onSessionStart'] = true;
                    $_SESSION['__cf_session_started'] = \time();
                    $app->onSessionStart();
                } else {
                    $_SESSION['__cf_session_started'] = $_SESSION['__cf_session_started'] ?? \time();
                }
            }
            if ($app && \method_exists($app, 'onRequestStart')) {
                $r = $app->onRequestStart($logicalTarget);
                if (app_is_falsey($r)) {
                    return;
                }
            }

            // REST: rest/... → Cf\Rest over config/routes.php
            if (\preg_match('#^rest(/|$)#i', $target)) {
                $restPath = '/' . \ltrim((string) \preg_replace('#^rest/?#i', '', $target), '/');
                $method = \strtoupper((string) ($_SERVER['REQUEST_METHOD'] ?? 'GET'));
                if (\class_exists(Rest::class, false)) {
                    Rest::dispatch($appRoot, $restPath === '/' ? '/' : $restPath, $method);
                }
                if ($app && \method_exists($app, 'onRequestEnd')) {
                    $app->onRequestEnd($logicalTarget);
                }
                return;
            }

            // Remote CFC: path/to/Foo.php?method=bar  or  Foo.cfc?method=bar
            $methodName = $_GET['method'] ?? $_REQUEST['method'] ?? null;
            if ($methodName && \preg_match('/\.(php|cfc)$/i', $target)) {
                self::invokeCfcRequest($app, $appRoot, $target, $targetPath, (string) $methodName);
                if ($app && \method_exists($app, 'onRequestEnd')) {
                    $app->onRequestEnd($logicalTarget);
                }
                return;
            }

            if ($app && \method_exists($app, 'onRequest')) {
                $app->onRequest($logicalTarget);
            } else {
                app_include_target($app, $appRoot, $target, $targetPath);
            }
            if ($app && \method_exists($app, 'onRequestEnd')) {
                $app->onRequestEnd($logicalTarget);
            }
        } catch (\Throwable $e) {
            if ($app && \method_exists($app, 'onError')) {
                $app->onError(catch_wrap($e), $logicalTarget);
                return;
            }
            throw $e;
        }
    }

    /** onCFCRequest hook or default remote/public method invoke. */
    private static function invokeCfcRequest($app, string $appRoot, string $target, string $targetPath, string $methodName): void
    {
        $args = [];
        foreach (\array_merge($_GET, $_POST) as $k => $v) {
            if (\strcasecmp((string) $k, 'method') === 0) {
                continue;
            }
            $args[\strtolower((string) $k)] = $v;
        }
        if ($app && \method_exists($app, 'onCFCRequest')) {
            $app->onCFCRequest($target, $methodName, $args);
            return;
        }
        $phpPath = $targetPath;
        if (!\is_file($phpPath) && \preg_match('/\.cfc$/i', $phpPath)) {
            $phpPath = (string) \preg_replace('/\.cfc$/i', '.php', $phpPath);
        }
        if (\is_file($phpPath)) {
            require_once $phpPath;
        }
        $stem = \pathinfo($phpPath, PATHINFO_FILENAME);
        $cls = find_class($stem);
        if (!\class_exists($cls, false)) {
            $rel = \preg_replace('/\.php$/i', '', \str_replace('\\', '/', $target));
            $rel = \str_replace('/', '.', (string) $rel);
            load_component($rel);
            $cls = find_class($rel);
        }
        if (!\class_exists($cls, false)) {
            throw new Exception('Object', 'Cannot find component for ' . $target);
        }
        $obj = new $cls();
        if (!\method_exists($obj, $methodName)) {
            throw new Exception('Expression', 'Method ' . $methodName . ' not found');
        }
        $rm = new \ReflectionMethod($obj, $methodName);
        $call = [];
        foreach ($rm->getParameters() as $p) {
            $n = \strtolower($p->getName());
            if (\array_key_exists($n, $args)) {
                $call[] = $args[$n];
            } elseif ($p->isDefaultValueAvailable()) {
                $call[] = $p->getDefaultValue();
            } else {
                $call[] = null;
            }
        }
        $result = $rm->invokeArgs($obj, $call);
        $fmt = \strtolower((string) ($_GET['returnformat'] ?? $_REQUEST['returnFormat'] ?? 'json'));
        if ($fmt === 'json' || $fmt === 'jsonp') {
            if (!\headers_sent()) {
                \header('Content-Type: application/json; charset=utf-8');
            }
            echo \json_encode($result);
            return;
        }
        echo Value::string($result);
    }

    /** @deprecated use Config::apply */
    public static function configure($opts): array
    {
        return Config::apply($opts);
    }
}

/* ─── Component loading ───────────────────────────────────────────────────── */

function component_roots()
{
    $roots = [];
    if (!empty($GLOBALS['app_root'])) {
        $roots[] = $GLOBALS['app_root'];
    }
    if (Kernel::appRoot()) {
        $roots[] = Kernel::appRoot();
    }
    if (\defined('__CF_APP_ROOT__')) {
        $roots[] = __CF_APP_ROOT__;
    }
    $roots[] = __DIR__;
    $roots[] = \dirname(__DIR__);
    return \array_values(\array_unique(\array_filter($roots)));
}

/** Remove the deployed application's prefix from a web-root-relative CFC name. */
function app_relative_component_name(string $name): string
{
    $dotted = \trim(\str_replace(['\\', '/'], '.', $name), '.');
    $documentRoot = $_SERVER['DOCUMENT_ROOT'] ?? '';
    if ($documentRoot === '') {
        return $dotted;
    }
    $root = Config::appRoot();
    $documentRoot = \rtrim(\realpath($documentRoot) ?: $documentRoot, '/\\') . '/';
    $root = \realpath($root) ?: $root;
    if (\str_starts_with($root, $documentRoot)) {
        $prefix = \str_replace('/', '.', \substr($root, \strlen($documentRoot))) . '.';
        if (\strncasecmp($dotted, $prefix, \strlen($prefix)) === 0) {
            return \substr($dotted, \strlen($prefix));
        }
    }
    return $dotted;
}

function resolve_component_path($name)
{
    static $filesByRoot = [];

    $name = app_relative_component_name((string) $name);
    $parts = \array_values(\array_filter(\explode('.', $name), function ($p) {
        return $p !== '';
    }));
    if (!$parts) {
        return null;
    }
    $leaf = \end($parts);
    // A same-name page owns Stem.php when a component has Stem.class.php.
    $relVariants = [
        \implode('/', $parts) . '.class.php',
        \implode('/', $parts) . '.php',
    ];
    $baseVariants = [$leaf . '.class.php', $leaf . '.php'];

    $roots = component_roots();
    // Prefix dotted name with each CF mapping (mura.bean.X → /mura/bean/X under mapping).
    $maps = Config::get('mappings');
    if (\is_array($maps) || $maps instanceof \Traversable) {
        foreach ($maps as $logical => $physical) {
            $log = \trim(\str_replace(['\\', '/'], '.', (string) $logical), '.');
            $phys = (string) $physical;
            if ($phys === '') {
                continue;
            }
            if ($phys[0] !== '/' && !(\strlen($phys) > 2 && $phys[1] === ':')) {
                $appRoot = Config::appRoot() ?: ($GLOBALS['app_root'] ?? '');
                $phys = \rtrim((string) $appRoot, '/\\') . DIRECTORY_SEPARATOR . \ltrim($phys, '/\\');
            }
            $roots[] = \rtrim($phys, '/\\');
            // If name starts with mapping logical (mura.…), also try remainder under physical.
            if ($log !== '' && \stripos(\implode('.', $parts), $log . '.') === 0) {
                $rest = \array_slice($parts, \count(\explode('.', $log)));
                if ($rest) {
                    $relVariants[] = \implode('/', $rest) . '.class.php';
                    $relVariants[] = \implode('/', $rest) . '.php';
                }
            }
        }
    }
    $roots = \array_values(\array_unique(\array_filter($roots)));

    foreach ($roots as $root) {
        $root = \rtrim($root, '/');
        foreach ($relVariants as $rel) {
            $cand = $root . '/' . $rel;
            if (\is_file($cand)) {
                return $cand;
            }
        }
        foreach ($baseVariants as $base) {
            $cand = $root . '/' . $base;
            if (\is_file($cand)) {
                return $cand;
            }
        }
        if (!\is_dir($root)) {
            continue;
        }
        // Reuse the recursive search within this request. Keep the first
        // matching file in traversal order, including when both suffixes exist.
        if (!isset($filesByRoot[$root])) {
            $files = [];
            try {
                $directory = new \RecursiveDirectoryIterator($root, \FilesystemIterator::SKIP_DOTS);
                foreach (new \RecursiveIteratorIterator($directory) as $file) {
                    $filename = \strtolower($file->getFilename());
                    if (\str_ends_with($filename, '.php') && !isset($files[$filename])) {
                        $files[$filename] = [$file->getPathname(), \count($files)];
                    }
                }
            } catch (\Throwable $e) {
                // Keep matches found before an unreadable directory.
            }
            $filesByRoot[$root] = $files;
        }
        $first = null;
        foreach ($baseVariants as $base) {
            $match = $filesByRoot[$root][\strtolower($base)] ?? null;
            if ($match !== null && ($first === null || $match[1] < $first[1])) {
                $first = $match;
            }
        }
        if ($first !== null && \is_file($first[0])) {
            return $first[0];
        }
    }
    return null;
}

function ensure_component_autoload(): void
{
    static $registered = false;
    if ($registered) {
        return;
    }
    $registered = true;
    \spl_autoload_register(function ($class) {
        $class = \ltrim((string) $class, '\\');
        if ($class === '' || \stripos($class, 'App\\') !== 0) {
            return;
        }
        if (\class_exists($class, false) || \interface_exists($class, false)) {
            return;
        }
        $logicalClass = logical_component_class($class);
        $dotted = \str_replace('\\', '.', $logicalClass);
        // Resolve the app-relative package before any legacy basename search.
        $candidates = [\substr($dotted, 4), $dotted];
        // Mapping-style: App\mura\IniFile → also try under core\mura (physical mapping).
        if (\preg_match('/^App\\\\([^\\\\]+)\\\\(.+)$/', $logicalClass, $m)) {
            $candidates[] = $m[1] . '.' . \str_replace('\\', '.', $m[2]);
            $candidates[] = 'core.' . $m[1] . '.' . \str_replace('\\', '.', $m[2]);
            $candidates[] = 'core.setup.inc.' . $m[1] . '.' . \str_replace('\\', '.', $m[2]);
        }
        $leaf = \strrchr($dotted, '.');
        if ($leaf !== false) {
            $candidates[] = \substr($leaf, 1);
        }
        $candidates = \array_values(\array_unique($candidates));
        foreach ($candidates as $cand) {
            if (!load_component($cand)) {
                continue;
            }
            if (\class_exists($class, false) || \interface_exists($class, false)) {
                return;
            }
            // File loaded under a different FQCN (App\core\mura\X vs App\mura\X).
            $resolved = find_class($cand);
            if (\is_string($resolved) && $resolved !== '' && $resolved !== $class
                && (\class_exists($resolved, false) || \interface_exists($resolved, false))) {
                if (!\class_exists($class, false) && !\interface_exists($class, false)) {
                    \class_alias($resolved, $class);
                }
                return;
            }
            // Also try App\core\… when request was App\mapping\…
            if (\preg_match('/^App\\\\([^\\\\]+)\\\\(.+)$/', $class, $m)) {
                foreach ([
                    'App\\core\\' . $m[1] . '\\' . $m[2],
                    'App\\core\\setup\\inc\\' . $m[1] . '\\' . $m[2],
                ] as $alt) {
                    if (\class_exists($alt, false) || \interface_exists($alt, false)) {
                        \class_alias($alt, $class);
                        return;
                    }
                }
            }
        }
    });
}

function load_component($name)
{
    static $loaded = [];
    ensure_component_autoload();
    $name = resolve_import_alias((string) $name);
    $key = \strtolower($name);
    if (isset($loaded[$key])) {
        return true;
    }
    $path = resolve_component_path($name);
    if ($path === null) {
        return false;
    }
    // Mark before require so recursive parent autoload does not re-enter.
    $loaded[$key] = true;
    require_once $path;
    return true;
}

/** Script `import` aliases: short leaf → dotted CF path. */
final class ComponentImport
{
    /** @var array<string,string> */
    private static $aliases = [];

    public static function set(string $alias, string $dotted): void
    {
        self::$aliases[\strtolower($alias)] = $dotted;
    }

    public static function get(string $alias): ?string
    {
        return self::$aliases[\strtolower($alias)] ?? null;
    }

    public static function all(): array
    {
        return self::$aliases;
    }
}

/**
 * Register component import aliases (script `import foo.bar` / `import "pkg.*"`).
 * Wildcard registers the package prefix for leaf lookups under that package.
 */
function component_import(string $path, bool $wildcard = false): void
{
    $path = \trim($path, " \t\"'");
    $path = \str_replace(['/', '\\'], '.', $path);
    $path = \preg_replace('/\.+$/', '', $path) ?? $path;
    if ($wildcard || \str_ends_with($path, '.*')) {
        $pkg = \preg_replace('/\.\*$/', '', $path) ?? $path;
        ComponentImport::set('*' . \strtolower($pkg), $pkg);
        return;
    }
    $parts = \array_values(\array_filter(\explode('.', $path), static fn($p) => $p !== ''));
    if (!$parts) {
        return;
    }
    $leaf = $parts[\count($parts) - 1];
    ComponentImport::set($leaf, \implode('.', $parts));
}

function resolve_import_alias(string $name): string
{
    $name = \str_replace(['/', '\\'], '.', $name);
    $hit = ComponentImport::get($name);
    if ($hit !== null) {
        return $hit;
    }
    // Bare leaf: try wildcard packages
    if (\strpos($name, '.') === false) {
        foreach (ComponentImport::all() as $k => $pkg) {
            if ($k !== '' && $k[0] === '*') {
                $cand = $pkg . '.' . $name;
                if (resolve_component_path($cand) !== null) {
                    return $cand;
                }
            }
        }
    }
    return $name;
}

/** Read a CF static slot after its declaring component has initialized it. */
function read_component_static(string $class, string $field)
{
    try {
        $property = new \ReflectionProperty($class, $field);
    } catch (\ReflectionException $error) {
        throw new ExpressionException("Unknown static field: {$class}::{$field}");
    }
    if (!$property->isStatic()) {
        throw new ExpressionException("Unknown static field: {$class}::{$field}");
    }
    $owner = $property->getDeclaringClass();
    if ($owner->hasMethod('__cfEnsureStatic')) {
        $initializer = $owner->getMethod('__cfEnsureStatic');
        if ($initializer->getDeclaringClass()->getName() === $owner->getName()) {
            $initializer->invoke(null);
        }
    }
    return $property->getValue();
}

/**
 * Locate phusion for on-the-fly .cfm → .php (dynamic cfmodule templates).
 */
function phusion_bin(): string
{
    if (!empty($GLOBALS['PHUSION']) && \is_file($GLOBALS['PHUSION'])) {
        return (string) $GLOBALS['PHUSION'];
    }
    $env = \getenv('PHUSION');
    if (\is_string($env) && $env !== '' && \is_file($env)) {
        return $env;
    }
    // When inlined into a page, walk up from app_root looking for a built binary.
    $start = Config::appRoot();
    $dir = \realpath((string) $start) ?: (string) $start;
    for ($i = 0; $i < 8; $i++) {
        foreach (['target/debug/phusion', 'target/release/phusion'] as $rel) {
            $cand = $dir . DIRECTORY_SEPARATOR . $rel;
            if (\is_file($cand)) {
                return $cand;
            }
        }
        $parent = \dirname($dir);
        if ($parent === $dir) {
            break;
        }
        $dir = $parent;
    }
    return 'phusion';
}

/**
 * Last-resort resolver for *dynamic* include expressions only.
 * Static includes are rewritten to real `PHUSION_APP.'/…php'` / `__DIR__.'/…php'`
 * at transpile time — there is no include_map.php.
 */
function mapped_include($template, string $fromDir): string
{
    $t = \str_replace('\\', '/', \trim((string) $template));
    if ($t === '') {
        throw new MissingIncludeException('Missing template');
    }

    $toPhp = static function (string $p): string {
        return (string) \preg_replace('/\.(cfm|cfc|cfs)$/i', '.php', $p);
    };

    $stripRootAlias = static function (string $p): string {
        $p = \ltrim(\str_replace('\\', '/', $p), '/');
        foreach (['murawrm/', 'mura/', 'lucee/', 'cfusion/'] as $prefix) {
            if (\stripos($p, $prefix) === 0) {
                return \substr($p, \strlen($prefix));
            }
        }
        return $p;
    };

    $tryFile = static function (string $cand) use ($toPhp): ?string {
        if (\preg_match('/\.cfs$/i', $cand)) {
            foreach ([\substr($cand, 0, -4) . '.cfs.php', $toPhp($cand)] as $compiled) {
                $real = \realpath($compiled);
                if ($real !== false && \is_file($real)) {
                    return $real;
                }
            }
            return \is_file($cand) ? transpile_template($cand) : null;
        }
        foreach ([$cand, $toPhp($cand)] as $p) {
            if ($p === '') {
                continue;
            }
            $real = \realpath($p);
            if ($real !== false && \is_file($real)) {
                return $real;
            }
            $norm = \str_replace('\\', '/', $p);
            if (\is_file($norm)) {
                return $norm;
            }
            if (\is_file($p) && \preg_match('/\.(cfm|cfc)$/i', $p)) {
                return transpile_template($p);
            }
        }
        return null;
    };

    if ($mapped = mapping_resolve($t)) {
        if ($hit = $tryFile($mapped)) {
            return $hit;
        }
        if ($hit = $tryFile($toPhp($mapped))) {
            return $hit;
        }
    }

    $isAbs = ($t[0] ?? '') === '/'
        || ($t[0] ?? '') === '\\'
        || (\strlen($t) > 2 && $t[1] === ':' && ($t[2] === '/' || $t[2] === '\\'));
    $root = Config::appRoot();
    if (!$isAbs) {
        if ($hit = $tryFile($fromDir . '/' . $t)) {
            return $hit;
        }
        if ($hit = $tryFile($fromDir . '/' . $toPhp($t))) {
            return $hit;
        }
    } else {
        $rel = $stripRootAlias($t);
        $appPath = $t;
        if (!\preg_match('/\.cfs$/i', $t)) {
            $rel = $toPhp($rel);
            $appPath = $toPhp($appPath);
        }
        if ($hit = $tryFile(\rtrim($root, '/\\') . '/' . $rel)) {
            return $hit;
        }
        if ($hit = $tryFile(\rtrim($root, '/\\') . '/' . \ltrim($appPath, '/'))) {
            return $hit;
        }
        if ($hit = $tryFile($t)) {
            return $hit;
        }
        if ($hit = $tryFile(expand_path($t))) {
            return $hit;
        }
    }

    throw new MissingIncludeException('Missing template: ' . $t);
}

/** @deprecated Use mapped_include($template, __DIR__) */
function php_include_path($template): string
{
    return mapped_include($template, \dirname((string) (\debug_backtrace(\DEBUG_BACKTRACE_IGNORE_ARGS, 1)[0]['file'] ?? '.')));
}

/** @deprecated Use mapped_include */
function resolve_include_php($template): string
{
    return mapped_include($template, \dirname((string) (\debug_backtrace(\DEBUG_BACKTRACE_IGNORE_ARGS, 1)[0]['file'] ?? '.')));
}

/** @deprecated Prefer `include mapped_include(..., __DIR__)`. */
function include_template($template): void
{
    include mapped_include($template, \dirname((string) (\debug_backtrace(\DEBUG_BACKTRACE_IGNORE_ARGS, 1)[0]['file'] ?? '.')));
}

/** Transpile a .cfm/.cfc to a cached .php without re-embedding the Cf runtime. */
function transpile_template($path): string
{
    $path = (string) $path;
    if (\preg_match('/\.php$/i', $path)) {
        return $path;
    }
    if (!\is_file($path)) {
        throw new MissingIncludeException('Missing template: ' . $path);
    }
    $cacheDir = \rtrim(\sys_get_temp_dir(), '/\\') . DIRECTORY_SEPARATOR . 'phusion_modules';
    if (!\is_dir($cacheDir)) {
        @\mkdir($cacheDir, 0777, true);
    }
    $mtime = (int) @\filemtime($path);
    $out = $cacheDir . DIRECTORY_SEPARATOR . \md5($path . '|' . $mtime) . '.php';
    if (\is_file($out) && (int) @\filemtime($out) >= $mtime) {
        return $out;
    }
    $bin = \escapeshellarg(phusion_bin());
    $cmd = $bin
        . ' --omit-runtime'
        . ' --input ' . \escapeshellarg($path)
        . ' --output ' . \escapeshellarg($out)
        . ' 2>&1';
    $lines = [];
    $code = 0;
    \exec($cmd, $lines, $code);
    if ($code !== 0 || !\is_file($out)) {
        throw new ExpressionException(
            'Failed to transpile module template: ' . $path . ' — ' . \implode("\n", $lines)
        );
    }
    return $out;
}

/**
 * Proxy so `caller.x` reads/writes the calling template's variables bag.
 *
 * The bag lives in a holder object so it stays valid while the tag's own
 * (isolated) variables scope is swapped into `$GLOBALS['variables']`.
 */
final class CallerProxy implements \ArrayAccess
{
    /** @var \stdClass holder with a public array `$vars` (the caller's variables) */
    private $h;

    /**
     * Caller proxy of the enclosing tag when this tag was started from inside another tag's
     * template; plain `caller.x = v` writes are mirrored there so values keep flowing up to the page.
     *
     * @var CallerProxy|null
     */
    private $up;

    public function __construct($holder = null, $up = null)
    {
        $this->up = $up;
        if ($holder === null) {
            $holder = new \stdClass();
            $holder->vars = &$GLOBALS['variables'];
        }
        $this->h = $holder;
    }

    public function offsetExists($offset): bool
    {
        $k = \strtolower((string) $offset);
        return \array_key_exists($k, (array) ($this->h->vars ?? []));
    }

    public function &offsetGet($offset): mixed
    {
        $k = \strtolower((string) $offset);
        if (!\is_array($this->h->vars ?? null) || !\array_key_exists($k, $this->h->vars)) {
            $none = null;
            return $none;
        }
        return $this->h->vars[$k];
    }

    public function offsetSet($offset, $value): void
    {
        $k = \strtolower((string) $offset);
        if (!\is_array($this->h->vars ?? null)) {
            $this->h->vars = [];
        }
        $this->h->vars[$k] = $value;
        if ($this->up !== null) {
            $this->up->offsetSet($offset, $value);
        }
    }

    public function offsetUnset($offset): void
    {
        $k = \strtolower((string) $offset);
        if (\is_array($this->h->vars ?? null)) {
            unset($this->h->vars[$k]);
        }
    }

    public function __isset($name): bool
    {
        return $this->offsetExists($name);
    }

    public function __get($name)
    {
        return $this->offsetGet($name);
    }

    public function __set($name, $value): void
    {
        $this->offsetSet($name, $value);
    }
}

/** Custom tag / cfmodule call stack (replaces the former $GLOBALS['__cf_module_stack']). */
final class Module
{
    /** @var array<int,array<string,mixed>> */
    private static $stack = [];

    /** Push an entry; returns the new depth. */
    public static function push(array $entry): int
    {
        self::$stack[] = $entry;
        return \count(self::$stack);
    }

    /** @return array<string,mixed>|null */
    public static function pop(): ?array
    {
        return \array_pop(self::$stack);
    }

    /** Drop entries from $offset to the end (like array_splice). */
    public static function splice(int $offset): void
    {
        \array_splice(self::$stack, $offset);
    }

    public static function count(): int
    {
        return \count(self::$stack);
    }

    /** @return array<int,array<string,mixed>> outermost first */
    public static function all(): array
    {
        return self::$stack;
    }

    /** @return array<string,mixed>|null */
    public static function top(): ?array
    {
        return self::$stack ? self::$stack[\count(self::$stack) - 1] : null;
    }

    /** Directory of the innermost running custom tag template, or '' when none. */
    public static function currentDir(): string
    {
        $top = self::top();
        return ($top !== null && !empty($top['dir'])) ? (string) $top['dir'] : '';
    }
}

/** cfimport taglib prefix → directory (replaces the former $GLOBALS['__cf_taglib']). */
final class Taglib
{
    /** @var array<string,string> */
    private static $map = [];

    public static function set(string $prefix, string $dir): void
    {
        self::$map[\strtolower($prefix)] = $dir;
    }

    public static function get(string $prefix): ?string
    {
        return self::$map[\strtolower($prefix)] ?? null;
    }

    public static function has(string $prefix): bool
    {
        return isset(self::$map[\strtolower($prefix)]);
    }
}

/** Directory of the template currently executing (innermost custom tag, else the page). */
function module_current_dir(): string
{
    $dir = Module::currentDir();
    if ($dir !== '') {
        return $dir;
    }
    $sf = $_SERVER['SCRIPT_FILENAME'] ?? '';
    if (\is_string($sf) && $sf !== '' && \is_file($sf)) {
        return \dirname($sf);
    }
    return Config::appRoot();
}

/** Case-insensitive file lookup: exact path first, then scan the leaf directory. */
function module_find_file($dir, $rel): ?string
{
    $dir = \rtrim((string) $dir, '/\\');
    if ($dir === '' || !\is_dir($dir)) {
        return null;
    }
    $hit = module_find_file_exact($dir, (string) $rel);
    if ($hit !== null) {
        return $hit;
    }
    // Tag templates transpiled up front live next to (or instead of) their .cfm source as .php.
    if (\preg_match('/\.cfm$/i', (string) $rel)) {
        return module_find_file_exact($dir, (string) \preg_replace('/\.cfm$/i', '.php', (string) $rel));
    }
    return null;
}

/** Exact-then-case-insensitive lookup of a single file name under `$dir`. */
function module_find_file_exact(string $dir, string $rel): ?string
{
    $full = $dir . DIRECTORY_SEPARATOR . $rel;
    if (\is_file($full)) {
        return $full;
    }
    $leafDir = \dirname($full);
    $leaf = \basename($full);
    if (!\is_dir($leafDir)) {
        return null;
    }
    foreach ((array) @\scandir($leafDir) as $f) {
        if (\is_string($f) && \strcasecmp($f, $leaf) === 0 && \is_file($leafDir . DIRECTORY_SEPARATOR . $f)) {
            return $leafDir . DIRECTORY_SEPARATOR . $f;
        }
    }
    return null;
}

/** An existing tag template: the path itself, or its pre-transpiled `.php` sibling when only that exists. */
function module_existing_template(string $p): ?string
{
    if (\is_file($p)) {
        return $p;
    }
    if (\preg_match('/\.cfm$/i', $p)) {
        $php = (string) \preg_replace('/\.cfm$/i', '.php', $p);
        if (\is_file($php)) {
            return $php;
        }
    }
    return null;
}

/** Find `$rel` (e.g. "foo.cfm") under `$root` or any sub-directory (CF searches custom-tag roots recursively). */
function module_find_file_deep($root, $rel, $depth = 4): ?string
{
    $hit = module_find_file($root, $rel);
    if ($hit !== null) {
        return $hit;
    }
    if ($depth <= 0 || !\is_dir((string) $root)) {
        return null;
    }
    foreach ((array) @\scandir((string) $root) as $f) {
        if (!\is_string($f) || $f === '.' || $f === '..') {
            continue;
        }
        $sub = \rtrim((string) $root, '/\\') . DIRECTORY_SEPARATOR . $f;
        if (\is_dir($sub)) {
            $hit = module_find_file_deep($sub, $rel, $depth - 1);
            if ($hit !== null) {
                return $hit;
            }
        }
    }
    return null;
}

/** Register a `<cfimport taglib prefix>` directory for `<prefix:tag>` lookup. */
function import_taglib($taglib, $prefix): void
{
    $taglib = (string) $taglib;
    $cands = [];
    if ($taglib !== '' && $taglib[0] !== '/' && !(\strlen($taglib) > 2 && $taglib[1] === ':')) {
        $cands[] = module_current_dir() . DIRECTORY_SEPARATOR . $taglib;
    }
    $cands[] = $taglib;
    $cands[] = expand_path(\ltrim($taglib, '/\\'));
    $dir = null;
    foreach ($cands as $c) {
        if ($c !== '' && \is_dir($c)) {
            $dir = $c;
            break;
        }
    }
    if ($dir === null) {
        $dir = expand_path(\ltrim($taglib, '/\\'));
    }
    Taglib::set((string) $prefix, (string) $dir);
}

/**
 * Resolve a custom tag name (`foo`, `cf_foo`, `_foo`, `a.b`, `prefix.tag`) to a template path.
 * Search: cfimport taglibs, calling dir, app root, customTagPaths, <app_root>/customtags.
 */
function resolve_custom_tag($name): string
{
    $name = \trim((string) $name);
    if ($name === '') {
        throw new MissingIncludeException('Custom tag name is empty');
    }
    $name = \str_replace(':', '.', $name);
    $parts = \explode('.', $name);

    // prefix.tag via cfimport
    if (\count($parts) === 2) {
        $tl = Taglib::get($parts[0]);
        if ($tl !== null) {
            $hit = module_find_file($tl, $parts[1] . '.cfm');
            if ($hit === null) {
                $hit = module_find_file_deep($tl, $parts[1] . '.cfm');
            }
            if ($hit !== null) {
                return $hit;
            }
        }
    }

    // Normalise `cf_foo` / `_foo` / `foo`.
    $leaf = (string) \array_pop($parts);
    if (\stripos($leaf, 'cf_') === 0) {
        $leaf = \substr($leaf, 3);
    } elseif ($leaf !== '' && $leaf[0] === '_') {
        $leaf = \substr($leaf, 1);
    }
    $parts[] = $leaf;
    $rel = \implode(DIRECTORY_SEPARATOR, $parts) . '.cfm';

    $dirs = [module_current_dir()];
    $root = Config::appRoot();
    $dirs[] = (string) $root;
    $deep = [];
    $paths = Config::get('customTagPaths');
    if (\is_string($paths)) {
        $paths = \preg_split('/\s*,\s*/', \trim($paths), -1, PREG_SPLIT_NO_EMPTY);
    }
    foreach ((array) Value::toArray($paths ?: []) as $p) {
        $p = (string) $p;
        if ($p === '') {
            continue;
        }
        $abs = (\is_dir($p)) ? $p : expand_path(\ltrim($p, '/\\'));
        $deep[] = $abs;
    }
    $deep[] = \rtrim((string) $root, '/\\') . DIRECTORY_SEPARATOR . 'customtags';

    foreach ($dirs as $d) {
        $hit = module_find_file($d, $rel);
        if ($hit !== null) {
            return $hit;
        }
    }
    foreach ($deep as $d) {
        $hit = module_find_file_deep($d, $rel);
        if ($hit !== null) {
            return $hit;
        }
    }
    throw new MissingIncludeException('Custom tag not found: ' . $name);
}

/**
 * Display name used by getBaseTagList(): `CF_NAME`, `PREFIX:TAG` or `CFMODULE`.
 */
function module_tag_name($name): string
{
    $n = \trim((string) $name);
    if ($n !== '' && \strpos($n, '.') === false && \stripos($n, 'cf_') === 0) {
        return \strtoupper($n);
    }
    if ($n !== '' && \strpos($n, '.') !== false) {
        [$pfx, $rest] = \explode('.', $n, 2);
        if (Taglib::has($pfx)) {
            return \strtoupper($pfx . ':' . $rest);
        }
    }
    return 'CFMODULE';
}

/**
 * Start a custom tag / cfmodule: build attributes/caller/thisTag, run the start pass.
 * Returns a context for `module_end`.
 *
 * @param array<string,mixed> $attrs
 * @return array<string,mixed>
 */
function module_begin($template, $attrs = [], $name = null, $hasEndTag = false, ?string $callerDir = null): array
{
    $path = (string) $template;
    if ($path === '' && $name !== null && $name !== '') {
        $path = resolve_custom_tag((string) $name);
    }
    if ($path !== '' && $path[0] !== '/' && !(\strlen($path) > 2 && $path[1] === ':')) {
        // Relative template: calling template's directory first (like CF), then cwd, then app root.
        foreach ([($callerDir ?? module_current_dir()) . DIRECTORY_SEPARATOR . $path, $path, expand_path($path)] as $cand) {
            $hit = module_existing_template($cand);
            if ($hit !== null) {
                $path = $hit;
                break;
            }
        }
    } elseif ($path !== '') {
        $path = module_existing_template($path) ?? $path;
    }
    $php = transpile_template($path);

    if (!isset($GLOBALS['variables']) || !\is_array($GLOBALS['variables'])) {
        $GLOBALS['variables'] = [];
    }
    $attrMap = [];
    foreach ((array) Value::toArray($attrs) as $k => $v) {
        $attrMap[\strtolower((string) $k)] = $v;
    }
    $attributes = new Struct($attrMap);
    $holder = new \stdClass();
    $holder->vars = [];
    $execStack = $GLOBALS['__cf_exec_callers'] ?? [];
    $up = $execStack ? $execStack[\count($execStack) - 1] : null;
    $caller = new CallerProxy($holder, $up);
    $thisTag = new Struct([
        'executionmode' => 'start',
        'hasendtag' => (bool) $hasEndTag,
        'generatedcontent' => '',
        'assocattribs' => [],
    ]);

    $label = ($name !== null && $name !== '') ? (string) $name : \pathinfo($path, PATHINFO_FILENAME);
    $depth = Module::push([
        'name' => $label,
        'tagname' => module_tag_name($name),
        'template' => $path,
        'dir' => \dirname($path),
        'thistag' => $thisTag,
        'attributes' => $attributes,
        'caller' => $caller,
    ]);
    $GLOBALS['__cf_exit_module'] = null;

    $ctx = [
        'php' => $php,
        'attributes' => $attributes,
        'thisTag' => $thisTag,
        'caller' => $caller,
        'holder' => $holder,
        'tagvars' => [],
        'hasEndTag' => (bool) $hasEndTag,
        'skipEnd' => false,
        'acc' => '',
        'depth' => $depth,
    ];

    try {
        module_run($ctx);
    } catch (\Throwable $e) {
        Module::splice($depth - 1);
        throw $e;
    }

    if (($GLOBALS['__cf_exit_module'] ?? null) === 'template') {
        $ctx['skipEnd'] = true;
    }
    $GLOBALS['__cf_exit_module'] = null;

    return $ctx;
}

/**
 * Execute the tag template inside its own variables scope.
 *
 * The caller's variables bag is parked in the holder (so `caller.x` keeps working)
 * and `$GLOBALS['variables']` is swapped for the tag's private bag, which survives
 * between the start and end passes but never leaks into the caller.
 *
 * @param array<string,mixed> $ctx
 */
function module_run(array &$ctx): void
{
    $holder = $ctx['holder'];
    $holder->vars = $GLOBALS['variables'] ?? [];
    $GLOBALS['variables'] = $ctx['tagvars'];
    $GLOBALS['__cf_exec_callers'][] = $ctx['caller'];
    try {
        module_exec($ctx['php'], $ctx['attributes'], $ctx['caller'], $ctx['thisTag']);
    } finally {
        \array_pop($GLOBALS['__cf_exec_callers']);
        $ctx['tagvars'] = $GLOBALS['variables'];
        $GLOBALS['variables'] = $holder->vars;
    }
}

/** Include the transpiled tag template with a minimal, collision-resistant local scope. */
function module_exec($__cf_php, $attributes, $caller, $thisTag): void
{
    if (isset($GLOBALS['variables']) && \is_array($GLOBALS['variables'])) {
        \extract($GLOBALS['variables'], EXTR_OVERWRITE | EXTR_REFS);
    }
    $thistag = $thisTag;
    include $__cf_php;
}

/**
 * Finish a custom tag: run the end pass (when paired), echo generated content, pop the stack.
 *
 * Returns true when the end pass asked to loop (`<cfexit method="loop">`); the caller must
 * then re-run the tag body and call `module_end` again. The module stack entry is kept.
 *
 * @param array<string,mixed> $ctx
 */
function module_end(array &$ctx, $generatedContent = ''): bool
{
    $thisTag = $ctx['thisTag'];
    $depth = (int) $ctx['depth'];
    $loop = false;

    // Body may have left deeper entries behind (error recovery); drop to this tag.
    if (Module::count() > $depth) {
        Module::splice($depth);
    }

    try {
        if (!$ctx['skipEnd'] && $ctx['hasEndTag']) {
            $content = (string) ($ctx['acc'] ?? '') . (string) $generatedContent;
            $thisTag['executionmode'] = 'end';
            $thisTag['generatedcontent'] = $content;
            $GLOBALS['__cf_exit_module'] = null;
            \ob_start();
            try {
                module_run($ctx);
            } finally {
                $endOutput = \ob_get_clean();
                $exit = $GLOBALS['__cf_exit_module'] ?? null;
                $GLOBALS['__cf_exit_module'] = null;
            }
            if ($exit === 'loop') {
                $loop = true;
                $ctx['acc'] = (string) $thisTag['generatedcontent'];
                echo $endOutput;
            } else {
                echo $thisTag['generatedcontent'], $endOutput;
            }
        }
    } finally {
        if (!$loop) {
            Module::splice($depth - 1);
        }
    }
    return $loop;
}

/** Abort a started tag when its body threw: pop the module stack. */
function module_abort($ctx): void
{
    $depth = (int) ($ctx['depth'] ?? 1);
    Module::splice($depth - 1);
}

/**
 * Run a custom tag / cfmodule template with attributes + caller + thisTag scopes.
 *
 * @param array<string,mixed> $attrs
 */
function run_module($template, $attrs = [], $name = null, $hasEndTag = false, $generatedContent = '', ?string $callerDir = null): void
{
    $ctx = module_begin($template, $attrs, $name, $hasEndTag, $callerDir);
    module_end($ctx, $generatedContent);
}

/** Normalise an attributeCollection value to a lower-cased-key array (explicit attributes override it). */
function module_attr_collection($collection): array
{
    $out = [];
    foreach (as_array($collection) as $k => $v) {
        $out[\strtolower((string) $k)] = $v;
    }
    return $out;
}

/**
 * getBaseTagList(): comma-delimited, upper-case names of the enclosing custom tags
 * (innermost first, starting with the tag currently executing).
 */
function get_base_tag_list(): string
{
    $names = [];
    foreach (\array_reverse(Module::all()) as $e) {
        $names[] = (string) ($e['tagname'] ?? 'CFMODULE');
    }
    return \implode(',', $names);
}

/**
 * getBaseTagData(tagName [, instance]): data of an enclosing custom tag.
 * Returns a struct with `attributes`, `thisTag` and `caller`.
 */
function get_base_tag_data($tagName, $instance = 1): Struct
{
    $want = \strtoupper(\trim((string) $tagName));
    $n = \max(1, (int) $instance);
    foreach (\array_reverse(Module::all()) as $e) {
        $have = \strtoupper((string) ($e['tagname'] ?? ''));
        if ($have === $want || ($have !== '' && 'CF_' . $want === $have)) {
            if (--$n === 0) {
                return new Struct([
                    'attributes' => $e['attributes'],
                    'thistag' => $e['thistag'],
                    'caller' => $e['caller'],
                ]);
            }
        }
    }
    throw new ExpressionException('Could not find an ancestor tag named "' . $tagName . '"');
}

/**
 * cfassociate: append the current tag's attributes to the base (parent) tag's thisTag.
 */
function associate($baseTag, $dataCollection = null): void
{
    $stack = Module::all();
    $n = \count($stack);
    if ($n < 2) {
        throw new ExpressionException('cfassociate must be called from a custom tag nested in a base tag');
    }
    $norm = static function ($s) {
        $s = \strtolower((string) $s);
        $s = \preg_replace('/\.cfm$/', '', $s);
        $s = \preg_replace('/^(cf_|_)/', '', (string) $s);
        $pos = \strrpos((string) $s, '.');
        return $pos === false ? (string) $s : \substr((string) $s, $pos + 1);
    };
    $want = $norm($baseTag);
    $parentIdx = null;
    for ($i = $n - 2; $i >= 0; $i--) {
        $e = $stack[$i];
        if ($want === '' || $norm($e['name']) === $want || $norm(\pathinfo((string) $e['template'], PATHINFO_FILENAME)) === $want) {
            $parentIdx = $i;
            break;
        }
    }
    if ($parentIdx === null) {
        throw new ExpressionException('cfassociate: base tag "' . $baseTag . '" is not an ancestor of the current tag');
    }
    $parent = $stack[$parentIdx]['thistag'];
    $current = $stack[$n - 1]['attributes'];
    $copy = new Struct(as_array($current));

    $list = $parent['assocattribs'] ?? [];
    $list = (array) Value::toArray($list);
    $list[] = $copy;
    $parent['assocattribs'] = $list;

    if ($dataCollection !== null && $dataCollection !== '') {
        $key = \strtolower((string) $dataCollection);
        if ($key !== 'assocattribs') {
            $dc = $parent[$key] ?? [];
            $dc = (array) Value::toArray($dc);
            $dc[] = $copy;
            $parent[$key] = $dc;
        }
    }
}

/** A leading Cf_ is escaped too, so two CF names never share a PHP class. */
function php_component_identifier(string $name): string
{
    static $reserved = null;
    if ($reserved === null) {
        $words = \defined('PHUSION_PHP_RESERVED_CLASS_NAMES')
            ? \PHUSION_PHP_RESERVED_CLASS_NAMES
            : \file_get_contents(\dirname(__DIR__) . '/php-reserved-class-names.txt');
        $reserved = \array_fill_keys(\preg_split('/\s+/', \trim((string) $words)), true);
    }
    $key = \strtolower($name);
    return \str_starts_with($key, 'cf_') || isset($reserved[$key]) ? 'Cf_' . $name : $name;
}

/** Map CF dotted name / path to PHP FQCN under App\. */
function cf_name_to_fqcn($name): string
{
    $name = \str_replace(['\\', '/'], '.', (string) $name);
    $parts = \array_values(\array_filter(\explode('.', $name), function ($p) {
        return $p !== '';
    }));
    if (!$parts) {
        return 'App\\Application';
    }
    $last = \array_key_last($parts);
    $parts[$last] = php_component_identifier($parts[$last]);
    return 'App\\' . \implode('\\', $parts);
}

/** True for PHP extension / internal classes (not App\ components). */
function is_php_builtin_class(string $class): bool
{
    try {
        $rc = new \ReflectionClass($class);
        return $rc->isInternal();
    } catch (\Throwable $e) {
        return false;
    }
}

function find_class($name)
{
    $name = app_relative_component_name(resolve_import_alias((string) $name));
    $fqcn = cf_name_to_fqcn($name);
    if ((\class_exists($fqcn, false) || \interface_exists($fqcn, false)) && !is_php_builtin_class($fqcn)) {
        return $fqcn;
    }
    $declared = \array_merge(\get_declared_classes(), \get_declared_interfaces());
    foreach ($declared as $c) {
        if (\strcasecmp($c, $fqcn) === 0 && !is_php_builtin_class($c)) {
            return $c;
        }
    }
    // Leaf name match: App\components\Counter ↔ createObject("Counter").
    // Never pick PHP builtins (ResourceBundle, Query, DateTime, …) — CF components
    // live under App\ and collide case-insensitively with extension classes.
    $parts = \explode('.', \str_replace(['\\', '/'], '.', (string) $name));
    $logical = (string) \end($parts);
    $mapped = php_component_identifier($logical);
    $path = \count($parts) > 1 ? resolve_component_path($name) : null;
    $appPref = [];
    $other = [];
    foreach ($declared as $c) {
        if (is_php_builtin_class($c)) {
            continue;
        }
        $leaf = \strrchr($c, '\\');
        $leaf = $leaf === false ? $c : \substr($leaf, 1);
        $appComponent = \stripos($c, 'App\\') === 0;
        $want = $appComponent ? $mapped : $logical;
        if (\strcasecmp($leaf, $want) !== 0 && \strcasecmp($c, $want) !== 0 && \strcasecmp($c, 'App\\' . $want) !== 0) {
            continue;
        }
        if ($path !== null && (new \ReflectionClass($c))->getFileName() === (\realpath($path) ?: $path)) {
            return $c;
        }
        if ($appComponent) {
            $appPref[] = $c;
        } else {
            $other[] = $c;
        }
    }
    if ($appPref !== []) {
        // Prefer App\core\… when both App\mura\X and App\core\mura\X exist.
        foreach ($appPref as $c) {
            if (\stripos($c, 'App\\core\\') === 0) {
                return $c;
            }
        }
        return $appPref[0];
    }
    if ($other !== []) {
        return $other[0];
    }
    return $fqcn;
}

/** isInstanceOf(obj, "pkg.Type") — resolves CF type names (components + interfaces). */
function is_instance_of($obj, $type): bool
{
    if (!\is_object($obj)) {
        return false;
    }
    if (\is_object($type)) {
        return $obj instanceof $type;
    }
    $type = (string) $type;
    $cls = find_class($type);
    if (!\class_exists($cls, false) && !\interface_exists($cls, false)) {
        load_component($type);
        $cls = find_class($type);
    }
    if (\class_exists($cls, false) || \interface_exists($cls, false)) {
        return $obj instanceof $cls;
    }
    return false;
}

function resolve_application_class($path): ?string
{
    $path = norm_path($path);
    $base = \pathinfo($path, PATHINFO_FILENAME);
    foreach (\get_declared_classes() as $class) {
        $separator = \strrpos($class, '\\');
        $shortName = $separator === false ? $class : \substr($class, $separator + 1);
        if (\strcasecmp($shortName, $base) !== 0) {
            continue;
        }
        $declaration = (new \ReflectionClass($class))->getFileName();
        if ($declaration !== false && norm_path($declaration) === $path) {
            return $class;
        }
    }
    return null;
}

function prop_get($obj, $name)
{
    if (!\is_object($obj)) {
        return null;
    }
    $want = \strtolower((string) $name);
    foreach (\get_object_vars($obj) as $k => $v) {
        if (\strcasecmp((string) $k, $want) === 0) {
            return $v;
        }
    }
    return null;
}

function norm_path($p)
{
    $p = \str_replace('\\', '/', (string) $p);
    $r = \realpath($p);
    return $r !== false ? \str_replace('\\', '/', $r) : \rtrim($p, '/');
}

function find_application($startDir, $webRoot = null)
{
    $dir = norm_path($startDir);
    $root = $webRoot !== null && $webRoot !== '' ? norm_path($webRoot) : null;
    for ($i = 0; $i < 64; $i++) {
        foreach (['Application.php', 'application.php'] as $f) {
            $cand = $dir . DIRECTORY_SEPARATOR . $f;
            if (\is_file($cand)) {
                return $cand;
            }
        }
        if ($root !== null) {
            if (\strcasecmp($dir, $root) === 0) {
                break;
            }
            $prefix = $root . '/';
            if ($root !== '' && \stripos($dir . '/', $prefix) !== 0 && \strcasecmp($dir, $root) !== 0) {
                break;
            }
        }
        $parent = \dirname($dir);
        if ($parent === $dir) {
            break;
        }
        $dir = norm_path($parent);
    }
    return null;
}

/* ─── Thin aliases (internal / migration) ─────────────────────────────────── */

function app_settings_bag()
{
    return Config::all();
}

function app_bind_scope($appName)
{
    ApplicationScope::bind((string) ($appName !== null && $appName !== '' ? $appName : 'default'));
}

function application_configure($opts)
{
    return Config::apply($opts);
}

function app_apply_settings($app)
{
    $opts = [];
    $name = prop_get($app, 'name');
    if ($name !== null) {
        $opts['name'] = $name;
    }
    $sm = prop_get($app, 'sessionManagement');
    if ($sm === null) {
        $sm = prop_get($app, 'sessionmanagement');
    }
    if ($sm !== null) {
        $opts['sessionManagement'] = $sm;
    }
    $st = prop_get($app, 'sessionTimeout');
    if ($st === null) {
        $st = prop_get($app, 'sessiontimeout');
    }
    if ($st !== null) {
        $opts['sessionTimeout'] = $st;
    }
    $at = prop_get($app, 'applicationTimeout');
    if ($at === null) {
        $at = prop_get($app, 'applicationtimeout');
    }
    if ($at !== null) {
        $opts['applicationTimeout'] = $at;
    }
    $dss = prop_get($app, 'datasources');
    if ($dss !== null) {
        $opts['datasources'] = $dss;
    }
    $ds = prop_get($app, 'datasource');
    if ($ds !== null) {
        $opts['datasource'] = $ds;
    }
    foreach (['clientManagement', 'setClientCookies', 'setDomainCookies', 'scriptProtect', 'loginStorage',
        'mappings', 'customTagPaths', 'ormEnabled', 'ormSettings', 'enableNullSupport', 'nullSupport'] as $k) {
        $v = prop_get($app, $k);
        if ($v !== null) {
            $opts[$k] = $v;
        }
    }
    $ser = prop_get($app, 'serialization');
    if ($ser !== null) {
        $opts['serialization'] = $ser;
    }
    return Config::apply($opts);
}

function app_boot($appRoot = null, $startDir = null)
{
    return Kernel::boot($appRoot, $startDir);
}

function app_is_falsey($v)
{
    return $v === false || $v === 0 || $v === 0.0 || $v === '0'
        || (\is_string($v) && \strcasecmp($v, 'false') === 0)
        || (\is_string($v) && \strcasecmp($v, 'no') === 0);
}

function app_start_flag_path($appRoot, $appName)
{
    $safe = \preg_replace('/[^A-Za-z0-9_\-]+/', '_', (string) $appName);
    $dir = \rtrim((string) $appRoot, "/\\") . DIRECTORY_SEPARATOR . '.phusion';
    if (!\is_dir($dir)) {
        @\mkdir($dir, 0777, true);
    }
    return $dir . DIRECTORY_SEPARATOR . 'appstart_' . $safe . '.flag';
}

function app_has_started($appRoot, $appName)
{
    if (ApplicationScope::requiresStartup()) {
        return false;
    }
    if (ApplicationScope::get('onApplicationStart')) {
        return true;
    }
    return \is_file(app_start_flag_path($appRoot, $appName));
}

function app_mark_started($appRoot, $appName)
{
    ApplicationScope::markStartupRestored();
    ApplicationScope::set('onApplicationStart', true);
    @\file_put_contents(app_start_flag_path($appRoot, $appName), (string) \time());
}

function app_clear_started($appRoot, $appName): void
{
    ApplicationScope::set('onApplicationStart', null);
    $path = app_start_flag_path($appRoot, $appName);
    if (\is_file($path)) {
        @\unlink($path);
    }
}

/** True when applicationTimeout elapsed since app_mark_started. */
function app_is_expired($appRoot, $appName): bool
{
    $timeout = Config::get('applicationTimeout');
    $seconds = timespan_to_seconds($timeout);
    if ($seconds === null || $seconds <= 0) {
        return false;
    }
    $path = app_start_flag_path($appRoot, $appName);
    if (!\is_file($path)) {
        return false;
    }
    $started = (int) @\file_get_contents($path);
    if ($started <= 0) {
        $started = (int) @\filemtime($path);
    }
    return $started > 0 && (\time() - $started) >= $seconds;
}

/** Coerce CF createTimeSpan / seconds / DateInterval-ish values to seconds. */
function timespan_to_seconds($v): ?int
{
    if ($v === null || $v === '' || $v === false) {
        return null;
    }
    if (\is_numeric($v)) {
        return (int) $v;
    }
    if ($v instanceof \DateInterval) {
        return ($v->d * 86400) + ($v->h * 3600) + ($v->i * 60) + $v->s;
    }
    if (\is_object($v) && isset($v->seconds)) {
        return (int) $v->seconds;
    }
    if (\is_array($v) || $v instanceof \ArrayAccess) {
        $a = as_array($v);
        if (isset($a['seconds'])) {
            return (int) $a['seconds'];
        }
        $d = (int) ($a['days'] ?? $a['day'] ?? 0);
        $h = (int) ($a['hours'] ?? $a['hour'] ?? 0);
        $m = (int) ($a['minutes'] ?? $a['minute'] ?? 0);
        $s = (int) ($a['seconds'] ?? $a['second'] ?? 0);
        return $d * 86400 + $h * 3600 + $m * 60 + $s;
    }
    return null;
}

function session_is_expired(): bool
{
    if (\session_status() !== \PHP_SESSION_ACTIVE) {
        return false;
    }
    $timeout = Config::get('sessionTimeout');
    $seconds = timespan_to_seconds($timeout);
    if ($seconds === null || $seconds <= 0) {
        return false;
    }
    $started = (int) ($_SESSION['__cf_session_started'] ?? 0);
    return $started > 0 && (\time() - $started) >= $seconds;
}

function session_fire_end($app): void
{
    $sessionCopy = $_SESSION;
    if ($app && \method_exists($app, 'onSessionEnd')) {
        try {
            $app->onSessionEnd($sessionCopy, ApplicationScope::bag());
        } catch (\Throwable $e) { /* ignore */ }
    }
    $_SESSION = [];
}

function app_include_target($app, $appRoot, $target, $targetPath)
{
    if (!\is_file($targetPath)) {
        if ($app && \method_exists($app, 'onMissingTemplate')) {
            $app->onMissingTemplate($target);
            return;
        }
        throw new MissingIncludeException('Missing template: ' . $target);
    }
    require $targetPath;
}

function app_run($appRoot, $target)
{
    Kernel::run($appRoot, $target);
}

function normalize_app_dsn($cfg)
{
    $cfg = as_array($cfg);
    return \is_array($cfg) ? $cfg : [];
}

/** A named application datasource can override fields of its registered connection. */
function resolve_app_dsn($cfg)
{
    $options = normalize_app_dsn($cfg);
    $name = map_get($options, ['name', 'datasource'], null);
    $registered = $name === null ? null : Datasources::config((string) $name);
    if (!\is_array($registered)) {
        return $registered ?? $options;
    }
    // Empty authentication settings select the registered credentials.
    if ((string) map_get($options, ['username', 'user'], '') === ''
        && (string) map_get($options, ['password', 'pass'], '') === '') {
        foreach (\array_keys($options) as $key) {
            if (\in_array(\strtolower((string) $key), ['username', 'user', 'password', 'pass'], true)) {
                unset($options[$key]);
            }
        }
    }
    return \array_merge($registered, $options);
}


final class ErrorPage
{
    use Attrs;

    private static bool $exceptionHooked = false;
    private static bool $requestHooked = false;

    /** @param array<string,mixed> $attrs type=exception|request|validation, template, mailto, exception */
    public static function run(array $attrs): void
    {
        $type = \strtolower((string) self::atr($attrs, 'type', 'exception'));
        if (!\in_array($type, ['exception', 'request', 'validation'], true)) {
            throw new ExpressionException('cferror: invalid type ' . $type);
        }
        $tpl = (string) self::atr($attrs, 'template', '');
        if ($tpl === '') {
            throw new ExpressionException('cferror: template required');
        }
        $GLOBALS['cf_error_pages'][$type] = [
            'template' => $tpl,
            'mailto' => (string) self::atr($attrs, 'mailto', ''),
            'exception' => (string) self::atr($attrs, 'exception', 'any'),
        ];
        if ($type === 'exception' && !self::$exceptionHooked) {
            self::$exceptionHooked = true;
            \set_exception_handler(static function (\Throwable $e): void {
                if (!self::render('exception', $e)) {
                    \fwrite(PHP_SAPI === 'cli' ? STDERR : \fopen('php://output', 'w'), $e->getMessage() . "\n");
                }
            });
        }
        if ($type === 'request' && !self::$requestHooked) {
            self::$requestHooked = true;
            \set_error_handler(static function (int $no, string $msg, string $file, int $line): bool {
                if (!(\error_reporting() & $no) || !\in_array($no, [E_USER_ERROR, E_RECOVERABLE_ERROR], true)) {
                    return false;
                }
                self::render('request', new \ErrorException($msg, 0, $no, $file, $line));
                exit(1);
            });
            \register_shutdown_function(static function (): void {
                $e = \error_get_last();
                if ($e && \in_array($e['type'], [E_ERROR, E_PARSE, E_CORE_ERROR, E_COMPILE_ERROR], true)) {
                    self::render('request', new \ErrorException($e['message'], 0, $e['type'], $e['file'], $e['line']));
                }
            });
        }
    }

    /** Render the validation template for a list of messages. @param string[] $messages */
    public static function validation(array $messages): bool
    {
        return self::render('validation', new \InvalidArgumentException(\implode('; ', $messages)), \implode("\n", $messages));
    }

    /** Include the registered template for $type with an `$error` struct. Returns false if none usable. */
    public static function render(string $type, \Throwable $e, string $detail = ''): bool
    {
        $cfg = $GLOBALS['cf_error_pages'][$type] ?? null;
        $file = $cfg ? self::resolve($cfg['template']) : null;
        if ($file === null) {
            return false;
        }
        $isCf = $e instanceof Exception;
        $error = new ArrayValue([
            'message' => $isCf ? $e->cfMessage : $e->getMessage(),
            'type' => $isCf ? $e->cfType : \get_class($e),
            'detail' => $detail !== '' ? $detail : ($isCf ? (string) $e->cfDetail : ''),
            'template' => $_SERVER['SCRIPT_NAME'] ?? '',
            'browser' => $_SERVER['HTTP_USER_AGENT'] ?? '',
            'mailto' => $cfg['mailto'],
            'datetime' => \date('Y-m-d H:i:s'),
            'stacktrace' => $e->getTraceAsString(),
            'file' => $e->getFile(),
            'line' => $e->getLine(),
        ], true);
        while (\ob_get_level() > 0) {
            @\ob_end_clean();
        }
        if (PHP_SAPI !== 'cli' && !\headers_sent()) {
            \http_response_code($type === 'validation' ? 400 : 500);
        }
        (static function (string $__file, ArrayValue $error): void {
            include $__file;
        })($file, $error);
        return true;
    }

    private static function resolve(string $tpl): ?string
    {
        $bases = ['', (string) \getcwd() . '/', \rtrim((string) ($_SERVER['DOCUMENT_ROOT'] ?? ''), '/') . '/'];
        if (isset($_SERVER['SCRIPT_FILENAME'])) {
            $bases[] = \dirname((string) $_SERVER['SCRIPT_FILENAME']) . '/';
        }
        foreach ($bases as $b) {
            if (\is_file($b . $tpl)) {
                return $b . $tpl;
            }
        }
        return null;
    }
}


/**
 * PHP stand-in for Adobe getPageContext() (Java servlet PageContext).
 * Common CF usage: request/response, headers, cookies, attributes, forward.
 */
final class PageContext
{
    /** @var array<string,mixed> */
    private array $attrs = [];
    private ?PageRequest $request = null;
    private ?PageResponse $response = null;

    public function getRequest(): PageRequest
    {
        if ($this->request === null) {
            $this->request = new PageRequest();
        }
        return $this->request;
    }

    public function getResponse(): PageResponse
    {
        if ($this->response === null) {
            $this->response = new PageResponse();
        }
        return $this->response;
    }

    public function getCFOutput(): PageResponse
    {
        return $this->getResponse();
    }

    public function getApplicationContext(): Struct
    {
        return new Struct(Config::all());
    }

    public function setApplicationContext(Struct $context): void
    {
        Config::apply($context);
    }

    public function getServletContext(): Struct
    {
        return new Struct([
            'serverInfo' => 'phusion/' . PHP_VERSION,
            'contextPath' => (string) ($_SERVER['CONTEXT_PREFIX'] ?? ''),
        ]);
    }

    public function setAttribute(string $name, $value): void
    {
        $this->attrs[$name] = $value;
        Request::set($name, $value);
    }

    public function getAttribute(string $name, $default = null)
    {
        if (\array_key_exists($name, $this->attrs)) {
            return $this->attrs[$name];
        }
        return Request::get($name, $default);
    }

    public function removeAttribute(string $name): void
    {
        unset($this->attrs[$name]);
    }

    /** Forward to another template (include + stop). */
    public function forward(string $path): void
    {
        $p = \preg_replace('/\.(cfm|cfc)$/i', '.php', \str_replace('\\', '/', $path));
        $file = (($p[0] ?? '') === '/')
            ? \rtrim(Config::appRoot(), '/\\') . $p
            : \rtrim(Config::appRoot(), '/\\') . '/' . \ltrim($p, '/');
        include $file;
        exit;
    }

    public function include(string $path): void
    {
        $p = \preg_replace('/\.(cfm|cfc)$/i', '.php', \str_replace('\\', '/', $path));
        $file = (($p[0] ?? '') === '/')
            ? \rtrim(Config::appRoot(), '/\\') . $p
            : \rtrim(Config::appRoot(), '/\\') . '/' . \ltrim($p, '/');
        include $file;
    }

    public function getFusionContext(): self
    {
        return $this;
    }
}

/** Minimal request facade used by PageContext. */
final class PageRequest
{
    public function getScheme(): string
    {
        return request_is_secure() ? 'https' : 'http';
    }

    public function getHeader(string $name): string
    {
        $key = 'HTTP_' . \strtoupper(\str_replace('-', '_', $name));
        return (string) ($_SERVER[$key] ?? '');
    }

    public function getRemoteAddr(): string
    {
        return (string) ($_SERVER['REMOTE_ADDR'] ?? '127.0.0.1');
    }

    public function getMethod(): string
    {
        return (string) ($_SERVER['REQUEST_METHOD'] ?? 'GET');
    }

    public function getRequestURI(): string
    {
        return (string) ($_SERVER['REQUEST_URI'] ?? '');
    }

    public function getRequestURL(): string
    {
        $scheme = $this->getScheme();
        $host = (string) ($_SERVER['SERVER_NAME'] ?? 'localhost');
        if (\filter_var($host, \FILTER_VALIDATE_IP, \FILTER_FLAG_IPV6) !== false) {
            $host = '[' . $host . ']';
        }
        $port = (int) ($_SERVER['SERVER_PORT'] ?? 0);
        $defaultPort = $scheme === 'https' ? 443 : 80;
        $authority = $host . ($port > 0 && $port !== $defaultPort ? ':' . $port : '');
        $path = \explode('?', $this->getRequestURI(), 2)[0];
        return $scheme . '://' . $authority . $path;
    }

    public function getAttribute(string $name, $default = null)
    {
        return Request::get($name, $default);
    }

    public function setAttribute(string $name, $value): void
    {
        Request::set($name, $value);
    }

    public function getCookies(): array
    {
        return $_COOKIE ?? [];
    }

    public function getParameter(string $name, $default = null)
    {
        return $_REQUEST[$name] ?? $default;
    }
}

/** Minimal response facade used by PageContext. */
final class PageResponse
{
    public function setHeader(string $name, string $value): void
    {
        if (!\headers_sent()) {
            \header($name . ': ' . $value, true);
        }
    }

    public function addHeader(string $name, string $value): void
    {
        if (!\headers_sent()) {
            \header($name . ': ' . $value, false);
        }
    }

    public function setStatus(int $code): void
    {
        if (!\headers_sent()) {
            \http_response_code($code);
        }
    }

    public function setContentType(string $type): void
    {
        $this->setHeader('Content-Type', $type);
    }

    public function clear(): void
    {
        while (\ob_get_level() > 0) {
            @\ob_end_clean();
        }
        if (!\headers_sent()) {
            \header_remove();
        }
    }

    public function getOutput(): string
    {
        return \ob_get_contents() ?: '';
    }

    public function write($data): void
    {
        echo Value::string($data);
    }
}

function get_page_context(): PageContext
{
    static $ctx = null;
    if ($ctx === null) {
        $ctx = new PageContext();
    }
    return $ctx;
}

// Register App\ autoload as soon as the app group loads (supports idiomatic `new \App\…`).
ensure_component_autoload();
