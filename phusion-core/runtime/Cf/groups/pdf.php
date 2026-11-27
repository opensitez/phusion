<?php
/**
 * Cf runtime group: pdf
 * HTML → PDF via Composer `dompdf/dompdf` (cfhtmltopdf / cfdocument / cfpdf write).
 *
 * Migration-friendly: `<cfdocument format="rtf|docx|html">` is accepted and routed
 * through `\Cf\Report` / PHPWord (Adobe only allowed PDF|FlashPaper on cfdocument).
 *
 * Requires: composer require dompdf/dompdf
 *   (Cf/composer.json or app-root composer.json — see bootstrap autoload)
 *
 * ## Passwords / encryption (supported, weak)
 *
 * Dompdf’s Cpdf backend supports PDF passwords via RC4 (legacy; not AES).
 * Prefer this for casual open-protection; do not treat as strong security.
 *
 * Write-time (recommended — no Ghostscript):
 *   password= / userpassword=   open (user) password
 *   ownerpassword=              owner/permissions password (defaults to user)
 *   permissions=                comma list: print, modify, copy, add
 *                               (default: print,copy)
 *
 * Examples:
 *   <cfdocument format="pdf" filename="out.pdf" password="secret">…</cfdocument>
 *   <cfhtmltopdf destination="out.pdf" userpassword="u" ownerpassword="o">…</cfhtmltopdf>
 *   \Cf\Pdf::run('write', ['html' => $html, 'filename' => 'out.pdf', 'password' => 'secret']);
 *
 * Existing-file protect (`action="protect"`) needs Ghostscript (`gs`) for re-encrypt.
 *
 * ## Watermarks / stamps (Dompdf workaround)
 *
 * Not Acrobat OCG watermarks — a visual stamp on generated pages:
 *   watermark= / stamp= / watermarktext=     text (default angle -45°)
 *   watermarkimage= / stampimage=            image path
 *   watermarkopacity=                        0–1 (default 0.2)
 *   watermarkfontsize=                       points (default 64)
 *   watermarkangle= / watermarkrotation=     degrees (text; default -45)
 *   watermarkwidth= / watermarkheight=       image size in pt
 *   watermarklayer=                          front (default) | behind
 *     front  → Cpdf object stamped on every page (open_object + add_object all)
 *     behind → CSS fixed overlay under content (multi-page via position:fixed)
 *
 * Example:
 *   <cfdocument watermark="DRAFT" watermarkopacity="0.15" watermarkangle="-45">…</cfdocument>
 */
namespace Cf;

final class Pdf
{
    use Attrs;

    /**
     * @param array<string,mixed> $attrs destination/filename, orientation, pagetype/paper,
     *        margin*, unit, name, overwrite, password/userpassword/ownerpassword/permissions,
     *        watermark*, title/author/…
     * @return string PDF binary when no destination; true when written to disk; array for getinfo
     */
    public static function run(string $action, array $attrs = [], ?string $html = null)
    {
        $action = \strtolower($action !== '' ? $action : 'write');
        return match ($action) {
            'write', 'generate', 'document', 'htmltopdf', 'create' => self::writeHtml(
                $html ?? (string) self::atr($attrs, 'source', self::atr($attrs, 'html', '')),
                $attrs
            ),
            'read' => self::readFile((string) self::atr($attrs, 'source', '')),
            'getinfo', 'info' => self::getInfo((string) self::atr($attrs, 'source', self::atr($attrs, 'filename', ''))),
            'merge' => self::merge($attrs),
            'protect', 'encrypt' => self::protect($attrs),
            default => throw new ExpressionException(
                'cfpdf: unsupported action "' . $action . '" (supported: write/document/htmltopdf/read/getinfo/merge/protect)'
            ),
        };
    }

    /**
     * Capture HTML from a callable body then write/render PDF.
     * @param array<string,mixed> $attrs
     * @return string|true
     */
    public static function fromBody(array $attrs, callable $body)
    {
        \ob_start();
        try {
            $body();
            $html = (string) \ob_get_contents();
        } finally {
            \ob_end_clean();
        }
        return self::writeHtml($html, $attrs);
    }

