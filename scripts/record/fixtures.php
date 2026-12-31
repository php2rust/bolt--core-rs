<?php

// Records the records that `doctrine:fixtures:load` makes for a site with the
// configuration `tests/sites/core`, for `site/tests/fixtures.rs`.
// Usage: php fixtures.php SITE REPOSITORY, with DATABASE_URL for a database that
// does not exist yet, and six images in the files of the site.

declare(strict_types=1);

[, $site, $repository] = $argv;
$file = substr(getenv('DATABASE_URL'), strlen('sqlite:///'));
$output = [];
foreach (['doctrine:schema:create -q', 'doctrine:fixtures:load -n --group=without-images'] as $command) {
    exec('php ' . $site . '/bin/console ' . $command, $lines, $code);
    if ($code !== 0) {
        exit("The command {$command} failed.\n");
    }
}
$database = new PDO('sqlite:' . $file, options: [PDO::ATTR_ERRMODE => PDO::ERRMODE_EXCEPTION]);
$query = file_get_contents($repository . '/site/tests/data/fixtures.sql');
$rows = $database->query($query)->fetchAll(PDO::FETCH_NUM);
$rows = array_map(fn (array $row) => implode(' | ', $row), $rows);
file_put_contents($repository . '/site/tests/data/fixtures.txt', implode("\n", [...$lines, ...$rows]) . "\n");
