<?php
/**
 * Cf runtime group: media
 * Image (GD) + Feed (RSS/Atom) — PHP equivalents for cfimage / cffeed.
 */
namespace Cf;

/** `<cfimage>` — resize/crop/rotate/write/read/info via GD. */
final class Image
{
    /**
     * @param array<string,mixed> $attrs
     * @return mixed info struct, binary string, true, or captcha text
     */
    public static function run(string $action, array $attrs = [])
    {
        $action = \strtolower($action);
        return match ($action) {
            'read' => self::read($attrs),
            'write' => self::write($attrs),
            'resize' => self::resize($attrs),
            'crop' => self::crop($attrs),
            'rotate' => self::rotate($attrs),
            'info' => self::info($attrs),
            'convert' => self::convert($attrs),
            'border' => self::border($attrs),
            'grayscale', 'greyscale' => self::grayscale($attrs),
            'blur' => self::blur($attrs),
            'sharpen' => self::sharpen($attrs),
            'captcha' => self::captcha($attrs),
            default => throw new ExpressionException('cfimage: unsupported action ' . $action),
        };
    }

    /** @param array<string,mixed> $attrs */
    private static function atr(array $attrs, string $key, $default = null)
    {
        foreach ($attrs as $k => $v) {
            if (\strcasecmp((string) $k, $key) === 0) {
                return $v;
            }
        }
        return $default;
    }

    private static function requireGd(): void
    {
        if (!\function_exists('imagecreatetruecolor')) {
            throw new ExpressionException('cfimage requires the PHP GD extension');
        }
    }

    /** @return resource|\GdImage */
    private static function load($source)
    {
        self::requireGd();
        if (\is_resource($source) || $source instanceof \GdImage) {
            return $source;
        }
        $path = (string) $source;
        if ($path === '') {
            throw new ExpressionException('cfimage: source required');
        }
        // Prefer binary blob (PNG/JPEG magic) over path — avoids null-byte path errors
        if (\str_starts_with($path, "\x89PNG") || \str_starts_with($path, "\xff\xd8\xff")
            || \str_starts_with($path, 'GIF8') || \str_starts_with($path, 'RIFF')) {
            $img = @\imagecreatefromstring($path);
            if ($img !== false) {
                return $img;
            }
        }
        $data = false;
        if (!\str_contains($path, "\0") && (\is_file($path) || \preg_match('#^https?://#i', $path))) {
            $data = @\file_get_contents($path);
        }
        if ($data === false) {
            $data = $path; // treat as raw binary
        }
        $img = @\imagecreatefromstring($data);
        if ($img === false) {
            throw new ExpressionException('cfimage: unable to read image');
        }
        return $img;
    }

    /** @param resource|\GdImage $img */
    private static function save($img, string $dest, string $format = ''): bool
    {
        $dir = \dirname($dest);
        if ($dir !== '' && $dir !== '.' && !\is_dir($dir)) {
            @\mkdir($dir, 0777, true);
        }
        $ext = \strtolower($format !== '' ? $format : \pathinfo($dest, PATHINFO_EXTENSION));
        return match ($ext) {
            'jpg', 'jpeg' => \imagejpeg($img, $dest, 90),
            'gif' => \imagegif($img, $dest),
            'webp' => \function_exists('imagewebp') ? \imagewebp($img, $dest, 90) : \imagepng($img, $dest),
            default => \imagepng($img, $dest),
        };
    }

    /** @param array<string,mixed> $attrs */
    public static function read(array $attrs)
    {
        $src = self::atr($attrs, 'source', self::atr($attrs, 'file', ''));
        $img = self::load($src);
        \ob_start();
        \imagepng($img);
        $bin = \ob_get_clean();
        \imagedestroy($img);
        return $bin === false ? '' : $bin;
    }

