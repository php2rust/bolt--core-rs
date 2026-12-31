<?php

// Records which addresses embed/embed reads for a page, and what it makes of
// the answers, for tests/data/embeds.json. The answers are those in this file,
// so that no other site takes part.
// Usage: php embed_answers.php SITE REPOSITORY

declare(strict_types=1);

use Embed\Embed;
use Embed\Http\Crawler;
use Embed\Http\UrlPolicy;
use Nyholm\Psr7\Response;
use Psr\Http\Client\ClientInterface;
use Psr\Http\Message\RequestInterface;
use Psr\Http\Message\ResponseInterface;

[, $site, $repository] = $argv;
require $site . '/vendor/autoload.php';

final class Sites implements ClientInterface
{
    public array $read = [];

    public function __construct(private readonly array $pages)
    {
    }

    public function sendRequest(RequestInterface $request): ResponseInterface
    {
        $address = (string) $request->getUri();
        $this->read[] = $address;
        $page = $this->pages[$address] ?? $this->pages['*'] ?? [];
        $headers = array_filter(['Content-Type' => $page['type'] ?? 'text/html', 'Content-Location' => $page['location'] ?? null]);
        return new Response(200, $headers, mb_convert_encoding($page['body'] ?? '', $page['encoding'] ?? 'UTF-8', 'UTF-8'));
    }
}

$link = fn (string $address, string $type = 'application/json+oembed', string $more = ''): string => "<html><head><title>A</title><link rel=\"alternate\" type=\"{$type}\" href=\"{$address}\"{$more}></head><body>B</body></html>";
$data = ['body' => '{"title": "T", "html": "<p>É</p>", "width": 10, "ratio": 1.50, "nothing": null, "list": [1, {"a": true}]}'];
$page = 'https://example.com/a/b?c=d';
$with = fn (string $body, array $more = []): array => ['*' => $data, $page => ['body' => $body] + $more];

