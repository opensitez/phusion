<?php
/**
 * Cf runtime group: net
 * Cache, Lock, Http, Mail, Pop/Imap, Thread, Auth, ErrorPage —
 * PHP equivalents for cfcache, cflock, cfhttp, cfmail, cfpop, cfimap, cfthread, cflogin, cferror.
 */
namespace Cf;

/** Case-insensitive attribute lookup shared by the classes in this group. */
trait NetAttrs
{
    /** @param array<string|int,mixed> $attrs */
    private static function atr(array $attrs, string $key, $default = null)
    {
        foreach ($attrs as $k => $v) {
            if (\strcasecmp((string) $k, $key) === 0) {
                return $v;
            }
        }
        return $default;
    }

    private static function truthy($v, bool $default = false): bool
    {
        if ($v === null || $v === '') {
            return $default;
        }
        if (\is_bool($v)) {
            return $v;
        }
        return \in_array(\strtolower(\trim((string) $v)), ['1', 'true', 'yes', 'on', 'y'], true);
    }
}

/** `<cfcache>` — file-based (or APCu) page/fragment and key/value cache. */
final class Cache
{
    use NetAttrs;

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
        $rec = @\unserialize($raw, ['allowed_classes' => [\ArrayObject::class, \stdClass::class]]);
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
    use NetAttrs;

    /** @var array<string,bool> locks held by this process (re-entrant) */
    private static array $held = [];

    /**
     * @param int|float|string|null $timeoutSeconds
     * @return mixed body result
     */
    public static function run(string $name, $timeoutSeconds, string $type, callable $body, string $scope = '')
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
            return $body();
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
        try {
            return $body();
        } finally {
            unset(self::$held[$key]);
            \flock($fh, LOCK_UN);
            \fclose($fh);
        }
    }

    /** @param int|float|string|null $timeout @return mixed */
    public static function with(string $name, $timeout, string $type, callable $body, string $scope = '')
    {
        return self::run($name, $timeout, $type, $body, $scope);
    }
}

/** `<cfhttp>` — cURL wrapper returning a CF-like result struct. */
final class Http
{
    use NetAttrs;

