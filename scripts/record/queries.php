<?php

// Records the DQL and the results of the content queries in
// tests/data/queries/input.json, for tests/data/queries/results.json.
// Usage: php queries.php SITE REPOSITORY

declare(strict_types=1);

use Bolt\Event\Subscriber\EntityServiceProvider;
use Bolt\Twig\SetcontentExtension;
use Pagerfanta\Pagerfanta;
use Symfony\Component\Dotenv\Dotenv;
use Symfony\Component\HttpFoundation\Request;

[, $site, $repository] = $argv;
require $site . '/vendor/autoload.php';
(new Dotenv())->bootEnv($site . '/.env');

/** Runs one query, in a new kernel, as a visitor of the site. */
$run = static function (string $text, array $parameters): array {
    $kernel = new App\Kernel('prod', false);
    $kernel->boot();
    $container = $kernel->getContainer();
    $container->get('request_stack')->push(Request::create('http://localhost/'));
    $twig = null;
    foreach ($container->get('event_dispatcher')->getListeners('kernel.request') as $listener) {
        if (is_array($listener) && $listener[0] instanceof EntityServiceProvider) {
            $listener();
            $twig = (new ReflectionProperty($listener[0], 'twig'))->getValue($listener[0]);
        }
    }
    $query = null;
    $parameters['getquery'] = static function ($select) use (&$query): void {
        $query = $select;
    };
    try {
        $engine = $twig->getExtension(SetcontentExtension::class)->getQueryEngine();
        $found = $engine->getContentForTwig($text, $parameters);
    } catch (Throwable $exception) {
        return ['error' => $exception->getMessage()];
    }
    $values = [];
    foreach ($query->getQueryBuilder()->getParameters() as $parameter) {
        $values[$parameter->getName()] = $parameter->getValue();
    }
    $items = $found instanceof Pagerfanta ? iterator_to_array($found) : [];
    $items = array_map(static fn ($content): int => $content->getId(), $items);
    if (isset($parameters['random'])) {
        sort($items);
    }

    return [
        'dql' => $query->getQueryBuilder()->getDQL(),
        'parameters' => $values,
        'found' => $found instanceof Pagerfanta ? [
            'total' => $found->getNbResults(),
            'page' => $found->getCurrentPage(),
            'items' => $items,
        ] : $found?->getId(),
    ];
};

$folder = $repository . '/tests/data/queries/';
$input = json_decode(file_get_contents($folder . 'input.json'), true, flags: JSON_THROW_ON_ERROR);
$result = array_map(static fn (array $query): array => $run(...$query), $input);
$flags = JSON_THROW_ON_ERROR | JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_SLASHES | JSON_PRETTY_PRINT;
file_put_contents($folder . 'results.json', json_encode($result, $flags) . "\n");
