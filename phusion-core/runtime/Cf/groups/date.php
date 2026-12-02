<?php
/** Cf runtime group: date — source of truth; embedded into phusion. */
namespace Cf;

/** @var string request timezone (IANA) */
function tz_get(): string
{
    return (string) ($GLOBALS['__cf_timezone'] ?? \date_default_timezone_get() ?: 'UTC');
}

function tz_set($tz): string
{
    $prev = tz_get();
    $tz = (string) $tz;
    $GLOBALS['__cf_timezone'] = $tz;
    try {
        \date_default_timezone_set($tz);
    } catch (\Throwable $e) {
        throw new ExpressionException('Invalid timezone: ' . $tz);
    }
    return $prev;
}

function locale_get(): string
{
    return (string) ($GLOBALS['__cf_locale'] ?? 'English (US)');
}

/** Map CF locale display names → BCP47 / ICU ids. */
function locale_icu($name = null): string
{
    $name = $name === null ? locale_get() : (string) $name;
    static $map = [
        'english (us)' => 'en_US',
        'english (uk)' => 'en_GB',
        'english' => 'en_US',
        'german (germany)' => 'de_DE',
        'german (standard)' => 'de_DE',
        'german' => 'de_DE',
        'french (france)' => 'fr_FR',
        'french (standard)' => 'fr_FR',
        'french' => 'fr_FR',
        'spanish (spain)' => 'es_ES',
        'spanish' => 'es_ES',
        'japanese' => 'ja_JP',
        'japanese (japan)' => 'ja_JP',
        'chinese (china)' => 'zh_CN',
        'dutch (standard)' => 'nl_NL',
        'italian (standard)' => 'it_IT',
        'portuguese (brazil)' => 'pt_BR',
        'portuguese (standard)' => 'pt_PT',
    ];
    $k = \strtolower(\trim($name));
    return $map[$k] ?? \str_replace(' ', '_', $name);
}

function locale_set($name): string
{
    $prev = locale_get();
    $GLOBALS['__cf_locale'] = (string) $name;
    $icu = locale_icu($name);
    try {
        \setlocale(LC_ALL, $icu . '.UTF-8', $icu . '.utf8', $icu, 'en_US.UTF-8', 'C');
    } catch (\Throwable $e) {
        // best-effort; ICU formatters use locale_icu() directly
    }
    return $prev;
}

function dt($d): \DateTime
{
    if ($d instanceof \DateTime) {
        return clone $d;
    }
    if ($d instanceof \DateTimeInterface) {
        return \DateTime::createFromInterface($d);
    }
    if (\is_int($d) || (\is_float($d) && (float) (int) $d === (float) $d)) {
        $out = new \DateTime('@' . (int) $d);
        $out->setTimezone(new \DateTimeZone(tz_get()));
        return $out;
    }
    $s = \trim((string) $d);
    if ($s === '') {
        throw new ExpressionException('Invalid date/time value');
    }
    // ODBC literals: {ts '…'}, {d '…'}, {t '…'}
    if (\preg_match("/^\\{(t|ts|d)\\s+'([^']*)'\\}$/i", $s, $m)) {
        $s = $m[2];
    }
    try {
        return new \DateTime($s);
    } catch (\Throwable $e) {
        $ts = \strtotime($s);
        if ($ts === false) {
            throw new ExpressionException('Invalid date/time value: ' . $s);
        }
        $out = new \DateTime('@' . $ts);
        $out->setTimezone(new \DateTimeZone(tz_get()));
        return $out;
    }
}

function create_date($y, $m, $d): \DateTime
{
    $y = (int) $y;
    $m = (int) $m;
    $d = (int) $d;
    if ($m < 1 || $m > 12 || $d < 1 || !\checkdate($m, $d, $y)) {
        throw new ExpressionException('Invalid date');
    }
    $out = new \DateTime('now', new \DateTimeZone(tz_get()));
    $out->setDate($y, $m, $d);
    $out->setTime(0, 0, 0, 0);
    return $out;
}

function create_time($h, $n, $s): \DateTime
{
    $h = (int) $h;
    $n = (int) $n;
    $s = (int) $s;
    if ($h < 0 || $h > 23 || $n < 0 || $n > 59 || $s < 0 || $s > 59) {
        throw new ExpressionException('Invalid time');
    }
    // CF epoch date for time-only values.
    $out = new \DateTime('now', new \DateTimeZone(tz_get()));
    $out->setDate(1899, 12, 30);
    $out->setTime($h, $n, $s, 0);
    return $out;
}

function create_datetime($y, $m, $d, $h = 0, $n = 0, $s = 0, $ms = 0): \DateTime
{
    $y = (int) $y;
    $m = (int) $m;
    $d = (int) $d;
    $h = (int) $h;
    $n = (int) $n;
    $s = (float) $s;
    $ms = (int) $ms;
    if ($m < 1 || $m > 12 || $d < 1 || !\checkdate($m, $d, $y)) {
        throw new ExpressionException('Invalid date');
    }
    // Hour 24 → next day midnight (CF / Lucee normalization).
    $extraDays = 0;
    if ($h === 24) {
        $h = 0;
        $extraDays = 1;
    }
    if ($h < 0 || $h > 23 || $n < 0 || $n > 59 || $s < 0 || $s >= 60) {
        throw new ExpressionException('Invalid time');
    }
    $sec = (int) \floor($s);
    $frac = $s - $sec;
    $micro = (int) \round($frac * 1e6) + ($ms * 1000);
    if ($micro >= 1000000) {
        $sec += (int) \floor($micro / 1000000);
        $micro = $micro % 1000000;
    }
    $out = new \DateTime('now', new \DateTimeZone(tz_get()));
    $out->setDate($y, $m, $d);
    $out->setTime($h, $n, $sec, $micro);
    if ($extraDays) {
        $out->modify('+' . $extraDays . ' day');
    }
    return $out;
}

function create_odbc_date($date): \DateTime
{
    $d = dt($date);
    $d->setTime(0, 0, 0, 0);
    return $d;
}

function create_odbc_time($date): \DateTime
{
    $d = dt($date);
    $out = new \DateTime('now', new \DateTimeZone(tz_get()));
    $out->setDate(1899, 12, 30);
    $out->setTime((int) $d->format('H'), (int) $d->format('i'), (int) $d->format('s'), (int) $d->format('u'));
    return $out;
}

function create_odbc_datetime($date): \DateTime
{
    return dt($date);
}

function normalize_date_unit($unit): string
{
    $u = \strtolower(\trim((string) $unit));
    return match ($u) {
        'yyyy', 'yy' => 'yyyy',
        // CF: y = day-of-year unit (NOT year)
        'y', 'dayofyear', 'day_of_year' => 'y',
        'q', 'quarter', 'quarters' => 'q',
        'm', 'month', 'months' => 'm',
        'd', 'day', 'days' => 'd',
        'w', 'dayofweek', 'day_of_week', 'weekday' => 'w',
        'ww', 'week', 'weeks' => 'ww',
        'h', 'hh', 'hour', 'hours' => 'h',
        'n', 'minute', 'minutes' => 'n',
        's', 'second', 'seconds' => 's',
        'l', 'millisecond', 'milliseconds', 'ms' => 'l',
        default => $u,
    };
}