    /**
     * @param array<string,mixed> $opts username, password, timeout, redirect, charset, getasbinary,
     *        file, path, useragent, throwonerror, params (list of [type,name,value])
     * @return \ArrayObject<string,mixed>
     */
    public static function run(string $method, string $url, array $opts = []): \ArrayObject
    {
        if (!\function_exists('curl_init')) {
            throw new ExpressionException('cfhttp requires the PHP cURL extension');
        }
        $method = \strtoupper($method !== '' ? $method : 'GET');
        $headers = [];
        $cookies = [];
        $fields = [];
        $files = [];
        $query = [];
        $raw = null;

        foreach ((array) self::atr($opts, 'params', []) as $p) {
            if (!\is_array($p)) {
                continue;
            }
            if (\array_key_exists(0, $p)) {
                [$t, $n, $v] = [$p[0], $p[1] ?? '', $p[2] ?? ''];
            } else {
                [$t, $n, $v] = [self::atr($p, 'type', ''), self::atr($p, 'name', ''), self::atr($p, 'value', '')];
            }
            $n = (string) $n;
            switch (\strtolower((string) $t)) {
                case 'formfield':
                    $fields[$n] = $v;
                    break;
                case 'header':
                case 'cgi':
                    $headers[] = $n . ': ' . \preg_replace('/[\r\n]+/', ' ', (string) $v);
                    break;
                case 'cookie':
                    $cookies[] = $n . '=' . \rawurlencode((string) $v);
                    break;
                case 'body':
                    $raw = (string) $v;
                    break;
                case 'xml':
                    $raw = (string) $v;
                    $headers[] = 'Content-Type: text/xml';
                    break;
                case 'file':
                    if (!\is_file((string) $v)) {
                        throw new ExpressionException('cfhttp: file param not found: ' . $v);
                    }
                    $files[$n] = new \CURLFile((string) $v);
                    break;
                case 'url':
                    $query[$n] = $v;
                    break;
                default:
                    throw new ExpressionException('cfhttp: unsupported param type ' . $t);
            }
        }

        $hasBody = !\in_array($method, ['GET', 'HEAD'], true);
        if (!$hasBody && $fields) {
            $query += $fields;
            $fields = [];
        }
        if ($query) {
            $url .= (\str_contains($url, '?') ? '&' : '?') . \http_build_query($query);
        }

        $timeout = (float) self::atr($opts, 'timeout', 60);
        $ch = \curl_init($url);
        \curl_setopt_array($ch, [
            CURLOPT_RETURNTRANSFER => true,
            CURLOPT_HEADER => true,
            CURLOPT_FOLLOWLOCATION => self::truthy(self::atr($opts, 'redirect'), true),
            CURLOPT_MAXREDIRS => 10,
            CURLOPT_TIMEOUT_MS => (int) ($timeout * 1000),
            CURLOPT_CONNECTTIMEOUT => (int) \min(30, \max(1, $timeout)),
            CURLOPT_ENCODING => '',
            CURLOPT_USERAGENT => (string) self::atr($opts, 'useragent', 'cf2php'),
        ]);
        if ($method === 'HEAD') {
            \curl_setopt($ch, CURLOPT_NOBODY, true);
        } elseif ($method === 'POST') {
            \curl_setopt($ch, CURLOPT_POST, true);
        } elseif ($method !== 'GET') {
            \curl_setopt($ch, CURLOPT_CUSTOMREQUEST, $method);
        }
        if ($hasBody) {
            if ($files) {
                \curl_setopt($ch, CURLOPT_POSTFIELDS, $fields + $files);
            } elseif ($raw !== null) {
                \curl_setopt($ch, CURLOPT_POSTFIELDS, $raw);
            } else {
                \curl_setopt($ch, CURLOPT_POSTFIELDS, \http_build_query($fields));
            }
        }
        $user = (string) self::atr($opts, 'username', '');
        if ($user !== '') {
            \curl_setopt($ch, CURLOPT_USERPWD, $user . ':' . (string) self::atr($opts, 'password', ''));
        }
        if ($cookies) {
            \curl_setopt($ch, CURLOPT_COOKIE, \implode('; ', $cookies));
        }
        if ($headers) {
            \curl_setopt($ch, CURLOPT_HTTPHEADER, $headers);
        }

        $resp = \curl_exec($ch);
        $err = \curl_error($ch);
        $headerSize = (int) \curl_getinfo($ch, CURLINFO_HEADER_SIZE);
        $code = (int) \curl_getinfo($ch, CURLINFO_RESPONSE_CODE);
        \curl_close($ch);

        $out = [
            'fileContent' => '', 'statusCode' => '', 'statuscode' => '', 'status_code' => 0,
            'responseHeader' => [], 'header' => '', 'mimeType' => '',
            'charset' => '', 'errorDetail' => '', 'text' => true,
        ];

        if ($resp === false) {
            $out['statusCode'] = $out['statuscode'] = 'Connection Failure';
            $out['fileContent'] = 'Connection Failure';
            $out['errorDetail'] = $err;
            if (self::truthy(self::atr($opts, 'throwonerror'))) {
                throw new ExpressionException('cfhttp: ' . $err);
            }
            return new \ArrayObject($out, \ArrayObject::ARRAY_AS_PROPS);
        }

        $rawHeader = \substr((string) $resp, 0, $headerSize);
        $content = (string) \substr((string) $resp, $headerSize);
        $blocks = \preg_split('/\r?\n\r?\n/', \trim($rawHeader)) ?: [''];
        $last = (string) \end($blocks);
        $parsed = [];
        $explanation = '';
        foreach (\preg_split('/\r?\n/', $last) ?: [] as $i => $line) {
            if ($i === 0) {
                $explanation = \trim((string) \preg_replace('/^HTTP\/[\d.]+\s+\d+\s*/', '', $line));
                $parsed['http_version'] = \trim((string) \strtok($line, ' '));
                continue;
            }
            if (!\str_contains($line, ':')) {
                continue;
            }
            [$hn, $hv] = \explode(':', $line, 2);
            $hn = \trim($hn);
            $hv = \trim($hv);
            if (isset($parsed[$hn])) {
                $parsed[$hn] = \array_merge((array) $parsed[$hn], [$hv]);
            } else {
                $parsed[$hn] = $hv;
            }
        }
        $parsed['Status_Code'] = $code;
        $parsed['Explanation'] = $explanation;

        $ct = '';
        foreach ($parsed as $hn => $hv) {
            if (\strcasecmp((string) $hn, 'Content-Type') === 0) {
                $ct = \is_array($hv) ? (string) \end($hv) : (string) $hv;
            }
        }
        $mime = \strtolower(\trim((string) \strtok($ct, ';')));
        $charset = \preg_match('/charset=["\']?([\w.:-]+)/i', $ct, $m) ? $m[1] : (string) self::atr($opts, 'charset', 'UTF-8');

        $bin = \strtolower((string) self::atr($opts, 'getasbinary', 'auto'));
        $isTextMime = $mime === '' || \str_starts_with($mime, 'text/')
            || \preg_match('/(xml|json|javascript|ecmascript|html|yaml|x-www-form-urlencoded)/', $mime);
        $binary = \in_array($bin, ['yes', 'true', '1'], true) || (!\in_array($bin, ['no', 'false', '0'], true) && !$isTextMime);

        if (!$binary && \strcasecmp($charset, 'utf-8') !== 0 && \function_exists('mb_convert_encoding')) {
            try {
                $content = \mb_convert_encoding($content, 'UTF-8', $charset);
            } catch (\Throwable $e) {
                // unknown charset: keep raw bytes
            }
        }

        $dest = self::destination($opts, $url);
        if ($dest !== '') {
            $dir = \dirname($dest);
            if (!\is_dir($dir)) {
                @\mkdir($dir, 0777, true);
            }
            if (@\file_put_contents($dest, $resp === '' ? '' : (string) \substr((string) $resp, $headerSize)) === false) {
                throw new ExpressionException('cfhttp: unable to write ' . $dest);
            }
            $content = '';
        }

        $status = \trim($code . ' ' . $explanation);
        $out = [
            'fileContent' => $content, 'statusCode' => $status, 'statuscode' => $status, 'status_code' => $code,
            'responseHeader' => $parsed, 'header' => $rawHeader, 'mimeType' => $mime,
            'charset' => $charset, 'errorDetail' => $code >= 400 ? $status : '', 'text' => !$binary,
        ];
        if ($code >= 400 && self::truthy(self::atr($opts, 'throwonerror'))) {
            throw new ExpressionException('cfhttp: ' . $status);
        }
        return new \ArrayObject($out, \ArrayObject::ARRAY_AS_PROPS);
    }