    /** @param array<string,mixed> $attrs */
    public static function write(array $attrs): bool
    {
        $src = self::atr($attrs, 'source', '');
        $dest = (string) self::atr($attrs, 'destination', '');
        if ($dest === '') {
            throw new ExpressionException('cfimage write: destination required');
        }
        $img = self::load($src);
        $ok = self::save($img, $dest, (string) self::atr($attrs, 'format', ''));
        \imagedestroy($img);
        return $ok;
    }

    /** @param array<string,mixed> $attrs */
    public static function info(array $attrs): array
    {
        $src = (string) self::atr($attrs, 'source', self::atr($attrs, 'file', ''));
        $info = @\getimagesize($src);
        if ($info === false) {
            $img = self::load($src);
            $w = \imagesx($img);
            $h = \imagesy($img);
            \imagedestroy($img);
            return [
                'width' => $w,
                'height' => $h,
                'colormodel' => 'rgb',
                'source' => $src,
            ];
        }
        return [
            'width' => (int) $info[0],
            'height' => (int) $info[1],
            'mime' => $info['mime'] ?? '',
            'colormodel' => 'rgb',
            'source' => $src,
        ];
    }

    /** @param array<string,mixed> $attrs */
    public static function resize(array $attrs): bool
    {
        $src = self::atr($attrs, 'source', '');
        $dest = (string) self::atr($attrs, 'destination', '');
        $width = (int) self::atr($attrs, 'width', 0);
        $height = (int) self::atr($attrs, 'height', 0);
        $img = self::load($src);
        $sw = \imagesx($img);
        $sh = \imagesy($img);
        if ($width <= 0 && $height <= 0) {
            $width = $sw;
            $height = $sh;
        } elseif ($width <= 0) {
            $width = (int) \round($sw * ($height / $sh));
        } elseif ($height <= 0) {
            $height = (int) \round($sh * ($width / $sw));
        }
        $out = \imagecreatetruecolor($width, $height);
        \imagealphablending($out, false);
        \imagesavealpha($out, true);
        \imagecopyresampled($out, $img, 0, 0, 0, 0, $width, $height, $sw, $sh);
        $ok = $dest !== '' ? self::save($out, $dest, (string) self::atr($attrs, 'format', '')) : true;
        if ($dest === '') {
            // overwrite source when no destination
            $ok = self::save($out, (string) $src, (string) self::atr($attrs, 'format', ''));
        }
        \imagedestroy($img);
        \imagedestroy($out);
        return $ok;
    }

    /** @param array<string,mixed> $attrs */
    public static function crop(array $attrs): bool
    {
        $src = self::atr($attrs, 'source', '');
        $dest = (string) self::atr($attrs, 'destination', (string) $src);
        $x = (int) self::atr($attrs, 'x', 0);
        $y = (int) self::atr($attrs, 'y', 0);
        $width = (int) self::atr($attrs, 'width', 0);
        $height = (int) self::atr($attrs, 'height', 0);
        $img = self::load($src);
        if ($width <= 0) {
            $width = \imagesx($img) - $x;
        }
        if ($height <= 0) {
            $height = \imagesy($img) - $y;
        }
        $out = \imagecreatetruecolor($width, $height);
        \imagealphablending($out, false);
        \imagesavealpha($out, true);
        \imagecopy($out, $img, 0, 0, $x, $y, $width, $height);
        $ok = self::save($out, $dest, (string) self::atr($attrs, 'format', ''));
        \imagedestroy($img);
        \imagedestroy($out);
        return $ok;
    }

    /** @param array<string,mixed> $attrs */
    public static function rotate(array $attrs): bool
    {
        $src = self::atr($attrs, 'source', '');
        $dest = (string) self::atr($attrs, 'destination', (string) $src);
        $angle = 0 - (float) self::atr($attrs, 'angle', 0); // CF clockwise vs GD counter-clockwise
        $img = self::load($src);
        $bg = \imagecolorallocatealpha($img, 0, 0, 0, 127);
        $out = \imagerotate($img, $angle, $bg);
        $ok = self::save($out, $dest, (string) self::atr($attrs, 'format', ''));
        \imagedestroy($img);
        if ($out) {
            \imagedestroy($out);
        }
        return $ok;
    }

