-- What does not depend on the time and on the images.
SELECT
    content.id,
    content.content_type,
    content.status,
    author.username,
    (
        SELECT group_concat(name, ',') FROM (
            SELECT field.name || '=' || substr(coalesce(translation.value, ''), 1, 40) AS name
            FROM bolt_field field
            LEFT JOIN bolt_field_translation translation ON translation.translatable_id = field.id
            WHERE field.content_id = content.id AND field.name IN ('title', 'slug', 'selectfield', 'geolocation')
            ORDER BY field.id, translation.locale
        )
    ),
    (SELECT count(*) FROM bolt_field field WHERE field.content_id = content.id),
    (
        SELECT group_concat(name, ',') FROM (
            SELECT taxonomy.slug AS name
            FROM bolt_taxonomy_content link
            JOIN bolt_taxonomy taxonomy ON taxonomy.id = link.taxonomy_id
            WHERE link.content_id = content.id
            ORDER BY taxonomy.id
        )
    ),
    (
        SELECT group_concat(name, ',') FROM (
            SELECT relation.to_content_id AS name
            FROM bolt_relation relation
            WHERE relation.from_content_id = content.id
            ORDER BY relation.id
        )
    )
FROM bolt_content content
LEFT JOIN bolt_user author ON author.id = content.author_id
ORDER BY content.id