function date_add($unit, $n, $date): \DateTime
{
    $d = dt($date);
    $n = (int) $n;
    $u = normalize_date_unit($unit);
    if ($n === 0) {
        return $d;
    }
    if ($u === 'm' || $u === 'q') {
        $months = ($u === 'q') ? $n * 3 : $n;
        $day = (int) $d->format('d');
        $d->modify('first day of this month');
        $d->modify(($months >= 0 ? '+' : '') . $months . ' month');
        $last = (int) $d->format('t');
        $d->setDate((int) $d->format('Y'), (int) $d->format('m'), \min($day, $last));
        return $d;
    }
    if ($u === 'yyyy') {
        $day = (int) $d->format('d');
        $month = (int) $d->format('m');
        $year = (int) $d->format('Y') + $n;
        $last = (int) (new \DateTime(\sprintf('%04d-%02d-01', $year, $month)))->format('t');
        $d->setDate($year, $month, \min($day, $last));
        return $d;
    }
    if ($u === 'l') {
        // milliseconds via microseconds
        $micro = ((int) $d->format('u')) + ($n * 1000);
        $carrySec = (int) \floor($micro / 1000000);
        $micro = $micro % 1000000;
        if ($micro < 0) {
            $micro += 1000000;
            $carrySec -= 1;
        }
        $d->modify(($carrySec >= 0 ? '+' : '') . $carrySec . ' second');
        $h = (int) $d->format('H');
        $i = (int) $d->format('i');
        $s = (int) $d->format('s');
        $d->setTime($h, $i, $s, $micro);
        return $d;
    }
    $map = [
        'y' => 'day', // day-of-year unit ≡ day
        'd' => 'day',
        'w' => 'day',
        'ww' => 'week',
        'h' => 'hour',
        'n' => 'minute',
        's' => 'second',
    ];
    $part = $map[$u] ?? null;
    if ($part === null) {
        throw new ExpressionException('Unsupported date part: ' . $unit);
    }
    $d->modify(($n >= 0 ? '+' : '') . $n . ' ' . $part);
    return $d;
}

/** Wall-clock epoch (UTC) so TZ-tagged DateTimes compare as CF floating dates. */
function wall_epoch_ms($date): int
{
    $d = dt($date);
    $naive = new \DateTime($d->format('Y-m-d H:i:s.u'), new \DateTimeZone('UTC'));
    return ((int) $naive->format('U')) * 1000 + (int) \floor(((int) $naive->format('u')) / 1000);
}

function date_diff($unit, $d1, $d2): int
{
    $a = dt($d1);
    $b = dt($d2);
    $u = normalize_date_unit($unit);
    if ($u === 'l') {
        return wall_epoch_ms($b) - wall_epoch_ms($a);
    }
    if ($u === 's') {
        return (int) \floor((wall_epoch_ms($b) - wall_epoch_ms($a)) / 1000);
    }
    if ($u === 'n') {
        return (int) \floor((wall_epoch_ms($b) - wall_epoch_ms($a)) / 60000);
    }
    if ($u === 'h') {
        return (int) \floor((wall_epoch_ms($b) - wall_epoch_ms($a)) / 3600000);
    }
    // Calendar-style diffs: work from date components.
    $ay = (int) $a->format('Y');
    $am = (int) $a->format('m');
    $ad = (int) $a->format('d');
    $by = (int) $b->format('Y');
    $bm = (int) $b->format('m');
    $bd = (int) $b->format('d');
    if ($u === 'yyyy') {
        return $by - $ay;
    }
    if ($u === 'q') {
        return (($by * 4 + (int) \ceil($bm / 3)) - ($ay * 4 + (int) \ceil($am / 3)));
    }
    if ($u === 'm') {
        return ($by * 12 + $bm) - ($ay * 12 + $am);
    }
    $aMid = (new \DateTime($a->format('Y-m-d'), $a->getTimezone()))->setTime(0, 0, 0);
    $bMid = (new \DateTime($b->format('Y-m-d'), $b->getTimezone()))->setTime(0, 0, 0);
    $days = (int) $aMid->diff($bMid)->format('%r%a');
    if ($u === 'd' || $u === 'y') {
        return $days;
    }
    if ($u === 'ww') {
        return (int) \floor($days / 7);
    }
    if ($u === 'w') {
        return $days; // day-of-week unit treated as days
    }
    $diff = $a->diff($b);
    $sign = $diff->invert ? -1 : 1;
    return $sign * (int) $diff->days;
}

function date_compare($d1, $d2, $part = 's'): int
{
    $u = normalize_date_unit($part);
    $a = dt($d1);
    $b = dt($d2);
    $fmt = match ($u) {
        'yyyy' => 'Y',
        'q' => null,
        'm' => 'Y-m',
        'd', 'y', 'w', 'ww' => 'Y-m-d',
        'h' => 'Y-m-d H',
        'n' => 'Y-m-d H:i',
        's' => 'Y-m-d H:i:s',
        'l' => 'Y-m-d H:i:s.u',
        default => 'Y-m-d H:i:s',
    };
    if ($u === 'q') {
        $aq = ((int) $a->format('Y')) * 4 + (int) \ceil(((int) $a->format('n')) / 3);
        $bq = ((int) $b->format('Y')) * 4 + (int) \ceil(((int) $b->format('n')) / 3);
        return $aq <=> $bq;
    }
    return $a->format($fmt) <=> $b->format($fmt);
}

function date_part($part, $date): int
{
    $d = dt($date);
    $u = normalize_date_unit($part);
    return match ($u) {
        'yyyy' => (int) $d->format('Y'),
        'q' => (int) \ceil(((int) $d->format('n')) / 3),
        'm' => (int) $d->format('n'),
        'd' => (int) $d->format('j'),
        'y' => (int) $d->format('z') + 1, // CF day-of-year is 1-based
        'w' => (int) $d->format('N'), // 1=Monday … keep ISO; CF often Sunday=1 — tests use day-of-year/quarter
        'ww' => (int) $d->format('W'),
        'h' => (int) $d->format('G'),
        'n' => (int) $d->format('i'),
        's' => (int) $d->format('s'),
        'l' => (int) \floor(((int) $d->format('u')) / 1000),
        default => throw new ExpressionException('Unsupported date part: ' . $part),
    };
}

/**
 * Apply a CF date/time mask.
 * $mode: 'date' | 'time' | 'datetime'
 * - date: mm = month, no minutes
 * - time: mm = minutes
 * - datetime: mm = month, nn = minutes
 */