    /** @param array<string,mixed> $attrs */
    public static function convert(array $attrs): bool
    {
        return self::write($attrs);
    }

    /** @param array<string,mixed> $attrs */
    public static function border(array $attrs): bool
    {
        $src = self::atr($attrs, 'source', '');
        $dest = (string) self::atr($attrs, 'destination', (string) $src);
        $thickness = \max(1, (int) self::atr($attrs, 'thickness', 1));
        $color = (string) self::atr($attrs, 'color', '000000');
        $img = self::load($src);
        $rgb = self::parseColor($color);
        $c = \imagecolorallocate($img, $rgb[0], $rgb[1], $rgb[2]);
        $w = \imagesx($img);
        $h = \imagesy($img);
        for ($i = 0; $i < $thickness; $i++) {
            \imagerectangle($img, $i, $i, $w - 1 - $i, $h - 1 - $i, $c);
        }
        $ok = self::save($img, $dest, (string) self::atr($attrs, 'format', ''));
        \imagedestroy($img);
        return $ok;
    }

    /** @param array<string,mixed> $attrs */
    public static function grayscale(array $attrs): bool
    {
        $src = self::atr($attrs, 'source', '');
        $dest = (string) self::atr($attrs, 'destination', (string) $src);
        $img = self::load($src);
        if (\function_exists('imagefilter')) {
            \imagefilter($img, IMG_FILTER_GRAYSCALE);
        }
        $ok = self::save($img, $dest, (string) self::atr($attrs, 'format', ''));
        \imagedestroy($img);
        return $ok;
    }

    /** @param array<string,mixed> $attrs */
    public static function blur(array $attrs): bool
    {
        $src = self::atr($attrs, 'source', '');
        $dest = (string) self::atr($attrs, 'destination', (string) $src);
        $blur = \max(1, (int) self::atr($attrs, 'blurRadius', self::atr($attrs, 'radius', 1)));
        $img = self::load($src);
        if (\function_exists('imagefilter')) {
            for ($i = 0; $i < $blur; $i++) {
                \imagefilter($img, IMG_FILTER_GAUSSIAN_BLUR);
            }
        }
        $ok = self::save($img, $dest, (string) self::atr($attrs, 'format', ''));
        \imagedestroy($img);
        return $ok;
    }

    /** @param array<string,mixed> $attrs */
    public static function sharpen(array $attrs): bool
    {
        $src = self::atr($attrs, 'source', '');
        $dest = (string) self::atr($attrs, 'destination', (string) $src);
        $img = self::load($src);
        if (\function_exists('imagefilter') && \defined('IMG_FILTER_SMOOTH')) {
            // negative smooth ≈ sharpen
            \imagefilter($img, IMG_FILTER_SMOOTH, -8);
        }
        $ok = self::save($img, $dest, (string) self::atr($attrs, 'format', ''));
        \imagedestroy($img);
        return $ok;
    }

    /**
     * Apply an in-memory transform and return PNG binary (CF image* builtins).
     * @param callable(resource|\GdImage):void $fn
     */
    public static function transformBinary($source, callable $fn): string
    {
        $img = self::load($source);
        $fn($img);
        \ob_start();
        \imagepng($img);
        $bin = \ob_get_clean();
        \imagedestroy($img);
        return $bin === false ? '' : $bin;
    }