    /**
     * @param array<string,mixed> $attrs
     * @return string|true PDF bytes or true if saved
     */
    public static function writeHtml(string $html, array $attrs = [])
    {
        if ($html === '' && ($src = self::atr($attrs, 'source')) !== null && $src !== '') {
            $path = (string) $src;
            if (\is_file($path)) {
                $html = (string) \file_get_contents($path);
            } else {
                $html = $path; // treat as inline HTML
            }
        }
        if ($html === '') {
            throw new ExpressionException('cfpdf: empty HTML source');
        }

        // Non-PDF formats on cfdocument (transpile / migration): delegate.
        $fmt = \strtolower(\trim((string) self::atr($attrs, 'format', 'pdf')));
        $fmt = match ($fmt) {
            'flashpaper', 'pdf', '' => 'pdf',
            'htm', 'html' => 'html',
            'rtf' => 'rtf',
            'docx', 'doc', 'word' => 'docx',
            default => $fmt,
        };
        if ($fmt !== 'pdf') {
            if (!\class_exists(__NAMESPACE__ . '\\Report', false)) {
                throw new ExpressionException(
                    'cfdocument format=' . $fmt . ' requires the report runtime group'
                );
            }
            return Report::fromHtml($html, \array_merge($attrs, ['format' => $fmt]));
        }

        self::requireDompdf();

        $html = self::injectPageCss($html, $attrs);
        $html = self::injectWatermarkMarkup($html, $attrs);

        $paper = self::paper($attrs);
        $orientation = \strtolower((string) self::atr($attrs, 'orientation', 'portrait'));
        if (!\in_array($orientation, ['portrait', 'landscape'], true)) {
            $orientation = 'portrait';
        }

        $options = new \Dompdf\Options();
        $options->set('isRemoteEnabled', self::truthy(self::atr($attrs, 'enableremote', true), true));
        $options->set('isHtml5ParserEnabled', true);
        $options->set('isPhpEnabled', self::truthy(self::atr($attrs, 'enablephp', false), false));
        $options->set('isFontSubsettingEnabled', true);
        $options->set('defaultFont', (string) self::atr($attrs, 'font', 'DejaVu Sans'));
        // Match Options default paper to setPaper() so Cpdf is not re-inited on render
        // (that quirk drops encryption if set too early — we encrypt after render anyway).
        if (\is_string($paper)) {
            $options->set('defaultPaperSize', $paper);
            $options->set('defaultPaperOrientation', $orientation);
        }
        $fontDir = self::atr($attrs, 'fontdir', self::atr($attrs, 'fontpath'));
        if ($fontDir !== null && $fontDir !== '' && \is_dir((string) $fontDir)) {
            $options->setChroot([(string) $fontDir]);
            $options->set('fontDir', (string) $fontDir);
        }

        $dompdf = new \Dompdf\Dompdf($options);
        $base = self::atr($attrs, 'basepath', self::atr($attrs, 'base'));
        if ($base !== null && $base !== '') {
            $dompdf->setBasePath((string) $base);
        } elseif ($fontDir !== null && $fontDir !== '') {
            $dompdf->setBasePath((string) $fontDir);
        }
        $dompdf->loadHtml($html, (string) self::atr($attrs, 'encoding', 'UTF-8'));
        $dompdf->setPaper($paper, $orientation);
        $dompdf->render();

        // Metadata + watermark, then password (must be after render — Dompdf/Cpdf)
        $canvas = $dompdf->getCanvas();
        if ($canvas !== null) {
            self::applyWatermark($dompdf, $canvas, $attrs);
            self::applyMetadata($canvas, $attrs);
            self::applyPassword($canvas, $attrs);
        }

        $bin = $dompdf->output();
        if ($bin === null) {
            throw new ExpressionException('cfpdf: render produced no output');
        }
        if (self::wantsPassword($attrs) && !self::pdfLooksEncrypted($bin)) {
            throw new ExpressionException(
                'cfpdf: password was set but Dompdf did not encrypt the PDF (Cpdf setEncryption unavailable?)'
            );
        }

        $dest = self::atr($attrs, 'destination', self::atr($attrs, 'filename', self::atr($attrs, 'file')));
        if ($dest === null || $dest === '') {
            $name = self::atr($attrs, 'name');
            if ($name !== null && $name !== '') {
                return $bin; // caller assigns
            }
            // Stream to browser when no destination (CF-ish)
            if (PHP_SAPI !== 'cli' && !\headers_sent()) {
                \header('Content-Type: application/pdf');
                $save = self::atr($attrs, 'saveas', self::atr($attrs, 'name', 'document.pdf'));
                \header('Content-Disposition: inline; filename="' . \basename((string) $save) . '"');
            }
            echo $bin;
            return true;
        }

        $path = (string) $dest;
        $dir = \dirname($path);
        if ($dir !== '' && $dir !== '.' && !\is_dir($dir)) {
            @\mkdir($dir, 0777, true);
        }
        if (\is_file($path) && !self::truthy(self::atr($attrs, 'overwrite', true), true)) {
            throw new ExpressionException('cfpdf: destination exists and overwrite=false');
        }
        if (@\file_put_contents($path, $bin) === false) {
            throw new ExpressionException('cfpdf: unable to write ' . $path);
        }
        return true;
    }