    /** @param array<string,mixed> $opts */
    private static function destination(array $opts, string $url): string
    {
        $path = (string) self::atr($opts, 'path', '');
        $file = (string) self::atr($opts, 'file', '');
        if ($file !== '') {
            return $path !== '' ? \rtrim($path, '/\\') . '/' . $file : $file;
        }
        if ($path === '') {
            return '';
        }
        if (\is_dir($path) || \str_ends_with($path, '/')) {
            $base = \basename((string) \parse_url($url, PHP_URL_PATH));
            return \rtrim($path, '/\\') . '/' . ($base !== '' ? $base : 'index.html');
        }
        return $path;
    }
}

/** `<cfmail>` — mail() with MIME multipart for attachments. */
final class Mail
{
    use NetAttrs;

    /**
     * @param array<string,mixed> $attrs to, from, subject, type, cc, bcc, replyto, server, port, charset
     * @param array<int,array<string,mixed>> $params cfmailparam: file[,type,disposition,filename] or name+value (header)
     */
    public static function send(array $attrs, string $body = '', array $params = []): bool
    {
        $to = self::addr(self::atr($attrs, 'to', ''));
        $from = self::clean((string) self::atr($attrs, 'from', \ini_get('sendmail_from') ?: ''));
        if ($to === '') {
            throw new ExpressionException('cfmail: to required');
        }
        if ($from === '') {
            throw new ExpressionException('cfmail: from required');
        }
        $charset = (string) self::atr($attrs, 'charset', 'UTF-8');
        $isHtml = \strtolower((string) self::atr($attrs, 'type', 'text')) === 'html';
        $subject = self::clean((string) self::atr($attrs, 'subject', ''));
        if (\preg_match('/[^\x20-\x7e]/', $subject)) {
            $subject = '=?' . $charset . '?B?' . \base64_encode($subject) . '?=';
        }

        $h = ['MIME-Version: 1.0', 'From: ' . $from];
        foreach (['cc' => 'Cc', 'bcc' => 'Bcc', 'replyto' => 'Reply-To'] as $k => $label) {
            $v = self::addr(self::atr($attrs, $k, ''));
            if ($v !== '') {
                $h[] = $label . ': ' . $v;
            }
        }

        $files = [];
        foreach ($params as $p) {
            if (!\is_array($p)) {
                continue;
            }
            $file = self::atr($p, 'file');
            if ($file !== null && $file !== '') {
                if (!\is_file((string) $file)) {
                    throw new ExpressionException('cfmail: attachment not found: ' . $file);
                }
                $files[] = $p;
                continue;
            }
            $name = self::clean((string) self::atr($p, 'name', ''));
            if ($name !== '') {
                $h[] = $name . ': ' . self::clean((string) self::atr($p, 'value', ''));
            }
        }

        $ctype = ($isHtml ? 'text/html' : 'text/plain') . '; charset=' . $charset;
        if (!$files) {
            $h[] = 'Content-Type: ' . $ctype;
            $h[] = 'Content-Transfer-Encoding: quoted-printable';
            $message = \quoted_printable_encode($body);
        } else {
            $b = '=_cf_' . \md5(\uniqid('', true));
            $h[] = 'Content-Type: multipart/mixed; boundary="' . $b . '"';
            $message = '--' . $b . "\r\n" . 'Content-Type: ' . $ctype . "\r\n"
                . "Content-Transfer-Encoding: quoted-printable\r\n\r\n" . \quoted_printable_encode($body) . "\r\n";
            foreach ($files as $p) {
                $path = (string) self::atr($p, 'file');
                $fname = self::clean((string) self::atr($p, 'filename', \basename($path)));
                $mime = (string) self::atr($p, 'type', '');
                if ($mime === '' || \in_array(\strtolower($mime), ['text', 'html'], true)) {
                    $mime = \function_exists('mime_content_type') ? (\mime_content_type($path) ?: 'application/octet-stream') : 'application/octet-stream';
                }
                $disp = \strtolower((string) self::atr($p, 'disposition', 'attachment'));
                $message .= '--' . $b . "\r\n"
                    . 'Content-Type: ' . $mime . '; name="' . $fname . "\"\r\n"
                    . "Content-Transfer-Encoding: base64\r\n"
                    . 'Content-Disposition: ' . ($disp === 'inline' ? 'inline' : 'attachment') . '; filename="' . $fname . "\"\r\n";
                $cid = (string) self::atr($p, 'contentid', '');
                if ($cid !== '') {
                    $message .= 'Content-ID: <' . self::clean($cid) . ">\r\n";
                }
                $message .= "\r\n" . \chunk_split(\base64_encode((string) \file_get_contents($path))) . "\r\n";
            }
            $message .= '--' . $b . "--\r\n";
        }

        $server = (string) self::atr($attrs, 'server', '');
        $oldHost = \ini_get('SMTP');
        $oldPort = \ini_get('smtp_port');
        if ($server !== '') {
            @\ini_set('SMTP', $server);
        }
        $port = (string) self::atr($attrs, 'port', '');
        if ($port !== '') {
            @\ini_set('smtp_port', $port);
        }
        try {
            return @\mail($to, $subject, $message, \implode("\r\n", $h));
        } finally {
            if ($server !== '' && $oldHost !== false) {
                @\ini_set('SMTP', $oldHost);
            }
            if ($port !== '' && $oldPort !== false) {
                @\ini_set('smtp_port', $oldPort);
            }
        }
    }

