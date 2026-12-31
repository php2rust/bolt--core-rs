<?php

// Records the documents of the API that are the same for all sites, for
// data/api.
// Usage: php api_documents.php SITE REPOSITORY

declare(strict_types=1);

use App\Kernel;
use Symfony\Component\HttpFoundation\Request;

[, $site, $repository] = $argv;
require $site . '/vendor/autoload.php';
(new Symfony\Component\Dotenv\Dotenv())->bootEnv($site . '/.env');
$kernel = new Kernel('prod', false);
$documents = [
    'resources' => ['docs', 'application/json, */*'],
    'documentation' => ['docs.jsonld', '*/*'],
    'openapi' => ['docs.jsonopenapi', '*/*'],
];
foreach (['Content', 'Field', 'Relation', 'Error', 'ConstraintViolation', 'ConstraintViolationList', 'Entrypoint'] as $name) {
    $documents['context_' . strtolower($name)] = ['contexts/' . $name, '*/*'];
}
@mkdir($repository . '/data/api', recursive: true);
$flags = JSON_THROW_ON_ERROR | JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_SLASHES | JSON_PRETTY_PRINT;
foreach ($documents as $file => [$path, $accept]) {
    $request = Request::create('http://localhost/api/' . $path, server: ['HTTP_ACCEPT' => $accept]);
    $response = $kernel->handle($request);
    if ($response->getStatusCode() !== 200) {
        throw new RuntimeException($path . ': ' . $response->getStatusCode());
    }
    $document = json_decode($response->getContent(), flags: JSON_THROW_ON_ERROR);
    file_put_contents("$repository/data/api/$file.json", json_encode($document, $flags) . "\n");
    $kernel->shutdown();
}