    /** @param array<string,mixed> $attrs @return string captcha text */
    public static function captcha(array $attrs): string
    {
        self::requireGd();
        $dest = (string) self::atr($attrs, 'destination', '');
        $text = (string) self::atr($attrs, 'text', self::randomCaptchaText((int) self::atr($attrs, 'difficulty', 2)));
        $w = \max(80, (int) self::atr($attrs, 'width', 160));
        $h = \max(30, (int) self::atr($attrs, 'height', 50));
        $img = \imagecreatetruecolor($w, $h);
        $bg = \imagecolorallocate($img, 240, 240, 240);
        \imagefilledrectangle($img, 0, 0, $w, $h, $bg);
        $fg = \imagecolorallocate($img, 20, 20, 20);
        $x = 10;
        for ($i = 0, $n = \strlen($text); $i < $n; $i++) {
            $y = \random_int(5, \max(5, $h - 20));
            \imagestring($img, 5, $x, $y, $text[$i], $fg);
            $x += 14;
        }
        for ($i = 0; $i < 6; $i++) {
            $line = \imagecolorallocate($img, \random_int(100, 200), \random_int(100, 200), \random_int(100, 200));
            \imageline($img, \random_int(0, $w), \random_int(0, $h), \random_int(0, $w), \random_int(0, $h), $line);
        }
        if ($dest !== '') {
            self::save($img, $dest, 'png');
        }
        \imagedestroy($img);
        return $text;
    }

    private static function randomCaptchaText(int $difficulty): string
    {
        $len = $difficulty >= 3 ? 6 : 4;
        $chars = 'ABCDEFGHJKLMNPQRSTUVWXYZ23456789';
        $out = '';
        for ($i = 0; $i < $len; $i++) {
            $out .= $chars[\random_int(0, \strlen($chars) - 1)];
        }
        return $out;
    }

    /** @return array{0:int,1:int,2:int} */
    private static function parseColor(string $color): array
    {
        $color = \ltrim($color, '#');
        if (\preg_match('/^[0-9a-fA-F]{6}$/', $color)) {
            return [
                \hexdec(\substr($color, 0, 2)),
                \hexdec(\substr($color, 2, 2)),
                \hexdec(\substr($color, 4, 2)),
            ];
        }
        return [0, 0, 0];
    }
}

/** `<cffeed>` — read/create RSS & Atom. */
final class Feed
{
    /**
     * @param array<string,mixed> $attrs
     * @return mixed query, metadata struct, or XML string
     */
    public static function run(string $action, array $attrs = [])
    {
        $action = \strtolower($action);
        return match ($action) {
            'read' => self::read($attrs),
            'create' => self::create($attrs),
            'query' => self::read($attrs), // alias
            default => throw new ExpressionException('cffeed: unsupported action ' . $action),
        };
    }

    /** @param array<string,mixed> $attrs */
    private static function atr(array $attrs, string $key, $default = null)
    {
        foreach ($attrs as $k => $v) {
            if (\strcasecmp((string) $k, $key) === 0) {
                return $v;
            }
        }
        return $default;
    }