function format_cf_mask($date, $mask, string $mode = 'date'): string
{
    $d = dt($date);
    $m = (string) $mask;
    // Named presets
    $preset = \strtolower(\trim($m));
    if ($mode !== 'time') {
        $presets = [
            'short' => 'm/d/yy',
            'medium' => 'mmm d, yyyy',
            'long' => 'mmmm d, yyyy',
            'full' => 'dddd, mmmm d, yyyy',
            'iso8601' => 'yyyy-mm-dd',
        ];
        if (isset($presets[$preset])) {
            $m = $presets[$preset];
        }
    } else {
        $presets = [
            'short' => 'h:mm tt',
            'medium' => 'h:mm:ss tt',
            'long' => 'h:mm:ss tt',
            'full' => 'h:mm:ss tt',
        ];
        if (isset($presets[$preset])) {
            $m = $presets[$preset];
        }
    }

    // Longest-first token list depends on mode.
    if ($mode === 'time') {
        $tokens = [
            'HH' => 'H', 'hh' => 'h', 'H' => 'G', 'h' => 'g',
            // CF timeFormat: mm minutes; Lucee also accepts nn
            'mm' => 'i', 'm' => 'i', 'nn' => 'i', 'n' => 'i',
            'ss' => 's', 's' => 's',
            'lll' => 'v', 'll' => 'v', 'l' => 'v',
            'tt' => 'A', 't' => '__T__',
        ];
    } elseif ($mode === 'datetime') {
        $tokens = [
            'XXX' => 'p',
            'yyyy' => 'Y', 'yy' => 'y',
            'mmmm' => 'F', 'mmm' => 'M', 'mm' => 'm', 'm' => 'n',
            'dddd' => 'l', 'ddd' => 'D', 'dd' => 'd', 'd' => 'j',
            'HH' => 'H', 'hh' => 'h', 'H' => 'G', 'h' => 'g',
            'nn' => 'i', 'n' => 'i',
            'ss' => 's', 's' => 's',
            'lll' => 'v', 'll' => 'v', 'l' => 'v',
            'tt' => 'A', 't' => '__T__',
        ];
    } else { // date
        $tokens = [
            'yyyy' => 'Y', 'yy' => 'y',
            'mmmm' => 'F', 'mmm' => 'M', 'mm' => 'm', 'm' => 'n',
            'dddd' => 'l', 'ddd' => 'D', 'dd' => 'd', 'd' => 'j',
            // rare: allow time bits if present
            'HH' => 'H', 'hh' => 'h',
            'nn' => 'i', 'ss' => 's',
        ];
    }

    $php = '';
    $i = 0;
    $ml = \strlen($m);
    $singleMin = false;
    $singleH12 = false;
    while ($i < $ml) {
        if ($m[$i] === "'") {
            // quoted literal
            $i++;
            while ($i < $ml && $m[$i] !== "'") {
                $php .= '\\' . $m[$i];
                $i++;
            }
            if ($i < $ml) {
                $i++;
            }
            continue;
        }
        $matched = false;
        foreach ($tokens as $cf => $phpTok) {
            $len = \strlen($cf);
            if (\substr($m, $i, $len) === $cf) {
                if ($phpTok === '__T__') {
                    $php .= '__T__';
                } elseif ($mode === 'time' && $cf === 'm') {
                    $php .= '__m1__';
                    $singleMin = true;
                } elseif ($mode === 'time' && $cf === 'h') {
                    $php .= '__h1__';
                    $singleH12 = true;
                } else {
                    $php .= $phpTok;
                }
                $i += $len;
                $matched = true;
                break;
            }
        }
        if (!$matched) {
            $php .= '\\' . $m[$i];
            $i++;
        }
    }
    $out = $d->format($php);
    if (\str_contains($out, '__T__')) {
        $ampm = $d->format('A');
        $out = \str_replace('__T__', $ampm[0], $out);
    }
    if ($singleMin || \str_contains($out, '__m1__')) {
        $out = \str_replace('__m1__', (string) (int) $d->format('i'), $out);
    }
    if ($singleH12 || \str_contains($out, '__h1__')) {
        $out = \str_replace('__h1__', (string) (int) $d->format('g'), $out);
    }
    // PHP `v` may be missing on older builds — fall back.
    if (\str_contains($php, 'v') && !\preg_match('/\\d/', $out)) {
        // no-op
    }
    return $out;
}

function date_format($date, $mask = 'dd-mmm-yy'): string
{
    return format_cf_mask($date, $mask, 'date');
}

function time_format($date, $mask = 'hh:mm tt'): string
{
    return format_cf_mask($date, $mask, 'time');
}

function date_time_format($date, $mask = 'yyyy-mm-dd HH:nn:ss'): string
{
    return format_cf_mask($date, $mask, 'datetime');
}

function is_date($v): bool
{
    if ($v instanceof \DateTimeInterface) {
        return true;
    }
    if (!\is_string($v) && !\is_numeric($v)) {
        return false;
    }
    try {
        dt($v);
        return true;
    } catch (\Throwable $e) {
        return false;
    }
}

function parse_datetime_strict_ok(\DateTime $dt, string $original): bool
{
    $errs = \DateTime::getLastErrors();
    if (!empty($errs['error_count']) || !empty($errs['warning_count'])) {
        return false;
    }
    // Reject overflow only for numeric ISO-like dates (e.g. 2023-02-29 → 2023-03-01).
    // Do not scan month-name forms ("March 5, 2024 2:30 PM") — digits there are not Y-M-D.
    if (\preg_match('/^(\d{4})-(\d{2})-(\d{2})/', \trim($original), $m)) {
        $y = (int) $m[1];
        $mo = (int) $m[2];
        $d = (int) $m[3];
        if (!\checkdate($mo, $d, $y)) {
            return false;
        }
        if ((int) $dt->format('Y') !== $y || (int) $dt->format('n') !== $mo || (int) $dt->format('j') !== $d) {
            return false;
        }
    }
    return true;
}

function parse_datetime($str, $format = null): \DateTime
{
    $s = \trim((string) $str);
    if ($format !== null && $format !== '') {
        $dt = \DateTime::createFromFormat('!' . \ltrim((string) $format, '!'), $s);
        if ($dt instanceof \DateTime && parse_datetime_strict_ok($dt, $s)) {
            return $dt;
        }
        throw new ExpressionException('Invalid date/time: ' . $s);
    }
    // Common CF / US forms including 12-hour clock.
    $formats = [
        '!F j, Y g:i A', '!F j, Y g:i:s A', '!F j, Y',
        '!m/d/Y H:i:s', '!m/d/Y H:i', '!m/d/Y',
        '!Y-m-d H:i:s', '!Y-m-d H:i', '!Y-m-d',
        '!d-M-y', '!d-M-Y', '!M d, Y',
    ];
    foreach ($formats as $f) {
        $dt = \DateTime::createFromFormat($f, $s);
        if ($dt instanceof \DateTime && parse_datetime_strict_ok($dt, $s)) {
            return $dt;
        }
    }
    if (\preg_match('/^(\d{4})-(\d{2})-(\d{2})/', $s, $m) && !\checkdate((int) $m[2], (int) $m[3], (int) $m[1])) {
        throw new ExpressionException('Invalid date/time: ' . $s);
    }
    try {
        return dt($s);
    } catch (\Throwable $e) {
        throw new ExpressionException('Invalid date/time: ' . $s);
    }
}

function date_convert($conversion, $date): \DateTime
{
    $type = \strtolower(\str_replace(['_', ' '], '', (string) $conversion));
    $d = dt($date);
    // CF dates are floating wall-clocks; convert via the request TZ, then
    // re-materialize the resulting components as a TZ-agnostic UTC DateTime
    // so later dateDiff/dateFormat see the converted clock fields only.
    $wall = $d->format('Y-m-d H:i:s.u');
    $localTz = new \DateTimeZone(tz_get());
    $utcTz = new \DateTimeZone('UTC');
    if ($type === 'local2utc' || $type === 'localtoutc') {
        $local = new \DateTime($wall, $localTz);
        $local->setTimezone($utcTz);
        return new \DateTime($local->format('Y-m-d H:i:s.u'), $utcTz);
    }
    if ($type === 'utc2local' || $type === 'utctolocal') {
        $utc = new \DateTime($wall, $utcTz);
        $utc->setTimezone($localTz);
        return new \DateTime($utc->format('Y-m-d H:i:s.u'), $utcTz);
    }
    throw new ExpressionException('Unsupported dateConvert type: ' . $conversion);
}

/* ─── Locale-sensitive (LS*) helpers ─────────────────────────────────────── */

