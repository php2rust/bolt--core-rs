<?php

// Records what the entities and the repositories of Bolt give for the
// database of the reference site, for tests/data/records.
// Usage: php records.php SITE REPOSITORY

declare(strict_types=1);

use Bolt\Collection\DeepCollection;
use Bolt\Configuration\Content\ContentType;
use Bolt\Entity\Content;
use Bolt\Entity\Field;
use Bolt\Entity\Media;
use Bolt\Entity\Relation;
use Bolt\Entity\User;
use Bolt\Event\Subscriber\EntityServiceProvider;
use Doctrine\ORM\Mapping\ClassMetadata;
use Doctrine\ORM\Tools\SchemaTool;
use Pagerfanta\Pagerfanta;
use Symfony\Component\Dotenv\Dotenv;
use Symfony\Component\HttpFoundation\Request;

[, $site, $repository] = $argv;
require $site . '/vendor/autoload.php';
(new Dotenv())->bootEnv($site . '/.env');

/** The kernel for one language, with a request as a visitor sends it. */
function boot(string $locale): App\Kernel
{
    $kernel = new App\Kernel('prod', false);
    $kernel->boot();
    $request = Request::create('http://localhost/');
    $request->setLocale($locale);
    $kernel->getContainer()->get('request_stack')->push($request);
    // The entities get their services at the start of a request.
    foreach ($kernel->getContainer()->get('event_dispatcher')->getListeners('kernel.request') as $listener) {
        if (is_array($listener) && $listener[0] instanceof EntityServiceProvider) {
            $listener();
        }
    }

    return $kernel;
}

function store(string $name, array $data): void
{
    $flags = JSON_THROW_ON_ERROR | JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_SLASHES | JSON_PRETTY_PRINT;
    file_put_contents($GLOBALS['repository'] . "/tests/data/records/$name.json", json_encode($data, $flags) . "\n");
}

function record(Content $content): array
{
    $fields = $taxonomies = [];
    foreach ($content->getFields() as $field) {
        $fields[$field->getName()] = [
            'type' => $field->getType(),
            'locale' => $field->getCurrentLocale(),
            'label' => $field->getDefinition()->get('label'),
            'text' => (string) $field,
            'value' => $field->getApiValue(),
        ];
    }
    foreach ($content->getTaxonomies() as $taxonomy) {
        $taxonomies[] = $taxonomy->getTaxonomyTypeSlug() . '/' . $taxonomy->getSlug();
    }

    return [
        'text' => (string) $content,
        'type' => $content->getContentTypeSlug(),
        'singular' => $content->getContentTypeSingularName(),
        'status' => $content->getStatus(),
        'slug' => $content->getSlug(),
        'author' => $content->getAuthor()?->getDisplayName(),
        'published' => $content->getPublishedAt()?->format('c'),
        'fields' => $fields,
        'taxonomies' => $taxonomies,
    ];
}

function identifiers(mixed $result): mixed
{
    return match (true) {
        $result instanceof Pagerfanta => [
            'total' => $result->getNbResults(),
            'pages' => $result->getNbPages(),
            'items' => identifiers(iterator_to_array($result)),
        ],
        is_array($result) => array_map(identifiers(...), array_values($result)),
        $result === null => null,
        default => $result->getId(),
    };
}

foreach (['en', 'nl'] as $locale) {
    $manager = boot($locale)->getContainer()->get('doctrine')->getManager();
    $count = $records = [];
    foreach ($manager->getRepository(Content::class)->findBy([], ['id' => 'ASC']) as $content) {
        $type = $content->getContentTypeSlug();
        $count[$type] = ($count[$type] ?? 0) + 1;
        if ($count[$type] <= 2) {
            $records[$content->getId()] = record($content);
        }
    }
    store("records-$locale", $records);
}

