<?php
/**
 * Cf runtime group: io
 * File upload, ZIP, FTP, LDAP — thin wrappers over PHP extensions.
 */
namespace Cf;

/**
 * Multi-file upload widget — PHP stand-in for Adobe `<cffileupload>`.
 * Fluent, echoable; posts multipart when a URL is set.
 *
 *   echo (new \Cf\FileUpload('docs'))->url('/upload.php')->accept('pdf')->label('Send');
 */
final class FileUpload implements \Stringable
{
    private string $name;
    private string $url = '';
    private int $maxFiles = 0;
    private int $maxFileSize = 0;
    private ?string $accept = null;
    private string $label = 'Upload';

    public function __construct(string $name = 'fileupload')
    {
        $this->name = $name !== '' ? $name : 'fileupload';
    }

    public function url(string $url): self
    {
        $this->url = $url;
        return $this;
    }

    public function maxFiles(int $n): self
    {
        $this->maxFiles = \max(0, $n);
        return $this;
    }

    public function maxFileSize(int $bytes): self
    {
        $this->maxFileSize = \max(0, $bytes);
        return $this;
    }

    public function accept($extensions): self
    {
        $this->accept = $extensions === null || $extensions === '' ? null : (string) $extensions;
        return $this;
    }

    public function label(string $label): self
    {
        $this->label = $label !== '' ? $label : 'Upload';
        return $this;
    }

    public function render(): string
    {
        $name = $this->name;
        $id = 'cf_fu_' . \preg_replace('/[^a-zA-Z0-9_]/', '_', $name);

        $acceptAttr = '';
        if ($this->accept !== null) {
            $parts = [];
            foreach (\preg_split('/[\s,;]+/', $this->accept) as $p) {
                $p = \trim($p);
                if ($p === '') {
                    continue;
                }
                if ($p[0] !== '.' && !\str_contains($p, '/')) {
                    $p = '.' . \ltrim($p, '*.');
                }
                $parts[] = $p;
            }
            if ($parts) {
                $acceptAttr = ' accept="' . \htmlspecialchars(\implode(',', $parts), ENT_QUOTES, 'UTF-8') . '"';
            }
        }

        $input = '<input type="file" name="'
            . \htmlspecialchars($name, ENT_QUOTES, 'UTF-8')
            . '[]" id="' . \htmlspecialchars($id, ENT_QUOTES, 'UTF-8') . '" multiple'
            . $acceptAttr;
        if ($this->maxFiles > 0) {
            $input .= ' data-max-files="' . $this->maxFiles . '"';
        }
        if ($this->maxFileSize > 0) {
            $input .= ' data-max-size="' . $this->maxFileSize . '"';
        }
        $input .= '>';

        $btn = \htmlspecialchars($this->label, ENT_QUOTES, 'UTF-8');
        $html = '<div class="cf-file-upload" data-name="'
            . \htmlspecialchars($name, ENT_QUOTES, 'UTF-8') . '">';
        if ($this->url !== '') {
            $html .= '<form class="cf-file-upload-form" method="post" enctype="multipart/form-data" action="'
                . \htmlspecialchars($this->url, ENT_QUOTES, 'UTF-8') . '">'
                . $input
                . '<button type="submit">' . $btn . '</button></form>';
        } else {
            $html .= '<label for="' . \htmlspecialchars($id, ENT_QUOTES, 'UTF-8') . '">' . $btn . '</label> '
                . $input;
        }
        $html .= '</div>';
        return $html;
    }

    public function __toString(): string
    {
        return $this->render();
    }
}

/**
 * Multipart HTTP upload (`$_FILES` / `move_uploaded_file`).
 * Returns a result struct (serverFile, fileWasSaved, …).
 */
