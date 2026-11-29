<?php
/**
 * Cf runtime group: crypto — encrypt/decrypt/HMAC/secret keys (openssl).
 */
namespace Cf;

final class Crypto
{
    /**
     * @param string $algorithm AES|AES128|AES256|BF|DES|…
     * @param string $encoding Base64|Hex|UU
     */
    public static function encrypt(
        $plain,
        $key,
        string $algorithm = 'AES',
        string $encoding = 'Base64',
        $iv = null,
        $iterations = null,
    ): string
    {
        if (\str_contains($algorithm, '/')) {
            $raw = self::aesTransform((string) $plain, (string) $key, $algorithm, $iv, $iterations, true);
            return binary_encode($raw, $encoding);
        }
        self::checkLegacyOptions($iv, $iterations);
        [$cipher, $keyLen] = self::cipher($algorithm);
        $key = self::fitKey((string) $key, $keyLen);
        $ivLen = \openssl_cipher_iv_length($cipher) ?: 16;
        $iv = \random_bytes($ivLen);
        $raw = \openssl_encrypt((string) $plain, $cipher, $key, \OPENSSL_RAW_DATA, $iv);
        if ($raw === false) {
            throw new ExpressionException('encrypt failed');
        }
        return self::encode($iv . $raw, $encoding);
    }

    public static function decrypt(
        $encoded,
        $key,
        string $algorithm = 'AES',
        string $encoding = 'Base64',
        $iv = null,
        $iterations = null,
    ): string
    {
        if (\str_contains($algorithm, '/')) {
            $raw = binary_decode($encoded, $encoding)->bytes;
            return self::aesTransform($raw, (string) $key, $algorithm, $iv, $iterations, false);
        }
        self::checkLegacyOptions($iv, $iterations);
        [$cipher, $keyLen] = self::cipher($algorithm);
        $key = self::fitKey((string) $key, $keyLen);
        $bin = self::decode((string) $encoded, $encoding);
        $ivLen = \openssl_cipher_iv_length($cipher) ?: 16;
        if (\strlen($bin) < $ivLen) {
            throw new ExpressionException('decrypt: ciphertext too short');
        }
        $iv = \substr($bin, 0, $ivLen);
        $raw = \substr($bin, $ivLen);
        $plain = \openssl_decrypt($raw, $cipher, $key, \OPENSSL_RAW_DATA, $iv);
        if ($plain === false) {
            throw new ExpressionException('decrypt failed');
        }
        return $plain;
    }

    private static function checkLegacyOptions($iv, $iterations): void
    {
        if ($iv !== null || $iterations !== null) {
            throw new ExpressionException('An explicit supported AES transformation is required for a supplied IV');
        }
    }

    /** Java-style AES transformations use a Base64 key and a binary IV. */
    private static function aesTransform(
        string $data,
        string $encodedKey,
        string $algorithm,
        $providedIv,
        $iterations,
        bool $encrypt,
    ): string {
        if (!\preg_match('~^AES/(CBC|ECB|CTR)/(PKCS5Padding|PKCS7Padding|NoPadding)$~i', $algorithm, $parts)) {
            throw new ExpressionException('Unsupported encryption transformation: ' . $algorithm);
        }
        [$mode, $padding] = [\strtolower($parts[1]), \strtolower($parts[2])];
        if ($iterations !== null || ($mode === 'ctr' && $padding !== 'nopadding')) {
            throw new ExpressionException('Unsupported padding or iterations for ' . $algorithm);
        }
        $key = \base64_decode($encodedKey, true);
        if ($key === false || !\in_array(\strlen($key), [16, 24, 32], true)) {
            throw new ExpressionException('Expected a 128-, 192-, or 256-bit Base64 AES key');
        }
        $cipher = 'aes-' . (\strlen($key) * 8) . '-' . $mode;
        $ivLength = $mode === 'ecb' ? 0 : 16;
        $prefix = '';
        if ($providedIv !== null) {
            $iv = (string) $providedIv;
            if ($ivLength === 0 || \strlen($iv) !== $ivLength) {
                throw new ExpressionException('Invalid initialization vector for ' . $algorithm);
            }
        } elseif ($ivLength === 0) {
            $iv = '';
        } elseif ($encrypt) {
            $iv = $prefix = \random_bytes($ivLength);
        } else {
            if (\strlen($data) < $ivLength) {
                throw new ExpressionException('Ciphertext is missing its initialization vector');
            }
            $iv = \substr($data, 0, $ivLength);
            $data = \substr($data, $ivLength);
        }
        $options = \OPENSSL_RAW_DATA | ($padding === 'nopadding' ? \OPENSSL_ZERO_PADDING : 0);
        $result = $encrypt
            ? \openssl_encrypt($data, $cipher, $key, $options, $iv)
            : \openssl_decrypt($data, $cipher, $key, $options, $iv);
        if ($result === false) {
            throw new ExpressionException($encrypt ? 'encrypt failed' : 'decrypt failed');
        }
        return $prefix . $result;
    }

    public static function generateSecretKey(string $algorithm = 'AES', int $keysize = 128): string
    {
        [, $keyLen] = self::cipher($algorithm);
        if ($keysize > 0) {
            $keyLen = (int) \ceil($keysize / 8);
        }
        return \base64_encode(\random_bytes(\max(8, $keyLen)));
    }