    /**
     * Read a feed URL or XML file into metadata + items query.
     * @param array<string,mixed> $attrs
     * @return array{metadata:array,query:mixed}|mixed
     */
    public static function read(array $attrs)
    {
        $source = (string) self::atr($attrs, 'source', '');
        if ($source === '') {
            throw new ExpressionException('cffeed read: source required');
        }
        $xml = @\file_get_contents($source);
        if ($xml === false) {
            throw new ExpressionException('cffeed: unable to read ' . $source);
        }
        $sx = @\simplexml_load_string($xml);
        if ($sx === false) {
            throw new ExpressionException('cffeed: invalid feed XML');
        }

        $items = [];
        $meta = [
            'title' => '',
            'link' => '',
            'description' => '',
            'version' => '',
            'publisheddate' => '',
        ];

        if (isset($sx->channel)) {
            // RSS
            $ch = $sx->channel;
            $meta['title'] = (string) ($ch->title ?? '');
            $meta['link'] = (string) ($ch->link ?? '');
            $meta['description'] = (string) ($ch->description ?? '');
            $meta['version'] = 'rss';
            $meta['publisheddate'] = (string) ($ch->pubDate ?? $ch->lastBuildDate ?? '');
            foreach ($ch->item as $item) {
                $items[] = [
                    'title' => (string) ($item->title ?? ''),
                    'link' => (string) ($item->link ?? ''),
                    'description' => (string) ($item->description ?? ''),
                    'publisheddate' => (string) ($item->pubDate ?? ''),
                    'author' => (string) ($item->author ?? $item->children('http://purl.org/dc/elements/1.1/')->creator ?? ''),
                    'id' => (string) ($item->guid ?? ''),
                ];
            }
        } else {
            // Atom
            $ns = $sx->getNamespaces(true);
            $atom = $ns[''] ?? 'http://www.w3.org/2005/Atom';
            $meta['title'] = (string) ($sx->title ?? '');
            $meta['link'] = '';
            foreach ($sx->link as $link) {
                $rel = (string) ($link['rel'] ?? 'alternate');
                if ($rel === 'alternate' || $rel === '') {
                    $meta['link'] = (string) ($link['href'] ?? '');
                    break;
                }
            }
            $meta['description'] = (string) ($sx->subtitle ?? $sx->summary ?? '');
            $meta['version'] = 'atom';
            $meta['publisheddate'] = (string) ($sx->updated ?? '');
            foreach ($sx->entry as $entry) {
                $link = '';
                foreach ($entry->link as $l) {
                    $link = (string) ($l['href'] ?? '');
                    break;
                }
                $items[] = [
                    'title' => (string) ($entry->title ?? ''),
                    'link' => $link,
                    'description' => (string) ($entry->summary ?? $entry->content ?? ''),
                    'publisheddate' => (string) ($entry->updated ?? $entry->published ?? ''),
                    'author' => (string) ($entry->author->name ?? ''),
                    'id' => (string) ($entry->id ?? ''),
                ];
            }
        }

        $query = \function_exists(__NAMESPACE__ . '\\query_from_rows')
            ? query_from_rows($items, ['title', 'link', 'description', 'publisheddate', 'author', 'id'])
            : $items;

        // CF often wants both name=metadata and query=items
        if (self::atr($attrs, 'name', null) !== null || self::atr($attrs, 'query', null) !== null) {
            return ['metadata' => $meta, 'query' => $query];
        }
        return $query;
    }

    /**
     * Create feed XML from a query / item array and optional metadata.
     * @param array<string,mixed> $attrs
     */
    public static function create(array $attrs): string
    {
        $title = (string) self::atr($attrs, 'title', 'Feed');
        $link = (string) self::atr($attrs, 'link', '');
        $desc = (string) self::atr($attrs, 'description', '');
        $query = self::atr($attrs, 'query', []);
        $format = \strtolower((string) self::atr($attrs, 'xmlformat', self::atr($attrs, 'format', 'rss2')));
        $dest = (string) self::atr($attrs, 'outputfile', self::atr($attrs, 'destination', ''));

        $rows = [];
        if (\function_exists(__NAMESPACE__ . '\\query_data_get')) {
            try {
                $rows = \array_values(query_data_get($query));
            } catch (\Throwable $e) {
                $rows = [];
            }
        }
        if ($rows === [] && (\is_array($query) || $query instanceof \Traversable)) {
            $rows = \is_array($query) ? \array_values($query) : \iterator_to_array($query, false);
        }

        if (\str_starts_with($format, 'atom')) {
            $xml = self::buildAtom($title, $link, $desc, $rows);
        } else {
            $xml = self::buildRss($title, $link, $desc, $rows);
        }

        if ($dest !== '') {
            $dir = \dirname($dest);
            if ($dir !== '' && $dir !== '.' && !\is_dir($dir)) {
                @\mkdir($dir, 0777, true);
            }
            \file_put_contents($dest, $xml);
        }
        return $xml;
    }

