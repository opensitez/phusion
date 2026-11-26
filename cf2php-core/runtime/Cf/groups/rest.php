<?php
/**
 * Cf runtime group: rest — thin dispatcher over config/routes.php.
 */
namespace Cf;

/** Session-backed roles bag for roles= checks (stub until cflogin). */
function is_user_in_role($role): bool
{
    if (\session_status() !== \PHP_SESSION_ACTIVE) {
        @\session_start();
    }
    $roles = $_SESSION['cf_roles'] ?? $_SESSION['roles'] ?? [];
    if (\is_string($roles)) {
        $roles = \preg_split('/\s*,\s*/', $roles, -1, PREG_SPLIT_NO_EMPTY) ?: [];
    }
    if (!\is_array($roles)) {
        return false;
    }
    $want = \strtolower(\trim((string) $role));
    foreach ($roles as $r) {
        if (\strtolower(\trim((string) $r)) === $want) {
            return true;
        }
    }
    return false;
}

function user_has_roles($rolesCsv): bool
{
    $rolesCsv = \trim((string) $rolesCsv);
    if ($rolesCsv === '') {
        return true;
    }
    foreach (\preg_split('/\s*,\s*/', $rolesCsv, -1, PREG_SPLIT_NO_EMPTY) ?: [] as $r) {
        if (!is_user_in_role($r)) {
            return false;
        }
    }
    return true;
}

/**
 * Lightweight REST router: loads config/routes.php and dispatches.
 *
 * Route row shapes:
 *   ['GET', '/users/{id}', [UserService::class, 'getById']]
 *   ['GET', '/users/{id}', [UserService::class, 'getById'], ['roles' => ['admin'], 'returnFormat' => 'json']]
 */
final class Rest
{
    /** @var list<array>|null */
    private static $routes = null;

    public static function loadRoutes(?string $appRoot = null): array
    {
        if (self::$routes !== null) {
            return self::$routes;
        }
        $root = $appRoot ?: Config::appRoot();
        $path = \rtrim($root, "/\\") . DIRECTORY_SEPARATOR . 'config' . DIRECTORY_SEPARATOR . 'routes.php';
        $data = \is_file($path) ? include $path : [];
        self::$routes = \is_array($data) ? $data : [];
        return self::$routes;
    }

    /** Reset cached routes (tests). */
    public static function reset(): void
    {
        self::$routes = null;
    }

    /**
     * @return mixed
     */
    public static function dispatch(string $appRoot, string $path, string $httpMethod)
    {
        $httpMethod = \strtoupper($httpMethod);
        $path = '/' . \ltrim($path, '/');
        foreach (self::loadRoutes($appRoot) as $row) {
            if (!\is_array($row) || \count($row) < 3) {
                continue;
            }
            $method = \strtoupper((string) $row[0]);
            $pattern = (string) $row[1];
            $handler = $row[2];
            $opts = isset($row[3]) && \is_array($row[3]) ? $row[3] : [];
            if ($method !== $httpMethod && $method !== 'ANY') {
                continue;
            }
            $params = self::match($pattern, $path);
            if ($params === null) {
                continue;
            }
            $roles = $opts['roles'] ?? null;
            if ($roles !== null) {
                $csv = \is_array($roles) ? \implode(',', $roles) : (string) $roles;
                if (!user_has_roles($csv)) {
                    throw new Exception('Security', 'User is not in required role(s)');
                }
            }
            $result = self::invoke($handler, $params, $opts);
            self::emit($result, $opts['returnFormat'] ?? $opts['returnformat'] ?? 'json');
            return $result;
        }
        throw new Exception('Expression', 'No REST route for ' . $httpMethod . ' ' . $path);
    }

    /** @return array<string,string>|null */
    private static function match(string $pattern, string $path): ?array
    {
        $pattern = '/' . \ltrim($pattern, '/');
        $names = [];
        $regex = \preg_replace_callback('/\{([a-zA-Z_][a-zA-Z0-9_]*)\}/', function ($m) use (&$names) {
            $names[] = $m[1];
            return '([^/]+)';
        }, $pattern);
        $regex = '#^' . $regex . '$#';
        if (!\preg_match($regex, $path, $m)) {
            return null;
        }
        $params = [];
        foreach ($names as $i => $n) {
            $params[$n] = $m[$i + 1] ?? '';
        }
        return $params;
    }

    /**
     * @param mixed $handler
     * @param array<string,string> $params
     * @param array<string,mixed> $opts
     * @return mixed
     */
    private static function invoke($handler, array $params, array $opts)
    {
        if (\is_array($handler) && \count($handler) >= 2) {
            $class = $handler[0];
            $method = $handler[1];
            if (\is_string($class)) {
                $cls = \ltrim($class, '\\');
                if (!\class_exists($cls, false)) {
                    // Try CF dotted / App path load.
                    $dotted = \str_replace('\\', '.', $cls);
                    if (\stripos($dotted, 'App.') === 0) {
                        $dotted = \substr($dotted, 4);
                    }
                    load_component($dotted);
                }
                $obj = new $cls();
            } else {
                $obj = $class;
            }
            $rm = new \ReflectionMethod($obj, $method);
            $args = [];
            foreach ($rm->getParameters() as $p) {
                $n = $p->getName();
                if (\array_key_exists($n, $params)) {
                    $args[] = $params[$n];
                } elseif ($p->isDefaultValueAvailable()) {
                    $args[] = $p->getDefaultValue();
                } elseif ($p->isOptional() || $p->allowsNull()) {
                    $args[] = null;
                } else {
                    $args[] = $params[$n] ?? null;
                }
            }
            return $rm->invokeArgs($obj, $args);
        }
        if (\is_callable($handler)) {
            return $handler($params, $opts);
        }
        throw new Exception('Expression', 'Invalid REST handler');
    }

    /** @param mixed $result */
    private static function emit($result, $format): void
    {
        $format = \strtolower((string) $format);
        if ($format === 'json' || $format === 'jsonp') {
            if (!\headers_sent()) {
                \header('Content-Type: application/json; charset=utf-8');
            }
            echo \json_encode(self::jsonize($result));
            return;
        }
        if ($format === 'wddx' || $format === 'xml') {
            if (!\headers_sent()) {
                \header('Content-Type: application/xml; charset=utf-8');
            }
            echo '<?xml version="1.0"?><response>' . \htmlspecialchars((string) Value::string($result)) . '</response>';
            return;
        }
        echo Value::string($result);
    }

    /** @param mixed $v @return mixed */
    private static function jsonize($v)
    {
        if ($v instanceof Struct || $v instanceof \ArrayObject) {
            $out = [];
            foreach ($v as $k => $x) {
                $out[$k] = self::jsonize($x);
            }
            return $out;
        }
        if (\is_array($v)) {
            $out = [];
            foreach ($v as $k => $x) {
                $out[$k] = self::jsonize($x);
            }
            return $out;
        }
        if (\is_object($v)) {
            return self::jsonize((array) $v);
        }
        return $v;
    }
}
