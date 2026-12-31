<?php

// Records which entries `array_rand()` chooses from arrays with gaps, for
// `src/fixtures/array_rand.rs`.

[, , $repository] = $argv;
$lists = [
    'one' => [3],
    'full' => range(0, 5),
    'gaps' => [1, 4, 6],
    'start' => range(30, 40),
    'end' => range(0, 40, 3),
    'far' => [2, 5, 90, 91, 92, 200],
    'large' => array_merge(range(5, 20), range(60, 130, 2)),
    'late' => array_merge(range(0, 9), range(17, 19), range(40, 60)),
];
$cases = [];
foreach ($lists as $name => $keys) {
    // As `array_filter()` leaves them.
    $entries = array_filter(range(0, 210), fn ($key) => in_array($key, $keys, true));
    foreach ([1, 2, 4] as $amount) {
        if ($amount > count($keys)) {
            continue;
        }
        mt_srand(20 + $amount);
        $chosen = [];
        for ($i = 0; $i < 12; ++$i) {
            $chosen[] = array_map(fn ($key) => array_search($key, $keys, true), (array) array_rand($entries, $amount));
        }
        $cases["{$name}_{$amount}"] = ['keys' => $keys, 'amount' => $amount, 'seed' => 20 + $amount, 'chosen' => $chosen];
    }
}
file_put_contents($repository . '/tests/data/array_rand.json', json_encode($cases) . "\n");