    public static function readFile(string $path): string
    {
        if ($path === '' || !\is_file($path)) {
            throw new ExpressionException('cfpdf read: file not found');
        }
        $bin = \file_get_contents($path);
        if ($bin === false) {
            throw new ExpressionException('cfpdf read: unable to read file');
        }
        return $bin;
    }

    /** Basic PDF info from binary header / size (Dompdf cannot parse PDF structure deeply). */
    public static function getInfo(string $path): array
    {
        $bin = self::readFile($path);
        $info = [
            'filename' => \basename($path),
            'filesize' => \strlen($bin),
            'pages' => self::countPdfPages($bin),
            'version' => null,
            'title' => null,
            'author' => null,
            'subject' => null,
            'creator' => null,
            'producer' => null,
        ];
        if (\preg_match('/%PDF-([0-9.]+)/', $bin, $m)) {
            $info['version'] = $m[1];
        }
        foreach (['Title' => 'title', 'Author' => 'author', 'Subject' => 'subject', 'Creator' => 'creator', 'Producer' => 'producer'] as $pdfKey => $outKey) {
            if (\preg_match('/\\/' . $pdfKey . '\\s*\\(([^\\\\)]*(?:\\\\.[^\\\\)]*)*)\\)/', $bin, $m)) {
                $info[$outKey] = \stripcslashes($m[1]);
            } elseif (\preg_match('/\\/' . $pdfKey . '\\s*<([0-9A-Fa-f]+)>/', $bin, $m)) {
                $hex = $m[1];
                $raw = @\hex2bin($hex);
                if ($raw !== false && \str_starts_with($raw, "\xfe\xff")) {
                    $info[$outKey] = \mb_convert_encoding(\substr($raw, 2), 'UTF-8', 'UTF-16BE') ?: null;
                } elseif ($raw !== false && \str_starts_with($raw, "\xff\xfe")) {
                    $info[$outKey] = \mb_convert_encoding(\substr($raw, 2), 'UTF-8', 'UTF-16LE') ?: null;
                } else {
                    $info[$outKey] = $raw !== false ? $raw : $hex;
                }
            }
        }
        return $info;
    }

