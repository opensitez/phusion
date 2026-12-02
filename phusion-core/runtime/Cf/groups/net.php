<?php
/**
 * Cf runtime group: net — HTTP, mail, POP/IMAP.
 */
namespace Cf;

final class Http
{
    use Attrs;

    /**
     * @param array<string,mixed> $opts username, password, timeout, redirect, charset, getasbinary,
     *        file, path, useragent, throwonerror, params (list of [type,name,value])
     */
    public static function run(string $method, string $url, array $opts = []): Struct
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
            CURLOPT_USERAGENT => (string) self::atr($opts, 'useragent', 'phusion'),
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
        unset($ch);

        $out = [
            'fileContent' => '', 'statusCode' => '', 'status_code' => 0,
            'responseHeader' => new Struct(), 'header' => '', 'mimeType' => '',
            'charset' => '', 'errorDetail' => '', 'text' => true,
        ];

        if ($resp === false) {
            $out['statusCode'] = 'Connection Failure';
            $out['fileContent'] = 'Connection Failure';
            $out['errorDetail'] = $err;
            if (self::truthy(self::atr($opts, 'throwonerror'))) {
                throw new ExpressionException('cfhttp: ' . $err);
            }
            return new Struct($out);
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
            'fileContent' => $content, 'statusCode' => $status, 'status_code' => $code,
            'responseHeader' => new Struct($parsed), 'header' => $rawHeader, 'mimeType' => $mime,
            'charset' => $charset, 'errorDetail' => $code >= 400 ? $status : '', 'text' => !$binary,
        ];
        if ($code >= 400 && self::truthy(self::atr($opts, 'throwonerror'))) {
            throw new ExpressionException('cfhttp: ' . $status);
        }
        return new Struct($out);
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
    use Attrs;

    /**
     * @param array<string,mixed> $attrs to, from, subject, type, cc, bcc, replyto, server, port, charset
     * @param array<int,array<string,mixed>> $params cfmailparam: file[,type,disposition,filename] or name+value (header)
     */
    public static function send(array $attrs, string $body = '', array $params = [], array $parts = []): bool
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

        [$bodyHeaders, $message] = self::messageBody($body, $parts, $isHtml, $charset);
        if (!$files) {
            $h = [...$h, ...$bodyHeaders];
        } else {
            $b = '=_cf_' . \bin2hex(\random_bytes(16));
            $h[] = 'Content-Type: multipart/mixed; boundary="' . $b . '"';
            $message = '--' . $b . "\r\n" . \implode("\r\n", $bodyHeaders) . "\r\n\r\n" . $message . "\r\n";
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
        $port = (int) self::atr($attrs, 'port', $server !== '' ? 25 : 0);
        $user = (string) self::atr($attrs, 'username', self::atr($attrs, 'user', ''));
        $pass = (string) self::atr($attrs, 'password', '');
        $useSsl = self::truthy(self::atr($attrs, 'usessl', self::atr($attrs, 'ssl', false)), false)
            || $port === 465;
        $useTls = self::truthy(self::atr($attrs, 'usetls', self::atr($attrs, 'starttls', true)), true);
        $timeout = (int) self::atr($attrs, 'timeout', 30);

        // Real SMTP when server= is set (mail() SMTP ini only works on Windows).
        if ($server !== '') {
            return self::smtpSend(
                $server,
                $port > 0 ? $port : ($useSsl ? 465 : 25),
                $from,
                $to,
                $subject,
                $message,
                $h,
                $user,
                $pass,
                $useSsl,
                $useTls,
                $timeout
            );
        }

        return @\mail($to, $subject, $message, \implode("\r\n", $h));
    }

    private static function messageBody(string $body, array $parts, bool $isHtml, string $charset): array
    {
        $encode = static function (string $type, string $text, string $encoding): array {
            return [
                ['Content-Type: ' . $type . '; charset=' . self::clean($encoding),
                    'Content-Transfer-Encoding: quoted-printable'],
                \quoted_printable_encode($text),
            ];
        };
        if ($parts === []) {
            return $encode($isHtml ? 'text/html' : 'text/plain', $body, $charset);
        }
        $entities = [];
        foreach ($parts as $part) {
            $type = match (\strtolower((string) self::atr($part, 'type', 'text/plain'))) {
                'text', 'plain' => 'text/plain',
                'html' => 'text/html',
                default => (string) self::atr($part, 'type', 'text/plain'),
            };
            if (!\preg_match('~^[a-z0-9!#$&^_.+*-]+/[a-z0-9!#$&^_.+*-]+$~iD', $type)) {
                throw new ExpressionException('cfmailpart: invalid media type');
            }
            $text = (string) self::atr($part, 'body', '');
            $width = (int) self::atr($part, 'wraptext', 0);
            if ($width > 0) {
                $text = \wordwrap($text, $width, "\r\n");
            }
            $entities[] = $encode($type, $text, (string) self::atr($part, 'charset', $charset));
        }
        if (\count($entities) === 1) {
            return $entities[0];
        }
        $boundary = '=_cf_alt_' . \bin2hex(\random_bytes(16));
        $message = '';
        foreach ($entities as [$headers, $text]) {
            $message .= '--' . $boundary . "\r\n" . \implode("\r\n", $headers) . "\r\n\r\n" . $text . "\r\n";
        }
        return [['Content-Type: multipart/alternative; boundary="' . $boundary . '"'],
            $message . '--' . $boundary . "--\r\n"];
    }

