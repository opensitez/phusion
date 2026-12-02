<?php
/**
 * Cf runtime group: async — cfthread stand-in (pcntl fork on CLI, else sync).
 */
namespace Cf;

/** A timeout body keeps the caller's PHP frame. Ticks enforce the deadline in that frame. */
final class RequestDeadline
{
    private ?float $expires = null;

    public function __construct(private mixed $duration)
    {
        if ($duration === null) {
            return;
        }
        $seconds = \is_numeric($duration) ? (float) $duration : timespan_to_seconds($duration);
        if ($seconds !== null && $seconds > 0) {
            $this->expires = \hrtime(true) + $seconds * 1_000_000_000;
            \register_tick_function([$this, 'check']);
        }
    }

    public function check(): void
    {
        if ($this->expires !== null && \hrtime(true) >= $this->expires) {
            throw new DeadlineExceeded($this);
        }
    }

    public function close(): void
    {
        if ($this->expires !== null) {
            $this->expires = null;
            \unregister_tick_function([$this, 'check']);
        }
    }

    public function handle(\Throwable $error, $onTimeout, $onError): void
    {
        $this->close();
        if ($error instanceof DeadlineExceeded) {
            if ($error->deadline !== $this || $onTimeout === null) {
                throw $error;
            }
            apply($onTimeout, [$this->duration]);
        } elseif ($onError !== null) {
            apply($onError, [Exception::info($error)]);
        } else {
            throw $error;
        }
    }
}

final class DeadlineExceeded extends \RuntimeException
{
    public function __construct(public readonly RequestDeadline $deadline)
    {
        parent::__construct('cftimeout exceeded its time limit');
    }
}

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

    public static function isCurrent(): bool
    {
        return isset($GLOBALS['cfthread']) || JavaScheduledJob::isRunningInCurrentFiber();
    }

    /** @param array<string,mixed> $attrs @return ArrayValue<string,mixed> the thread scope */
    public static function run(string $name, callable $body, array $attrs = []): ArrayValue
    {
        $name = $name !== '' ? $name : 'thread_' . (++self::$seq);
        if (isset(self::$reg[$name]) && self::poll($name)) {
            throw new ExpressionException('cfthread: thread "' . $name . '" is already running');
        }
        $bag = new ArrayValue([
            'name' => $name, 'status' => 'RUNNING', 'attributes' => $attrs,
            'output' => '', 'error' => null, 'starttime' => \microtime(true), 'elapsedtime' => 0,
        ], true);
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
        $seconds = \max(0, (int) $ms) / 1000;
        if (JavaScheduledJob::isRunningInCurrentFiber()) {
            \Fiber::suspend($seconds);
            return;
        }
        \usleep((int) ($seconds * 1000000));
        JavaScheduledExecutor::runDue();
    }

    /** @return ArrayValue<string,mixed> */
    public static function scope(string $name): ArrayValue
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
            ? @\unserialize((string) \file_get_contents($tmp), ['allowed_classes' => [ArrayValue::class, \stdClass::class]])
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
    private static function execute(callable $body, ArrayValue $bag, array $attrs): void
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

/**
 * Adobe/Lucee Future for runAsync — then / error / get.
 * Runs via pcntl fork when available; otherwise resolves lazily on get().
 */
final class Future
{
    /** @var callable|null */
    private $starter;
    /** @var list<callable> */
    private array $thens = [];
    /** @var callable|null */
    private $onError = null;
    /** @var mixed */
    private $value = null;
    private ?\Throwable $error = null;
    private bool $resolved = false;
    private string $threadName = '';
    private int $timeoutMs;

    /** @param callable():mixed $callback */
    public static function start(callable $callback, int $timeoutMs = 1000): self
    {
        $f = new self();
        $f->timeoutMs = \max(0, $timeoutMs);
        $f->starter = $callback;
        if (Thread::canFork()) {
            $f->threadName = 'async_' . \bin2hex(\random_bytes(4));
            Thread::run($f->threadName, static function () use ($callback, $f) {
                try {
                    $GLOBALS['cfthread']['result'] = $callback();
                } catch (\Throwable $e) {
                    $GLOBALS['cfthread']['error'] = $e->getMessage();
                    $GLOBALS['cfthread']['result'] = null;
                }
            });
        }
        return $f;
    }