    /**
     * Protect an existing PDF by re-wrapping through Dompdf is not possible;
     * for write-time protect use password= on document/htmltopdf.
     * For an on-disk file, re-encrypt via Ghostscript if available.
     *
     * @param array<string,mixed> $attrs source, destination, userpassword/password, ownerpassword
     */
    public static function protect(array $attrs): bool
    {
        $src = (string) self::atr($attrs, 'source', self::atr($attrs, 'filename', ''));
        if ($src === '' || !\is_file($src)) {
            throw new ExpressionException('cfpdf protect: source PDF required');
        }
        $dest = (string) self::atr($attrs, 'destination', $src);
        $user = (string) self::atr($attrs, 'userpassword', self::atr($attrs, 'password', ''));
        $owner = (string) self::atr($attrs, 'ownerpassword', $user);
        if ($user === '' && $owner === '') {
            throw new ExpressionException('cfpdf protect: password required');
        }
        $gs = self::findGhostscript();
        if ($gs === null) {
            throw new ExpressionException(
                'cfpdf protect on an existing file requires Ghostscript (`gs`); '
                . 'for new PDFs set password= on cfdocument/cfhtmltopdf (Dompdf RC4)'
            );
        }
        $tmp = $dest . '.tmp.' . \getmypid() . '.pdf';
        $cmd = \escapeshellarg($gs)
            . ' -dBATCH -dNOPAUSE -q -sDEVICE=pdfwrite'
            . ' -sOwnerPassword=' . \escapeshellarg($owner !== '' ? $owner : $user)
            . ' -sUserPassword=' . \escapeshellarg($user)
            . ' -dEncryptionR=3 -dKeyLength=128'
            . ' -sOutputFile=' . \escapeshellarg($tmp)
            . ' ' . \escapeshellarg($src);
        $out = [];
        $code = 0;
        \exec($cmd . ' 2>&1', $out, $code);
        if ($code !== 0 || !\is_file($tmp)) {
            @\unlink($tmp);
            throw new ExpressionException('cfpdf protect failed: ' . \implode("\n", $out));
        }
        if (!@\rename($tmp, $dest)) {
            @\unlink($tmp);
            throw new ExpressionException('cfpdf protect: unable to write destination');
        }
        return true;
    }

    /**
     * Concatenate PDF files via Ghostscript (`gs` on PATH).
     *
     * Attrs: source (comma list or array of paths), destination/filename, overwrite.
     */
    public static function merge(array $attrs): bool
    {
        $src = self::atr($attrs, 'source', self::atr($attrs, 'files', ''));
        $paths = [];
        if (\is_array($src) || $src instanceof \ArrayObject) {
            foreach (as_array($src) as $p) {
                $paths[] = (string) $p;
            }
        } else {
            foreach (\preg_split('/\s*,\s*/', (string) $src) ?: [] as $p) {
                if ($p !== '') {
                    $paths[] = $p;
                }
            }
        }
        if (\count($paths) < 2) {
            throw new ExpressionException('cfpdf merge: need at least two source PDFs');
        }
        foreach ($paths as $p) {
            if (!\is_file($p)) {
                throw new ExpressionException('cfpdf merge: missing file ' . $p);
            }
        }
        $dest = (string) self::atr($attrs, 'destination', self::atr($attrs, 'filename', ''));
        if ($dest === '') {
            throw new ExpressionException('cfpdf merge: destination required');
        }
        if (\is_file($dest) && !self::truthy(self::atr($attrs, 'overwrite', true), true)) {
            throw new ExpressionException('cfpdf merge: destination exists and overwrite=false');
        }

        $gs = self::findGhostscript();
        if ($gs === null) {
            throw new ExpressionException(
                'cfpdf merge requires Ghostscript (`gs`) on PATH — Dompdf cannot merge PDFs alone'
            );
        }
        $cmd = \escapeshellarg($gs) . ' -dBATCH -dNOPAUSE -q -sDEVICE=pdfwrite -sOutputFile='
            . \escapeshellarg($dest);
        foreach ($paths as $p) {
            $cmd .= ' ' . \escapeshellarg($p);
        }
        $out = [];
        $code = 0;
        \exec($cmd . ' 2>&1', $out, $code);
        if ($code !== 0 || !\is_file($dest)) {
            throw new ExpressionException('cfpdf merge failed: ' . \implode("\n", $out));
        }
        return true;
    }

