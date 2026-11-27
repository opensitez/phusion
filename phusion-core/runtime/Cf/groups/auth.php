<?php
/**
 * Cf runtime group: auth
 * Session/cookie login, roles, and CF auth builtins.
 *
 *   \Cf\Auth::run('login'|…, $attrs [, $body])
 *   getAuthUser() / isUserLoggedIn() / isUserInRole() / getUserRoles()
 */
namespace Cf;

/**
 * `<cflogin>` / `<cfloginuser>` / `<cflogout>` — full session (or cookie) auth.
 *
 * CF semantics we honour:
 * - `cflogin` body runs only when nobody is logged in (or idle timed out).
 * - `cfloginuser` establishes identity + roles (app verifies credentials first).
 * - `cflogout` clears auth for the current application token.
 * - Idle timeout is enforced on every auth read (user / roles / inRole).
 * - `applicationtoken` isolates auth keys when multiple apps share a session.
 * - `loginstorage="cookie"` mirrors identity into a signed cookie (optional).
 */
final class Auth
{
    use Attrs;

    private const SESS_USER = 'cf_auth_user';
    private const SESS_ROLES = 'cf_auth_roles';
    private const SESS_PASS = 'cf_auth_password';
    private const SESS_LAST = 'cf_auth_last';
    private const SESS_IDLE = 'cf_auth_idle';
    private const SESS_TOKEN = 'cf_auth_token';
    private const SESS_STORAGE = 'cf_auth_storage';

    /** Default idle seconds when cflogin sets idletimeout (0 = none). */
    private static int $defaultIdle = 0;
    private static string $appToken = '';
    private static string $cookieDomain = '';
    private static bool $cookieSecure = false;

    /**
     * @param array<string,mixed> $attrs
     * @return mixed body result for login; bool for loginuser/logout
     */
    public static function run(string $action, array $attrs = [], ?callable $body = null)
    {
        self::boot($attrs);
        switch (\strtolower($action)) {
            case 'login':
                return self::loginGate($attrs, $body);
            case 'loginuser':
                return self::loginUser($attrs);
            case 'logout':
                return self::logout();
            default:
                throw new ExpressionException('cflogin: unsupported action ' . $action);
        }
    }

    /** Configure defaults from cflogin attrs (idletimeout, applicationtoken, cookiedomain…). */
    public static function configure(array $attrs): void
    {
        self::boot($attrs);
    }

    public static function user(): string
    {
        self::ensureSession();
        self::enforceIdle();
        self::hydrateFromCookie();
        return (string) (self::bag()[self::SESS_USER] ?? '');
    }

    public static function isLoggedIn(): bool
    {
        return self::user() !== '';
    }

    /** @return list<string> */
    public static function roles(): array
    {
        self::ensureSession();
        self::enforceIdle();
        self::hydrateFromCookie();
        $r = self::bag()[self::SESS_ROLES] ?? [];
        if (\is_string($r)) {
            $r = self::splitRoles($r);
        }
        if (!\is_array($r)) {
            return [];
        }
        return \array_values(\array_map('strval', $r));
    }

    public static function inRole($role): bool
    {
        $want = \strtolower(\trim((string) $role));
        if ($want === '') {
            return true;
        }
        foreach (self::roles() as $r) {
            if (\strtolower(\trim((string) $r)) === $want) {
                return true;
            }
        }
        return false;
    }

    /** True when every role in a comma list is present. */
    public static function hasRoles($rolesCsv): bool
    {
        $rolesCsv = \trim((string) $rolesCsv);
        if ($rolesCsv === '') {
            return true;
        }
        foreach (self::splitRoles($rolesCsv) as $r) {
            if (!self::inRole($r)) {
                return false;
            }
        }
        return true;
    }