    public function then(callable $cb): self
    {
        $this->thens[] = $cb;
        return $this;
    }

    public function error(callable $cb): self
    {
        $this->onError = $cb;
        return $this;
    }

    /** @param int|null $timeoutMs override */
    public function get($timeoutMs = null)
    {
        $this->resolve($timeoutMs);
        if ($this->error !== null) {
            if ($this->onError !== null) {
                return ($this->onError)($this->error);
            }
            throw $this->error;
        }
        $v = $this->value;
        foreach ($this->thens as $t) {
            $v = $t($v);
        }
        return $v;
    }

    public function isDone(): bool
    {
        if ($this->resolved) {
            return true;
        }
        if ($this->threadName !== '' && !Thread::isAlive($this->threadName)) {
            $this->resolve(0);
            return true;
        }
        return false;
    }

    private function resolve($timeoutMs): void
    {
        if ($this->resolved) {
            return;
        }
        $ms = $timeoutMs !== null ? (int) $timeoutMs : $this->timeoutMs;
        if ($this->threadName !== '') {
            $sec = $ms > 0 ? $ms / 1000.0 : null;
            Thread::join($this->threadName, $sec);
            $bag = Thread::scope($this->threadName);
            if (!empty($bag['error'])) {
                $this->error = new ExpressionException((string) $bag['error']);
            } else {
                $this->value = $bag['result'] ?? null;
            }
            $this->resolved = true;
            return;
        }
        // Sync fallback
        try {
            $this->value = ($this->starter)();
        } catch (\Throwable $e) {
            $this->error = $e;
        }
        $this->resolved = true;
    }
}

/**
 * runAsync(callback [, timeoutMs]) → Future
 * @param callable|mixed $callback
 */
function run_async($callback, $timeoutMs = 1000): Future
{
    if (!\is_callable($callback)) {
        throw new ExpressionException('runAsync: callback required');
    }
    return Future::start($callback, (int) $timeoutMs);
}

final class JavaThread
{
    public function currentThread(): self
    {
        return $this;
    }

    public function hashCode(): int
    {
        return \getmypid();
    }

    public function getName(): string
    {
        return $GLOBALS['cfthread']['name'] ?? 'main';
    }

    public function sleep(int $milliseconds): void
    {
        Thread::sleep($milliseconds);
    }
}

final class JavaDynamicProxy
{
    public function __construct(private object $target)
    {
    }

    public function __call(string $method, array $args): mixed
    {
        return invoke_method($this->target, $method, $args);
    }
}

function create_dynamic_proxy($target, $interfaces): JavaDynamicProxy
{
    if (\is_string($target)) {
        $target = create_component($target);
    }
    if (!\is_object($target)) {
        throw new ExpressionException('createDynamicProxy requires a component');
    }
    return new JavaDynamicProxy($target);
}

final class JavaExecutors
{
    public function newScheduledThreadPool(int $size): JavaScheduledExecutor
    {
        if ($size < 1) {
            throw new Exception('java.lang.IllegalArgumentException', 'Pool size must be positive');
        }
        return new JavaScheduledExecutor();
    }
}

/**
 * PHP requests have no JVM worker pool. Run ready tasks cooperatively on sleep,
 * future waits and request shutdown while preserving the component instances.
 */
final class JavaScheduledExecutor
{
    /** @var array<int,JavaScheduledJob> */
    private static array $jobs = [];
    private static bool $registered = false;

    public function schedule(object $task, int $delay, string $unit): JavaScheduledJob
    {
        return self::enqueue($task->call(...), $delay, $unit);
    }

    public function scheduleWithFixedDelay(object $task, int $delay, int $interval, string $unit): JavaScheduledJob
    {
        return self::enqueue($task->run(...), $delay, $unit, $interval);
    }

    public function scheduleAtFixedRate(object $task, int $delay, int $period, string $unit): JavaScheduledJob
    {
        return self::enqueue($task->run(...), $delay, $unit, $period, true);
    }