$cases = [];
// The sites that the package knows.
foreach ([
    'https://www.youtube.com/watch?v=dQw4w9WgXcQ', 'https://youtu.be/dQw4w9WgXcQ?t=3', 'https://www.youtube.com/playlist?list=PL1', 'https://www.youtube.com/shorts/abc',
    'https://vimeo.com/76979871', 'https://player.vimeo.com/video/76979871', 'https://VIMEO.com/76979871#t=1', 'https://soundcloud.com/a/b', 'https://open.spotify.com/track/abc',
    'https://www.flickr.com/photos/a/123/', 'https://flic.kr/p/abc', 'https://www.dailymotion.com/video/x1', 'https://www.ted.com/talks/a_b', 'https://codepen.io/a/pen/b',
    'https://twitter.com/bolt/status/1234567', 'https://mobile.twitter.com/bolt/statuses/1234567?s=20', 'https://x.com/bolt/status/1234567/photo/1', 'https://twitter.com/bolt', 'https://x.com/bolt',
    'https://www.instagram.com/p/abc/', 'https://www.instagram.com/accounts/login/?next=/p/abc/',
    'https://www.facebook.com/a/videos/1/', 'https://www.facebook.com/video.php?v=1', 'https://www.facebook.com/a/reel/1', 'https://www.facebook.com/a/posts/1', 'https://www.facebook.com/photo.php?fbid=1',
    'https://www.facebook.com/a', 'https://www.facebook.com/login/?next=https%3A%2F%2Fwww.facebook.com%2Fa%2Fposts%2F1', 'https://notfacebook.com/a/posts/1',
    'https://music.163.com/#/song?id=5', 'https://music.163.com/#/m/playlist?id=5', 'https://example.com/#/song?id=5',
    'https://example.com', 'https://example.com/ä b?q=ü&x=%C3%A4#part', 'http://example.com:80/', 'http://example.com:8080/A/../b//c', 'HTTPS://EXAMPLE.COM/A',
    'https://www.reddit.com/r/a/comments/b/c', 'https://giphy.com/gifs/a', 'https://www.slideshare.net/a/b', 'https://www.tiktok.com/@a/video/1', 'https://speakerdeck.com/a/b', 'https://issuu.com/a/docs/b',
    'https://www.kickstarter.com/projects/a/b', 'https://imgur.com/a/b', 'https://www.mixcloud.com/a/b', 'https://sketchfab.com/models/a', 'https://observablehq.com/@a/b',
] as $address) {
    $cases['page ' . $address] = [$address, ['*' => $data]];
}
// The links in a page.
foreach ([
    'full' => $link('https://api.example.com/o?url=a%20b&amp;x[]=1&amp;x[]=2&amp;e='), 'without a query' => $link('https://api.example.com/o'), 'other site' => $link('//api.example.com/o?a=1'),
    'path' => $link('/o?a=1'), 'relative path' => $link('../o/./p/?a=1'), 'only a query' => $link('?a=1'), 'only a part' => $link('#a'), 'empty' => $link(''), 'spaces' => $link(' https://api.example.com/o '),
    'other scheme' => $link('ftp://api.example.com/o'), 'script' => $link('javascript:alert(1)'), 'text type' => $link('/o', 'text/json+oembed'), 'capitals' => $link('/o', 'Application/JSON+OEMBED'),
    'no value' => '<link rel=alternate type=application/json+oembed><link rel=alternate type=application/json+oembed href=/second>', 'XML first' => $link('/x', 'application/xml+oembed') . $link('/j'),
    'letters' => $link('/ö/é?ü=ñ'), 'jsessionid' => $link('/o;jsessionid=1?a=1'), 'two slashes' => $link('/a//b///c'), 'feed' => $link('/o', 'application/rss+xml'),
    'in the body' => '<body><p>A<div><LINK REL="Alternate" TYPE="application/json+oembed" HREF="/body"></div>', 'broken' => '<html><head><link rel="alternate" type="application/json+oembed" href="/a"', 'user' => $link('https://a:b@api.example.com/o'),
    'port' => $link('https://api.example.com:8443/o'), 'comment' => '<!-- ' . $link('/o') . ' -->', 'two types' => $link('/o', 'application/json+oembed', ' rel="other"'),
] as $name => $body) {
    $cases['link ' . $name] = [$page, $with($body)];
}
// A page that leads to another page.
$refresh = fn (string $content): string => "<html><head><meta http-equiv=\"Refresh\" content=\"{$content}\"></head></html>";
foreach ([
    'full' => $refresh('0; url=https://vimeo.com/76979871'), 'path' => $refresh("3;URL='/other'"), 'no address' => $refresh('5'), 'entities' => $refresh('0; url=/a?b=1&amp;amp;c=2'), 'script' => $refresh('0;url=javascript:alert(1)'),
    'user' => $refresh('0;url=https://a:b@example.com/'), 'link and refresh' => str_replace('</head>', '<meta http-equiv="refresh" content="0;url=/other"></head>', $link('/o')),
] as $name => $body) {
    $cases['refresh ' . $name] = [$page, $with($body)];
}
$cases['refresh to a page with a link'] = [$page, [$page => ['body' => $refresh('0;url=/other')], 'https://example.com/other' => ['body' => $link('/data')], 'https://example.com/data' => $data]];
$cases['refresh to a page with a refresh'] = [$page, [$page => ['body' => $refresh('0;url=/other')], 'https://example.com/other' => ['body' => $refresh('0;url=/third')], '*' => $data]];
// Other addresses and encodings of a page.
$cases['location of the contents'] = [$page, [$page => ['body' => $link('o'), 'location' => 'https://other.example.com/x/y'], '*' => $data]];
$cases['location of a known site'] = [$page, [$page => ['location' => 'https://vimeo.com/76979871'], '*' => $data]];
$cases['location of an unknown site'] = ['https://vimeo.com/76979871', ['https://vimeo.com/76979871' => ['location' => 'https://example.com/x'], '*' => $data]];
foreach (['text/html; charset=ISO-8859-1' => 'ISO-8859-1', 'text/html; charset="windows-1251"' => 'Windows-1251', 'text/html; charset=nothing' => 'UTF-8', 'text/html;charset=Shift_JIS' => 'SJIS'] as $type => $encoding) {
    $cases['encoding ' . $type] = [$page, $with($link($encoding === 'SJIS' ? '/日本' : ($encoding === 'Windows-1251' ? '/я' : '/é')), ['type' => $type, 'encoding' => $encoding])];
}
$cases['encoding in the page'] = [$page, $with('<meta charset="iso-8859-1">' . $link('/é'), ['encoding' => 'ISO-8859-1'])];
// The answers.
$xml = '<?xml version="1.0" encoding="utf-8" standalone="yes"?>';
foreach ([
    'list' => ['/o', '[1, 2]'], 'text' => ['/o', '"a"'], 'empty' => ['/o', ''], 'empty object' => ['/o', '{}'], 'broken' => ['/o', '{"a": '], 'XML as JSON' => ['/o', $xml . '<oembed><a>1</a></oembed>'],
    'XML by format' => ['/o?format=XML', $xml . "\n<oembed>\n <title> A &amp; B </title><html>&lt;p&gt;C&lt;/p&gt;</html><html>last</html><empty/><deep>x<y>z</y>w</deep><c><![CDATA[<b>D</b>]]></c></oembed>\n"],
    'XML by name' => ['/o.xml', '<oembed><title>É</title></oembed>'], 'XML that is broken' => ['/o.xml', '<oembed><title>A</oembed>'], 'XML without elements' => ['/o.xml', '<oembed>A</oembed>'],
    'XML with a type' => ['/o.xml', '<!DOCTYPE oembed SYSTEM "oembed.dtd"><oembed><title>A</title></oembed>'], 'JSON as XML' => ['/o.xml', '{"a": 1}'], 'XML with a comment' => ['/o.xml', '<oembed><!-- a --><title>A<!-- b -->B</title></oembed>'],
] as $name => [$address, $body]) {
    $cases['answer ' . $name] = [$page, [$page => ['body' => $link($address)], '*' => ['body' => $body]]];
}

$result = [];
foreach ($cases as $name => [$address, $pages]) {
    $sites = new Sites($pages);
    $crawler = new Crawler($sites);
    $crawler->setUrlPolicy(UrlPolicy::default()->withResolver(fn (): array => ['93.184.215.14']));
    $case = ['name' => $name, 'address' => $address, 'pages' => $pages];
    try {
        $case['data'] = (new Embed($crawler))->get($address)->getOEmbed()->all();
    } catch (Throwable $error) {
        $case['error'] = $error->getMessage();
    }
    // A question without an answer is sent again for each use of the answer.
    $case['read'] = array_values(array_unique($sites->read));
    $result[] = $case;
}
$flags = JSON_THROW_ON_ERROR | JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_SLASHES | JSON_PRETTY_PRINT | JSON_PRESERVE_ZERO_FRACTION;
file_put_contents($repository . '/tests/data/embeds.json', json_encode($result, $flags) . "\n");