    private static function clean(string $s): string
    {
        return \trim((string) \preg_replace('/[\r\n]+/', ' ', $s));
    }

    private static function addr($v): string
    {
        if (\is_array($v)) {
            $v = \implode(',', $v);
        }
        return self::clean(\str_replace(';', ',', (string) $v));
    }
}

/** Shared IMAP-extension plumbing for Pop and Imap. */
abstract class Mailbox
{
    use NetAttrs;

    protected const PROTO = 'imap';

    /** @var array<string,mixed> open connections keyed by protocol:name */
    private static array $conns = [];

    /**
     * @param array<string,mixed> $attrs server, port, username, password, secure/ssl/tls, validatecert,
     *        folder, connection, attachmentpath, maxrows, startrow, messagenumber, uid
     * @return mixed list of \ArrayObject rows, bool, or connection
     */
    public static function run(string $action, array $attrs = [])
    {
        if (!\function_exists('imap_open')) {
            throw new ExpressionException('cf' . static::PROTO . ' requires the PHP imap extension');
        }
        $action = \strtolower($action);
        $name = static::PROTO . ':' . (string) self::atr($attrs, 'connection', 'default');

        if ($action === 'open') {
            if (isset(self::$conns[$name])) {
                @\imap_close(self::$conns[$name]);
            }
            self::$conns[$name] = static::connect($attrs);
            return true;
        }
        if ($action === 'close') {
            if (isset(self::$conns[$name])) {
                @\imap_close(self::$conns[$name]);
                unset(self::$conns[$name]);
            }
            return true;
        }

        $persistent = isset(self::$conns[$name]) && self::atr($attrs, 'server') === null;
        $c = $persistent ? self::$conns[$name] : static::connect($attrs);
        try {
            return static::dispatch($action, $c, $attrs);
        } finally {
            if (!$persistent) {
                @\imap_close($c, CL_EXPUNGE);
            }
            \imap_errors();
            \imap_alerts();
        }
    }