$manager = boot('en')->getContainer()->get('doctrine')->getManager();
$tables = array_filter(
    $manager->getMetadataFactory()->getAllMetadata(),
    static fn (ClassMetadata $class): bool => str_starts_with($class->getName(), 'Bolt\\'),
);
store('schema', (new SchemaTool($manager))->getCreateSchemaSql(array_values($tables)));
$general = (new Bolt\Configuration\Parser\GeneralParser($site))->parse();
$parser = new Bolt\Configuration\Parser\ContentTypesParser($site, $general, 'en', 'en|nl|es|pt_BR');
$types = DeepCollection::deepMake($parser->parse());
$taxonomies = DeepCollection::deepMake((new Bolt\Configuration\Parser\TaxonomyParser($site))->parse());
$content = $manager->getRepository(Content::class);
$fields = $manager->getRepository(Field::class);
$relations = $manager->getRepository(Relation::class);
$users = $manager->getRepository(User::class);
$media = $manager->getRepository(Media::class);
$some = $types->only('entries', 'pages');
$related = $manager->getRepository(Relation::class)->findOneBy([], ['id' => 'ASC']);
[$from, $to] = [$related->getFromContent(), $related->getToContent()];
$middle = $content->findBy(['contentType' => 'entries', 'status' => 'published'], ['id' => 'ASC'])[5];
$image = $media->findOneBy([], ['id' => 'ASC']);
$category = $manager->getRepository(Bolt\Entity\Taxonomy::class)->findOneBy(['type' => 'categories'], ['id' => 'ASC']);

store('input', [
    'from' => $from->getId(),
    'to' => $to->getId(),
    'middle' => $middle->getId(),
    'slug' => $middle->getSlug(),
    'word' => 'Lorem ipsum',
    'file' => $image->getFilenamePath(),
    'category' => $category->getSlug(),
]);
store('queries', array_map(identifiers(...), [
    'for_taxonomy' => $content->findForTaxonomy(1, $taxonomies->get('categories'), $category->getSlug(), 4),
    'for_taxonomy_all' => $content->findForTaxonomy(1, $taxonomies->get('categories'), $category->getSlug(), 4, false),
    'latest' => $content->findLatest($some, 2, 5),
    'search' => $content->searchNaive('Lorem ipsum', 1, 200, $some),
    'search_all' => $content->searchNaive('Lorem ipsum', 1, 200, $some, false),
    'search_quote' => $content->searchNaive('"é', 1, 200, $some),
    'by_id' => $content->findOneById(3),
    'by_slug' => $content->findOneBySlug($middle->getSlug()),
    'by_slug_in_type' => $content->findOneBySlug($middle->getSlug(), ContentType::factory('entries', $types)),
    'by_slug_in_other_type' => $content->findOneBySlug($middle->getSlug(), ContentType::factory('pages', $types)),
    'by_field_value' => $content->findOneByFieldValue('slug', $middle->getSlug()),
    'next' => $content->findAdjacentBy('id', 'next', $middle->getId(), 'entries'),
    'previous' => $content->findAdjacentBy('id', 'previous', $middle->getId(), 'entries'),
    'next_by_date' => $content->findAdjacentBy('publishedAt', 'next', $middle->getPublishedAt()),
    'fields_by_slug' => $fields->findAllBySlug($middle->getSlug()),
    'relations' => $relations->findRelations($from, null),
    'relations_from' => $relations->findRelations($from, null, null, false, 'from'),
    'relations_to' => $relations->findRelations($to, null, null, false, 'to'),
    'relations_named' => $relations->findRelations($from, $to->getContentTypeSlug(), 1),
    'first_relation' => $relations->findFirstRelation($to, null),
    'relation_between' => $relations->findRelation($to, $from),
    'media' => $media->findOneByFullFilename($image->getFilenamePath()),
    'user_by_name' => $users->findOneByUsername('jane_chief'),
    'user_by_credentials' => $users->findOneByCredentials('JANE_chief'),
    'users' => $users->findUsers('%o%', '-username'),
    'first_admin' => $users->getFirstAdminUser(),
]));
