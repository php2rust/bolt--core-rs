<?php

// Records the addresses that give the data for embeds, with the patterns of the
// pages that they know, for data/embeds. The patterns of embed/embed all have
// the form `|^...$|i`, so the file has them without the limits.
// Usage: php embeds.php SITE REPOSITORY

declare(strict_types=1);

[, $site, $repository] = $argv;
$providers = [];
foreach (require $site . '/vendor/embed/embed/src/resources/oembed.php' as $endpoint => $patterns) {
    foreach ($patterns as $pattern) {
        if (! str_starts_with($pattern, '|') || ! str_ends_with($pattern, '|i')) {
            throw new UnexpectedValueException('Another form of pattern: ' . $pattern);
        }
        $providers[$endpoint][] = substr($pattern, 1, -2);
    }
}
$flags = JSON_THROW_ON_ERROR | JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_SLASHES | JSON_PRETTY_PRINT;
file_put_contents($repository . '/data/embeds/providers.json', json_encode($providers, $flags) . "\n");