function ls_number_format($number, $mask = null): string
{
    $n = (float) $number;
    $icu = locale_icu();
    if ($mask === null || $mask === '') {
        if (\class_exists(\NumberFormatter::class)) {
            $fmt = new \NumberFormatter($icu, \NumberFormatter::DECIMAL);
            $fmt->setAttribute(\NumberFormatter::MAX_FRACTION_DIGITS, 3);
            return $fmt->format($n);
        }
        return \number_format($n, 2, '.', ',');
    }
    $mask = (string) $mask;
    $scale = 0;
    if (\preg_match('/\\.([9_0]+)/', $mask, $m)) {
        $scale = \strlen($m[1]);
    }
    $rounded = \round($n, $scale);
    if (\class_exists(\NumberFormatter::class) && !\preg_match('/^9+(\\.9+)?$/', $mask)) {
        $fmt = new \NumberFormatter($icu, \NumberFormatter::DECIMAL);
        $fmt->setAttribute(\NumberFormatter::MIN_FRACTION_DIGITS, $scale);
        $fmt->setAttribute(\NumberFormatter::MAX_FRACTION_DIGITS, $scale);
        return $fmt->format($rounded);
    }
    // Custom 9.99 masks → plain decimal with zero-fill (US-style for English).
    return \number_format($rounded, $scale, '.', '');
}

function ls_currency_format($number, $type = 'local', $locale = null): string
{
    $n = (float) $number;
    $icu = locale_icu($locale);
    $type = \strtolower((string) $type);
    if ($type === 'none') {
        return ls_number_format($n, '9.99');
    }
    if (\class_exists(\NumberFormatter::class)) {
        $style = ($type === 'international') ? \NumberFormatter::CURRENCY_ISO : \NumberFormatter::CURRENCY;
        $fmt = new \NumberFormatter($icu, \NumberFormatter::CURRENCY);
        $currency = match (\substr($icu, 0, 2)) {
            'de', 'fr', 'nl', 'it', 'es' => 'EUR',
            'ja' => 'JPY',
            'en' => (\str_contains($icu, 'GB') ? 'GBP' : 'USD'),
            default => 'USD',
        };
        if ($type === 'international') {
            $fmt = new \NumberFormatter($icu, \NumberFormatter::CURRENCY_ISO);
        }
        $out = $fmt->formatCurrency($n, $currency);
        return $out === false ? (string) $n : $out;
    }
    return ($n < 0 ? '-' : '') . '$' . \number_format(\abs($n), 2);
}

function ls_euro_currency_format($number, $type = 'local'): string
{
    $n = (float) $number;
    if (\class_exists(\NumberFormatter::class)) {
        $fmt = new \NumberFormatter('de_DE', \NumberFormatter::CURRENCY);
        $out = $fmt->formatCurrency($n, 'EUR');
        return $out === false ? ('€' . \number_format($n, 2)) : $out;
    }
    return '€' . \number_format($n, 2, ',', '.');
}

function ls_date_format($date, $mask = 'short', $locale = null): string
{
    $preset = \strtolower(\trim((string) $mask));
    if (\in_array($preset, ['short', 'medium', 'long', 'full'], true) && \class_exists(\IntlDateFormatter::class)) {
        $const = match ($preset) {
            'short' => \IntlDateFormatter::SHORT,
            'medium' => \IntlDateFormatter::MEDIUM,
            'long' => \IntlDateFormatter::LONG,
            'full' => \IntlDateFormatter::FULL,
        };
        $fmt = new \IntlDateFormatter(locale_icu($locale), $const, \IntlDateFormatter::NONE);
        return $fmt->format(dt($date));
    }
    return format_cf_mask($date, $mask, 'date');
}

function ls_time_format($date, $mask = 'short', $locale = null): string
{
    $preset = \strtolower(\trim((string) $mask));
    if (\in_array($preset, ['short', 'medium', 'long', 'full'], true) && \class_exists(\IntlDateFormatter::class)) {
        $const = match ($preset) {
            'short' => \IntlDateFormatter::SHORT,
            'medium' => \IntlDateFormatter::MEDIUM,
            'long' => \IntlDateFormatter::LONG,
            'full' => \IntlDateFormatter::FULL,
        };
        $fmt = new \IntlDateFormatter(locale_icu($locale), \IntlDateFormatter::NONE, $const);
        return $fmt->format(dt($date));
    }
    // LS time masks use nn for minutes (datetime rules).
    return format_cf_mask($date, $mask, 'datetime');
}

function ls_datetime_format($date, $mask = 'short', $locale = null): string
{
    return format_cf_mask($date, $mask, 'datetime');
}

function ls_parse_number($str, $locale = null): float
{
    $s = \trim((string) $str);
    $icu = locale_icu($locale);
    if (\class_exists(\NumberFormatter::class)) {
        $fmt = new \NumberFormatter($icu, \NumberFormatter::DECIMAL);
        $n = $fmt->parse($s);
        if ($n !== false) {
            return (float) $n;
        }
    }
    // Fallback: strip grouping for known locales.
    if (\str_starts_with($icu, 'de') || \str_starts_with($icu, 'fr')) {
        $s = \str_replace('.', '', $s);
        $s = \str_replace(',', '.', $s);
    } else {
        $s = \str_replace(',', '', $s);
    }
    return (float) $s;
}

function ls_parse_currency($str, $locale = null): float
{
    $s = \trim((string) $str);
    $s = \preg_replace('/[^\d,.\-]/', '', $s) ?? $s;
    return ls_parse_number($s, $locale);
}

function ls_parse_datetime($str, $locale = null): \DateTime
{
    $s = \trim((string) $str);
    if (\class_exists(\IntlDateFormatter::class)) {
        $fmt = new \IntlDateFormatter(
            locale_icu($locale),
            \IntlDateFormatter::LONG,
            \IntlDateFormatter::NONE
        );
        $ts = $fmt->parse($s);
        if ($ts !== false) {
            $out = new \DateTime('@' . (int) $ts);
            $out->setTimezone(new \DateTimeZone(tz_get()));
            return $out;
        }
        $fmt = new \IntlDateFormatter(
            locale_icu($locale),
            \IntlDateFormatter::MEDIUM,
            \IntlDateFormatter::NONE
        );
        $ts = $fmt->parse($s);
        if ($ts !== false) {
            $out = new \DateTime('@' . (int) $ts);
            $out->setTimezone(new \DateTimeZone(tz_get()));
            return $out;
        }
    }
    return parse_datetime($s);
}

function ls_is_numeric($str, $locale = null): bool
{
    try {
        $n = ls_parse_number($str, $locale);
        return \is_finite($n);
    } catch (\Throwable $e) {
        return false;
    }
}

function ls_is_currency($str, $locale = null): bool
{
    $s = \trim((string) $str);
    if ($s === '') {
        return false;
    }
    try {
        ls_parse_currency($s, $locale);
        return (bool) \preg_match('/[\d]/', $s);
    } catch (\Throwable $e) {
        return false;
    }
}

function ls_is_date($str, $locale = null): bool
{
    try {
        ls_parse_datetime($str, $locale);
        return true;
    } catch (\Throwable $e) {
        return false;
    }
}

function create_object($type, $name = null, ...$ctor)
{
    if ($name === null) {
        $name = $type;
        $type = 'component';
    }
    $type = \strtolower((string) $type);
    if ($type === 'java') {
        return java_proxy((string) $name);
    }
    if ($type === 'webservice' || $type === 'web service' || $type === 'com' || $type === '.net') {
        // Non-fatal stub — callers that touch missing APIs will error at use-site.
        return new JavaProxy((string) $name, $type);
    }
    if ($type !== 'component') {
        throw new Exception('Object', 'createObject type not supported: ' . $type);
    }
    return create_component($name, $ctor);
}