    private static function enqueue(\Closure $task, int $delay, string $unit, ?int $period = null, bool $fixedRate = false): JavaScheduledJob
    {
        if ($period !== null && $period <= 0) {
            throw new Exception('java.lang.IllegalArgumentException', 'Period must be positive');
        }
        $scale = self::secondsPerUnit($unit);
        $job = new JavaScheduledJob($task, \microtime(true) + \max(0, $delay) * $scale, $period === null ? null : $period * $scale, $fixedRate);
        self::$jobs[\spl_object_id($job)] = $job;
        if (!self::$registered) {
            \register_shutdown_function(self::runDue(...));
            self::$registered = true;
        }
        return $job;
    }

    public static function secondsPerUnit(string $unit): float
    {
        return match (\strtoupper($unit)) {
            'DAYS' => 86400,
            'HOURS' => 3600,
            'MINUTES' => 60,
            'SECONDS' => 1,
            'MILLISECONDS' => 1e-3,
            'MICROSECONDS' => 1e-6,
            'NANOSECONDS' => 1e-9,
            default => throw new ExpressionException('Unknown TimeUnit: ' . $unit),
        };
    }

    public static function runDue(): void
    {
        if (JavaScheduledJob::isRunningInCurrentFiber()) {
            return;
        }
        foreach (self::$jobs as $id => $job) {
            $job->runIfDue();
            if ($job->isDone()) {
                unset(self::$jobs[$id]);
            }
        }
    }
}

final class JavaScheduledJob
{
    private static ?\Fiber $runningFiber = null;
    private ?\Fiber $fiber = null;
    private bool $done = false;
    private bool $cancelled = false;
    private mixed $result = null;
    private ?\Throwable $error = null;
    private float $occurrence;

    public function __construct(
        private \Closure $task,
        private float $due,
        private ?float $period,
        private bool $fixedRate,
    ) {
        $this->occurrence = $due;
    }

    public static function isRunningInCurrentFiber(): bool
    {
        return self::$runningFiber !== null && self::$runningFiber === \Fiber::getCurrent();
    }

    public function runIfDue(): void
    {
        if ($this->done || \microtime(true) < $this->due) {
            return;
        }
        $this->fiber ??= new \Fiber($this->task);
        $previous = self::$runningFiber;
        self::$runningFiber = $this->fiber;
        try {
            $wait = $this->fiber->isStarted() ? $this->fiber->resume() : $this->fiber->start();
            if (!$this->fiber->isTerminated()) {
                $this->due = \microtime(true) + $wait;
                return;
            }
            $this->result = $this->fiber->getReturn();
            $this->fiber = null;
            if ($this->period === null) {
                $this->done = true;
            } else {
                $base = $this->fixedRate ? $this->occurrence : \microtime(true);
                $this->due = $this->occurrence = $base + $this->period;
            }
        } catch (\Throwable $error) {
            $this->error = $error;
            $this->done = true;
        } finally {
            self::$runningFiber = $previous;
        }
    }

    public function isDone(): bool { return $this->done; }
    public function isCancelled(): bool { return $this->cancelled; }
    public function isPeriodic(): bool { return $this->period !== null; }

    public function cancel(bool $interrupt = false): bool
    {
        if ($this->done || (!$interrupt && $this->fiber?->isRunning())) {
            return false;
        }
        $this->done = $this->cancelled = true;
        return true;
    }

    public function getDelay(string $unit): int
    {
        return (int) (($this->due - \microtime(true)) / JavaScheduledExecutor::secondsPerUnit($unit));
    }

    public function get(?int $timeout = null, string $unit = 'MILLISECONDS'): mixed
    {
        $deadline = $timeout === null ? INF : \microtime(true) + $timeout * JavaScheduledExecutor::secondsPerUnit($unit);
        while (!$this->done) {
            $this->runIfDue();
            if ($this->done) {
                break;
            }
            $remaining = $deadline - \microtime(true);
            if ($remaining <= 0) {
                throw new Exception('java.util.concurrent.TimeoutException', 'Scheduled task did not finish in time');
            }
            \usleep((int) (\max(0.001, \min($remaining, $this->due - \microtime(true), 0.1)) * 1000000));
        }
        if ($this->cancelled) {
            throw new Exception('java.util.concurrent.CancellationException', 'Scheduled task was cancelled');
        }
        if ($this->error !== null) {
            throw $this->error;
        }
        return $this->result;
    }
}
