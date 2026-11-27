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
    public static function encrypt($plain, $key, string $algorithm = 'AES', string $encoding = 'Base64'): string
    {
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

    public static function decrypt($encoded, $key, string $algorithm = 'AES', string $encoding = 'Base64'): string
    {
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

function encrypt($plain, $key, $algorithm = 'AES', $encoding = 'Base64'): string
{
    return Crypto::encrypt($plain, $key, (string) $algorithm, (string) $encoding);
}

function decrypt($encoded, $key, $algorithm = 'AES', $encoding = 'Base64'): string
{
    return Crypto::decrypt($encoded, $key, (string) $algorithm, (string) $encoding);
}

function generate_secret_key($algorithm = 'AES', $keysize = 128): string
{
    return Crypto::generateSecretKey((string) $algorithm, (int) $keysize);
}

/** encryptBinary(bytes, key [, algorithm]) → Binary */
function encrypt_binary($bytes, $key, $algorithm = 'AES'): Binary
{
    $plain = $bytes instanceof Binary ? $bytes->bytes : (string) $bytes;
    $encoded = Crypto::encrypt($plain, $key, (string) $algorithm, 'Base64');
    return new Binary((string) \base64_decode($encoded, true));
}

/** decryptBinary(binary, key [, algorithm]) → Binary */
function decrypt_binary($bytes, $key, $algorithm = 'AES'): Binary
{
    $raw = $bytes instanceof Binary ? $bytes->bytes : (string) $bytes;
    $encoded = \base64_encode($raw);
    $plain = Crypto::decrypt($encoded, $key, (string) $algorithm, 'Base64');
    return new Binary($plain);
}
