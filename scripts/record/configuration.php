<?php

// Records what the configuration parsers of Bolt make of the test sites, for
// tests/data/configuration. Usage: php configuration.php SITE REPOSITORY

declare(strict_types=1);

use Bolt\Collection\DeepCollection;
use Bolt\Configuration\Parser\ContentTypesParser;
use Bolt\Configuration\Parser\GeneralParser;
use Bolt\Configuration\Parser\MenuParser;
use Bolt\Configuration\Parser\PermissionsParser;
use Bolt\Configuration\Parser\TaxonomyParser;
use Bolt\Configuration\Parser\ThemeParser;

[, $site, $repository] = $argv;
require $site . '/vendor/autoload.php';

const LOCALES = 'en|nl|es|fr|de|pl|it|hu|pt_BR|ja|nb|nn|nl_NL|nl_BE|is|ru|cs|bg';

foreach (glob($repository . '/tests/sites/*', GLOB_ONLYDIR) as $folder) {
    try {
        $general = (new GeneralParser($folder))->parse();
        $config = [
            'general' => $general,
            'taxonomies' => (new TaxonomyParser($folder))->parse(),
            'contenttypes' => (new ContentTypesParser($folder, $general, 'en', LOCALES))->parse(),
            'menu' => (new MenuParser($folder))->parse(),
            'theme' => (new ThemeParser($folder, $folder . '/public/theme/' . $general['theme']))->parse(),
            'permissions' => (new PermissionsParser($folder))->parse(),
        ];
        $result = DeepCollection::deepMake($config)->toArray();
    } catch (Bolt\Exception\ConfigurationException $exception) {
        $result = ['error' => $exception->getMessage()];
    }
    $flags = JSON_THROW_ON_ERROR | JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_SLASHES | JSON_PRETTY_PRINT;
    file_put_contents($repository . '/tests/data/configuration/' . basename($folder) . '.json', json_encode($result, $flags) . "\n");
}