    /** @param mixed $c @param array<string,mixed> $attrs @return mixed */
    protected static function dispatch(string $action, $c, array $attrs)
    {
        switch ($action) {
            case 'getheader':
            case 'getheaderonly':
            case 'listmail':
                return self::fetch($c, $attrs, false);
            case 'getall':
                return self::fetch($c, $attrs, true);
            case 'delete':
                $nums = self::numbers($c, $attrs, false);
                return $nums ? (\imap_delete($c, \implode(',', $nums)) && \imap_expunge($c)) : false;
            case 'markread':
                $nums = self::numbers($c, $attrs, false);
                return $nums ? \imap_setflag_full($c, \implode(',', $nums), '\\Seen') : false;
            default:
                throw new ExpressionException('cf' . static::PROTO . ': unsupported action ' . $action);
        }
    }

    /** @param array<string,mixed> $attrs @return mixed connection */
    protected static function connect(array $attrs, ?string $folder = null)
    {
        $folder ??= (string) self::atr($attrs, 'folder', 'INBOX') ?: 'INBOX';
        $c = @\imap_open(self::spec($attrs) . $folder, (string) self::atr($attrs, 'username', ''), (string) self::atr($attrs, 'password', ''), 0, 1);
        if ($c === false) {
            $e = \imap_last_error();
            \imap_errors();
            throw new ExpressionException('cf' . static::PROTO . ': connection failed' . ($e ? ': ' . $e : ''));
        }
        return $c;
    }

    /** @param array<string,mixed> $attrs */
    protected static function spec(array $attrs): string
    {
        $server = (string) self::atr($attrs, 'server', 'localhost');
        $secure = \strtolower((string) self::atr($attrs, 'secure', ''));
        $ssl = self::truthy(self::atr($attrs, 'ssl')) || \in_array($secure, ['ssl', 'yes', 'true'], true);
        $tls = self::truthy(self::atr($attrs, 'tls')) || $secure === 'tls';
        $port = (int) self::atr($attrs, 'port', 0);
        if ($port <= 0) {
            $port = static::PROTO === 'pop3' ? ($ssl ? 995 : 110) : ($ssl ? 993 : 143);
        }
        $flags = '/' . static::PROTO . ($ssl ? '/ssl' : ($tls ? '/tls' : ''));
        if (!self::truthy(self::atr($attrs, 'validatecert'), true)) {
            $flags .= '/novalidate-cert';
        }
        return '{' . $server . ':' . $port . $flags . '}';
    }

