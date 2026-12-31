<?php

/**
 * Records the schema of Bolt's GraphQL API in `data/api/schema.graphql`.
 *
 *     php scripts/record/graphql_schema.php SITE REPOSITORY
 *
 * SITE is a Bolt project with its packages, APP_ENV and DATABASE_URL.
 */

use GraphQL\Utils\SchemaPrinter;
use Symfony\Component\Dotenv\Dotenv;

[, $site, $repository] = $argv;
require $site . '/vendor/autoload.php';
(new Dotenv())->usePutenv()->bootEnv($site . '/.env');
$kernel = new App\Kernel($_SERVER['APP_ENV'], false);
$kernel->boot();
$services = (new ReflectionMethod($kernel, 'getContainer'))->invoke($kernel);
$schema = $services->get('api_platform.graphql.action.entrypoint');
$builder = (new ReflectionProperty($schema, 'schemaBuilder'))->getValue($schema);
file_put_contents($repository . '/data/api/schema.graphql', SchemaPrinter::doPrint($builder->getSchema()));
