<?php
/**
 * Cf runtime group: app — Kernel, Config, ApplicationScope, Request, component loading.
 * Source of truth; embedded into cf2php.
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
            } else {
                self::$data[(string) $k] = $v;
            }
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
                    Datasources::register((string) $n, \array_merge(
                        Datasources::config((string) $n) ?? [],
                        normalize_app_dsn($cfg)
                    ));
                }
            }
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

    public static function get(string $key, $default = null)
    {
        $data = &self::$scopes[self::$current];
        return \array_key_exists($key, $data) ? $data[$key] : $default;
    }

    public static function set(string $key, $value): void
    {
        self::$scopes[self::$current][$key] = $value;
        self::persist();
    }

    private static function storagePath(string $appName): string
    {
        $root = Kernel::appRoot() ?: \sys_get_temp_dir();
        $safe = \preg_replace('/[^A-Za-z0-9_\-]+/', '_', $appName);
        $dir = \rtrim((string) $root, "/\\") . DIRECTORY_SEPARATOR . '.cf2php';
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
        if (\is_file($path)) {
            $raw = @\file_get_contents($path);
            $data = $raw !== false ? \json_decode($raw, true) : null;
            if (\is_array($data)) {
                return $data;
            }
        }
        return [];
    }

    private static function persist(): void
    {
        $appName = self::$current;
        $data = self::$scopes[$appName] ?? [];
        if (\function_exists('apcu_store')) {
            \apcu_store('cf_appscope_' . $appName, $data);
        }
        @\file_put_contents(self::storagePath($appName), \json_encode($data));
    }

    public function offsetExists($offset): bool
    {
        return \array_key_exists($offset, self::$scopes[self::$current] ?? []);
    }

    #[\ReturnTypeWillChange]
    public function &offsetGet($offset)
    {
        if (!isset(self::$scopes[self::$current])) {
            self::$scopes[self::$current] = [];
        }
        if (!\array_key_exists($offset, self::$scopes[self::$current])) {
            self::$scopes[self::$current][$offset] = null;
        }
        return self::$scopes[self::$current][$offset];
    }

    public function offsetSet($offset, $value): void
    {
        self::$scopes[self::$current][$offset] = $value;
        self::persist();
    }

    public function offsetUnset($offset): void
    {
        unset(self::$scopes[self::$current][$offset]);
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

    public static function get(string $key, $default = null)
    {
        return \array_key_exists($key, self::$data) ? self::$data[$key] : $default;
    }

    public static function set(string $key, $value): void
    {
        self::$data[$key] = $value;
    }

    public function offsetExists($offset): bool
    {
        return \array_key_exists($offset, self::$data);
    }

    #[\ReturnTypeWillChange]
    public function &offsetGet($offset)
    {
        if (!\array_key_exists($offset, self::$data)) {
            self::$data[$offset] = null;
        }
        return self::$data[$offset];
    }

    public function offsetSet($offset, $value): void
    {
        self::$data[$offset] = $value;
    }

    public function offsetUnset($offset): void
    {
        unset(self::$data[$offset]);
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

/* ─── Kernel (boot / run / find Application) ──────────────────────────────── */

final class Kernel
{
    private static $booted = false;
    private static $appRoot = null;
    private static $webRoot = null;
    private static $appName = 'default';
    /** @var object|null User App\Application (hooks), not ApplicationScope */
    private static $hooks = null;

    public static function booted(): bool
    {
        return self::$booted;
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
        if (self::$booted) {
            return self::$hooks;
        }
        Request::reset();
        $root = $appRoot ?: ($GLOBALS['app_root'] ?? (\defined('__CF_APP_ROOT__') ? __CF_APP_ROOT__ : __DIR__));
        self::$appRoot = $root;
        $GLOBALS['app_root'] = $root;
        if (empty($GLOBALS['web_root'])) {
            $GLOBALS['web_root'] = \defined('__CF_WEB_ROOT__') ? __CF_WEB_ROOT__ : $root;
        }
        self::$webRoot = $GLOBALS['web_root'];
        $web = self::$webRoot;
        $start = $startDir ?: $root;
        $path = find_application($start, $web);
        if ($path === null && \strcasecmp(norm_path($start), norm_path($root)) !== 0) {
            $path = find_application($root, $web);
        }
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
    }