    /** @param list<array<string,mixed>> $rows */
    private static function buildRss(string $title, string $link, string $desc, array $rows): string
    {
        $e = static fn ($s) => \htmlspecialchars((string) $s, ENT_XML1 | ENT_QUOTES, 'UTF-8');
        $out = '<?xml version="1.0" encoding="UTF-8"?>' . "\n";
        $out .= '<rss version="2.0"><channel>';
        $out .= '<title>' . $e($title) . '</title><link>' . $e($link) . '</link><description>' . $e($desc) . '</description>';
        foreach ($rows as $row) {
            $row = \is_array($row) ? $row : (array) $row;
            $get = static function ($row, $k) {
                foreach ($row as $ck => $cv) {
                    if (\is_string($ck) && \strcasecmp($ck, $k) === 0) {
                        return $cv;
                    }
                }
                return '';
            };
            $out .= '<item><title>' . $e($get($row, 'title')) . '</title>';
            $out .= '<link>' . $e($get($row, 'link')) . '</link>';
            $out .= '<description>' . $e($get($row, 'description')) . '</description>';
            $pub = $get($row, 'publisheddate');
            if ($pub !== '' && $pub !== null) {
                $out .= '<pubDate>' . $e($pub) . '</pubDate>';
            }
            $out .= '</item>';
        }
        $out .= '</channel></rss>';
        return $out;
    }

    /** @param list<array<string,mixed>> $rows */
    private static function buildAtom(string $title, string $link, string $desc, array $rows): string
    {
        $e = static fn ($s) => \htmlspecialchars((string) $s, ENT_XML1 | ENT_QUOTES, 'UTF-8');
        $now = \gmdate('Y-m-d\\TH:i:s\\Z');
        $out = '<?xml version="1.0" encoding="UTF-8"?>' . "\n";
        $out .= '<feed xmlns="http://www.w3.org/2005/Atom">';
        $out .= '<title>' . $e($title) . '</title>';
        $out .= '<link href="' . $e($link) . '"/>';
        $out .= '<subtitle>' . $e($desc) . '</subtitle>';
        $out .= '<updated>' . $now . '</updated>';
        $out .= '<id>' . $e($link !== '' ? $link : 'urn:feed:' . \md5($title)) . '</id>';
        foreach ($rows as $row) {
            $row = \is_array($row) ? $row : (array) $row;
            $get = static function ($row, $k) {
                foreach ($row as $ck => $cv) {
                    if (\is_string($ck) && \strcasecmp($ck, $k) === 0) {
                        return $cv;
                    }
                }
                return '';
            };
            $itemLink = (string) $get($row, 'link');
            $out .= '<entry><title>' . $e($get($row, 'title')) . '</title>';
            $out .= '<link href="' . $e($itemLink) . '"/>';
            $out .= '<id>' . $e($get($row, 'id') !== '' ? $get($row, 'id') : $itemLink) . '</id>';
            $out .= '<summary>' . $e($get($row, 'description')) . '</summary>';
            $out .= '<updated>' . $e($get($row, 'publisheddate') !== '' ? $get($row, 'publisheddate') : $now) . '</updated>';
            $out .= '</entry>';
        }
        $out .= '</feed>';
        return $out;
    }
}

function image_read($source)
{
    return Image::run('read', ['source' => $source]);
}

function image_write($source, $destination, $format = '')
{
    $a = ['source' => $source, 'destination' => $destination];
    if ($format !== '') {
        $a['format'] = $format;
    }
    return Image::run('write', $a);
}

function image_resize($source, $width, $height = '', $destination = '')
{
    $a = ['source' => $source, 'width' => $width];
    if ($height !== '' && $height !== null) {
        $a['height'] = $height;
    }
    if ($destination !== '') {
        $a['destination'] = $destination;
    }
    return Image::run('resize', $a);
}

function image_info($source): array
{
    return Image::run('info', ['source' => $source]);
}

function image_get_width($source): int
{
    $i = image_info($source);
    return (int) ($i['width'] ?? 0);
}

function image_get_height($source): int
{
    $i = image_info($source);
    return (int) ($i['height'] ?? 0);
}