    /** True when any role matches. */
    public static function hasAnyRole($rolesCsv): bool
    {
        $rolesCsv = \trim((string) $rolesCsv);
        if ($rolesCsv === '') {
            return true;
        }
        foreach (self::splitRoles($rolesCsv) as $r) {
            if (self::inRole($r)) {
                return true;
            }
        }
        return false;
    }

    /**
     * Establish identity. Password is stored hashed for getAuthUser contexts that
     * expect it; credential checking is the caller's job before this runs.
     *
     * @param array<string,mixed>|string $roles
     */
    public static function loginUser(array $attrs): bool
    {
        self::boot($attrs);
        $name = \trim((string) self::atr($attrs, 'name', ''));
        if ($name === '') {
            throw new ExpressionException('cfloginuser: name required');
        }
        $password = (string) self::atr($attrs, 'password', '');
        $roles = self::atr($attrs, 'roles', []);
        if (!\is_array($roles)) {
            $roles = self::splitRoles((string) $roles);
        } else {
            $roles = \array_values(\array_map('strval', $roles));
        }

        if (\session_status() === \PHP_SESSION_ACTIVE && !\headers_sent()) {
            @\session_regenerate_id(true);
        }

        $bag = &self::bag();
        $bag[self::SESS_USER] = $name;
        $bag[self::SESS_ROLES] = $roles;
        $bag[self::SESS_PASS] = $password !== '' ? self::hashPassword($password) : '';
        $bag[self::SESS_LAST] = \time();
        $bag[self::SESS_IDLE] = self::$defaultIdle;
        $bag[self::SESS_TOKEN] = self::$appToken;
        $storage = \strtolower((string) self::atr($attrs, 'loginstorage', self::atr($attrs, 'storage', 'session')));
        $bag[self::SESS_STORAGE] = $storage === 'cookie' ? 'cookie' : 'session';

        // Compatibility aliases used by older Rest helpers / apps.
        $_SESSION['cf_roles'] = $roles;
        $_SESSION['roles'] = $roles;
        $_SESSION['cf_auth_user'] = $name;

        if ($bag[self::SESS_STORAGE] === 'cookie') {
            self::writeCookie($name, $roles, $password);
        }

        self::touch();
        return true;
    }

    public static function logout(): bool
    {
        self::ensureSession();
        $bag = &self::bag();
        unset(
            $bag[self::SESS_USER],
            $bag[self::SESS_ROLES],
            $bag[self::SESS_PASS],
            $bag[self::SESS_LAST],
            $bag[self::SESS_IDLE],
            $bag[self::SESS_TOKEN],
            $bag[self::SESS_STORAGE]
        );
        unset($_SESSION['cf_roles'], $_SESSION['roles'], $_SESSION['cf_auth_user']);
        self::clearCookie();
        return true;
    }

    /** Require login; throws ExpressionException when anonymous. */
    public static function requireLogin(): void
    {
        if (!self::isLoggedIn()) {
            throw new ExpressionException('Not authenticated');
        }
    }

    /** Require a role; throws when missing. */
    public static function requireRole($role): void
    {
        self::requireLogin();
        if (!self::inRole($role)) {
            throw new ExpressionException('Not authorized for role ' . $role);
        }
    }

    /** Verify a cleartext password against the hashed value stored at login. */
    public static function checkPassword(string $password): bool
    {
        self::ensureSession();
        self::enforceIdle();
        $hash = (string) (self::bag()[self::SESS_PASS] ?? '');
        if ($hash === '') {
            return $password === '';
        }
        return \password_verify($password, $hash);
    }

    /** @return array{user:string,roles:list<string>,loggedIn:bool,idleTimeout:int,lastActivity:int} */
    public static function info(): array
    {
        return [
            'user' => self::user(),
            'roles' => self::roles(),
            'loggedIn' => self::isLoggedIn(),
            'idleTimeout' => (int) (self::bag()[self::SESS_IDLE] ?? 0),
            'lastActivity' => (int) (self::bag()[self::SESS_LAST] ?? 0),
        ];
    }