    public static function run($appRoot, $target): void
    {
        $target = \ltrim(\str_replace('\\', '/', (string) $target), '/');
        $targetPath = \rtrim($appRoot, "/\\") . DIRECTORY_SEPARATOR . \str_replace('/', DIRECTORY_SEPARATOR, $target);
        $startDir = \is_file($targetPath) ? \dirname($targetPath) : (\is_dir(\dirname($targetPath)) ? \dirname($targetPath) : $appRoot);
        $GLOBALS['web_root'] = $GLOBALS['web_root'] ?? $appRoot;
        $app = self::boot($appRoot, $startDir);
        $appName = (string) (self::$appName ?: ($GLOBALS['app_name'] ?? 'default'));
        try {
            if ($app && \method_exists($app, 'onApplicationStart') && !app_has_started($appRoot, $appName)) {
                $ok = $app->onApplicationStart();
                if (app_is_falsey($ok)) {
                    return;
                }
                app_mark_started($appRoot, $appName);
            }
            if ($app && \method_exists($app, 'onSessionStart')) {
                if (\session_status() !== \PHP_SESSION_ACTIVE) {
                    \session_start();
                }
                if (empty($_SESSION['onSessionStart'])) {
                    $_SESSION['onSessionStart'] = true;
                    $app->onSessionStart();
                }
            }
            if ($app && \method_exists($app, 'onRequestStart')) {
                $r = $app->onRequestStart($target);
                if (app_is_falsey($r)) {
                    return;
                }
            }
            if ($app && \method_exists($app, 'onRequest')) {
                $app->onRequest($target);
            } else {
                app_include_target($app, $appRoot, $target, $targetPath);
            }
            if ($app && \method_exists($app, 'onRequestEnd')) {
                $app->onRequestEnd($target);
            }
        } catch (\Throwable $e) {
            if ($app && \method_exists($app, 'onError')) {
                $app->onError(catch_wrap($e), $target);
                return;
            }
            throw $e;
        }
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

function resolve_component_path($name)
{
    $name = \str_replace(['\\', '/'], '.', (string) $name);
    $parts = \array_values(\array_filter(\explode('.', $name), function ($p) {
        return $p !== '';
    }));
    if (!$parts) {
        return null;
    }
    $rel = \implode('/', $parts) . '.php';
    $base = \end($parts) . '.php';
    foreach (component_roots() as $root) {
        $root = \rtrim($root, '/');
        foreach ([$root . '/' . $rel, $root . '/' . $base] as $cand) {
            if (\is_file($cand)) {
                return $cand;
            }
        }
        $it = new \RecursiveDirectoryIterator($root, \FilesystemIterator::SKIP_DOTS);
        $rit = new \RecursiveIteratorIterator($it);
        foreach ($rit as $f) {
            if (\strcasecmp($f->getFilename(), $base) === 0) {
                return $f->getPathname();
            }
        }
    }
    return null;
}

function load_component($name)
{
    static $loaded = [];
    $key = \strtolower((string) $name);
    if (isset($loaded[$key])) {
        return true;
    }
    $path = resolve_component_path($name);
    if ($path === null) {
        return false;
    }
    require_once $path;
    $loaded[$key] = true;
    return true;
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
    return 'App\\' . \implode('\\', $parts);
}

function find_class($name)
{
    $fqcn = cf_name_to_fqcn($name);
    if (\class_exists($fqcn, false)) {
        return $fqcn;
    }
    foreach (\get_declared_classes() as $c) {
        if (\strcasecmp($c, $fqcn) === 0) {
            return $c;
        }
    }
    // Legacy: bare leaf name (pre-App\ emit)
    $parts = \explode('.', \str_replace(['\\', '/'], '.', (string) $name));
    $want = \end($parts);
    if (\class_exists($want, false)) {
        return $want;
    }
    foreach (\get_declared_classes() as $c) {
        if (\strcasecmp($c, $want) === 0) {
            return $c;
        }
        if (\strcasecmp($c, 'App\\' . $want) === 0) {
            return $c;
        }
    }
    return $fqcn;
}

function resolve_application_class($path): ?string
{
    foreach (['App\\Application', 'Application'] as $cls) {
        if (\class_exists($cls, false)) {
            return $cls;
        }
    }
    $base = \pathinfo($path, PATHINFO_FILENAME);
    foreach (\get_declared_classes() as $c) {
        if (\strcasecmp($c, $base) === 0 || \strcasecmp($c, 'App\\' . $base) === 0) {
            return $c;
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
    foreach (['clientManagement', 'setClientCookies', 'setDomainCookies', 'scriptProtect', 'loginStorage', 'mappings', 'customTagPaths'] as $k) {
        $v = prop_get($app, $k);
        if ($v !== null) {
            $opts[$k] = $v;
        }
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
    $dir = \rtrim((string) $appRoot, "/\\") . DIRECTORY_SEPARATOR . '.cf2php';
    if (!\is_dir($dir)) {
        @\mkdir($dir, 0777, true);
    }
    return $dir . DIRECTORY_SEPARATOR . 'appstart_' . $safe . '.flag';
}

function app_has_started($appRoot, $appName)
{
    if (ApplicationScope::get('onApplicationStart')) {
        return true;
    }
    return \is_file(app_start_flag_path($appRoot, $appName));
}

function app_mark_started($appRoot, $appName)
{
    ApplicationScope::set('onApplicationStart', true);
    @\file_put_contents(app_start_flag_path($appRoot, $appName), (string) \time());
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