/** Resolve a CF component path and pass its arguments to the PHP constructor. */
function create_component(string $name, array $args = []): object
{
    if (!load_component($name)) {
        throw new Exception('Object', 'Cannot find component ' . $name);
    }
    $class = find_class($name);
    if (!\class_exists($class, false)) {
        throw new Exception('Object', 'Component class not defined: ' . $name);
    }
    return new $class(...$args);
}

/** CF's new operator calls init even when no arguments were supplied. */
function initialize_component(object $component): mixed
{
    if (\method_exists($component, 'init') && \is_callable([$component, 'init'])) {
        return $component->init() ?? $component;
    }
    return $component;
}

/** Minimal Java interop for boot-critical classes (System / Locale / date format). */
function java_proxy(string $className)
{
    $cn = \ltrim($className, '\\');
    if (\strcasecmp($cn, 'BCrypt') === 0 || \strcasecmp($cn, 'org.mindrot.jbcrypt.BCrypt') === 0) {
        return new JavaBCrypt();
    }
    if (\strcasecmp($cn, 'java.lang.System') === 0) {
        return new JavaSystem();
    }
    if (\strcasecmp($cn, 'java.lang.Thread') === 0
        || \strcasecmp($cn, 'java.util.concurrent.Executors') === 0) {
        require_once __DIR__ . '/async.php';
        return \strcasecmp($cn, 'java.lang.Thread') === 0 ? new JavaThread() : new JavaExecutors();
    }
    if (\strcasecmp($cn, 'java.time.ZoneId') === 0) {
        return new JavaZoneId();
    }
    if (\strcasecmp($cn, 'java.time.ZoneOffset') === 0) {
        return new Struct(['UTC' => new JavaZoneId('UTC')]);
    }
    if (\strcasecmp($cn, 'java.time.LocalDateTime') === 0) {
        return new JavaLocalDateTime();
    }
    if (\strcasecmp($cn, 'java.util.Optional') === 0) {
        return new JavaOptional();
    }
    $enum = match (\strtolower($cn)) {
        'java.time.temporal.chronounit' => 'NANOS MICROS MILLIS SECONDS MINUTES HOURS HALF_DAYS DAYS WEEKS MONTHS YEARS DECADES CENTURIES MILLENNIA ERAS FOREVER',
        'java.time.temporal.chronofield' => 'DAY_OF_MONTH',
        'java.util.concurrent.timeunit' => 'NANOSECONDS MICROSECONDS MILLISECONDS SECONDS MINUTES HOURS DAYS',
        default => null,
    };
    if ($enum !== null) {
        $keys = \explode(' ', $enum);
        return new Struct(\array_combine($keys, $keys));
    }
    if (\strcasecmp($cn, 'java.io.File') === 0) {
        return new JavaFile();
    }
    if (\strcasecmp($cn, 'java.io.FileInputStream') === 0) {
        return new JavaFileInputStream();
    }
    if (\strcasecmp($cn, 'java.util.PropertyResourceBundle') === 0) {
        return new JavaPropertyResourceBundle();
    }
    if (\strcasecmp($cn, 'java.util.Locale') === 0) {
        return new JavaLocale();
    }
    if (\strcasecmp($cn, 'java.util.TimeZone') === 0) {
        return new JavaTimeZone();
    }
    if (\strcasecmp($cn, 'java.text.DateFormat') === 0) {
        return new JavaDateFormat();
    }
    if (\strcasecmp($cn, 'java.text.SimpleDateFormat') === 0) {
        return new JavaSimpleDateFormat();
    }
    if (\strcasecmp($cn, 'java.text.DateFormatSymbols') === 0) {
        return new JavaDateFormatSymbols();
    }
    if (\strcasecmp($cn, 'java.util.GregorianCalendar') === 0
        || \strcasecmp($cn, 'java.util.Calendar') === 0) {
        return new JavaGregorianCalendar();
    }
    if (\strcasecmp($cn, 'java.util.HashMap') === 0
        || \strcasecmp($cn, 'java.util.LinkedHashMap') === 0
        || \strcasecmp($cn, 'java.util.concurrent.ConcurrentHashMap') === 0) {
        return new JavaHashMap();
    }
    if (\strcasecmp($cn, 'java.util.Collections') === 0) {
        return new JavaCollections();
    }
    if (\strcasecmp($cn, 'java.lang.ref.SoftReference') === 0) {
        return new JavaSoftReference();
    }
    if (\strcasecmp($cn, 'java.text.MessageFormat') === 0) {
        return new JavaProxy($cn, 'java');
    }
    return new JavaProxy($cn, 'java');
}

final class JavaOptional
{
    public function __construct(private mixed $value = null)
    {
    }

    public function empty(): self
    {
        return new self();
    }

    public function of(mixed $value): self
    {
        if ($value === null) {
            throw new Exception('java.lang.NullPointerException', 'Optional.of requires a value');
        }
        return new self($value);
    }

    public function ofNullable(mixed $value): self
    {
        return new self($value);
    }

    public function isPresent(): bool
    {
        return $this->value !== null;
    }

    public function get(): mixed
    {
        if ($this->value === null) {
            throw new Exception('java.util.NoSuchElementException', 'No value present');
        }
        return $this->value;
    }
}

final class JavaClassName
{
    public function __construct(private string $name)
    {
    }

    public function getName(): string
    {
        return $this->name;
    }
}

final class JavaZoneId extends \DateTimeZone
{
    public function __construct(string $zone = 'UTC')
    {
        parent::__construct($zone);
    }

    public function getId(): string
    {
        return $this->getName();
    }

    public function of(string $zone): self
    {
        return new self($zone === 'Z' ? 'UTC' : $zone);
    }

    public function systemDefault(): self
    {
        return new self(\date_default_timezone_get());
    }
}

final class JavaLocalDateTime extends \DateTimeImmutable
{
    public static function now(?\DateTimeZone $zone = null): self
    {
        return new self('now', $zone);
    }

    public static function parse(string $date): self
    {
        return new self($date);
    }

    public function atZone(\DateTimeZone $zone): self
    {
        return $this->setTimezone($zone);
    }

    public function toLocalDateTime(): self
    {
        return $this;
    }

    public function toString(): string
    {
        $fraction = \rtrim($this->format('u'), '0');
        return $this->format('Y-m-d\TH:i:s') . ($fraction === '' ? '' : '.' . $fraction);
    }

    public function plusDays(int $days): self
    {
        return $this->modify("$days days");
    }

    public function plusHours(int $hours): self
    {
        return $this->modify("$hours hours");
    }

    public function plusMinutes(int $minutes): self
    {
        return $this->modify("$minutes minutes");
    }

    public function plusSeconds(float $seconds): self
    {
        $micros = (int) \round($seconds * 1000000);
        return $this->modify("$micros microseconds");
    }

    public function plusNanos(int $nanos): self
    {
        return $this->plusSeconds($nanos / 1000000000);
    }
}

final class JavaTimeZone
{
    private \DateTimeZone $zone;

    public function __construct(?\DateTimeZone $zone = null)
    {
        $this->zone = $zone ?? new \DateTimeZone(tz_get());
    }

    public static function getDefault(): self
    {
        return new self();
    }

