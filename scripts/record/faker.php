<?php

/**
 * Records what `fakerphp/faker` gives for one seed:
 *
 *     php faker.php VENDOR_FOLDER > crates/faker/tests/data/values.json
 */

require $argv[1] . '/autoload.php';

$faker = Faker\Factory::create();
$calls = [
    ['sentence', 4, true], ['sentence', 3, false], ['sentence', 0], ['paragraph', 3], ['paragraph', 2, false],
    ['paragraphs', 3, true], ['sentences', 2, true], ['words', 5, true], ['text', 200], ['text', 60], ['text', 20],
    ['randomFloat', 6, -90, 90], ['randomFloat', 2, 0, 10], ['numberBetween', -100, 1000], ['dateTimeBetween', '@0', '@1000000'],
];
$names = [
    'name', 'firstName', 'lastName', 'title', 'suffix', 'jobTitle', 'company', 'companySuffix', 'catchPhrase', 'bs',
    'email', 'safeEmail', 'freeEmailDomain', 'userName', 'domainName', 'url', 'slug', 'word', 'sentence', 'paragraph',
    'text', 'city', 'streetName', 'streetAddress', 'address', 'secondaryAddress', 'postcode', 'state', 'stateAbbr',
    'country', 'buildingNumber', 'latitude', 'longitude', 'randomDigit', 'randomDigitNotNull', 'boolean',
];
foreach ($names as $name) {
    $calls[] = [$name];
}
$recorded = [];
foreach ($calls as $call) {
    $values = [];
    $faker->seed(87654);
    for ($i = 0; $i < 40; $i++) {
        $value = $faker->format($call[0], array_slice($call, 1));
        $values[] = $value instanceof DateTime ? (string) $value->getTimestamp() : (string) $value;
    }
    $recorded[] = ['call' => $call, 'values' => $values];
}
echo json_encode($recorded, JSON_PRETTY_PRINT | JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_SLASHES | JSON_PRESERVE_ZERO_FRACTION), "\n";
