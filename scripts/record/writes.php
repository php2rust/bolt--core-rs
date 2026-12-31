<?php

// Records what the listeners of Bolt change when records are stored, for
// tests/data/records/writes.json. It works on a copy of the database.
// Usage: php writes.php SITE REPOSITORY

declare(strict_types=1);

use Bolt\Collection\DeepCollection;
use Bolt\Configuration\Content\ContentType;
use Bolt\Entity\Content;
use Bolt\Event\Subscriber\EntityServiceProvider;
use Symfony\Component\Dotenv\Dotenv;
use Symfony\Component\HttpFoundation\Request;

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
$general = (new Bolt\Configuration\Parser\GeneralParser($site))->parse();
$parser = new Bolt\Configuration\Parser\ContentTypesParser($site, $general, 'en', 'en|nl|es|pt_BR');
$types = DeepCollection::deepMake($parser->parse());

/** Stores a record, changes it, and gives it as the database then has it. */
$write = static function (string $type, array $values, array $changes = []) use ($manager, $types): array {
    $record = new Content(ContentType::factory($type, $types));
    $record->setStatus('published');
    foreach ([$values, $changes] as $step) {
        foreach ($step as $name => $value) {
            $record->setFieldValue($name, $value);
        }
        $manager->persist($record);
        $manager->flush();
    }
    $id = $record->getId();
    $manager->clear();
    $record = $manager->find(Content::class, $id);
    $fields = [];
    foreach ($record->getRawFields() as $field) {
        $fields[$field->getName()] = $field->getValue();
    }

    return [
        'id' => $id,
        'author' => $record->getAuthor()->getUsername(),
        'published' => $record->getPublishedAt() !== null,
        'fields' => $fields,
    ];
};

$taken = $manager->find(Content::class, 29)->getSlug();
$html = '<p onclick="x()">Hello <script>alert(1)</script><b>you</b></p>';
$result = [
    'taken_slug' => $write('entries', ['title' => 'One', 'slug' => $taken]),
    'taken_again' => $write('entries', ['title' => 'Two', 'slug' => $taken]),
    'taken_in_other_type' => $write('pages', ['title' => 'Three', 'slug' => $taken]),
    'without_slug' => $write('entries', ['title' => 'Four']),
    'unsafe_html' => $write('entries', ['title' => $html, 'slug' => 'five', 'body' => $html]),
    'unsafe_change' => $write('entries', ['title' => 'Six', 'slug' => 'six', 'body' => 'x'], ['title' => $html, 'body' => $html]),
];
$flags = JSON_THROW_ON_ERROR | JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_SLASHES | JSON_PRETTY_PRINT;
file_put_contents($repository . '/tests/data/records/writes.json', json_encode($result, $flags) . "\n");