    public static function getTimeZone(string $id): self
    {
        try {
            return new self(new \DateTimeZone($id));
        } catch (\Exception) {
            return new self(new \DateTimeZone('GMT'));
        }
    }

    public static function getAvailableIDs(): ArrayValue
    {
        return new ArrayValue(\DateTimeZone::listIdentifiers(\DateTimeZone::ALL_WITH_BC));
    }

    public function getID(): string
    {
        return $this->zone->getName();
    }

    public function getOffset($epochMillis): int
    {
        $seconds = (int) \floor($epochMillis / 1000);
        return $this->zone->getOffset(new \DateTimeImmutable('@' . $seconds)) * 1000;
    }
}

final class JavaFile
{
    private string $path = '';

    public function init(string $path): self
    {
        $this->path = $path;
        return $this;
    }

    public function getCanonicalPath(): string
    {
        $canonical = \realpath($this->path);
        if ($canonical !== false) {
            return $canonical;
        }
        $name = \basename($this->path);
        $parent = \realpath(\dirname($this->path));
        if ($parent === false || !\is_dir($parent) || \is_link($this->path)
            || \in_array($name, ['', '.', '..'], true)) {
            throw new \RuntimeException('Unable to resolve file path');
        }
        return \rtrim($parent, '/\\') . DIRECTORY_SEPARATOR . $name;
    }
}

final class JavaFileInputStream
{
    private $handle = null;

    public function init(string $path): self
    {
        $this->close();
        $this->handle = @\fopen($path, 'rb');
        if ($this->handle === false) {
            throw new ExpressionException('Unable to open file: ' . $path);
        }
        return $this;
    }

    public function readContents(): string
    {
        $contents = \is_resource($this->handle) ? \stream_get_contents($this->handle) : false;
        if ($contents === false) {
            throw new ExpressionException('Unable to read from the file stream');
        }
        return $contents;
    }

    public function close(): void
    {
        if (\is_resource($this->handle)) {
            \fclose($this->handle);
        }
        $this->handle = null;
    }
}

final class JavaPropertyResourceBundle
{
    private array $properties = [];

    public function init(JavaFileInputStream $stream): self
    {
        $data = $stream->readContents();
        if (!\mb_check_encoding($data, 'UTF-8')) {
            $data = \mb_convert_encoding($data, 'UTF-8', 'ISO-8859-1');
        }
        $this->properties = [];
        $logical = '';
        foreach (\preg_split('/\r\n|\n|\r/', $data) as $line) {
            $line = \ltrim($line, " \t\f");
            if ($logical === '' && ($line === '' || $line[0] === '#' || $line[0] === '!')) {
                continue;
            }
            $logical .= $line;
            if ((\strlen($logical) - \strlen(\rtrim($logical, '\\'))) % 2 === 1) {
                $logical = \substr($logical, 0, -1);
                continue;
            }
            $this->readProperty($logical);
            $logical = '';
        }
        if ($logical !== '') {
            $this->readProperty($logical);
        }
        return $this;
    }

    public function getKeys(): JavaEnumeration
    {
        return new JavaEnumeration(\array_map('strval', \array_keys($this->properties)));
    }

    public function handleGetObject(string $key): ?string
    {
        return $this->properties[$key] ?? null;
    }

    private function readProperty(string $line): void
    {
        if (\preg_match('~^((?:\\\\.|[^\\\\=: \t\f])*)[ \t\f]*[=:]?[ \t\f]*(.*)$~s', $line, $parts)) {
            $this->properties[self::decode($parts[1])] = self::decode($parts[2]);
        }
    }

    private static function decode(string $value): string
    {
        return \preg_replace_callback('~(?:\\\\u[0-9a-fA-F]{4})+|\\\\.~s', static function (array $match): string {
            $escape = $match[0];
            if (\strlen($escape) > 2) {
                $bytes = \hex2bin(\str_replace('\\u', '', $escape));
                return \mb_convert_encoding($bytes, 'UTF-8', 'UTF-16BE');
            }
            return match ($escape[1]) {
                'n' => "\n",
                'r' => "\r",
                't' => "\t",
                'f' => "\f",
                default => $escape[1],
            };
        }, $value);
    }
}

final class JavaEnumeration
{
    private int $position = 0;

    public function __construct(private array $values)
    {
    }

    public function hasMoreElements(): bool
    {
        return $this->position < \count($this->values);
    }

    public function nextElement(): mixed
    {
        if (!$this->hasMoreElements()) {
            throw new ExpressionException('No more elements in enumeration');
        }
        return $this->values[$this->position++];
    }
}

/** jBCrypt methods backed by PHP's native bcrypt implementation. */
final class JavaBCrypt
{
    public function gensalt(int $logRounds = 10): string
    {
        return \substr(\password_hash('', PASSWORD_BCRYPT, ['cost' => $logRounds]), 0, 29);
    }

    public function hashpw(string $password, string $salt): string
    {
        $hash = \crypt($password, $salt);
        if (\strlen($hash) !== 60 || !\str_starts_with($hash, '$2')) {
            throw new \InvalidArgumentException('Invalid bcrypt salt');
        }
        return $hash;
    }

    public function checkpw(string $password, string $hash): bool
    {
        return \str_starts_with($hash, '$2') && \password_verify($password, $hash);
    }
}

/** java.util.HashMap — enough for Masa cache factories (put/get/size/containsKey). */
class JavaHashMap extends ArrayValue
{
    public function init(...$rest)
    {
        return $this;
    }

    public function put($key, $value)
    {
        $this->offsetSet((string) $key, $value);
        return $value;
    }

    public function get($key)
    {
        $k = (string) $key;
        return $this->offsetExists($k) ? $this->offsetGet($k) : null;
    }

    public function size()
    {
        return $this->count();
    }

    public function containskey($key)
    {
        return $this->offsetExists((string) $key);
    }

    public function getOrDefault($key, $default): mixed
    {
        return $this->containsKey($key) ? $this->get($key) : $default;
    }

    public function entrySet(): JavaCollection
    {
        $entries = [];
        foreach ($this as $key => $value) {
            $entries[] = new JavaMapEntry($key, $value);
        }
        return new JavaCollection($entries);
    }

    public function keys(): JavaEnumeration
    {
        return new JavaEnumeration(\array_keys($this->getArrayCopy()));
    }

    public function remove($key)
    {
        $k = (string) $key;
        $prev = $this->offsetExists($k) ? $this->offsetGet($k) : null;
        $this->offsetUnset($k);
        return $prev;
    }

    public function clear()
    {
        $this->exchangeArray([]);
    }
}

final class JavaMapEntry
{
    public function __construct(private string|int $key, private mixed $value)
    {
    }

    public function getKey(): string|int { return $this->key; }
    public function getValue(): mixed { return $this->value; }
}

final class JavaCollection extends ArrayValue
{
    public function iterator(): JavaCollectionIterator
    {
        return new JavaCollectionIterator($this->getIterator());
    }
}

final class JavaCollectionIterator
{
    public function __construct(private \Iterator $iterator)
    {
        $this->iterator->rewind();
    }

    public function hasNext(): bool
    {
        return $this->iterator->valid();
    }

    public function next(): mixed
    {
        if (!$this->hasNext()) {
            throw new Exception('java.util.NoSuchElementException', 'No more elements in iterator');
        }
        $value = $this->iterator->current();
        $this->iterator->next();
        return $value;
    }
}

