<?php

// Writes data/locales/dates.json: the names of months and days that Carbon
// has for the locales of Bolt, and data/locales/flags.json: the tables of
// LocaleHelper. Usage: php locales.php SITE REPOSITORY

declare(strict_types=1);

use Bolt\Utils\LocaleHelper;
use Carbon\Carbon;

[, $site, $repository] = $argv;
require $site . '/vendor/autoload.php';

$locales = 'en|nl|es|fr|de|pl|it|hu|pt_BR|ja|nb|nn|nl_NL|nl_BE|is|ru|cs|sk|bg';
$each = static fn (int $count, callable $read): array => array_map($read, range(0, $count - 1));
$dates = [];
foreach (explode('|', $locales) as $locale) {
    $date = static fn (int $month, int $day, int $hour, string $format): string =>
        Carbon::create(2023, $month, $day, $hour)->locale($locale)->translatedFormat($format);
    // 1 January 2023 is a Sunday.
    $dates[$locale] = [
        'months' => $each(12, static fn (int $i): string => mb_substr($date($i + 1, 1, 0, 'j F'), 2)),
        'months_alone' => $each(12, static fn (int $i): string => $date($i + 1, 1, 0, 'F')),
        'short_months' => $each(12, static fn (int $i): string => mb_substr($date($i + 1, 1, 0, 'j M'), 2)),
        'short_months_alone' => $each(12, static fn (int $i): string => $date($i + 1, 1, 0, 'M')),
        'days' => $each(7, static fn (int $i): string => $date(1, $i + 1, 0, 'l')),
        'short_days' => $each(7, static fn (int $i): string => $date(1, $i + 1, 0, 'D')),
        'upper_meridiems' => $each(24, static fn (int $i): string => $date(1, 1, $i, 'A')),
        'lower_meridiems' => $each(24, static fn (int $i): string => $date(1, 1, $i, 'a')),
        'suffixes' => $each(31, static fn (int $i): string => $date(1, $i + 1, 0, 'S')),
    ];
}

$helper = (new ReflectionClass(LocaleHelper::class))->newInstanceWithoutConstructor();
$table = static fn (string $method): array =>
    (new ReflectionMethod(LocaleHelper::class, $method))->invoke($helper)->all();
$flags = ['flags' => array_keys($table('getFlagCodes')), 'countries' => $table('getCodetoCountry')];

$options = JSON_THROW_ON_ERROR | JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_SLASHES | JSON_PRETTY_PRINT;
foreach (['dates' => $dates, 'flags' => $flags] as $name => $data) {
    file_put_contents("{$repository}/data/locales/{$name}.json", json_encode($data, $options) . "\n");
}
