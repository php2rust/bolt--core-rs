<?php

// Records what a template gets from a field with `allow_twig`, for each text
// of tests/data/allow_twig/texts.json.
// Usage: php allow_twig.php SITE REPOSITORY

declare(strict_types=1);

use Bolt\Controller\Frontend\DetailController;
use Bolt\Entity\Content;
use Bolt\Entity\Field\HtmlField;
use Bolt\Event\Subscriber\EntityServiceProvider;
use Illuminate\Support\Collection;
use Symfony\Component\Dotenv\Dotenv;
use Symfony\Component\HttpFoundation\Request;

[, $site, $repository] = $argv;
require $site . '/vendor/autoload.php';
(new Dotenv())->bootEnv($site . '/.env');

// The same start as in templates.php: a visitor of the page of a record.
$kernel = new App\Kernel('prod', false);
$kernel->boot();
$container = $kernel->getContainer();
$request = Request::create('http://localhost:8000/entry/29');
$request->attributes->add([
    '_route' => 'record',
    '_route_params' => ['contentTypeSlug' => 'entry', 'slugOrId' => '29'],
    'contentTypeSlug' => 'entry',
    'slugOrId' => '29',
]);
$container->get('request_stack')->push($request);
$controller = $container->get(DetailController::class);
(new ReflectionMethod($controller, 'setThemePackage'))->invoke($controller);
$container->get('router')->getContext()->fromRequest($request);
foreach ($container->get('event_dispatcher')->getListeners('kernel.request') as $listener) {
    if (is_array($listener) && $listener[0] instanceof EntityServiceProvider) {
        $listener();
    }
}

$record = $container->get('doctrine')->getRepository(Content::class)->find(29);
$definition = ['type' => 'html', 'allow_twig' => true, 'allow_html' => true, 'sanitise' => false];
$value = static function (string $text, array $own) use ($record, $definition): string|array {
    $field = new HtmlField();
    $field->setDefinition('text', new Collection([...$definition, ...$own]));
    $field->setContent($record);
    $field->setValue($text);
    try {
        return (string) $field->getTwigValue();
    } catch (Throwable $exception) {
        return ['error' => $exception::class . ': ' . $exception->getMessage()];
    }
};

$folder = $repository . '/tests/data/allow_twig/';
$texts = json_decode(file_get_contents($folder . 'texts.json'), true, 512, JSON_THROW_ON_ERROR);
$results = [
    'on' => array_map(static fn (string $text) => $value($text, []), $texts),
    'sanitised' => array_map(static fn (string $text) => $value($text, ['sanitise' => true]), [
        'sanitised' => $texts['sanitised'],
        'calculation' => $texts['calculation'],
    ]),
    'off' => ['calculation' => $value($texts['calculation'], ['allow_twig' => false])],
];
$flags = JSON_THROW_ON_ERROR | JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_SLASHES | JSON_PRETTY_PRINT;
file_put_contents($folder . 'results.json', json_encode($results, $flags) . "\n");
