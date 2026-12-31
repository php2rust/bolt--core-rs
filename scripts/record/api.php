<?php

// Records answers of the API for tests/data/api. Each case is a list of
// requests with a new copy of the database.
// Usage: php api.php SITE REPOSITORY

declare(strict_types=1);

use App\Kernel;
use Symfony\Component\HttpFoundation\Request;

[, $site, $repository] = $argv;
require $site . '/vendor/autoload.php';
(new Symfony\Component\Dotenv\Dotenv())->bootEnv($site . '/.env');
$copy = sys_get_temp_dir() . '/api.sqlite';
putenv('DATABASE_URL=' . $_SERVER['DATABASE_URL'] = $_ENV['DATABASE_URL'] = 'sqlite:///' . $copy);

$get = static fn (string $path, array $headers = []): array => ['GET', $path, $headers, null];
// The tests give the same password to this user.
$basic = ['Authorization' => 'Basic ' . base64_encode('admin:example')];
$json = $basic + ['Content-Type' => 'application/json'];
$query = static fn (string $query, array $headers = []): array => [
    'POST', '/api/graphql', $headers + ['Content-Type' => 'application/json'], json_encode(['query' => $query]),
];
$cases = [];
foreach (['json', 'jsonld', 'jsonapi'] as $format) {
    foreach (['contents/2', 'contents/40', 'contents/9', 'fields/30', 'relations/2', 'contents?id[]=5&id[]=7',
        'contents?contentType=pages&page=2', 'fields?name=slug&content=5', 'relations?page=2', 'contents?page=0',
        'contents/5/fields?page=1', 'errors/404'] as $path) {
        [$path, $parameters] = explode('?', $path) + [1 => null];
        $cases["$format of $path?$parameters"] = [$get("/api/$path.$format" . ($parameters ? "?$parameters" : ''))];
    }
}
$cases['include'] = [$get('/api/relations.jsonapi?include=toContent')];
$cases['words of a record'] = [$get('/api/contexts/Content')];
$cases['names of the resources'] = [$get('/api/docs', ['Accept' => 'application/json, */*'])];
foreach (['*/*', 'application/ld+json', 'application/*+json', 'text/html', 'application/json;q=0.1, application/ld+json',
    'application/json; version=1', '*', 'image/png', 'Application/LD+JSON', ',', 'application/problem+json'] as $accept) {
    $cases["Accept: $accept"] = [$get('/api/relations/2', ['Accept' => $accept]), $get('/api/relations/0', ['Accept' => $accept])];
}
foreach (['contents/2', 'fields/30', 'relations/2', 'contents/9999'] as $path) {
    $cases["DELETE $path"] = [['DELETE', "/api/$path", $basic, null], $get("/api/$path"), $get('/api/relations')];
    $cases["DELETE $path without a user"] = [['DELETE', "/api/$path", [], null], $get("/api/$path")];
}
foreach (['{', '5', 'null', '{"status":5}', '{"createdAt":"garbage"}', '{"fields":5}', '{"id":4}'] as $body) {
    $cases["PUT $body"] = [['PUT', '/api/contents/2', $json, $body], $get('/api/contents/2')];
}
$cases['PUT of a relation without records'] = [['PUT', '/api/relations/2', $json, '{"fromContent":"/api/contents/9999"}']];
$cases['PUT as text'] = [['PUT', '/api/contents/2', ['Content-Type' => 'text/plain'] + $basic, 'x']];
foreach ([
    '{content(id:"/api/contents/2"){id _id contentType status createdAt fieldValues taxonomyValues authorName extras}}',
    '{contents(first:2,after:"MQ=="){totalCount edges{cursor node{id}} pageInfo{endCursor startCursor hasNextPage hasPreviousPage}}}',
    '{contents(last:2,contentType:"pages"){totalCount edges{cursor node{id}} pageInfo{endCursor startCursor hasNextPage hasPreviousPage}}}',
    '{contents(before:"NQ=="){edges{cursor} pageInfo{endCursor startCursor hasNextPage hasPreviousPage}}}',
    '{node(id:"/api/relations/2"){__typename id ... on Relation{toContent{id}}}}',
    '{content(id:"/api/contents/9999"){id}}',
    '{field(id:"/api/fields/30"){name type definition}}',
    'mutation{delete_relationRelation(input:{id:"/api/relations/2",fromContent:"/api/contents/40",toContent:"/api/contents/10",position:0,clientMutationId:"m"}){relation{id} clientMutationId}}',
] as $text) {
    $cases["GraphQL $text"] = [$query($text, $basic), $get('/api/relations/2')];
}
$cases['GraphQL change without a user'] = [
    $query('mutation{delete_relationRelation(input:{id:"/api/relations/2",fromContent:"x",toContent:"x",position:0}){relation{id}}}'),
];
$cases['GraphQL without a query'] = [$get('/api/graphql'), ['POST', '/api/graphql', ['Content-Type' => 'application/json'], '{']];

// `FileExtrasTrait` reads the address of the site from the globals.
$_SERVER = ['HTTP_HOST' => 'localhost', 'SERVER_PORT' => 80] + $_SERVER;

$recorded = [];
$hash = password_hash('example', PASSWORD_BCRYPT, ['cost' => 4]);
foreach ($cases as $name => $requests) {
    copy($site . '/var/data/bolt.sqlite', $copy);
    (new PDO('sqlite:' . $copy))->exec("UPDATE bolt_user SET password = '$hash' WHERE username = 'admin'");
    $answers = [];
    foreach ($requests as [$method, $path, $headers, $body]) {
        $kernel = new Kernel('prod', false);
        $request = Request::create('http://localhost' . $path, $method, content: $body);
        $request->headers->remove('Accept-Language');
        $request->headers->set('Accept', '*/*');
        $request->headers->remove('Content-Type');
        $request->headers->add($headers);
        if (isset($headers['Authorization'])) {
            $request->server->add(['PHP_AUTH_USER' => 'admin', 'PHP_AUTH_PW' => 'example']);
            $request->headers->add(['PHP_AUTH_USER' => 'admin', 'PHP_AUTH_PW' => 'example']);
        }
        $response = $kernel->handle($request);
        $kept = array_intersect_key($response->headers->all(), array_flip(['content-type', 'allow', 'link', 'content-location', 'etag', 'www-authenticate']));
        $answers[] = [
            'method' => $method,
            'path' => $path,
            'headers' => $headers,
            'body' => $body,
            'status' => $response->getStatusCode(),
            'answer' => array_map(static fn (array $values): string => implode(', ', $values), $kept),
            'content' => preg_replace('/token=[^"\\\\]+/', 'token=', (string) $response->getContent()),
        ];
        $kernel->shutdown();
    }
    $recorded[$name] = $answers;
}
@mkdir($repository . '/tests/data/api', recursive: true);
$flags = JSON_THROW_ON_ERROR | JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_SLASHES | JSON_PRETTY_PRINT;
file_put_contents($repository . '/tests/data/api/requests.json', json_encode($recorded, $flags) . "\n");