    /** @param mixed $c @return int[] message sequence numbers */
    private static function numbers($c, array $attrs, bool $range = true): array
    {
        $nums = [];
        $mn = self::atr($attrs, 'messagenumber', self::atr($attrs, 'messagenumbers'));
        $uid = self::atr($attrs, 'uid');
        foreach (\preg_split('/\s*,\s*/', (string) $mn, -1, PREG_SPLIT_NO_EMPTY) ?: [] as $n) {
            $nums[] = (int) $n;
        }
        foreach (\preg_split('/\s*,\s*/', (string) $uid, -1, PREG_SPLIT_NO_EMPTY) ?: [] as $u) {
            $nums[] = (int) \imap_msgno($c, (int) $u);
        }
        $nums = \array_values(\array_filter(\array_unique($nums)));
        if ($nums || !$range) {
            return $nums;
        }
        $total = (int) \imap_num_msg($c);
        $start = \max(1, (int) self::atr($attrs, 'startrow', 1));
        $max = (int) self::atr($attrs, 'maxrows', 0);
        $end = $max > 0 ? \min($total, $start + $max - 1) : $total;
        return $start <= $end ? \range($start, $end) : [];
    }

    /** @param mixed $c @param array<string,mixed> $attrs @return \ArrayObject[] */
    private static function fetch($c, array $attrs, bool $withBody): array
    {
        $dir = (string) self::atr($attrs, 'attachmentpath', '');
        $rows = [];
        foreach (self::numbers($c, $attrs) as $n) {
            $rawHeader = (string) \imap_fetchheader($c, $n);
            $h = \imap_rfc822_parse_headers($rawHeader);
            $dec = static fn ($s) => (string) \imap_utf8((string) $s);
            $row = [
                'MESSAGENUMBER' => $n,
                'UID' => (int) \imap_uid($c, $n),
                'MESSAGEID' => (string) ($h->message_id ?? ''),
                'SUBJECT' => $dec($h->subject ?? ''),
                'FROM' => $dec($h->fromaddress ?? ''),
                'TO' => $dec($h->toaddress ?? ''),
                'CC' => $dec($h->ccaddress ?? ''),
                'REPLYTO' => $dec($h->reply_toaddress ?? ''),
                'DATE' => isset($h->udate) ? \date('Y-m-d H:i:s', (int) $h->udate) : (string) ($h->date ?? ''),
                'SIZE' => (int) ($h->Size ?? 0),
                'SEEN' => \trim((string) ($h->Unseen ?? '')) !== 'U',
                'HEADER' => $rawHeader,
                'BODY' => '', 'TEXTBODY' => '', 'HTMLBODY' => '',
                'ATTACHMENTS' => '', 'ATTACHMENTFILES' => '',
            ];
            if ($withBody) {
                $b = ['text' => '', 'html' => '', 'names' => [], 'files' => []];
                $st = \imap_fetchstructure($c, $n);
                if ($st) {
                    if (empty($st->parts)) {
                        self::part($c, $n, $st, '1', $dir, $b);
                    } else {
                        foreach ($st->parts as $i => $p) {
                            self::part($c, $n, $p, (string) ($i + 1), $dir, $b);
                        }
                    }
                }
                $row['TEXTBODY'] = $b['text'];
                $row['HTMLBODY'] = $b['html'];
                $row['BODY'] = $b['text'] !== '' ? $b['text'] : $b['html'];
                $row['ATTACHMENTS'] = \implode("\t", $b['names']);
                $row['ATTACHMENTFILES'] = \implode("\t", $b['files']);
            }
            $rows[] = new \ArrayObject($row, \ArrayObject::ARRAY_AS_PROPS);
        }
        return $rows;
    }