function file_upload($filefield, $destination, string $nameconflict = 'error', $accept = null)
{
    $field = (string) $filefield;
    $destDir = \rtrim((string) $destination, '/\\');
    $nc = \strtolower($nameconflict);
    if ($destDir === '') {
        throw new ExpressionException('file upload: destination required');
    }
    if (!isset($_FILES[$field]) || !\is_array($_FILES[$field])) {
        throw new ExpressionException('file upload: form field not found: ' . $field);
    }
    $f = $_FILES[$field];
    if (!empty($f['error']) && (int) $f['error'] !== UPLOAD_ERR_OK) {
        throw new ExpressionException('file upload failed with error code ' . (int) $f['error']);
    }
    $orig = (string) ($f['name'] ?? 'upload');
    $tmp = (string) ($f['tmp_name'] ?? '');
    if ($tmp === '' || !\is_uploaded_file($tmp)) {
        throw new ExpressionException('file upload: invalid temp file');
    }
    if ($accept !== null && $accept !== '') {
        $ext = \strtolower(\pathinfo($orig, PATHINFO_EXTENSION));
        $ok = false;
        foreach (\preg_split('/\s*,\s*/', (string) $accept) as $pat) {
            $pat = \ltrim(\strtolower(\trim($pat)), '*.');
            if ($pat === '' || $pat === $ext || $pat === '*') {
                $ok = true;
                break;
            }
        }
        if (!$ok) {
            throw new ExpressionException('file upload: extension not accepted');
        }
    }
    if (!\is_dir($destDir)) {
        @\mkdir($destDir, 0777, true);
    }
    $serverFile = $orig;
    $target = $destDir . DIRECTORY_SEPARATOR . $serverFile;
    if (\file_exists($target)) {
        if ($nc === 'error') {
            throw new ExpressionException('file upload: file already exists');
        }
        if ($nc === 'skip') {
            return new Struct([
                'filewassaved' => false,
                'fileexisted' => true,
                'serverfile' => $serverFile,
                'serverdirectory' => $destDir,
                'clientfile' => $orig,
                'filesize' => (int) ($f['size'] ?? 0),
                'contenttype' => (string) ($f['type'] ?? ''),
            ]);
        }
        if ($nc === 'makeunique') {
            $base = \pathinfo($orig, PATHINFO_FILENAME);
            $ext = \pathinfo($orig, PATHINFO_EXTENSION);
            $i = 1;
            do {
                $serverFile = $base . '_' . $i . ($ext !== '' ? '.' . $ext : '');
                $target = $destDir . DIRECTORY_SEPARATOR . $serverFile;
                $i++;
            } while (\file_exists($target));
        }
        // overwrite — fall through
    }
    if (!@\move_uploaded_file($tmp, $target)) {
        throw new ExpressionException('file upload: move_uploaded_file failed');
    }
    return new Struct([
        'filewassaved' => true,
        'fileexisted' => false,
        'serverfile' => $serverFile,
        'serverdirectory' => $destDir,
        'clientfile' => $orig,
        'clientfileext' => \strtolower((string) \pathinfo($orig, PATHINFO_EXTENSION)),
        'filesize' => (int) ($f['size'] ?? 0),
        'contenttype' => (string) ($f['type'] ?? ''),
    ]);
}

function file_upload_all($destination, string $nameconflict = 'error', $accept = null)
{
    $out = [];
    foreach (\array_keys($_FILES ?? []) as $field) {
        $out[$field] = file_upload($field, $destination, $nameconflict, $accept);
    }
    return new Struct($out);
}