    // ─── internals ───────────────────────────────────────────────────────────

    /** @param array<string,mixed> $attrs */
    private static function loginGate(array $attrs, ?callable $body)
    {
        self::boot($attrs);
        if (self::isLoggedIn()) {
            self::touch();
            return null;
        }
        return $body !== null ? $body() : null;
    }

    /** @param array<string,mixed> $attrs */
    private static function boot(array $attrs): void
    {
        self::ensureSession();
        $token = self::atr($attrs, 'applicationtoken');
        if ($token !== null && $token !== '') {
            self::$appToken = (string) $token;
        } elseif (self::$appToken === '' && \class_exists(__NAMESPACE__ . '\\Config', false)) {
            $n = Config::get('name', '');
            if (\is_string($n) && $n !== '') {
                self::$appToken = $n;
            }
        }
        $idle = self::atr($attrs, 'idletimeout');
        if ($idle !== null && $idle !== '') {
            // CF idletimeout is seconds (sometimes a timespan days value — accept int seconds).
            self::$defaultIdle = \max(0, (int) $idle);
        }
        $dom = self::atr($attrs, 'cookiedomain');
        if ($dom !== null) {
            self::$cookieDomain = (string) $dom;
        }
        if (self::atr($attrs, 'cookiesecure') !== null) {
            self::$cookieSecure = self::truthy(self::atr($attrs, 'cookiesecure'));
        } elseif (!empty($_SERVER['HTTPS']) && $_SERVER['HTTPS'] !== 'off') {
            self::$cookieSecure = true;
        }
    }

    private static function ensureSession(): void
    {
        if (\session_status() === \PHP_SESSION_NONE) {
            @\session_start();
        }
        if (!isset($_SESSION) || !\is_array($_SESSION)) {
            $_SESSION = [];
        }
        $ns = self::ns();
        if (!isset($_SESSION[$ns]) || !\is_array($_SESSION[$ns])) {
            $_SESSION[$ns] = [];
        }
    }

    private static function ns(): string
    {
        return self::$appToken !== '' ? 'cf_auth:' . self::$appToken : 'cf_auth';
    }

    /** @return array<string,mixed> */
    private static function &bag(): array
    {
        self::ensureSession();
        $ns = self::ns();
        if (!isset($_SESSION[$ns]) || !\is_array($_SESSION[$ns])) {
            $_SESSION[$ns] = [];
        }
        return $_SESSION[$ns];
    }

    private static function enforceIdle(): void
    {
        $bag = &self::bag();
        $idle = (int) ($bag[self::SESS_IDLE] ?? self::$defaultIdle);
        if ($idle <= 0) {
            return;
        }
        $last = (int) ($bag[self::SESS_LAST] ?? 0);
        if ($last > 0 && (\time() - $last) > $idle) {
            self::logout();
        }
    }

    private static function touch(): void
    {
        $bag = &self::bag();
        if (($bag[self::SESS_USER] ?? '') !== '') {
            $bag[self::SESS_LAST] = \time();
            if (self::$defaultIdle > 0 && empty($bag[self::SESS_IDLE])) {
                $bag[self::SESS_IDLE] = self::$defaultIdle;
            }
        }
    }

    private static function hashPassword(string $password): string
    {
        return \password_hash($password, \PASSWORD_DEFAULT);
    }

    /** @return list<string> */
    private static function splitRoles(string $csv): array
    {
        $parts = \preg_split('/\s*,\s*/', $csv, -1, \PREG_SPLIT_NO_EMPTY) ?: [];
        return \array_values(\array_map('strval', $parts));
    }

    private static function cookieName(): string
    {
        $tok = self::$appToken !== '' ? \preg_replace('/[^a-zA-Z0-9_]/', '_', self::$appToken) : 'default';
        return 'CFAUTH_' . $tok;
    }