    /** @param mixed $c @param array<string,mixed> $b */
    private static function part($c, int $n, object $p, string $sec, string $dir, array &$b): void
    {
        if (!empty($p->parts)) {
            foreach ($p->parts as $i => $sub) {
                self::part($c, $n, $sub, $sec . '.' . ($i + 1), $dir, $b);
            }
            return;
        }
        $filename = '';
        $charset = '';
        foreach (\array_merge((array) ($p->dparameters ?? []), (array) ($p->parameters ?? [])) as $prm) {
            if ($filename === '' && \in_array(\strtoupper($prm->attribute), ['FILENAME', 'NAME'], true)) {
                $filename = (string) \imap_utf8($prm->value);
            }
            if (\strtoupper($prm->attribute) === 'CHARSET') {
                $charset = $prm->value;
            }
        }
        $isAtt = $filename !== '' || (!empty($p->ifdisposition) && \strtoupper((string) $p->disposition) === 'ATTACHMENT');
        if (!$isAtt && (int) $p->type !== 0) {
            return;
        }
        $data = (string) \imap_fetchbody($c, $n, $sec, FT_PEEK);
        $data = match ((int) $p->encoding) {
            3 => (string) \base64_decode($data),
            4 => \quoted_printable_decode($data),
            default => $data,
        };
        if ($isAtt) {
            $filename = $filename !== '' ? $filename : 'attachment_' . \str_replace('.', '_', $sec);
            $b['names'][] = $filename;
            if ($dir !== '') {
                if (!\is_dir($dir)) {
                    @\mkdir($dir, 0777, true);
                }
                $dest = \rtrim($dir, '/\\') . '/' . \preg_replace('/[^\w.\- ]+/u', '_', \basename($filename));
                if (\is_file($dest)) {
                    $dest = \dirname($dest) . '/' . \uniqid('', true) . '_' . \basename($dest);
                }
                if (@\file_put_contents($dest, $data) !== false) {
                    $b['files'][] = $dest;
                }
            }
            return;
        }
        if ($charset !== '' && \strcasecmp($charset, 'utf-8') !== 0 && \function_exists('mb_convert_encoding')) {
            try {
                $data = \mb_convert_encoding($data, 'UTF-8', $charset);
            } catch (\Throwable $e) {
                // keep raw
            }
        }
        $key = \strtoupper((string) ($p->subtype ?? '')) === 'HTML' ? 'html' : 'text';
        $b[$key] .= $data;
    }
}

/** `<cfpop>` */
final class Pop extends Mailbox
{
    protected const PROTO = 'pop3';
}

/** `<cfimap>` — adds folder actions. */
final class Imap extends Mailbox
{
    protected const PROTO = 'imap';

    /** @param mixed $c @param array<string,mixed> $attrs @return mixed */
    protected static function dispatch(string $action, $c, array $attrs)
    {
        $utf7 = static fn (string $s): string => \function_exists('mb_convert_encoding') ? \mb_convert_encoding($s, 'UTF7-IMAP', 'UTF-8') : $s;
        switch ($action) {
            case 'listfolder':
            case 'listfolders':
                $rows = [];
                foreach ((array) \imap_list($c, self::spec($attrs), '*') as $full) {
                    $n = (string) \substr((string) $full, (int) \strpos((string) $full, '}') + 1);
                    $n = \function_exists('mb_convert_encoding') ? \mb_convert_encoding($n, 'UTF-8', 'UTF7-IMAP') : $n;
                    $rows[] = new \ArrayObject(['NAME' => $n, 'FULLNAME' => $full], \ArrayObject::ARRAY_AS_PROPS);
                }
                return $rows;
            case 'createfolder':
                $new = (string) self::atr($attrs, 'newfolder', self::atr($attrs, 'folder', ''));
                if ($new === '') {
                    throw new ExpressionException('cfimap createFolder: folder name required');
                }
                return \imap_createmailbox($c, self::spec($attrs) . $utf7($new));
            default:
                return parent::dispatch($action, $c, $attrs);
        }
    }
}