/** `<cfzip action="zip|unzip|list|delete|read">` via ZipArchive. */
function zip_action(string $action, array $opts = [])
{
    if (!\class_exists(\ZipArchive::class, false)) {
        throw new ExpressionException('cfzip requires the PHP zip extension');
    }
    $action = \strtolower($action);
    $file = (string) ($opts['file'] ?? '');
    $source = $opts['source'] ?? null;
    $destination = $opts['destination'] ?? null;
    $entry = isset($opts['entrypath']) ? (string) $opts['entrypath'] : null;
    $filter = isset($opts['filter']) ? (string) $opts['filter'] : null;
    $recurse = !empty($opts['recurse']);
    $params = $opts['params'] ?? [];

    if ($action === 'zip') {
        if ($file === '') {
            throw new ExpressionException('cfzip zip: file required');
        }
        $zip = new \ZipArchive();
        if ($zip->open($file, \ZipArchive::CREATE | \ZipArchive::OVERWRITE) !== true) {
            throw new ExpressionException('cfzip: cannot create ' . $file);
        }
        if (\is_array($params) && $params) {
            foreach ($params as $p) {
                zip_add_param($zip, $p);
            }
        } elseif ($source !== null && $source !== '') {
            zip_add_path($zip, (string) $source, '', $recurse, $filter);
        }
        $zip->close();
        return true;
    }

    if ($action === 'unzip') {
        if ($file === '' || $destination === null || $destination === '') {
            throw new ExpressionException('cfzip unzip: file and destination required');
        }
        $zip = new \ZipArchive();
        if ($zip->open($file) !== true) {
            throw new ExpressionException('cfzip: cannot open ' . $file);
        }
        $dest = (string) $destination;
        if (!\is_dir($dest)) {
            @\mkdir($dest, 0777, true);
        }
        if ($entry !== null && $entry !== '') {
            $zip->extractTo($dest, [$entry]);
        } else {
            $zip->extractTo($dest);
        }
        $zip->close();
        return true;
    }

    if ($action === 'list') {
        if ($file === '') {
            throw new ExpressionException('cfzip list: file required');
        }
        $zip = new \ZipArchive();
        if ($zip->open($file) !== true) {
            throw new ExpressionException('cfzip: cannot open ' . $file);
        }
        $rows = [];
        for ($i = 0; $i < $zip->numFiles; $i++) {
            $stat = $zip->statIndex($i);
            if (!$stat) {
                continue;
            }
            $name = (string) ($stat['name'] ?? '');
            if ($filter !== null && $filter !== '' && !zip_filter_match($name, $filter)) {
                continue;
            }
            $rows[] = [
                'name' => $name,
                'size' => (int) ($stat['size'] ?? 0),
                'compressedsize' => (int) ($stat['comp_size'] ?? 0),
                'type' => \str_ends_with($name, '/') ? 'dir' : 'file',
            ];
        }
        $zip->close();
        return query_from_rows($rows, ['name', 'size', 'compressedsize', 'type']);
    }

    if ($action === 'delete') {
        if ($file === '' || $entry === null || $entry === '') {
            throw new ExpressionException('cfzip delete: file and entryPath required');
        }
        $zip = new \ZipArchive();
        if ($zip->open($file) !== true) {
            throw new ExpressionException('cfzip: cannot open ' . $file);
        }
        $zip->deleteName($entry);
        $zip->close();
        return true;
    }

    if ($action === 'read') {
        if ($file === '' || $entry === null || $entry === '') {
            throw new ExpressionException('cfzip read: file and entryPath required');
        }
        $zip = new \ZipArchive();
        if ($zip->open($file) !== true) {
            throw new ExpressionException('cfzip: cannot open ' . $file);
        }
        $data = $zip->getFromName($entry);
        $zip->close();
        return $data === false ? '' : $data;
    }

    throw new ExpressionException('cfzip: unsupported action ' . $action);
}

function zip_add_param(\ZipArchive $zip, array $p): void
{
    if (isset($p['content'])) {
        $entry = (string) ($p['entrypath'] ?? $p['name'] ?? 'entry');
        $zip->addFromString($entry, (string) $p['content']);
        return;
    }
    $src = (string) ($p['source'] ?? '');
    if ($src === '') {
        return;
    }
    $entry = isset($p['entrypath']) ? (string) $p['entrypath'] : \basename($src);
    if (\is_dir($src)) {
        zip_add_path($zip, $src, $entry, !empty($p['recurse']), $p['filter'] ?? null);
    } else {
        $zip->addFile($src, $entry);
    }
}

function zip_add_path(\ZipArchive $zip, string $path, string $prefix, bool $recurse, $filter): void
{
    $path = \rtrim($path, '/\\');
    if (\is_file($path)) {
        $entry = $prefix !== '' ? $prefix : \basename($path);
        if ($filter === null || $filter === '' || zip_filter_match($entry, (string) $filter)) {
            $zip->addFile($path, $entry);
        }
        return;
    }
    if (!\is_dir($path)) {
        return;
    }
    $basePrefix = $prefix !== '' ? \rtrim($prefix, '/\\') . '/' : '';
    $iter = $recurse
        ? new \RecursiveIteratorIterator(new \RecursiveDirectoryIterator($path, \FilesystemIterator::SKIP_DOTS))
        : new \DirectoryIterator($path);
    foreach ($iter as $item) {
        if ($item->isDot()) {
            continue;
        }
        if (!$recurse && $item->isDir()) {
            continue;
        }
        $full = $item->getPathname();
        $rel = \ltrim(\substr($full, \strlen($path)), '/\\');
        $entry = $basePrefix . \str_replace('\\', '/', $rel);
        if ($item->isDir()) {
            $zip->addEmptyDir(\rtrim($entry, '/') . '/');
            continue;
        }
        if ($filter !== null && $filter !== '' && !zip_filter_match($entry, (string) $filter)) {
            continue;
        }
        $zip->addFile($full, $entry);
    }
}

