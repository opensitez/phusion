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
        $dotted = \str_replace('\\', '.', $class);
        // App.components.Greeter → try components.Greeter and Greeter
        $candidates = [$dotted];
        if (\stripos($dotted, 'App.') === 0) {
            $candidates[] = \substr($dotted, 4);
        }
        $leaf = \strrchr($dotted, '.');
        if ($leaf !== false) {
            $candidates[] = \substr($leaf, 1);
        }
        foreach ($candidates as $cand) {
            if (load_component($cand)) {
                return;
            }
        }
    });
}

function load_component($name)
{
    static $loaded = [];
    ensure_component_autoload();
    $key = \strtolower((string) $name);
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

/**
 * Locate cf2php for on-the-fly .cfm → .php (dynamic cfmodule templates).
 */
function cf2php_bin(): string
{
    if (!empty($GLOBALS['CF2PHP']) && \is_file($GLOBALS['CF2PHP'])) {
        return (string) $GLOBALS['CF2PHP'];
    }
    $env = \getenv('CF2PHP');
    if (\is_string($env) && $env !== '' && \is_file($env)) {
        return $env;
    }
    // When inlined into a page, walk up from app_root looking for a built binary.
    $start = $GLOBALS['app_root'] ?? \getcwd();
    $dir = \realpath((string) $start) ?: (string) $start;
    for ($i = 0; $i < 8; $i++) {
        foreach (['target/debug/cf2php', 'target/release/cf2php'] as $rel) {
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
    return 'cf2php';
}

/**
 * Resolve a CF include template to a PHP file path (absolute .cfm → transpile).
 * Caller must `include` the result in its own scope so variables are shared.
 */
function resolve_include_php($template): string
{
    $path = expand_path((string) $template);
    if ($path === '') {
        throw new MissingIncludeException('Missing template');
    }
    if (\preg_match('/\.php$/i', $path)) {
        if (!\is_file($path)) {
            throw new MissingIncludeException('Missing template: ' . $path);
        }
        return $path;
    }
    $sibling = \preg_replace('/\.(cfm|cfc)$/i', '.php', $path);
    if (\is_string($sibling) && \is_file($sibling)) {
        return $sibling;
    }
    if (!\is_file($path)) {
        throw new MissingIncludeException('Missing template: ' . $path);
    }
    return transpile_template($path);
}

/** @deprecated Prefer resolve_include_php + include at call site for shared scope. */
function include_template($template): void
{
    include resolve_include_php($template);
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
    $cacheDir = \rtrim(\sys_get_temp_dir(), '/\\') . DIRECTORY_SEPARATOR . 'cf2php_modules';
    if (!\is_dir($cacheDir)) {
        @\mkdir($cacheDir, 0777, true);
    }
    $mtime = (int) @\filemtime($path);
    $out = $cacheDir . DIRECTORY_SEPARATOR . \md5($path . '|' . $mtime) . '.php';
    if (\is_file($out) && (int) @\filemtime($out) >= $mtime) {
        return $out;
    }
    $bin = \escapeshellarg(cf2php_bin());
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

/** Directory of the template currently executing (innermost custom tag, else the page). */
function module_current_dir(): string
{
    $st = $GLOBALS['__cf_module_stack'] ?? [];
    if ($st) {
        $top = $st[\count($st) - 1];
        if (!empty($top['dir'])) {
            return (string) $top['dir'];
        }
    }
    $sf = $_SERVER['SCRIPT_FILENAME'] ?? '';
    if (\is_string($sf) && $sf !== '' && \is_file($sf)) {
        return \dirname($sf);
    }
    $root = $GLOBALS['app_root'] ?? \getcwd();
    return (string) $root;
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
    if (!isset($GLOBALS['__cf_taglib']) || !\is_array($GLOBALS['__cf_taglib'])) {
        $GLOBALS['__cf_taglib'] = [];
    }
    $GLOBALS['__cf_taglib'][\strtolower((string) $prefix)] = $dir;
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
        $tl = $GLOBALS['__cf_taglib'][\strtolower($parts[0])] ?? null;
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
    $root = $GLOBALS['app_root'] ?? (\defined('__CF_APP_ROOT__') ? __CF_APP_ROOT__ : \getcwd());
    $dirs[] = (string) $root;
    $deep = [];
    $paths = Config::get('customTagPaths');
    if (\is_string($paths)) {
        $paths = \preg_split('/\s*,\s*/', \trim($paths), -1, PREG_SPLIT_NO_EMPTY);
    }
    foreach ((array) ($paths ?: []) as $p) {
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
        if (isset($GLOBALS['__cf_taglib'][\strtolower($pfx)])) {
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
function module_begin($template, $attrs = [], $name = null, $hasEndTag = false): array
{
    $path = (string) $template;
    if ($path === '' && $name !== null && $name !== '') {
        $path = resolve_custom_tag((string) $name);
    }
    if ($path !== '' && $path[0] !== '/' && !(\strlen($path) > 2 && $path[1] === ':')) {
        // Relative template: calling template's directory first (like CF), then cwd, then app root.
        foreach ([module_current_dir() . DIRECTORY_SEPARATOR . $path, $path, expand_path($path)] as $cand) {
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
    foreach ((array) $attrs as $k => $v) {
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

    if (!isset($GLOBALS['__cf_module_stack']) || !\is_array($GLOBALS['__cf_module_stack'])) {
        $GLOBALS['__cf_module_stack'] = [];
    }
    $label = ($name !== null && $name !== '') ? (string) $name : \pathinfo($path, PATHINFO_FILENAME);
    $GLOBALS['__cf_module_stack'][] = [
        'name' => $label,
        'tagname' => module_tag_name($name),
        'template' => $path,
        'dir' => \dirname($path),
        'thistag' => $thisTag,
        'attributes' => $attributes,
        'caller' => $caller,
    ];
    $depth = \count($GLOBALS['__cf_module_stack']);
    $GLOBALS['__cf_exit_module'] = null;

    $ctx = [
        'php' => $php,
        'attributes' => $attributes,
        'thisTag' => $thisTag,
        'caller' => $caller,
        'holder' => $holder,
        'tagvars' => [],
        'hasEndTag' => (bool) $hasEndTag,
        'usesThisTag' => module_uses_thistag($php),
        'skipEnd' => false,
        'acc' => '',
        'depth' => $depth,
    ];

    try {
        module_run($ctx);
    } catch (\Throwable $e) {
        \array_splice($GLOBALS['__cf_module_stack'], $depth - 1);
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

/** True when the transpiled template references thisTag (so the end pass is meaningful). */
function module_uses_thistag($php): bool
{
    static $memo = [];
    if (!isset($memo[$php])) {
        $src = (string) @\file_get_contents((string) $php);
        $memo[$php] = \stripos($src, 'thistag') !== false;
    }
    return $memo[$php];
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
    if (\count($GLOBALS['__cf_module_stack'] ?? []) > $depth) {
        \array_splice($GLOBALS['__cf_module_stack'], $depth);
    }

    try {
        if (!$ctx['skipEnd'] && $ctx['hasEndTag']) {
            $content = (string) ($ctx['acc'] ?? '') . (string) $generatedContent;
            if ($ctx['usesThisTag']) {
                $thisTag['executionmode'] = 'end';
                $thisTag['generatedcontent'] = $content;
                $GLOBALS['__cf_exit_module'] = null;
                module_run($ctx);
                $exit = $GLOBALS['__cf_exit_module'] ?? null;
                $GLOBALS['__cf_exit_module'] = null;
                if ($exit === 'loop') {
                    // Re-run the body: its output is appended to what generatedContent holds now.
                    $loop = true;
                    $ctx['acc'] = (string) $thisTag['generatedcontent'];
                } else {
                    echo $thisTag['generatedcontent'];
                }
            } else {
                // Template never reads thisTag: run once (start) and pass the body through.
                echo $content;
            }
        }
    } finally {
        if (!$loop) {
            \array_splice($GLOBALS['__cf_module_stack'], $depth - 1);
        }
    }
    return $loop;
}

/** Abort a started tag when its body threw: pop the module stack. */
function module_abort($ctx): void
{
    $depth = (int) ($ctx['depth'] ?? 1);
    if (isset($GLOBALS['__cf_module_stack']) && \is_array($GLOBALS['__cf_module_stack'])) {
        \array_splice($GLOBALS['__cf_module_stack'], $depth - 1);
    }
}

/**
 * Run a custom tag / cfmodule template with attributes + caller + thisTag scopes.
 *
 * @param array<string,mixed> $attrs
 */
function run_module($template, $attrs = [], $name = null, $hasEndTag = false, $generatedContent = ''): void
{
    $ctx = module_begin($template, $attrs, $name, $hasEndTag);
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
    foreach (\array_reverse($GLOBALS['__cf_module_stack'] ?? []) as $e) {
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
    foreach (\array_reverse($GLOBALS['__cf_module_stack'] ?? []) as $e) {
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
    $stack = $GLOBALS['__cf_module_stack'] ?? [];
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
    $copy = new Struct($current instanceof \ArrayObject ? $current->getArrayCopy() : (array) $current);

    $list = $parent['assocattribs'] ?? [];
    $list = \is_array($list) ? $list : (array) $list;
    $list[] = $copy;
    $parent['assocattribs'] = $list;

    if ($dataCollection !== null && $dataCollection !== '') {
        $key = \strtolower((string) $dataCollection);
        if ($key !== 'assocattribs') {
            $dc = $parent[$key] ?? [];
            $dc = \is_array($dc) ? $dc : (array) $dc;
            $dc[] = $copy;
            $parent[$key] = $dc;
        }
    }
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
    if (\class_exists($fqcn, false) || \interface_exists($fqcn, false)) {
        return $fqcn;
    }
    $declared = \array_merge(\get_declared_classes(), \get_declared_interfaces());
    foreach ($declared as $c) {
        if (\strcasecmp($c, $fqcn) === 0) {
            return $c;
        }
    }
    // Leaf name match: App\components\Counter ↔ createObject("Counter")
    $parts = \explode('.', \str_replace(['\\', '/'], '.', (string) $name));
    $want = \end($parts);
    if (\class_exists($want, false) || \interface_exists($want, false)) {
        return $want;
    }
    foreach ($declared as $c) {
        if (\strcasecmp($c, $want) === 0) {
            return $c;
        }
        if (\strcasecmp($c, 'App\\' . $want) === 0) {
            return $c;
        }
        $leaf = \strrchr($c, '\\');
        $leaf = $leaf === false ? $c : \substr($leaf, 1);
        if (\strcasecmp($leaf, $want) === 0) {
            return $c;
        }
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

function component_cf_name($fqcn): string
{
    $n = \ltrim((string) $fqcn, '\\');
    if (\stripos($n, 'App\\') === 0) {
        $n = \substr($n, 4);
    }
    return \str_replace('\\', '.', $n);
}

/** JSON-decoded `__CF_META` for the class itself (not inherited), or null. */
function component_meta_const(\ReflectionClass $rc): ?array
{
    if (!$rc->hasConstant('__CF_META')) {
        return null;
    }
    $c = $rc->getReflectionConstant('__CF_META');
    if (!$c || $c->getDeclaringClass()->getName() !== $rc->getName()) {
        return null;
    }
    $d = \json_decode((string) $c->getValue(), true);
    return \is_array($d) ? $d : null;
}

/** Decoded JSON → CF Struct (assoc) / array (list). */
function component_meta_value($v)
{
    if (!\is_array($v)) {
        return $v;
    }
    if (\array_is_list($v)) {
        return new \ArrayObject(\array_map(__NAMESPACE__ . '\\component_meta_value', $v));
    }
    $out = new Struct();
    foreach ($v as $k => $x) {
        $out[$k] = component_meta_value($x);
    }
    return $out;
}

function component_metadata(\ReflectionClass $rc): Struct
{
    $name = component_cf_name($rc->getName());
    $meta = component_meta_const($rc);
    $functions = [];
    if ($meta !== null && isset($meta['functions'])) {
        foreach ($meta['functions'] as $f) {
            $functions[] = component_meta_value($f);
        }
    } else {
        foreach ($rc->getMethods() as $m) {
            if ($m->getDeclaringClass()->getName() !== $rc->getName() || \strpos($m->getName(), '__') === 0) {
                continue;
            }
            $access = $m->isPrivate() ? 'private' : ($m->isProtected() ? 'protected' : 'public');
            $functions[] = new Struct(['name' => $m->getName(), 'access' => $access]);
        }
    }
    $properties = [];
    if ($meta !== null && isset($meta['properties'])) {
        foreach ($meta['properties'] as $p) {
            $properties[] = component_meta_value($p);
        }
    } else {
        foreach ($rc->getProperties() as $p) {
            if ($p->isStatic() || $p->getDeclaringClass()->getName() !== $rc->getName() || $p->getName() === 'variables') {
                continue;
            }
            $properties[] = new Struct(['name' => $p->getName()]);
        }
    }
    $implements = [];
    foreach ($rc->getInterfaceNames() as $i) {
        $implements[] = component_cf_name($i);
    }
    $md = new Struct([
        'name' => $name,
        'fullname' => $name,
        'type' => $rc->isInterface() ? 'interface' : 'component',
        'functions' => new \ArrayObject($functions),
        'properties' => new \ArrayObject($properties),
        'implements' => new \ArrayObject($implements),
    ]);
    if ($meta !== null) {
        foreach (['displayname', 'hint'] as $k) {
            if (isset($meta[$k])) {
                $md[$k] = $meta[$k];
            }
        }
    }
    $parent = $rc->getParentClass();
    if ($parent) {
        $md['extends'] = component_metadata($parent);
    }
    return $md;
}

/** getMetaData(obj) / getComponentMetaData("pkg.Name") via reflection. */
function get_metadata($objOrName)
{
    if (\function_exists(__NAMESPACE__.'\\is_query') && is_query($objOrName)) {
        $out = [];
        $types = $objOrName['types'] ?? [];
        foreach (($objOrName['columns'] ?? []) as $c) {
            $type = $types[\strtolower($c)] ?? 'varchar';
            $out[] = new Struct([
                'name' => $c,
                'typeName' => \strtoupper((string)$type),
                'isCaseSensitive' => !query_type_is_numeric($type),
            ]);
        }
        // Plain list so serializeJSON / json_encode emits a JSON array (not a keyed object).
        return $out;
    }
    if (\is_object($objOrName)) {
        if ($objOrName instanceof \ArrayObject || $objOrName instanceof \Closure) {
            // Non-component values: minimal struct so callers can still read .name
            return new Struct(['name' => \get_class($objOrName), 'type' => 'object']);
        }
        return component_metadata(new \ReflectionObject($objOrName));
    }
    $name = (string) $objOrName;
    $cls = find_class($name);
    if (!\class_exists($cls, false) && !\interface_exists($cls, false)) {
        if (!load_component($name)) {
            throw new Exception('Object', 'Cannot find component ' . $name);
        }
        $cls = find_class($name);
    }
    if (!\class_exists($cls, false) && !\interface_exists($cls, false)) {
        throw new Exception('Object', 'Component class not defined: ' . $name);
    }
    return component_metadata(new \ReflectionClass($cls));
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