/** `<cfthread>` — fork()-based when possible, otherwise synchronous with an isolated scope. */
final class Thread
{
    use NetAttrs;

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
final class Auth
{
    use NetAttrs;

    /**
     * @param array<string,mixed> $attrs name, password, roles, idletimeout (seconds)
     * @return mixed body result for login, bool otherwise
     */
    public static function run(string $action, array $attrs = [], ?callable $body = null)
    {
        self::session();
        switch (\strtolower($action)) {
            case 'login':
                $idle = (int) self::atr($attrs, 'idletimeout', 0);
                if ($idle > 0 && self::isLoggedIn() && \time() - (int) ($_SESSION['cf_auth_last'] ?? 0) > $idle) {
                    self::logout();
                }
                if (self::isLoggedIn()) {
                    $_SESSION['cf_auth_last'] = \time();
                    return null;
                }
                return $body !== null ? $body() : null;
            case 'loginuser':
                $name = (string) self::atr($attrs, 'name', '');
                if ($name === '') {
                    throw new ExpressionException('cfloginuser: name required');
                }
                $roles = self::atr($attrs, 'roles', []);
                if (!\is_array($roles)) {
                    $roles = \preg_split('/\s*,\s*/', (string) $roles, -1, PREG_SPLIT_NO_EMPTY) ?: [];
                }
                $roles = \array_values(\array_map('trim', \array_map('strval', $roles)));
                if (\session_status() === PHP_SESSION_ACTIVE && !\headers_sent()) {
                    @\session_regenerate_id(true);
                }
                $_SESSION['cf_auth_user'] = $name;
                $_SESSION['cf_roles'] = $roles;
                $_SESSION['roles'] = $roles;
                $_SESSION['cf_auth_last'] = \time();
                return true;
            case 'logout':
                return self::logout();
            default:
                throw new ExpressionException('cflogin: unsupported action ' . $action);
        }
    }

    public static function user(): string
    {
        self::session();
        return (string) ($_SESSION['cf_auth_user'] ?? '');
    }

    public static function isLoggedIn(): bool
    {
        return self::user() !== '';
    }

    /** @return string[] */
    public static function roles(): array
    {
        self::session();
        $r = $_SESSION['cf_roles'] ?? $_SESSION['roles'] ?? [];
        if (\is_string($r)) {
            $r = \preg_split('/\s*,\s*/', $r, -1, PREG_SPLIT_NO_EMPTY) ?: [];
        }
        return \is_array($r) ? \array_values(\array_map('strval', $r)) : [];
    }

    public static function logout(): bool
    {
        self::session();
        unset($_SESSION['cf_auth_user'], $_SESSION['cf_roles'], $_SESSION['roles'], $_SESSION['cf_auth_last']);
        return true;
    }

    private static function session(): void
    {
        if (\session_status() === PHP_SESSION_NONE) {
            @\session_start();
        }
        if (!isset($_SESSION) || !\is_array($_SESSION)) {
            $_SESSION = [];
        }
    }
}

/** `<cferror>` — registers error templates; installs PHP handlers. */
final class ErrorPage
{
    use NetAttrs;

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
        $error = new \ArrayObject([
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
        ], \ArrayObject::ARRAY_AS_PROPS);
        while (\ob_get_level() > 0) {
            @\ob_end_clean();
        }
        if (PHP_SAPI !== 'cli' && !\headers_sent()) {
            \http_response_code($type === 'validation' ? 400 : 500);
        }
        (static function (string $__file, \ArrayObject $error): void {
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

// ---- free functions -------------------------------------------------------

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

if (!\function_exists(__NAMESPACE__ . '\\get_auth_user')) {
    function get_auth_user(): string
    {
        return Auth::user();
    }
}

if (!\function_exists(__NAMESPACE__ . '\\is_user_logged_in')) {
    function is_user_logged_in(): bool
    {
        return Auth::isLoggedIn();
    }
}

if (!\function_exists(__NAMESPACE__ . '\\get_user_roles')) {
    /** @return string[] */
    function get_user_roles(): array
    {
        return Auth::roles();
    }
}
