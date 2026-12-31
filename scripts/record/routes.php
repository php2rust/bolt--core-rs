<?php

// Writes the routes in the attributes of the controllers of Bolt to
// config/routes/*.yaml. Usage: php routes.php SITE REPOSITORY

declare(strict_types=1);

use Symfony\Bundle\FrameworkBundle\Routing\AttributeRouteControllerLoader;
use Symfony\Component\Config\FileLocator;
use Symfony\Component\Routing\Loader\AttributeDirectoryLoader;
use Symfony\Component\Routing\Loader\AttributeFileLoader;
use Symfony\Component\Routing\Route;
use Symfony\Component\Routing\RouteCollection;
use Symfony\Component\Yaml\Yaml;

[, $site, $repository] = $argv;
require $site . '/vendor/autoload.php';

$source = $site . '/vendor/bolt/core/src/Controller/';
$loader = new AttributeRouteControllerLoader();

$load = static function (string $path) use ($source, $loader): RouteCollection {
    return is_dir($source . $path)
        ? (new AttributeDirectoryLoader(new FileLocator(), $loader))->load($source . $path)
        : (new AttributeFileLoader(new FileLocator(), $loader))->load($source . $path);
};

$describe = static fn (Route $route): array => array_filter([
    'path' => $route->getPath(),
    'methods' => $route->getMethods(),
    'defaults' => $route->getDefaults(),
    'requirements' => $route->getRequirements(),
]);

$paths = [
    'frontend' => 'Frontend/',
    'backend' => 'Backend/',
    'async' => 'Backend/Async/',
    'images' => 'ImageController.php',
];
foreach ($paths as $name => $path) {
    $routes = $load($path)->all();
    if ($name === 'backend') {
        // These routes have a prefix of their own.
        $routes = array_diff_key($routes, $load($paths['async'])->all());
    }
    $routes = array_map($describe, $routes);
    $text = "# The routes in `src/Controller/{$path}`, written by scripts/record/routes.php.\n";
    file_put_contents("{$repository}/config/routes/{$name}.yaml", $text . Yaml::dump($routes, 3));
}