function image_new($width, $height, $canvasColor = 'white')
{
    if (!\function_exists('imagecreatetruecolor')) {
        throw new ExpressionException('imageNew requires the PHP GD extension');
    }
    $w = \max(1, (int) $width);
    $h = \max(1, (int) $height);
    $img = \imagecreatetruecolor($w, $h);
    $color = \strtolower(\trim((string) $canvasColor));
    $rgb = [255, 255, 255];
    if (\preg_match('/^#?([0-9a-f]{6})$/i', $color, $m)) {
        $rgb = [\hexdec(\substr($m[1], 0, 2)), \hexdec(\substr($m[1], 2, 2)), \hexdec(\substr($m[1], 4, 2))];
    } elseif ($color === 'black') {
        $rgb = [0, 0, 0];
    }
    $fill = \imagecolorallocate($img, $rgb[0], $rgb[1], $rgb[2]);
    \imagefilledrectangle($img, 0, 0, $w, $h, $fill);
    \ob_start();
    \imagepng($img);
    $bin = \ob_get_clean();
    \imagedestroy($img);
    return $bin === false ? '' : $bin;
}

function image_grayscale($source): string
{
    return Image::transformBinary($source, static function ($img) {
        if (\function_exists('imagefilter')) {
            \imagefilter($img, IMG_FILTER_GRAYSCALE);
        }
    });
}

function image_blur($source, $blurRadius = 3): string
{
    $n = \max(1, (int) $blurRadius);
    return Image::transformBinary($source, static function ($img) use ($n) {
        if (\function_exists('imagefilter')) {
            for ($i = 0; $i < $n; $i++) {
                \imagefilter($img, IMG_FILTER_GAUSSIAN_BLUR);
            }
        }
    });
}

function image_sharpen($source): string
{
    return Image::transformBinary($source, static function ($img) {
        if (\function_exists('imagefilter') && \defined('IMG_FILTER_SMOOTH')) {
            \imagefilter($img, IMG_FILTER_SMOOTH, -8);
        }
    });
}

/** Load image from path or binary blob. @return resource|\GdImage */
function image_load_gd($source)
{
    if (!\function_exists('imagecreatefromstring')) {
        throw new ExpressionException('image* requires the PHP GD extension');
    }
    if (\is_string($source) && \is_file($source)) {
        $data = \file_get_contents($source);
        $gd = $data !== false ? @\imagecreatefromstring($data) : false;
    } else {
        $gd = @\imagecreatefromstring((string) $source);
    }
    if ($gd === false) {
        throw new ExpressionException('Unable to read image');
    }
    return $gd;
}

/** @param resource|\GdImage $gd */
function image_gd_to_png($gd): string
{
    \ob_start();
    \imagepng($gd);
    $bin = \ob_get_clean();
    return $bin === false ? '' : $bin;
}

function image_crop($source, $x, $y, $width, $height): string
{
    $gd = image_load_gd($source);
    $x = (int) $x;
    $y = (int) $y;
    $w = \max(1, (int) $width);
    $h = \max(1, (int) $height);
    if (\function_exists('imagecrop')) {
        $out = \imagecrop($gd, ['x' => $x, 'y' => $y, 'width' => $w, 'height' => $h]);
    } else {
        $out = \imagecreatetruecolor($w, $h);
        \imagecopy($out, $gd, 0, 0, $x, $y, $w, $h);
    }
    \imagedestroy($gd);
    if ($out === false) {
        throw new ExpressionException('imageCrop failed');
    }
    $bin = image_gd_to_png($out);
    \imagedestroy($out);
    return $bin;
}

function image_rotate($source, $angle = 90): string
{
    $gd = image_load_gd($source);
    $bg = \imagecolorallocatealpha($gd, 0, 0, 0, 127);
    $out = \imagerotate($gd, 0 - (float) $angle, $bg); // CF clockwise
    \imagedestroy($gd);
    if ($out === false) {
        throw new ExpressionException('imageRotate failed');
    }
    $bin = image_gd_to_png($out);
    \imagedestroy($out);
    return $bin;
}