function zip_filter_match(string $name, string $filter): bool
{
    $filter = \str_replace(['*', '?'], ['.*', '.'], $filter);
    return (bool) \preg_match('/^' . $filter . '$/i', $name);
}

/**
 * `<cfftp>` — connection-less one-shot actions via ftp_* / ftp_ssl_*.
 * `$opts` keys mirror CF attrs (action, server, username, password, …).
 */
function ftp_action(string $action, array $opts = [])
{
    $action = \strtolower($action);
    if ($action === 'open' || $action === 'close') {
        // Connection pooling not modeled; open/close are no-ops that return success.
        return new Struct(['succeeded' => true, 'errorcode' => 0, 'errormessage' => '']);
    }
    if (!\function_exists('ftp_connect') && !\function_exists('ftp_ssl_connect')) {
        throw new ExpressionException('cfftp requires the PHP ftp extension');
    }
    $server = (string) ($opts['server'] ?? '');
    $port = (int) ($opts['port'] ?? 21);
    $user = (string) ($opts['username'] ?? 'anonymous');
    $pass = (string) ($opts['password'] ?? '');
    $timeout = (int) ($opts['timeout'] ?? 90);
    $passive = \array_key_exists('passive', $opts) ? (bool) $opts['passive'] : true;
    $secure = !empty($opts['secure']) || !empty($opts['ssl']);
    $local = isset($opts['localfile']) ? (string) $opts['localfile'] : null;
    $remote = isset($opts['remotefile']) ? (string) $opts['remotefile']
        : (isset($opts['item']) ? (string) $opts['item'] : null);
    $directory = isset($opts['directory']) ? (string) $opts['directory'] : null;

    $conn = null;
    try {
        if ($secure && \function_exists('ftp_ssl_connect')) {
            $conn = @\ftp_ssl_connect($server, $port, $timeout);
        } else {
            $conn = @\ftp_connect($server, $port, $timeout);
        }
        if (!$conn) {
            return ftp_result(false, 1, 'connect failed');
        }
        if (!@\ftp_login($conn, $user, $pass)) {
            return ftp_result(false, 2, 'login failed');
        }
        if ($passive) {
            @\ftp_pasv($conn, true);
        }

        $ok = false;
        $listing = null;
        switch ($action) {
            case 'changedir':
            case 'cwd':
                $ok = $directory !== null && @\ftp_chdir($conn, $directory);
                break;
            case 'createdir':
                $ok = $directory !== null && @\ftp_mkdir($conn, $directory);
                break;
            case 'removedir':
                $ok = $directory !== null && @\ftp_rmdir($conn, $directory);
                break;
            case 'existsdir':
            case 'existsfile':
                $target = $remote ?? $directory ?? '';
                $ok = $target !== '' && (@\ftp_size($conn, $target) !== -1 || @\ftp_chdir($conn, $target));
                break;
            case 'getfile':
            case 'download':
                $ok = $local && $remote && @\ftp_get($conn, $local, $remote, FTP_BINARY);
                break;
            case 'putfile':
            case 'upload':
                $ok = $local && $remote && @\ftp_put($conn, $remote, $local, FTP_BINARY);
                break;
            case 'remove':
            case 'delete':
                $ok = $remote && @\ftp_delete($conn, $remote);
                break;
            case 'rename':
                $ok = isset($opts['existing'], $opts['new'])
                    && @\ftp_rename($conn, (string) $opts['existing'], (string) $opts['new']);
                break;
            case 'listdir':
            case 'list':
                $dir = $directory ?? '.';
                $raw = @\ftp_nlist($conn, $dir);
                $listing = \is_array($raw) ? $raw : [];
                $ok = \is_array($raw);
                break;
            default:
                return ftp_result(false, 3, 'unsupported action ' . $action);
        }
        $res = ftp_result($ok, $ok ? 0 : 4, $ok ? '' : 'action failed');
        if ($listing !== null) {
            $res['listing'] = $listing;
        }
        return $res;
    } finally {
        if (\is_resource($conn) || $conn instanceof \FTP\Connection) {
            @\ftp_close($conn);
        }
    }
}

function ftp_result(bool $ok, int $code, string $msg)
{
    return new Struct([
        'succeeded' => $ok,
        'errorcode' => $code,
        'errormessage' => $msg,
    ]);
}