    /**
     * Minimal SMTP client (AUTH LOGIN, optional SSL/STARTTLS).
     *
     * @param list<string> $headers
     */
    private static function smtpSend(
        string $host,
        int $port,
        string $from,
        string $to,
        string $subject,
        string $body,
        array $headers,
        string $user,
        string $pass,
        bool $ssl,
        bool $tls,
        int $timeout
    ): bool {
        $remote = ($ssl ? 'ssl://' : '') . $host . ':' . $port;
        $fp = @\stream_socket_client($remote, $errno, $errstr, \max(1, $timeout), STREAM_CLIENT_CONNECT);
        if ($fp === false) {
            throw new ExpressionException("cfmail: SMTP connect failed ({$errno}): {$errstr}");
        }
        \stream_set_timeout($fp, \max(1, $timeout));
        $read = static function () use ($fp): string {
            $data = '';
            while (($line = \fgets($fp, 515)) !== false) {
                $data .= $line;
                if (isset($line[3]) && $line[3] === ' ') {
                    break;
                }
            }
            return $data;
        };
        $cmd = static function (string $c) use ($fp, $read): string {
            \fwrite($fp, $c . "\r\n");
            return $read();
        };
        $expect = static function (string $resp, string $want, string $what) {
            if (!\str_starts_with($resp, $want)) {
                throw new ExpressionException('cfmail: SMTP ' . $what . ' failed: ' . \trim($resp));
            }
        };

        $expect($read(), '220', 'banner');
        $ehloHost = $_SERVER['SERVER_NAME'] ?? 'localhost';
        $r = $cmd('EHLO ' . $ehloHost);
        if (!\str_starts_with($r, '250')) {
            $r = $cmd('HELO ' . $ehloHost);
            $expect($r, '250', 'HELO');
        }
        if ($tls && !$ssl && \stripos($r, 'STARTTLS') !== false) {
            $expect($cmd('STARTTLS'), '220', 'STARTTLS');
            if (!\stream_socket_enable_crypto($fp, true, STREAM_CRYPTO_METHOD_TLS_CLIENT)) {
                throw new ExpressionException('cfmail: STARTTLS negotiation failed');
            }
            $r = $cmd('EHLO ' . $ehloHost);
            $expect($r, '250', 'EHLO after TLS');
        }
        if ($user !== '') {
            $expect($cmd('AUTH LOGIN'), '334', 'AUTH');
            $expect($cmd(\base64_encode($user)), '334', 'AUTH user');
            $expect($cmd(\base64_encode($pass)), '235', 'AUTH pass');
        }
        $fromAddr = $from;
        if (\preg_match('/<([^>]+)>/', $from, $m)) {
            $fromAddr = $m[1];
        }
        $expect($cmd('MAIL FROM:<' . $fromAddr . '>'), '250', 'MAIL FROM');
        foreach (\preg_split('/\s*,\s*/', $to) ?: [] as $rcpt) {
            $rcpt = \trim($rcpt);
            if ($rcpt === '') {
                continue;
            }
            if (\preg_match('/<([^>]+)>/', $rcpt, $m)) {
                $rcpt = $m[1];
            }
            $expect($cmd('RCPT TO:<' . $rcpt . '>'), '250', 'RCPT TO');
        }
        $expect($cmd('DATA'), '354', 'DATA');
        $payload = 'Subject: ' . $subject . "\r\n" . \implode("\r\n", $headers) . "\r\n\r\n" . $body;
        $payload = \preg_replace('/^\\./m', '..', $payload) ?? $payload;
        \fwrite($fp, $payload . "\r\n.\r\n");
        $expect($read(), '250', 'message');
        $cmd('QUIT');
        \fclose($fp);
        return true;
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
    use Attrs;

    protected const PROTO = 'imap';

    /** @var array<string,mixed> open connections keyed by protocol:name */
    private static array $conns = [];

    /**
     * @param array<string,mixed> $attrs server, port, username, password, secure/ssl/tls, validatecert,
     *        folder, connection, attachmentpath, maxrows, startrow, messagenumber, uid
     * @return mixed list of ArrayValue rows, bool, or connection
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

    /** @param mixed $c @param array<string,mixed> $attrs @return ArrayValue[] */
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
            $rows[] = new ArrayValue($row, true);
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
                    $rows[] = new ArrayValue(['NAME' => $n, 'FULLNAME' => $full], true);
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