    private static function requireDompdf(): void
    {
        if (!\class_exists(\Dompdf\Dompdf::class)) {
            throw new ExpressionException(
                'cfpdf requires Composer package dompdf/dompdf — run `composer install` in the app root or Cf/ directory'
            );
        }
    }

    /** @param array<string,mixed> $attrs */
    private static function wantsPassword(array $attrs): bool
    {
        foreach (['password', 'userpassword', 'ownerpassword', 'encrypt'] as $k) {
            $v = self::atr($attrs, $k);
            if ($v !== null && $v !== '' && $v !== false) {
                if ($k === 'encrypt' && !self::truthy($v, false) && !\is_string($v)) {
                    continue;
                }
                return true;
            }
        }
        return false;
    }

    private static function pdfLooksEncrypted(string $bin): bool
    {
        return \str_contains($bin, '/Encrypt');
    }

    /**
     * Dompdf/Cpdf RC4 password protection (weak by design of the library).
     * Call only after $dompdf->render().
     *
     * @param mixed $canvas Dompdf canvas
     * @param array<string,mixed> $attrs
     */
    private static function applyPassword($canvas, array $attrs): void
    {
        if (!self::wantsPassword($attrs)) {
            return;
        }
        if (!\is_object($canvas) || !\method_exists($canvas, 'get_cpdf')) {
            throw new ExpressionException('cfpdf: password requested but canvas has no Cpdf backend');
        }
        $cpdf = $canvas->get_cpdf();
        if (!\is_object($cpdf) || !\method_exists($cpdf, 'setEncryption')) {
            throw new ExpressionException('cfpdf: password requested but Cpdf::setEncryption is unavailable');
        }
        $userPass = self::atr($attrs, 'userpassword', self::atr($attrs, 'password', ''));
        // encrypt="secret" shorthand
        if (($userPass === null || $userPass === '') && \is_string(self::atr($attrs, 'encrypt'))) {
            $userPass = self::atr($attrs, 'encrypt');
        }
        $ownerPass = self::atr($attrs, 'ownerpassword', $userPass);
        $userPass = (string) ($userPass ?? '');
        $ownerPass = (string) ($ownerPass ?? $userPass);
        if ($userPass === '' && $ownerPass === '') {
            return;
        }
        // Empty user + non-empty owner → open without prompt but restrict perms (PDF model)
        $perms = self::atr($attrs, 'permissions', ['print', 'copy']);
        if (\is_string($perms)) {
            $permList = \array_values(\array_filter(\array_map(
                static fn($p) => \strtolower(\trim($p)),
                \preg_split('/\s*,\s*/', $perms) ?: []
            )));
        } else {
            $permList = \array_values(\array_map(
                static fn($p) => \strtolower((string) $p),
                as_array($perms)
            ));
        }
        $allowed = ['print', 'modify', 'copy', 'add'];
        $permList = \array_values(\array_intersect($permList, $allowed));
        if ($permList === []) {
            $permList = ['print', 'copy'];
        }
        $cpdf->setEncryption($userPass, $ownerPass !== '' ? $ownerPass : $userPass, $permList);
    }

    /**
     * @param mixed $canvas
     * @param array<string,mixed> $attrs
     */
    private static function applyMetadata($canvas, array $attrs): void
    {
        if (!\is_object($canvas) || !\method_exists($canvas, 'get_cpdf')) {
            return;
        }
        $cpdf = $canvas->get_cpdf();
        if (!\is_object($cpdf) || !\method_exists($cpdf, 'addInfo')) {
            return;
        }
        foreach ([
            'Title' => self::atr($attrs, 'title', self::atr($attrs, 'name')),
            'Author' => self::atr($attrs, 'author'),
            'Subject' => self::atr($attrs, 'subject'),
            'Keywords' => self::atr($attrs, 'keywords'),
            'Creator' => self::atr($attrs, 'creator', 'phusion'),
        ] as $k => $v) {
            if ($v !== null && $v !== '') {
                $cpdf->addInfo($k, (string) $v);
            }
        }
    }