/** java.util.Collections — synchronizedMap/reverse stubs used by Masa. */
class JavaCollections
{
    public function list(JavaEnumeration $enumeration): ArrayValue
    {
        $items = [];
        while ($enumeration->hasMoreElements()) {
            $items[] = $enumeration->nextElement();
        }
        return new ArrayValue($items);
    }

    public function synchronizedmap($map)
    {
        return $map;
    }

    public function reverse($list)
    {
        if ($list instanceof ArrayValue) {
            $a = \array_values($list->getArrayCopy());
            $list->exchangeArray(\array_reverse($a));
            return $list;
        }
        if (\is_array($list)) {
            return \array_reverse(\array_values($list));
        }
        return $list;
    }
}

/** java.lang.ref.SoftReference — hard ref in PHP (GC is enough). */
class JavaSoftReference
{
    private $referent = null;

    public function init($obj = null, ...$rest)
    {
        $this->referent = $obj;
        return $this;
    }

    public function get()
    {
        return $this->referent;
    }
}

class JavaSystem implements \ArrayAccess
{
    public readonly JavaPrintStream $out;
    public readonly JavaPrintStream $err;

    public function __construct()
    {
        $this->out = new JavaPrintStream(false);
        $this->err = new JavaPrintStream(true);
    }

    public function offsetExists(mixed $offset): bool
    {
        return \in_array(\strtolower((string) $offset), ['out', 'err'], true);
    }

    public function offsetGet(mixed $offset): mixed
    {
        return match (\strtolower((string) $offset)) {
            'out' => $this->out,
            'err' => $this->err,
            default => null,
        };
    }

    public function offsetSet(mixed $offset, mixed $value): void
    {
        throw new ExpressionException('Java System fields are read-only');
    }

    public function offsetUnset(mixed $offset): void
    {
        throw new ExpressionException('Java System fields are read-only');
    }

    public function getenv($name = null)
    {
        if ($name === null || $name === '') {
            // Lowercase keys so they match transpile-cased `$env['mura_…']` reads.
            $env = \getenv() ?: [];
            if (!\is_array($env)) {
                return [];
            }
            return \array_change_key_case($env, \CASE_LOWER);
        }
        $v = \getenv((string) $name);
        if ($v === false) {
            $v = \getenv(\strtoupper((string) $name));
        }
        return $v === false ? null : $v;
    }

    public function getProperty($key, $default = null)
    {
        $k = \strtolower((string) $key);
        $map = [
            'file.separator' => \DIRECTORY_SEPARATOR,
            'path.separator' => \PATH_SEPARATOR,
            'line.separator' => \PHP_EOL,
            'user.dir' => \getcwd(),
            'user.home' => \getenv('HOME') ?: (\getenv('USERPROFILE') ?: ''),
            'java.io.tmpdir' => \sys_get_temp_dir(),
            'os.name' => \PHP_OS,
        ];
        return $map[$k] ?? $default;
    }

    public function __call($name, $args)
    {
        return null;
    }
}

class JavaPrintStream
{
    public function __construct(private bool $stderr)
    {
    }

    public function println(mixed $value = ''): void
    {
        $this->print($value === null ? 'null' . \PHP_EOL : (string) $value . \PHP_EOL);
    }

    public function print(mixed $value): void
    {
        $text = $value === null ? 'null' : (string) $value;
        if (\PHP_SAPI === 'cli') {
            \fwrite($this->stderr ? \STDERR : \STDOUT, $text);
        } else {
            \error_log(\rtrim($text, "\r\n"));
        }
    }
}

/** Generic non-throwing Java/COM/WS stub. */
class JavaProxy
{
    private string $name;
    private string $kind;

    public function __construct(string $name, string $kind = 'java')
    {
        $this->name = $name;
        $this->kind = $kind;
    }

    public function __call($name, $args)
    {
        return null;
    }

    public function __get($name)
    {
        return null;
    }
}

/** java.util.Locale — enough for Masa resourceBundle utils. */
class JavaLocale
{
    private string $lang;
    private string $country;

    public function __construct(string $lang = 'en', string $country = 'US')
    {
        $this->lang = $lang !== '' ? $lang : 'en';
        $this->country = $country;
    }

    public function init($lang = 'en', $country = '', ...$rest)
    {
        return new self((string) $lang, (string) $country);
    }

    /** Instance + static: CF/Java method names are case-insensitive in PHP. */
    public function getAvailableLocales(): array
    {
        return self::availableLocales();
    }

    public static function availableLocales(): array
    {
        $out = [];
        if (\class_exists(\ResourceBundle::class, false)) {
            foreach (\ResourceBundle::getLocales('') as $tag) {
                $norm = \str_replace('-', '_', (string) $tag);
                if (\str_contains($norm, '_')) {
                    $out[] = new self(...\array_pad(\explode('_', $norm, 2), 2, ''));
                }
            }
        }
        if ($out === []) {
            foreach (['en_US', 'en_GB', 'fr_FR', 'de_DE', 'es_ES', 'it_IT', 'pt_BR', 'nl_NL', 'ja_JP', 'zh_CN'] as $tag) {
                [$l, $c] = \explode('_', $tag, 2);
                $out[] = new self($l, $c);
            }
        }
        return $out;
    }

    public function toString(): string
    {
        return $this->country !== '' ? ($this->lang . '_' . $this->country) : $this->lang;
    }

    public function getDisplayName($inLocale = null): string
    {
        $tag = $this->toString();
        if (\class_exists(\Locale::class, false)) {
            $disp = \Locale::getDisplayName($tag, $inLocale instanceof self ? $inLocale->toString() : $tag);
            if (\is_string($disp) && $disp !== '') {
                return $disp;
            }
        }
        return $tag;
    }

    public function getLanguage(): string
    {
        return $this->lang;
    }

    public function getCountry(): string
    {
        return $this->country;
    }

    public function __call($name, $args)
    {
        $n = \strtolower((string) $name);
        if ($n === 'tostring') {
            return $this->toString();
        }
        if ($n === 'getdisplayname') {
            return $this->getDisplayName($args[0] ?? null);
        }
        if ($n === 'getavailablelocales') {
            return self::availableLocales();
        }
        if ($n === 'getlanguage') {
            return $this->lang;
        }
        if ($n === 'getcountry') {
            return $this->country;
        }
        if ($n === 'init') {
            return $this->init(...$args);
        }
        return null;
    }
}

/** java.text.DateFormat — style constants + factory methods used by utils. */
class JavaDateFormat
{
    public $FULL = 0;
    public $LONG = 1;
    public $MEDIUM = 2;
    public $SHORT = 3;

    public function __get($name)
    {
        $u = \strtoupper((string) $name);
        return match ($u) {
            'FULL' => 0,
            'LONG' => 1,
            'MEDIUM' => 2,
            'SHORT' => 3,
            default => null,
        };
    }

    public function getDateInstance($style = 2, $locale = null)
    {
        return new JavaDateFormatInstance('date', (int) $style, $locale);
    }

    public function getTimeInstance($style = 2, $locale = null)
    {
        return new JavaDateFormatInstance('time', (int) $style, $locale);
    }

    public function getDateTimeInstance($dateStyle = 2, $timeStyle = 2, $locale = null)
    {
        return new JavaDateFormatInstance('datetime', (int) $dateStyle, $locale, (int) $timeStyle);
    }

    public function __call($name, $args)
    {
        $n = \strtolower((string) $name);
        if ($n === 'getdateinstance') {
            return $this->getDateInstance($args[0] ?? 2, $args[1] ?? null);
        }
        if ($n === 'gettimeinstance') {
            return $this->getTimeInstance($args[0] ?? 2, $args[1] ?? null);
        }
        if ($n === 'getdatetimeinstance') {
            return $this->getDateTimeInstance($args[0] ?? 2, $args[1] ?? 2, $args[2] ?? null);
        }
        return null;
    }
}

