<?php
/**
 * Cf runtime group: async — cfthread stand-in (pcntl fork on CLI, else sync).
 */
namespace Cf;

final class Thread
{
    use Attrs;

    /** @var array<string,array{pid:int,tmp:string,done:bool}> */
    private static array $reg = [];
    private static int $seq = 0;

    public static function canFork(): bool
    {
        return PHP_SAPI === 'cli' && \function_exists('pcntl_fork') && \function_exists('pcntl_waitpid');
    }

    /** @param array<string,mixed> $attrs @return \ArrayObject<string,mixed> the thread scope */
    public static function run(string $name, callable $body, array $attrs = []): \ArrayObject
    {
        $name = $name !== '' ? $name : 'thread_' . (++self::$seq);
        if (isset(self::$reg[$name]) && self::poll($name)) {
            throw new ExpressionException('cfthread: thread "' . $name . '" is already running');
        }
        $bag = new \ArrayObject([
            'name' => $name, 'status' => 'RUNNING', 'attributes' => $attrs,
            'output' => '', 'error' => null, 'starttime' => \microtime(true), 'elapsedtime' => 0,
        ], \ArrayObject::ARRAY_AS_PROPS);
        $GLOBALS['cf_thread_scopes'][$name] = $bag;
        self::$reg[$name] = ['pid' => 0, 'tmp' => '', 'done' => false];

        $pid = -1;
        $tmp = \sys_get_temp_dir() . '/cf_thread_' . \getmypid() . '_' . \md5($name . \microtime()) . '.dat';
        if (self::canFork()) {
            $pid = \pcntl_fork();
        }
        if ($pid === 0) {
            while (\ob_get_level() > 0) {
                @\ob_end_clean();
            }
            self::execute($body, $bag, $attrs);
            $data = $bag->getArrayCopy();
            try {
                $blob = \serialize($data);
            } catch (\Throwable $e) {
                $blob = \serialize(\array_intersect_key($data, \array_flip(['status', 'output', 'error', 'elapsedtime'])));
            }
            @\file_put_contents($tmp, $blob);
            if (\function_exists('posix_kill')) {
                \posix_kill(\getmypid(), 9);
            }
            exit(0);
        }
        if ($pid > 0) {
            self::$reg[$name]['pid'] = $pid;
            self::$reg[$name]['tmp'] = $tmp;
        } else {
            self::execute($body, $bag, $attrs);
            self::$reg[$name]['done'] = true;
        }
        return $bag;
    }

    /** @param string|string[]|null $names @param int|float|null $timeoutSeconds */
    public static function join($names, $timeoutSeconds = null): bool
    {
        $list = self::names($names);
        $deadline = $timeoutSeconds !== null && (float) $timeoutSeconds > 0 ? \microtime(true) + (float) $timeoutSeconds : null;
        foreach ($list as $n) {
            while (self::poll($n)) {
                if ($deadline !== null && \microtime(true) >= $deadline) {
                    return false;
                }
                \usleep(10000);
            }
        }
        return true;
    }

    public static function terminate(string $name): bool
    {
        self::assertKnown($name);
        $pid = self::$reg[$name]['pid'];
        if (!self::poll($name)) {
            return false;
        }
        self::kill($pid, 15);
        for ($i = 0; $i < 100 && self::poll($name); $i++) {
            \usleep(10000);
        }
        if (self::poll($name)) {
            self::kill($pid, 9);
            \pcntl_waitpid($pid, $st);
            self::finish($name);
        }
        $GLOBALS['cf_thread_scopes'][$name]['status'] = 'TERMINATED';
        return true;
    }

    public static function isAlive(string $name): bool
    {
        self::assertKnown($name);
        return self::poll($name);
    }

    public static function sleep($ms): void
    {
        \usleep(\max(0, (int) $ms) * 1000);
    }

    /** @return \ArrayObject<string,mixed> */
    public static function scope(string $name): \ArrayObject
    {
        self::assertKnown($name);
        return $GLOBALS['cf_thread_scopes'][$name];
    }

    /** @param string|string[]|null $names @return string[] */
    private static function names($names): array
    {
        if ($names === null || $names === '' || $names === []) {
            return \array_keys(self::$reg);
        }
        $list = \is_array($names) ? $names : (\preg_split('/\s*,\s*/', (string) $names, -1, PREG_SPLIT_NO_EMPTY) ?: []);
        foreach ($list as $n) {
            self::assertKnown((string) $n);
        }
        return \array_map('strval', $list);
    }

    private static function assertKnown(string $name): void
    {
        if (!isset(self::$reg[$name])) {
            throw new ExpressionException('cfthread: unknown thread "' . $name . '"');
        }
    }

    private static function kill(int $pid, int $sig): void
    {
        if (\function_exists('posix_kill')) {
            \posix_kill($pid, $sig);
        } else {
            @\exec('kill -' . $sig . ' ' . $pid . ' 2>/dev/null');
        }
    }

    /** True while a forked child is still running; reaps it otherwise. */
    private static function poll(string $name): bool
    {
        $r = self::$reg[$name];
        if ($r['done'] || $r['pid'] <= 0) {
            return false;
        }
        $res = \pcntl_waitpid($r['pid'], $st, WNOHANG);
        if ($res === 0) {
            return true;
        }
        self::finish($name);
        return false;
    }

    private static function finish(string $name): void
    {
        $bag = $GLOBALS['cf_thread_scopes'][$name];
        $tmp = self::$reg[$name]['tmp'];
        self::$reg[$name]['done'] = true;
        $data = $tmp !== '' && \is_file($tmp)
            ? @\unserialize((string) \file_get_contents($tmp), ['allowed_classes' => [\ArrayObject::class, \stdClass::class]])
            : false;
        if ($tmp !== '') {
            @\unlink($tmp);
        }
        if (\is_array($data)) {
            foreach ($data as $k => $v) {
                $bag[$k] = $v;
            }
        } elseif ($bag['status'] === 'RUNNING') {
            $bag['status'] = 'TERMINATED';
        }
        $bag['elapsedtime'] = (int) ((\microtime(true) - $bag['starttime']) * 1000);
    }

    /** @param array<string,mixed> $attrs */
    private static function execute(callable $body, \ArrayObject $bag, array $attrs): void
    {
        $had = \array_key_exists('cfthread', $GLOBALS);
        $prev = $had ? $GLOBALS['cfthread'] : null;
        $GLOBALS['cfthread'] = $bag;
        \ob_start();
        try {
            $body($bag, $attrs);
            $bag['status'] = 'COMPLETED';
        } catch (\Throwable $e) {
            $bag['status'] = 'TERMINATED';
            $bag['error'] = ['message' => $e->getMessage(), 'type' => $e instanceof Exception ? $e->cfType : \get_class($e), 'detail' => $e instanceof Exception ? $e->cfDetail : ''];
        } finally {
            $bag['output'] = (string) \ob_get_clean();
            $bag['elapsedtime'] = (int) ((\microtime(true) - $bag['starttime']) * 1000);
            if ($had) {
                $GLOBALS['cfthread'] = $prev;
            } else {
                unset($GLOBALS['cfthread']);
            }
        }
    }
}

/** `<cflogin>` / `<cfloginuser>` / `<cflogout>` — session-backed auth. */

/** @param string|string[]|null $names */
function thread_join($names = null, $timeoutSeconds = null): bool
{
    return Thread::join($names, $timeoutSeconds);
}

function thread_terminate(string $name): bool
{
    return Thread::terminate($name);
}

function is_thread_alive(string $name): bool
{
    return Thread::isAlive($name);
}
