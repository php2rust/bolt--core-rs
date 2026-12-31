<?php

// Records the blocks of tests/templates/*.twig in tests/data/templates.
// Usage: php templates.php SITE REPOSITORY

declare(strict_types=1);

use Bolt\Controller\Frontend\DetailController;
use Bolt\Event\Subscriber\EntityServiceProvider;
use Symfony\Component\Dotenv\Dotenv;
use Symfony\Component\HttpFoundation\Request;

[, $site, $repository] = $argv;
require $site . '/vendor/autoload.php';
(new Dotenv())->bootEnv($site . '/.env');

/** The Twig environment of a new kernel, for a visitor of the page of a record. */
$environment = static function () use ($repository): Twig\Environment {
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
            $twig = (new ReflectionProperty($listener[0], 'twig'))->getValue($listener[0]);
            $twig->setCache(false);
            $twig->getLoader()->addPath($repository . '/tests/templates');

            return $twig;
        }
    }
    throw new LogicException('There is no Twig environment');
};

$flags = JSON_THROW_ON_ERROR | JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_SLASHES | JSON_PRETTY_PRINT;
foreach (glob($repository . '/tests/templates/*.twig') as $file) {
    $twig = $environment();
    $template = $twig->load(basename($file));
    $blocks = [];
    foreach ($template->getBlockNames() as $name) {
        try {
            $text = trim($template->renderBlock($name, $twig->mergeGlobals([])));
            // The port has no backtrace in a notification.
            $blocks[$name] = preg_replace('~<ul>\s*<li>\s*<code><abbr title=.*?</ul>~s', "<ul>\n            </ul>", $text);
        } catch (Throwable $exception) {
            $exception = $exception->getPrevious() ?? $exception;
            // The names of the templates and the lines of PHP are others in the port.
            $message = $exception instanceof Twig\Error\Error ? $exception->getRawMessage() : $exception->getMessage();
            $blocks[$name] = ['error' => explode(', called in ', $message)[0]];
        }
    }
    $target = $repository . '/tests/data/templates/' . basename($file, '.twig') . '.json';
    file_put_contents($target, json_encode($blocks, $flags) . "\n");
}
