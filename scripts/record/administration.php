<?php

// Records what the pages of the administration do with files: the pixels of
// smaller images, the sizes of drawings and the changes of translations, for
// tests/data/administration.
// Usage: php administration.php SITE REPOSITORY

declare(strict_types=1);

use League\Glide\ServerFactory;
use Symfony\Component\Translation\Dumper;
use Symfony\Component\Translation\Loader;
use Symfony\Component\Translation\Reader\TranslationReader;
use Symfony\Component\Translation\Writer\TranslationWriter;
use Translation\Common\Model\Message;
use Translation\SymfonyStorage\FileStorage;

[, $site, $repository] = $argv;
require $site . '/vendor/autoload.php';
$work = sys_get_temp_dir() . '/administration';
$write = static function (string $name, array $data) use ($repository): void {
    $flags = JSON_THROW_ON_ERROR | JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_SLASHES | JSON_PRETTY_PRINT;
    $file = $repository . '/tests/data/administration/' . $name . '.json';
    file_put_contents($file, json_encode($data, $flags) . "\n");
};
@mkdir($repository . '/tests/data/administration', recursive: true);
@mkdir($work . '/translations', recursive: true);

// The picture that `picture()` in tests/administration.rs makes too.
$picture = static function (int $width, int $height) use ($work): string {
    $image = imagecreatetruecolor($width, $height);
    imagealphablending($image, false);
    imagesavealpha($image, true);
    for ($y = 0; $y < $height; ++$y) {
        for ($x = 0; $x < $width; ++$x) {
            $alpha = $x + $y < 20 ? 127 : 0;
            $colour = imagecolorallocatealpha($image, intdiv($x * 255, $width), intdiv($y * 255, $height), $x * $y % 256, $alpha);
            imagesetpixel($image, $x, $y, $colour);
        }
    }
    $name = "{$width}x{$height}.png";
    imagepng($image, $work . '/' . $name);

    return $name;
};
$server = ServerFactory::create(['source' => $work, 'cache' => $work . '/cache']);
$cases = [];
foreach ([[61, 47], [40, 90]] as [$width, $height]) {
    $name = $picture($width, $height);
    foreach (['contain', 'max', 'fill', 'stretch', 'crop', 'crop-top-left', 'crop-25-75', 'crop-25-75-2', 'other'] as $fit) {
        foreach ([[30, 30], [100, 20], [100, 120], [30, 300]] as [$w, $h]) {
            $copy = imagecreatefromstring($server->getCache()->read($server->makeImage($name, ['w' => $w, 'h' => $h, 'fit' => $fit])));
            $pixels = '';
            for ($y = 0; $y < imagesy($copy); ++$y) {
                for ($x = 0; $x < imagesx($copy); ++$x) {
                    ['red' => $red, 'green' => $green, 'blue' => $blue, 'alpha' => $alpha] = imagecolorsforindex($copy, imagecolorat($copy, $x, $y));
                    // A PNG file has 8 bits for the transparency, GD has 7.
                    $pixels .= $alpha === 127 ? "\0\0\0" : chr($red) . chr($green) . chr($blue);
                }
            }
            $cases[] = [
                'original' => [$width, $height], 'width' => $w, 'height' => $h, 'fit' => $fit,
                'size' => [imagesx($copy), imagesy($copy)], 'pixels' => md5($pixels),
            ];
        }
    }
}
$write('thumbnails', $cases);

$cases = [];
foreach ([
    '<svg xmlns="http://www.w3.org/2000/svg" width="12" height="34"/>',
    '<svg width="12px" height="34mm"></svg>',
    '<svg width="1.5" height="34"/>',
    '<svg width="100%" height="34"/>',
    '<svg viewBox="0 0 12 34"/>',
    '<svg width="12"/>',
    '<svg width="" height="34"/>',
    '<svg width="-12" height="34"/>',
    '<svg width=" 12" height="34"/>',
    '<svg width="px" height="34"/>',
    '<SVG width="12" height="34"/>',
    '<svg WIDTH="12" HEIGHT="34"/>',
    '<s:svg xmlns:s="http://www.w3.org/2000/svg" width="12" height="34"/>',
    '<html width="12" height="34"/>',
    '<html><svg width="12" height="34"/></html>',
    '<?xml version="1.0"?><!-- text --><!DOCTYPE svg><svg width="12" height="34"/>',
    "<svg width='12' height='34'>",
    "<!-- text -->\n<svg width='12' height='34'>text",
    "\n<svg width='12' height='34'>",
    ' <svg width="12" height="34"/>',
    "\u{feff}<svg width='12' height='34'>",
    'text',
    '',
] as $contents) {
    file_put_contents($work . '/drawing.svg', $contents);
    $size = @getimagesize($work . '/drawing.svg');
    $cases[] = ['contents' => $contents, 'size' => $size === false ? null : [$size[0], $size[1]]];
}
$write('drawings', $cases);