    /**
     * Front-layer watermark: Cpdf reusable object on every page (rotated + opacity).
     * Behind-layer is handled in HTML/CSS via injectWatermarkMarkup().
     *
     * @param array<string,mixed> $attrs
     */
    private static function applyWatermark(\Dompdf\Dompdf $dompdf, $canvas, array $attrs): void
    {
        [$text, $img] = self::watermarkSources($attrs);
        if ($text === null && $img === null) {
            return;
        }
        $layer = \strtolower((string) self::atr($attrs, 'watermarklayer', 'front'));
        if ($layer === 'behind' || $layer === 'back' || $layer === 'under') {
            return; // CSS path already injected
        }
        if (!\is_object($canvas) || !\method_exists($canvas, 'open_object') || !\method_exists($canvas, 'add_object')) {
            // Fallback: stamp current page only
            self::drawWatermarkOnCanvas($dompdf, $canvas, $attrs, $text, $img);
            return;
        }
        $oid = $canvas->open_object();
        try {
            self::drawWatermarkOnCanvas($dompdf, $canvas, $attrs, $text, $img);
        } finally {
            if (\method_exists($canvas, 'close_object')) {
                $canvas->close_object();
            }
        }
        $where = \strtolower((string) self::atr($attrs, 'watermarkpages', 'all'));
        if (!\in_array($where, ['all', 'odd', 'even', 'add', 'next'], true)) {
            $where = 'all';
        }
        $canvas->add_object($oid, $where);
    }

    /**
     * @param mixed $canvas
     * @param array<string,mixed> $attrs
     */
    private static function drawWatermarkOnCanvas(\Dompdf\Dompdf $dompdf, $canvas, array $attrs, ?string $text, ?string $img): void
    {
        $w = $canvas->get_width();
        $h = $canvas->get_height();
        $cx = $w / 2;
        $cy = $h / 2;
        $opacity = (float) self::atr($attrs, 'watermarkopacity', 0.2);
        $opacity = \max(0.05, \min(1.0, $opacity));
        if (\method_exists($canvas, 'set_opacity')) {
            $canvas->set_opacity($opacity);
        }

        $angle = self::atr($attrs, 'watermarkangle', self::atr($attrs, 'watermarkrotation'));
        if ($angle === null || $angle === '') {
            $angle = ($text !== null) ? -45 : 0;
        }
        $angle = (float) $angle;
        $rotated = $angle != 0.0 && \method_exists($canvas, 'rotate');

        if ($rotated && \method_exists($canvas, 'save')) {
            $canvas->save();
        }
        try {
            if ($rotated) {
                $canvas->rotate($angle, $cx, $cy);
            }
            if ($img !== null) {
                $iw = (float) self::atr($attrs, 'watermarkwidth', $w * 0.5);
                $ih = (float) self::atr($attrs, 'watermarkheight', $h * 0.25);
                $canvas->image($img, $cx - $iw / 2, $cy - $ih / 2, $iw, $ih);
            } elseif ($text !== null) {
                $fontMetrics = $dompdf->getFontMetrics();
                $size = (float) self::atr($attrs, 'watermarkfontsize', 64);
                $font = $fontMetrics->getFont('Helvetica', 'bold')
                    ?: $fontMetrics->getFont('DejaVu Sans', 'bold')
                    ?: $fontMetrics->getFont('DejaVu Sans');
                $tw = $fontMetrics->getTextWidth($text, $font, $size);
                $th = $fontMetrics->getFontHeight($font, $size);
                $canvas->text($cx - $tw / 2, $cy - $th / 2, $text, $font, $size);
            }
        } finally {
            if ($rotated && \method_exists($canvas, 'restore')) {
                $canvas->restore();
            }
            if (\method_exists($canvas, 'set_opacity')) {
                $canvas->set_opacity(1.0);
            }
        }
    }