/**
 * `<cfldap>` — query / add / modify / delete via ldap_*.
 * Returns a query-like list of attribute maps for action=query.
 */
function ldap_action(string $action, array $opts = [])
{
    if (!\function_exists('ldap_connect')) {
        throw new ExpressionException('cfldap requires the PHP ldap extension');
    }
    $action = \strtolower($action);
    $server = (string) ($opts['server'] ?? '');
    $port = (int) ($opts['port'] ?? 389);
    $conn = @\ldap_connect($server, $port);
    if (!$conn) {
        throw new ExpressionException('cfldap: connect failed');
    }
    @\ldap_set_option($conn, LDAP_OPT_PROTOCOL_VERSION, 3);
    @\ldap_set_option($conn, LDAP_OPT_REFERRALS, 0);
    $user = $opts['username'] ?? null;
    $pass = $opts['password'] ?? null;
    if ($user !== null && $user !== '') {
        if (!@\ldap_bind($conn, (string) $user, (string) ($pass ?? ''))) {
            @\ldap_unbind($conn);
            throw new ExpressionException('cfldap: bind failed');
        }
    } else {
        @\ldap_bind($conn);
    }

    try {
        if ($action === 'query') {
            $base = (string) ($opts['start'] ?? $opts['basedn'] ?? '');
            $filter = (string) ($opts['filter'] ?? '(objectClass=*)');
            $attrs = [];
            if (!empty($opts['attributes'])) {
                $attrs = \array_map('trim', \explode(',', (string) $opts['attributes']));
            }
            $scope = \strtolower((string) ($opts['scope'] ?? 'subtree'));
            $sr = match ($scope) {
                'onelevel', 'one' => @\ldap_list($conn, $base, $filter, $attrs ?: ['*']),
                'base' => @\ldap_read($conn, $base, $filter, $attrs ?: ['*']),
                default => @\ldap_search($conn, $base, $filter, $attrs ?: ['*']),
            };
            if ($sr === false) {
                throw new ExpressionException('cfldap: search failed');
            }
            $entries = @\ldap_get_entries($conn, $sr);
            $rows = [];
            if (\is_array($entries)) {
                $n = (int) ($entries['count'] ?? 0);
                for ($i = 0; $i < $n; $i++) {
                    $e = $entries[$i];
                    $row = ['dn' => $e['dn'] ?? ''];
                    foreach ($e as $k => $v) {
                        if (!\is_string($k) || $k === 'count' || $k === 'dn') {
                            continue;
                        }
                        if (\is_array($v)) {
                            if (($v['count'] ?? 0) > 1) {
                                $vals = [];
                                foreach ($v as $kk => $vv) {
                                    if ($kk === 'count') {
                                        continue;
                                    }
                                    $vals[] = $vv;
                                }
                                $row[$k] = $vals;
                            } else {
                                $row[$k] = (string) ($v[0] ?? '');
                            }
                        }
                    }
                    $rows[] = $row;
                }
            }
            $cols = $rows ? \array_keys($rows[0]) : ['dn'];
            return query_from_rows($rows, $cols);
        }

        $dn = (string) ($opts['dn'] ?? $opts['name'] ?? '');
        if ($dn === '') {
            throw new ExpressionException('cfldap: dn required');
        }
        $attributes = $opts['attributes_struct'] ?? [];
        if (!\is_array($attributes) && !empty($opts['attributes'])) {
            // "cn=x,mail=y" style is uncommon; prefer attributes_struct from codegen.
            $attributes = [];
        }
        $ok = match ($action) {
            'add' => @\ldap_add($conn, $dn, $attributes),
            'modify' => @\ldap_modify($conn, $dn, $attributes),
            'delete' => @\ldap_delete($conn, $dn),
            default => throw new ExpressionException('cfldap: unsupported action ' . $action),
        };
        if (!$ok) {
            throw new ExpressionException('cfldap: ' . $action . ' failed');
        }
        return true;
    } finally {
        @\ldap_unbind($conn);
    }
}

/**
 * `<cfcontent>` — set response MIME, optionally stream a file or variable.
 *
 * Normalizes short type aliases used in migrated apps (rtf, msword, docx, pdf, excel, …)
 * and supports filename=/name= for Content-Disposition downloads (common with RTF/Word).
 *
 * Attrs: type, file, variable, filename|name, reset (default true), deletefile
 */
final class Content
{
    use Attrs;