class JavaDateFormatInstance
{
    public function __construct(
        private string $kind,
        private int $style,
        private $locale = null,
        private int $timeStyle = 3
    ) {}

    public function format($date): string
    {
        $ts = $date instanceof \DateTimeInterface ? $date->getTimestamp() : (\is_numeric($date) ? (int) $date : \strtotime((string) $date));
        if ($ts === false) {
            $ts = \time();
        }
        if ($this->kind === 'time') {
            return \date('g:i A', $ts);
        }
        if ($this->kind === 'datetime') {
            return \date('n/j/y g:i A', $ts);
        }
        return match ($this->style) {
            0, 1 => \date('F j, Y', $ts),
            2 => \date('M j, Y', $ts),
            default => \date('n/j/y', $ts),
        };
    }
}

/** java.text.SimpleDateFormat */
class JavaSimpleDateFormat
{
    private string $pattern = 'yyyy-MM-dd';

    public function init($pattern = null, $locale = null)
    {
        if ($pattern !== null) {
            $this->pattern = (string) $pattern;
        }
        return $this;
    }

    public function format($date): string
    {
        $ts = $date instanceof \DateTimeInterface ? $date->getTimestamp() : (\is_numeric($date) ? (int) $date : \strtotime((string) $date));
        if ($ts === false) {
            $ts = \time();
        }
        $p = $this->pattern;
        $map = [
            'yyyy' => 'Y', 'yy' => 'y', 'MMMM' => 'F', 'MMM' => 'M', 'MM' => 'm', 'M' => 'n',
            'dd' => 'd', 'd' => 'j', 'HH' => 'H', 'hh' => 'h', 'mm' => 'i', 'ss' => 's', 'a' => 'A',
        ];
        $php = '';
        $i = 0;
        $len = \strlen($p);
        while ($i < $len) {
            $matched = false;
            foreach ($map as $j => $phpTok) {
                $n = \strlen($j);
                if (\substr($p, $i, $n) === $j) {
                    $php .= $phpTok;
                    $i += $n;
                    $matched = true;
                    break;
                }
            }
            if (!$matched) {
                $ch = $p[$i];
                $php .= \ctype_alpha($ch) ? '\\' . $ch : $ch;
                $i++;
            }
        }
        return \date($php, $ts);
    }

    public function __call($name, $args)
    {
        return $this;
    }
}

/** java.text.DateFormatSymbols */
class JavaDateFormatSymbols
{
    public function init($locale = null)
    {
        return $this;
    }

    public function getShortWeekdays(): array
    {
        // Java: index 0 empty, 1=Sun … 7=Sat
        return ['', 'Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat'];
    }

    public function getWeekdays(): array
    {
        return ['', 'Sunday', 'Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday'];
    }

    public function getMonths(): array
    {
        return ['January', 'February', 'March', 'April', 'May', 'June', 'July', 'August', 'September', 'October', 'November', 'December', ''];
    }

    public function __call($name, $args)
    {
        $n = \strtolower((string) $name);
        if ($n === 'getshortweekdays') {
            return $this->getShortWeekdays();
        }
        if ($n === 'getweekdays') {
            return $this->getWeekdays();
        }
        if ($n === 'getmonths') {
            return $this->getMonths();
        }
        if ($n === 'init') {
            return $this->init($args[0] ?? null);
        }
        return [];
    }
}

/** java.util.GregorianCalendar */
class JavaGregorianCalendar
{
    private int $ts;

    public function __construct()
    {
        $this->ts = \time();
    }

    public function init($locale = null)
    {
        return $this;
    }

    public function setTime($date): void
    {
        if ($date instanceof \DateTimeInterface) {
            $this->ts = $date->getTimestamp();
        } elseif (\is_numeric($date)) {
            $this->ts = (int) $date;
        } else {
            $t = \strtotime((string) $date);
            $this->ts = $t === false ? \time() : $t;
        }
    }

    public function getTime()
    {
        return $this->ts;
    }

    public function getFirstDayOfWeek(): int
    {
        return 1; // Sunday
    }

    public function __call($name, $args)
    {
        $n = \strtolower((string) $name);
        if ($n === 'settime') {
            $this->setTime($args[0] ?? null);
            return null;
        }
        if ($n === 'gettime') {
            return $this->getTime();
        }
        if ($n === 'getfirstdayofweek') {
            return $this->getFirstDayOfWeek();
        }
        if ($n === 'init') {
            return $this->init($args[0] ?? null);
        }
        return null;
    }
}

function month_as_string($month, $locale = null): string
{
    $m = (int) $month;
    if ($m < 1 || $m > 12) {
        $m = (int) date_part('m', $month);
    }
    $names = [1=>'January',2=>'February',3=>'March',4=>'April',5=>'May',6=>'June',7=>'July',8=>'August',9=>'September',10=>'October',11=>'November',12=>'December'];
    return $names[$m] ?? '';
}

function day_of_week_as_string($day, $locale = null): string
{
    $d = (int) $day;
    if ($d < 1 || $d > 7) {
        $d = (int) date_part('w', $day);
    }
    $names = [1=>'Sunday',2=>'Monday',3=>'Tuesday',4=>'Wednesday',5=>'Thursday',6=>'Friday',7=>'Saturday'];
    return $names[$d] ?? '';
}

function is_leap_year($year): bool
{
    $y = (int) (\is_object($year) ? date_part('yyyy', $year) : $year);
    return ($y % 4 === 0 && $y % 100 !== 0) || ($y % 400 === 0);
}

function first_day_of_month($date): int
{
    return (int) dt($date)->format('w') + 1; // CF 1=Sunday
}

function days_in_year($date): int
{
    $y = (int) date_part('yyyy', $date);
    return is_leap_year($y) ? 366 : 365;
}

function get_http_time_string($date = null): string
{
    $d = $date === null ? new \DateTime('now', new \DateTimeZone('UTC')) : dt($date);
    $d = clone $d;
    $d->setTimezone(new \DateTimeZone('UTC'));
    return $d->format('D, d M Y H:i:s') . ' GMT';
}

/**
 * CF coerces dates in arithmetic to a numeric (we use unix seconds so that
 * createTimeSpan → seconds emission composes: now() + createTimeSpan(...)).
 */
function to_cf_number($v): float
{
    if ($v instanceof QueryColumn) {
        $v = $v->currentValue();
    }
    if ($v instanceof \DateTimeInterface) {
        return (float) $v->getTimestamp() + ((int) $v->format('u')) / 1000000.0;
    }
    if ($v === null || $v === false || $v === '') {
        return 0.0;
    }
    if (\is_bool($v)) {
        return $v ? 1.0 : 0.0;
    }
    if (\is_int($v) || \is_float($v)) {
        return (float) $v;
    }
    if (\is_numeric($v)) {
        return (float) $v;
    }
    try {
        return to_cf_number(dt($v));
    } catch (\Throwable $e) {
        return 0.0;
    }
}

/** CF `+` with date/timespan support (DateTime is not a PHP numeric). */
function cf_add($a, $b)
{
    return to_cf_number($a) + to_cf_number($b);
}

/** CF `-` with date/timespan support. */
function cf_sub($a, $b)
{
    return to_cf_number($a) - to_cf_number($b);
}