    /**
     * Behind-content watermark via fixed CSS (works across Dompdf pages).
     * @param array<string,mixed> $attrs
     */
    private static function injectWatermarkMarkup(string $html, array $attrs): string
    {
        [$text, $img] = self::watermarkSources($attrs);
        if ($text === null && $img === null) {
            return $html;
        }
        $layer = \strtolower((string) self::atr($attrs, 'watermarklayer', 'front'));
        $behind = \in_array($layer, ['behind', 'back', 'under'], true);
        // Front uses canvas object; still inject CSS when explicitly requested mode=css|both
        $mode = \strtolower((string) self::atr($attrs, 'watermarkmode', $behind ? 'css' : 'canvas'));
        if (!$behind && $mode !== 'css' && $mode !== 'both') {
            return $html;
        }

        $opacity = \max(0.05, \min(1.0, (float) self::atr($attrs, 'watermarkopacity', 0.2)));
        $angle = self::atr($attrs, 'watermarkangle', self::atr($attrs, 'watermarkrotation'));
        if ($angle === null || $angle === '') {
            $angle = ($text !== null) ? -45 : 0;
        }
        $angle = (float) $angle;
        $z = $behind ? '-1' : '9999';
        $size = (float) self::atr($attrs, 'watermarkfontsize', 64);
        $color = (string) self::atr($attrs, 'watermarkcolor', '#888888');

        $inner = '';
        if ($img !== null) {
            $iw = self::atr($attrs, 'watermarkwidth', '50%');
            $ih = self::atr($attrs, 'watermarkheight', 'auto');
            $wCss = \is_numeric($iw) ? $iw . 'pt' : (string) $iw;
            $hCss = \is_numeric($ih) ? $ih . 'pt' : (string) $ih;
            $src = \htmlspecialchars($img, ENT_QUOTES, 'UTF-8');
            $inner = '<img src="' . $src . '" alt="" style="width:' . $wCss . ';height:' . $hCss . ';max-width:90%;" />';
        } else {
            $inner = \htmlspecialchars((string) $text, ENT_QUOTES, 'UTF-8');
        }

        $css = '.cf-watermark{position:fixed;left:0;top:0;width:100%;height:100%;'
            . 'display:flex;align-items:center;justify-content:center;'
            . 'z-index:' . $z . ';opacity:' . $opacity . ';'
            . 'pointer-events:none;overflow:hidden;}'
            . '.cf-watermark-inner{font-family:Helvetica,DejaVu Sans,sans-serif;'
            . 'font-weight:bold;font-size:' . $size . 'pt;color:' . $color . ';'
            . 'transform:rotate(' . $angle . 'deg);white-space:nowrap;}'
            . ($behind ? 'body{position:relative;z-index:0;}' : '');

        $markup = '<div class="cf-watermark" aria-hidden="true"><div class="cf-watermark-inner">'
            . $inner . '</div></div>';
        $styleTag = '<style type="text/css">' . $css . '</style>';

        if (\preg_match('/<body[^>]*>/i', $html)) {
            $html = \preg_replace('/(<body[^>]*>)/i', '$1' . $markup, $html, 1) ?? ($markup . $html);
        } else {
            $html .= $markup;
        }
        if (\preg_match('/<head[^>]*>/i', $html)) {
            $html = \preg_replace('/(<head[^>]*>)/i', '$1' . $styleTag, $html, 1) ?? ($styleTag . $html);
        } else {
            $html = $styleTag . $html;
        }
        return $html;
    }

    /** @param array<string,mixed> $attrs @return array{0:?string,1:?string} text, imagePath */
    private static function watermarkSources(array $attrs): array
    {
        $text = self::atr($attrs, 'watermark', self::atr($attrs, 'stamp', self::atr($attrs, 'watermarktext')));
        $img = self::atr($attrs, 'watermarkimage', self::atr($attrs, 'stampimage'));
        $textOut = ($text !== null && $text !== '') ? (string) $text : null;
        $imgOut = null;
        if ($img !== null && $img !== '' && \is_file((string) $img)) {
            $imgOut = (string) $img;
        }
        return [$textOut, $imgOut];
    }

