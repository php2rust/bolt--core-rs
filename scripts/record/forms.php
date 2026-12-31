<?php

// Records what the forms of tests/data/editing/forms.json make of a record,
// for tests/data/editing/records.json. It works on a copy of the database.
// The folder config/bolt of the site has to be that of tests/sites/forms, and
// its cache has to be empty.
// Usage: php forms.php SITE REPOSITORY

declare(strict_types=1);

use Bolt\Controller\Backend\ContentEditController;
use Bolt\Entity\Content;
use Bolt\Event\Subscriber\EntityServiceProvider;
use Bolt\Validator\ContentValidator;
use Symfony\Component\Dotenv\Dotenv;
use Symfony\Component\HttpFoundation\Request;
use Symfony\Component\Validator\Validation;

[, $site, $repository] = $argv;
require $site . '/vendor/autoload.php';
copy($site . '/var/data/bolt.sqlite', '/tmp/copy.sqlite');
(new Dotenv())->bootEnv($site . '/.env');
$_SERVER['DATABASE_URL'] = $_ENV['DATABASE_URL'] = 'sqlite:////tmp/copy.sqlite';

$kernel = new App\Kernel('prod', false);
$kernel->boot();
$container = $kernel->getContainer();
$container->get('request_stack')->push(Request::create('http://localhost/'));
foreach ($container->get('event_dispatcher')->getListeners('kernel.request') as $listener) {
    if (is_array($listener) && $listener[0] instanceof EntityServiceProvider) {
        $listener();
    }
}
$manager = $container->get('doctrine')->getManager();
$controller = $container->get(ContentEditController::class);
$part = static fn (string $name) => (new ReflectionProperty($controller, $name))->getValue($controller);
$config = $part('config');
$validator = new ContentValidator(Validation::createValidator(), $config);

$result = [];
$data = $repository . '/tests/data/editing';
foreach (json_decode(file_get_contents("$data/forms.json"), true) as $name => $case) {
    $form = $case['form'];
    if (isset($case['id'])) {
        $record = $manager->find(Content::class, $case['id']);
    } else {
        $record = new Content();
        $record->setContentType($case['type']);
        $part('contentFillListener')->fillContent($record);
    }
    $record = $controller->contentFromPost(new Request(request: $form), $record);
    $errors = [];
    foreach ($validator->validate($record) as $error) {
        $errors[] = [$error->getPropertyPath(), (string) $error->getMessage()];
    }
    $manager->persist($record);
    $manager->flush();
    $id = $record->getId();
    $manager->clear();
    $record = $manager->find(Content::class, $id);
    $taxonomies = array_map(fn ($one) => $one->getType() . '/' . $one->getSlug(), $record->getTaxonomies()->toArray());
    $relations = array_map(fn ($one) => $one->getToContent()->getId(), $record->getRelationsFromThisContent()->toArray());
    sort($taxonomies);
    $result[$name] = [
        'id' => $id,
        'title' => (new ReflectionProperty($record, 'title'))->getValue($record),
        'status' => $record->getStatus(),
        'published' => $record->getPublishedAt()?->format('c'),
        'depublished' => $record->getDepublishedAt()?->format('c'),
        'fields' => $record->getFieldValues(),
        'taxonomies' => $taxonomies,
        'relations' => array_values($relations),
        'errors' => $errors,
    ];
    if (! isset($form['publishedAt'])) {
        unset($result[$name]['published']);
    }
    $manager->clear();
}
$flags = JSON_THROW_ON_ERROR | JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_SLASHES | JSON_PRETTY_PRINT;
file_put_contents("$data/records.json", json_encode($result, $flags) . "\n");
