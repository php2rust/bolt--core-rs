<?php

// Records the rows of the reference site, for
// tests/data/database. The passwords of the example users stay out.
// Usage: php database.php SITE REPOSITORY

declare(strict_types=1);

[, $site, $repository] = $argv;
$database = new PDO('sqlite:' . $site . '/var/data/bolt.sqlite', options: [PDO::ATTR_ERRMODE => PDO::ERRMODE_EXCEPTION]);

$query = "SELECT name FROM sqlite_master WHERE sql IS NOT NULL AND type = 'table' AND tbl_name LIKE 'bolt_%' ORDER BY name";
$rows = [];
foreach ($database->query($query, PDO::FETCH_ASSOC) as ['name' => $name]) {
    $rows[$name] = $database->query('SELECT * FROM ' . $name . ' ORDER BY rowid')->fetchAll(PDO::FETCH_ASSOC);
}
foreach ($rows['bolt_user'] as &$user) {
    $user['password'] = '';
}
unset($user);

$flags = JSON_THROW_ON_ERROR | JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_SLASHES;
file_put_contents($repository . '/tests/data/database/rows.json', json_encode(array_filter($rows), $flags | JSON_PRETTY_PRINT) . "\n");