$reader = new TranslationReader();
$writer = new TranslationWriter();
$xliff = new Loader\XliffFileLoader();
foreach ([
    'xlf' => [$xliff, new Dumper\XliffFileDumper()],
    'yaml' => [new Loader\YamlFileLoader(), new Dumper\YamlFileDumper('yaml')],
    'json' => [new Loader\JsonFileLoader(), new Dumper\JsonFileDumper()],
    'po' => [new Loader\PoFileLoader(), new Dumper\PoFileDumper()],
    'csv' => [new Loader\CsvFileLoader(), new Dumper\CsvFileDumper()],
    'ini' => [new Loader\IniFileLoader(), new Dumper\IniFileDumper()],
] as $format => [$loader, $dumper]) {
    $reader->addLoader($format, $loader);
    $writer->addDumper($format, $dumper);
}
$folder = $work . '/translations';
$unit = '<unit id="a" name="cart"><notes><note category="state">new</note></notes><segment><source>cart</source><target>Cart</target></segment></unit>';
$old = <<<'XLF'
    <?xml version="1.0" encoding="utf-8"?>
    <xliff xmlns="urn:oasis:names:tc:xliff:document:2.0" version="2.0" srcLang="en" trgLang="en"><file id="shop.en">UNIT</file></xliff>
    XLF;
$files = [
    'shop.en.xlf' => str_replace('UNIT', $unit, $old),
    'shop.de.yaml' => "cart: Wagen\nmore:\n    two: Zwei\n",
    'shop.fr.json' => '{"cart": "Panier", "more": {"two": "Deux"}}',
    'shop.it.po' => "msgid \"\"\nmsgstr \"\"\n\nmsgid \"cart\"\nmsgstr \"Carrello\"\n",
    'shop.pl.csv' => "cart;Koszyk\n",
    'shop.es.ini' => "cart = \"Carro\"\n",
    'shop+intl-icu.cs.xlf' => str_replace(['UNIT', 'trgLang="en"'], [$unit, 'trgLang="cs"'], $old),
];
$texts = ['new.key' => 'É <b> & "x"', 'cart' => 'Other', 'more.two' => " a ]]> b \n c "];
$cases = [];
foreach (['en', 'de', 'fr', 'it', 'pl', 'es', 'cs', 'hu'] as $locale) {
    foreach (['create', 'update', 'delete'] as $change) {
        foreach ($texts as $key => $text) {
            if ([$locale, $change, $key] === ['cs', 'update', 'cart']) {
                // Two files then have the message, and PHP reads them in the
                // sequence of the file system.
                continue;
            }
            array_map(unlink(...), glob($folder . '/*'));
            foreach ($files as $name => $contents) {
                file_put_contents($folder . '/' . $name, $contents);
            }
            $storage = new FileStorage($writer, $reader, [$folder]);
            $message = new Message($key, 'shop', $locale, $text);
            $change === 'delete' ? $storage->delete($locale, 'shop', $key) : $storage->$change($message);
            $changed = [];
            foreach (glob($folder . '/*') as $path) {
                if (file_get_contents($path) !== ($files[basename($path)] ?? null)) {
                    $changed[] = basename($path);
                }
            }
            $after = (new FileStorage($writer, $reader, [$folder]));
            $catalogue = new Symfony\Component\Translation\MessageCatalogue($locale);
            $after->export($catalogue);
            $cases[] = [
                'locale' => $locale, 'change' => $change, 'key' => $key, 'text' => $text,
                'changed' => $changed, 'messages' => $catalogue->all('shop'),
                'notes' => $catalogue->getMetadata('cart', 'shop')['notes'] ?? null,
            ];
        }
    }
}
$write('translations', ['files' => $files, 'cases' => $cases]);