    /** @param array<string,mixed> $attrs */
    public static function run(array $attrs = []): bool
    {
        if (self::truthy(self::atr($attrs, 'reset', true), true)) {
            while (\ob_get_level() > 0) {
                \ob_end_clean();
            }
        }

        $type = self::normalizeMime((string) self::atr($attrs, 'type', ''));
        $download = (string) self::atr($attrs, 'filename', self::atr($attrs, 'name', ''));
        $file = self::atr($attrs, 'file');
        $variable = self::atr($attrs, 'variable');

        $body = null;
        $path = null;
        if ($file !== null && $file !== '') {
            $path = (string) $file;
            if (!\is_file($path) || !\is_readable($path)) {
                throw new ExpressionException('cfcontent: file not found: ' . $path);
            }
            if ($type === '') {
                $type = self::mimeFromPath($path);
            }
            if ($download === '') {
                $download = \basename($path);
            }
        } elseif ($variable !== null) {
            if (\is_array($variable) || $variable instanceof \ArrayObject) {
                $body = \json_encode(as_array($variable), JSON_UNESCAPED_UNICODE) ?: '';
                if ($type === '') {
                    $type = 'application/json';
                }
            } else {
                $body = (string) $variable;
            }
        }

        if ($type === '') {
            $type = 'text/html; charset=utf-8';
        }

        if (PHP_SAPI !== 'cli' && !\headers_sent()) {
            \header('Content-Type: ' . $type);
            if ($download !== '') {
                $safe = \str_replace(['"', "\r", "\n"], '', $download);
                $disp = self::truthy(self::atr($attrs, 'attachment', true), true)
                    ? 'attachment'
                    : 'inline';
                \header('Content-Disposition: ' . $disp . '; filename="' . $safe . '"');
            }
        }

        if ($path !== null) {
            \readfile($path);
            if (self::truthy(self::atr($attrs, 'deletefile', false), false)) {
                @\unlink($path);
            }
            return true;
        }
        if ($body !== null) {
            echo $body;
            return true;
        }
        // type-only: subsequent page output uses the new Content-Type
        return true;
    }

    /** Map CF/migration aliases → MIME. */
    public static function normalizeMime(string $type): string
    {
        $t = \trim($type);
        if ($t === '') {
            return '';
        }
        // Already a MIME type
        if (\str_contains($t, '/')) {
            $lower = \strtolower($t);
            // Fix common wrong labels for RTF served as Word
            if ($lower === 'application/msword' || $lower === 'application/x-msword') {
                return $t; // keep — callers may stream .doc or .rtf
            }
            return $t;
        }
        $key = \strtolower(\preg_replace('/[^a-z0-9]+/i', '', $t) ?? $t);
        return match ($key) {
            'rtf', 'richtext' => 'application/rtf',
            'doc', 'msword', 'word' => 'application/msword',
            'docx' => 'application/vnd.openxmlformats-officedocument.wordprocessingml.document',
            'pdf' => 'application/pdf',
            'xls', 'excel' => 'application/vnd.ms-excel',
            'xlsx' => 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet',
            'csv' => 'text/csv; charset=utf-8',
            'html', 'htm' => 'text/html; charset=utf-8',
            'text', 'txt', 'plain' => 'text/plain; charset=utf-8',
            'xml' => 'application/xml; charset=utf-8',
            'json' => 'application/json; charset=utf-8',
            'zip' => 'application/zip',
            default => $t,
        };
    }

    private static function mimeFromPath(string $path): string
    {
        $ext = \strtolower(\pathinfo($path, PATHINFO_EXTENSION));
        return match ($ext) {
            'rtf' => 'application/rtf',
            'doc' => 'application/msword',
            'docx' => 'application/vnd.openxmlformats-officedocument.wordprocessingml.document',
            'pdf' => 'application/pdf',
            'xls' => 'application/vnd.ms-excel',
            'xlsx' => 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet',
            'csv' => 'text/csv; charset=utf-8',
            'html', 'htm' => 'text/html; charset=utf-8',
            'txt' => 'text/plain; charset=utf-8',
            'xml' => 'application/xml; charset=utf-8',
            'json' => 'application/json; charset=utf-8',
            'zip' => 'application/zip',
            'png' => 'image/png',
            'jpg', 'jpeg' => 'image/jpeg',
            'gif' => 'image/gif',
            default => 'application/octet-stream',
        };
    }
}