    /** Inject @page margins / background CSS; wrap fragment HTML. @param array<string,mixed> $attrs */
    private static function injectPageCss(string $html, array $attrs): string
    {
        $unit = \strtolower((string) self::atr($attrs, 'unit', 'in'));
        if (!\in_array($unit, ['in', 'cm', 'mm', 'pt', 'px'], true)) {
            $unit = 'in';
        }
        $mt = self::atr($attrs, 'margintop', self::atr($attrs, 'margin', 0.5));
        $mr = self::atr($attrs, 'marginright', self::atr($attrs, 'margin', 0.5));
        $mb = self::atr($attrs, 'marginbottom', self::atr($attrs, 'margin', 0.5));
        $ml = self::atr($attrs, 'marginleft', self::atr($attrs, 'margin', 0.5));
        $bg = self::truthy(self::atr($attrs, 'backgroundvisible', true), true) ? '' : 'background: transparent !important;';
        $scale = self::atr($attrs, 'scale');
        $zoom = ($scale !== null && $scale !== '' && \is_numeric($scale))
            ? 'body { zoom: ' . ((float) $scale / 100.0) . '; }'
            : '';

        $css = '@page { margin: '
            . (float) $mt . $unit . ' '
            . (float) $mr . $unit . ' '
            . (float) $mb . $unit . ' '
            . (float) $ml . $unit . '; }'
            . $zoom
            . ($bg !== '' ? ' html, body { ' . $bg . ' }' : '');

        $styleTag = '<style type="text/css">' . $css . '</style>';

        if (!\preg_match('/<html[\s>]/i', $html)) {
            return '<!DOCTYPE html><html><head><meta charset="UTF-8">'
                . $styleTag . '</head><body>' . $html . '</body></html>';
        }
        if (\preg_match('/<head[^>]*>/i', $html)) {
            return \preg_replace('/(<head[^>]*>)/i', '$1' . $styleTag, $html, 1) ?? ($styleTag . $html);
        }
        return \preg_replace('/(<html[^>]*>)/i', '$1<head>' . $styleTag . '</head>', $html, 1)
            ?? ($styleTag . $html);
    }

    private static function countPdfPages(string $bin): int
    {
        if (\preg_match_all('/\\/Type\\s*\\/Page[^s]/', $bin, $m)) {
            return \count($m[0]);
        }
        return 1;
    }

    private static function findGhostscript(): ?string
    {
        foreach (['gs', 'gswin64c', 'gswin32c'] as $bin) {
            $out = [];
            $code = 0;
            \exec('command -v ' . \escapeshellarg($bin) . ' 2>/dev/null', $out, $code);
            if ($code === 0 && !empty($out[0])) {
                return $out[0];
            }
        }
        return null;
    }

    /** @param array<string,mixed> $attrs @return string|array */
    private static function paper(array $attrs)
    {
        $p = self::atr($attrs, 'pagetype', self::atr($attrs, 'paper', self::atr($attrs, 'pagesize', 'a4')));
        $p = \strtolower(\trim((string) $p));
        // Custom width/height in points when pagewidth+pageheight set
        $w = self::atr($attrs, 'pagewidth', self::atr($attrs, 'width'));
        $h = self::atr($attrs, 'pageheight', self::atr($attrs, 'height'));
        if ($w !== null && $h !== null && \is_numeric($w) && \is_numeric($h)) {
            $unit = \strtolower((string) self::atr($attrs, 'unit', 'in'));
            $toPt = match ($unit) {
                'cm' => 28.3465,
                'mm' => 2.83465,
                'pt' => 1.0,
                'px' => 0.75,
                default => 72.0, // in
            };
            return [(float) $w * $toPt, (float) $h * $toPt];
        }
        $map = [
            'letter' => 'letter',
            'legal' => 'legal',
            'a3' => 'a3',
            'a4' => 'a4',
            'a5' => 'a5',
            'b4' => 'b4',
            'b5' => 'b5',
            'tabloid' => 'tabloid',
            'executive' => 'executive',
        ];
        return $map[$p] ?? 'a4';
    }
}
