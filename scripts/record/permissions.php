<?php

// Records what each user may do, the menu of the control panel for each user,
// and the names of browsers, in tests/data/permissions.
// Usage: php permissions.php SITE REPOSITORY

declare(strict_types=1);

use Bolt\Configuration\Content\ContentType;
use Bolt\Controller\ErrorController;
use Bolt\Controller\Frontend\DetailController;
use Bolt\Entity\Content;
use Bolt\Entity\User;
use Bolt\Event\Subscriber\EntityServiceProvider;
use Symfony\Component\Dotenv\Dotenv;
use Symfony\Component\HttpFoundation\Request;
use Symfony\Component\Security\Core\Authentication\Token\UsernamePasswordToken;
use UAParser\Parser;

[, $site, $repository] = $argv;
require $site . '/vendor/autoload.php';
(new Dotenv())->bootEnv($site . '/.env');

$input = json_decode(file_get_contents($repository . '/tests/data/permissions/input.json'), true);
$flags = JSON_THROW_ON_ERROR | JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_SLASHES | JSON_PRETTY_PRINT;
$write = static function (string $name, array $data) use ($repository, $flags): void {
    file_put_contents("{$repository}/tests/data/permissions/{$name}.json", json_encode($data, $flags) . "\n");
};

$parser = Parser::create();
$browsers = [];
foreach ($input['browsers'] as $header) {
    $browsers[$header] = $parser->parse($header)->toString();
}
$write('browsers', $browsers);

foreach ($input['users'] as $name) {
    $kernel = new App\Kernel('prod', false);
    $kernel->boot();
    $container = $kernel->getContainer();
    $request = Request::create('http://localhost:8000/bolt/');
    $request->attributes->add(['_route' => 'bolt_dashboard', '_route_params' => []]);
    $container->get('request_stack')->push($request);
    $container->get('router')->getContext()->fromRequest($request);
    $manager = $container->get('doctrine')->getManager();
    $user = $manager->getRepository(User::class)->findOneBy(['username' => $name]);
    $security = (new ReflectionProperty(ErrorController::class, 'security'))->getValue($container->get(ErrorController::class));
    $services = (new ReflectionProperty($security, 'container'))->getValue($security);
    $services->get('security.token_storage')->setToken(new UsernamePasswordToken($user, 'main', $user->getRoles()));

    $twig = null;
    foreach ($container->get('event_dispatcher')->getListeners('kernel.request') as $listener) {
        if (is_array($listener) && $listener[0] instanceof EntityServiceProvider) {
            $listener();
            $twig = (new ReflectionProperty($listener[0], 'twig'))->getValue($listener[0]);
        }
    }
    $twig->setCache(false);
    $config = (new ReflectionProperty(DetailController::class, 'config'))->getValue($container->get(DetailController::class));

    $ask = static function (array $attributes, mixed $subject) use ($security): array {
        $granted = array_filter($attributes, static fn (string $attribute): bool => $security->isGranted($attribute, $subject));

        return array_values($granted);
    };
    $types = $records = [];
    foreach ($input['types'] as $type) {
        $types[$type] = $ask($input['content'], ContentType::factory($type, $config->get('contenttypes')));
    }
    foreach ($input['records'] as $id) {
        $records['record ' . $id] = $ask($input['content'], $manager->find(Content::class, $id));
    }
    $write($name, [
        'global' => $ask($input['global'], null),
        'types' => $types,
        'records' => $records,
        'menu' => $twig->getFunction('admin_menu_array')->getCallable()(),
    ]);
}
