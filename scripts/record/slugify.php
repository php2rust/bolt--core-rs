<?php

// Records the rules that cocur/slugify has active by default, for
// data/slugify/rules.json. Usage: php slugify.php SITE > rules.json

declare(strict_types=1);

require $argv[1] . '/vendor/autoload.php';

$rules = (new ReflectionProperty(Cocur\Slugify\Slugify::class, 'rules'))->getValue(new Cocur\Slugify\Slugify());
ksort($rules, SORT_STRING);
echo json_encode($rules, JSON_THROW_ON_ERROR | JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_SLASHES | JSON_PRETTY_PRINT), "\n";