    private static function cookieSecret(): string
    {
        if (\defined('CF_AUTH_COOKIE_SECRET')) {
            return (string) \constant('CF_AUTH_COOKIE_SECRET');
        }
        $root = '';
        if (\class_exists(__NAMESPACE__ . '\\Config', false)) {
            $root = (string) (Config::appRoot() ?? '');
        }
        return 'cf-auth:' . $root . ':' . self::$appToken;
    }

    /** @param list<string> $roles */
    private static function writeCookie(string $user, array $roles, string $password): void
    {
        if (\headers_sent()) {
            return;
        }
        $payload = \json_encode([
            'u' => $user,
            'r' => $roles,
            'p' => $password !== '' ? self::hashPassword($password) : '',
            't' => \time(),
            'i' => self::$defaultIdle,
        ], \JSON_UNESCAPED_SLASHES);
        if ($payload === false) {
            return;
        }
        $sig = \hash_hmac('sha256', $payload, self::cookieSecret());
        $val = \base64_encode($payload . '.' . $sig);
        $opts = [
            'expires' => self::$defaultIdle > 0 ? \time() + self::$defaultIdle : 0,
            'path' => '/',
            'secure' => self::$cookieSecure,
            'httponly' => true,
            'samesite' => 'Lax',
        ];
        if (self::$cookieDomain !== '') {
            $opts['domain'] = self::$cookieDomain;
        }
        \setcookie(self::cookieName(), $val, $opts);
    }

    private static function clearCookie(): void
    {
        if (\headers_sent()) {
            return;
        }
        $opts = [
            'expires' => \time() - 3600,
            'path' => '/',
            'secure' => self::$cookieSecure,
            'httponly' => true,
            'samesite' => 'Lax',
        ];
        if (self::$cookieDomain !== '') {
            $opts['domain'] = self::$cookieDomain;
        }
        \setcookie(self::cookieName(), '', $opts);
    }

    private static function hydrateFromCookie(): void
    {
        $bag = &self::bag();
        if (($bag[self::SESS_USER] ?? '') !== '') {
            return;
        }
        $raw = $_COOKIE[self::cookieName()] ?? '';
        if ($raw === '') {
            return;
        }
        $decoded = \base64_decode((string) $raw, true);
        if ($decoded === false || !\str_contains($decoded, '.')) {
            return;
        }
        [$payload, $sig] = \explode('.', $decoded, 2);
        if (!\hash_equals(\hash_hmac('sha256', $payload, self::cookieSecret()), $sig)) {
            return;
        }
        $data = \json_decode($payload, true);
        if (!\is_array($data) || empty($data['u'])) {
            return;
        }
        $idle = (int) ($data['i'] ?? 0);
        $t = (int) ($data['t'] ?? 0);
        if ($idle > 0 && $t > 0 && (\time() - $t) > $idle) {
            self::clearCookie();
            return;
        }
        $bag[self::SESS_USER] = (string) $data['u'];
        $bag[self::SESS_ROLES] = \is_array($data['r'] ?? null) ? $data['r'] : [];
        $bag[self::SESS_PASS] = (string) ($data['p'] ?? '');
        $bag[self::SESS_LAST] = \time();
        $bag[self::SESS_IDLE] = $idle;
        $bag[self::SESS_STORAGE] = 'cookie';
        $_SESSION['cf_roles'] = $bag[self::SESS_ROLES];
        $_SESSION['roles'] = $bag[self::SESS_ROLES];
        $_SESSION['cf_auth_user'] = $bag[self::SESS_USER];
    }
}

function is_user_in_role($role): bool
{
    return Auth::inRole($role);
}

function user_has_roles($rolesCsv): bool
{
    return Auth::hasRoles($rolesCsv);
}

function get_auth_user(): string
{
    return Auth::user();
}

function is_user_logged_in(): bool
{
    return Auth::isLoggedIn();
}

/** @return list<string> */
function get_user_roles(): array
{
    return Auth::roles();
}