    /** @param string $algorithm HMACSHA1|HMACSHA256|HMACMD5|SHA256|… */
    public static function hmac($data, $key, string $algorithm = 'HMACSHA256'): string
    {
        $algo = \strtolower(\preg_replace('/^hmac/i', '', $algorithm) ?: 'sha256');
        if (!\in_array($algo, \hash_hmac_algos(), true)) {
            $algo = 'sha256';
        }
        return \hash_hmac($algo, (string) $data, (string) $key);
    }

    /** @return array{0:string,1:int} cipher name + key bytes */
    private static function cipher(string $algorithm): array
    {
        $a = \strtoupper(\preg_replace('/[^A-Z0-9]/', '', $algorithm) ?? 'AES');
        if (\str_starts_with($a, 'AES256') || $a === 'AES256') {
            return ['AES-256-CBC', 32];
        }
        if (\str_starts_with($a, 'AES192')) {
            return ['AES-192-CBC', 24];
        }
        if (\str_starts_with($a, 'AES')) {
            return ['AES-128-CBC', 16];
        }
        if (\str_starts_with($a, 'BF') || \str_starts_with($a, 'BLOWFISH')) {
            return ['BF-CBC', 16];
        }
        if (\str_starts_with($a, 'DES3') || \str_starts_with($a, 'TRIPLEDES')) {
            return ['DES-EDE3-CBC', 24];
        }
        if (\str_starts_with($a, 'DES')) {
            return ['DES-CBC', 8];
        }
        return ['AES-128-CBC', 16];
    }

    private static function fitKey(string $key, int $len): string
    {
        if (\strlen($key) === $len) {
            return $key;
        }
        if (\strlen($key) > $len) {
            return \substr($key, 0, $len);
        }
        return \str_pad($key, $len, "\0");
    }

    private static function encode(string $bin, string $encoding): string
    {
        return match (\strtolower($encoding)) {
            'hex', 'hexadecimal' => \bin2hex($bin),
            'uu', 'uue' => \convert_uuencode($bin),
            default => \base64_encode($bin),
        };
    }

    private static function decode(string $data, string $encoding): string
    {
        return match (\strtolower($encoding)) {
            'hex', 'hexadecimal' => (string) \hex2bin($data),
            'uu', 'uue' => (string) \convert_uudecode($data),
            default => (string) \base64_decode($data, true),
        };
    }
}

/**
 * CF `Hash(string [, algorithm [, encoding]])`.
 * Maps CF algorithm names (incl. empty / CFMX_COMPAT / SHA-256) onto PHP `hash()`.
 */
function hash_cf($string, $algorithm = null, $encoding = 'hex'): string
{
    $algo = \strtoupper(\trim((string) ($algorithm ?? '')));
    // CF default when algorithm omitted/blank is MD5.
    if ($algo === '' || $algo === 'CFMX_COMPAT') {
        // CFMX_COMPAT is CF-proprietary; MD5 is the practical stand-in for PHP ports.
        $phpAlgo = 'md5';
    } else {
        $phpAlgo = match ($algo) {
            'MD5' => 'md5',
            'SHA', 'SHA1', 'SHA-1' => 'sha1',
            'SHA224', 'SHA-224' => 'sha224',
            'SHA256', 'SHA-256' => 'sha256',
            'SHA384', 'SHA-384' => 'sha384',
            'SHA512', 'SHA-512' => 'sha512',
            default => \strtolower(\str_replace('-', '', $algo)),
        };
        if (!\in_array($phpAlgo, \hash_algos(), true)) {
            $phpAlgo = 'md5';
        }
    }
    $digest = \hash($phpAlgo, (string) $string, false);
    $enc = \strtolower(\trim((string) $encoding));
    if ($enc === 'base64') {
        return \base64_encode(\hex2bin($digest) ?: '');
    }
    return $digest;
}

function encrypt($plain, $key, $algorithm = 'AES', $encoding = 'Base64', $iv = null, $iterations = null): string
{
    return Crypto::encrypt($plain, $key, (string) ($algorithm ?? 'AES'), (string) ($encoding ?? 'Base64'), $iv, $iterations);
}

function decrypt($encoded, $key, $algorithm = 'AES', $encoding = 'Base64', $iv = null, $iterations = null): string
{
    return Crypto::decrypt($encoded, $key, (string) ($algorithm ?? 'AES'), (string) ($encoding ?? 'Base64'), $iv, $iterations);
}

function generate_secret_key($algorithm = 'AES', $keysize = 128): string
{
    return Crypto::generateSecretKey((string) $algorithm, (int) $keysize);
}

/** encryptBinary(bytes, key [, algorithm]) → Binary */
function encrypt_binary($bytes, $key, $algorithm = 'AES', $iv = null, $iterations = null): Binary
{
    $plain = $bytes instanceof Binary ? $bytes->bytes : (string) $bytes;
    $encoded = encrypt($plain, $key, $algorithm, 'Base64', $iv, $iterations);
    return new Binary((string) \base64_decode($encoded, true));
}

/** decryptBinary(binary, key [, algorithm]) → Binary */
function decrypt_binary($bytes, $key, $algorithm = 'AES', $iv = null, $iterations = null): Binary
{
    $raw = $bytes instanceof Binary ? $bytes->bytes : (string) $bytes;
    $encoded = \base64_encode($raw);
    $plain = decrypt($encoded, $key, $algorithm, 'Base64', $iv, $iterations);
    return new Binary($plain);
}
