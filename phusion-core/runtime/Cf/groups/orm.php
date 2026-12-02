<?php
/**
 * Cf runtime group: orm — ColdFusion ORM façade over Doctrine ORM.
 *
 * Enable via composer.libs.json `id=orm` (doctrine/orm) then composer install.
 * Configure with Application `this.ormsettings` / `\Cf\Orm::configure([...])`.
 *
 * Builtins: entityNew/Load/Save/Delete/Merge/Reload/Name/ToQuery/LoadAll/LoadByPK/LoadByExample,
 * ormExecuteQuery, ormFlush/All, ormClear/Close/CloseAllSession, ormReload, ormGetSession*,
 * ormEvictEntity/Collection/Queries. ORMSearch/Index → DB LIKE/FTS approx (no Lucene required).
 *
 * Persistent CFCs transpile to Doctrine attribute-mapped entities; you can also
 * `Orm::registerEntity(MyEntity::class, 'Alias')` and point `entityPaths` at a dir.
 *
 * @see specs/orm.md
 */
namespace Cf;

if (!\class_exists(OrmHql::class, false)) {
    $__cfOrmHql = __DIR__ . '/orm_hql.php';
    if (\is_file($__cfOrmHql)) {
        require_once $__cfOrmHql;
    }
    unset($__cfOrmHql);
}

if (\class_exists(\Doctrine\ORM\Id\AbstractIdGenerator::class)) {
    final class OrmUuidGenerator extends \Doctrine\ORM\Id\AbstractIdGenerator
    {
        public function generateId(\Doctrine\ORM\EntityManagerInterface $em, ?object $entity): string
        {
            return \bin2hex(\random_bytes(16));
        }
    }
}

if (\class_exists(\Doctrine\ORM\Mapping\ClassMetadataFactory::class)) {
    final class OrmClassMetadata extends \Doctrine\ORM\Mapping\ClassMetadata
    {
        public function newInstance(): object
        {
            $class = $this->getReflectionClass();
            if ($class !== null && $class->getAttributes(MetaAttr::class) !== []) {
                return Orm::newEntityInstance($this->name);
            }
            return parent::newInstance();
        }
    }

    final class OrmClassMetadataFactory extends \Doctrine\ORM\Mapping\ClassMetadataFactory
    {
        private \Doctrine\ORM\Configuration $cfConfiguration;

        public function getMetadataFor($className): \Doctrine\Persistence\Mapping\ClassMetadata
        {
            return parent::getMetadataFor(Orm::registeredEntityClass($className) ?? $className);
        }

        public function setEntityManager(\Doctrine\ORM\EntityManagerInterface $em): void
        {
            parent::setEntityManager($em);
            $this->cfConfiguration = $em->getConfiguration();
        }

        protected function newClassMetadataInstance($className): \Doctrine\ORM\Mapping\ClassMetadata
        {
            return new OrmClassMetadata($className, $this->cfConfiguration->getNamingStrategy(),
                $this->cfConfiguration->getTypedFieldMapper());
        }
    }
}

final class Orm
{
    use Attrs;

    private static ?\Doctrine\ORM\EntityManagerInterface $em = null;
    /** @var array<string,mixed> */
    private static array $settings = [];
    /** @var array<string,class-string> short name / entityName → FQCN */
    private static array $aliases = [];
    /** @var list<string> */
    private static array $entityPaths = [];
    /** @var \WeakMap<object, true>|null */
    private static ?\WeakMap $initializedEntities = null;
    private static bool $flushRegistered = false;
    private static bool $autoFlush = true;

    /** @param array<string,mixed> $settings */
    public static function configure(array $settings): void
    {
        foreach ($settings as $k => $v) {
            self::$settings[\strtolower((string) $k)] = $v;
        }
        if (isset(self::$settings['entitypaths'])) {
            $paths = self::$settings['entitypaths'];
            if (\is_string($paths)) {
                $paths = \preg_split('/\s*,\s*/', $paths) ?: [];
            }
            foreach (as_array($paths) as $p) {
                $p = (string) $p;
                if ($p !== '' && !\in_array($p, self::$entityPaths, true)) {
                    self::$entityPaths[] = $p;
                }
            }
        }
        $auto = self::$settings['automanagesession']
            ?? self::$settings['flushatrequestend']
            ?? true;
        self::$autoFlush = self::truthy($auto, true);
        // Rebuild EM on next use
        self::$em = null;
        self::maybeRegisterFlush();
    }

    /** @return list<string> distinct CF entity short names */
    public static function entityNameList(): array
    {
        $out = [];
        foreach (self::$aliases as $alias => $class) {
            if (!\is_string($alias) || \str_contains($alias, '\\')) {
                continue;
            }
            $out[\strtolower($alias)] = $alias;
        }
        return \array_values($out);
    }

    /** @param class-string $class */
    public static function registerEntity(string $class, ?string $alias = null): void
    {
        if (!\class_exists($class)) {
            throw new ExpressionException('orm: unknown entity class ' . $class);
        }
        $short = $alias ?? self::shortName($class);
        self::$aliases[\strtolower($short)] = $class;
        self::$aliases[\strtolower($class)] = $class;
        // entityName attribute / CF entityname
        try {
            $rc = new \ReflectionClass($class);
            foreach ($rc->getAttributes() as $attr) {
                $n = $attr->getName();
                if (\str_ends_with($n, '\\Entity') || $n === 'Entity') {
                    $args = $attr->getArguments();
                    if (!empty($args['name']) || (isset($args[0]) && \is_string($args[0]))) {
                        $en = (string) ($args['name'] ?? $args[0]);
                        self::$aliases[\strtolower($en)] = $class;
                    }
                }
            }
        } catch (\Throwable $e) {
            // ignore
        }
        self::$em = null;
    }

    public static function registeredEntityClass(string $name): ?string
    {
        return self::$aliases[\strtolower($name)] ?? null;
    }

    public static function addEntityPath(string $path): void
    {
        if ($path !== '' && !\in_array($path, self::$entityPaths, true)) {
            self::$entityPaths[] = $path;
            self::$em = null;
        }
    }

    public static function em(): \Doctrine\ORM\EntityManagerInterface
    {
        self::requireLib();
        if (self::$em !== null && self::$em->isOpen()) {
            return self::$em;
        }
        self::$em = self::createEm();
        self::maybeRegisterFlush();
        return self::$em;
    }

    /**
     * Opaque session handle (EntityManager).
     * @param mixed $datasource optional CF datasource name (Adobe overload)
     */
    public static function ormGetSession($datasource = null)
    {
        return self::withDatasource($datasource, static fn () => self::em());
    }

    /**
     * Opaque factory-ish handle (same EM for now).
     * @param mixed $datasource
     */
    public static function ormGetSessionFactory($datasource = null)
    {
        return self::withDatasource($datasource, static fn () => self::em());
    }

    /** @param mixed $datasource */
    public static function ormFlush($datasource = null): bool
    {
        self::withDatasource($datasource, static function (): void {
            self::em()->flush();
        });
        return true;
    }

    public static function ormFlushAll(): bool
    {
        return self::ormFlush();
    }

    /** @param mixed $datasource */
    public static function ormClearSession($datasource = null): bool
    {
        self::withDatasource($datasource, static function (): void {
            self::em()->clear();
        });
        return true;
    }

    /** @param mixed $datasource */
    public static function ormCloseSession($datasource = null): bool
    {
        self::withDatasource($datasource, static function (): void {
            if (self::$em !== null && self::$em->isOpen()) {
                self::$em->close();
            }
            self::$em = null;
        });
        return true;
    }

    public static function ormCloseAllSessions(): bool
    {
        return self::ormCloseSession();
    }

    public static function ormReload(): bool
    {
        self::ormCloseSession();
        self::em();
        return true;
    }

    /**
     * Adobe ORMSearch — CF uses Hibernate Search/Lucene; we approximate with DB queries.
     * Returns Adobe-shaped struct: { data: [{entity, score}, …], maxTotalRecord }.
     *
     * @param mixed $entityName entity or comma-list (Adobe arg 2)
     * @param mixed $fields array/list of property names (omit → all string fields / Lucene field:term)
     * @param mixed $options sort, offset, maxresults
     * @return array{data:list<array{entity:object,score:float}>,maxTotalRecord:int}
     */
    public static function ormSearch($query, $entityName = null, $fields = null, $options = null): array
    {
        $qtext = \trim((string) $query);
        if ($qtext === '') {
            return ['data' => [], 'maxTotalRecord' => 0];
        }
        // Tolerate swapped args if someone passed fields as arg2
        if (\is_array($entityName) && ($fields === null || \is_string($fields))) {
            $tmp = $entityName;
            $entityName = $fields;
            $fields = $tmp;
        }
        if ($entityName === null || $entityName === '') {
            throw new ExpressionException('ORMSearch: entityName is required');
        }
        $opts = $options === null ? [] : as_array($options);
        $names = \preg_split('/\s*,\s*/', (string) $entityName) ?: [(string) $entityName];
        $fieldList = null;
        if ($fields !== null && $fields !== '') {
            $fieldList = as_array($fields);
            $fieldList = \array_values(\array_map('strval', $fieldList));
        }

        $data = [];
        foreach ($names as $name) {
            if ($name === '') {
                continue;
            }
            $hits = self::searchEntityDb($name, $qtext, $fieldList, $opts);
            foreach ($hits as $hit) {
                $data[] = $hit;
            }
        }
        // Higher score first
        \usort($data, static fn ($a, $b) => $b['score'] <=> $a['score']);
        $total = \count($data);
        $offset = (int) ($opts['offset'] ?? $opts['offSet'] ?? 0);
        $max = $opts['maxresults'] ?? $opts['maxResults'] ?? null;
        if ($offset > 0) {
            $data = \array_slice($data, $offset);
        }
        if ($max !== null && $max !== '') {
            $data = \array_slice($data, 0, (int) $max);
        }
        return ['data' => \array_values($data), 'maxTotalRecord' => $total];
    }

    /** Offline search = same DB-backed search (no separate Lucene index). */
    public static function ormSearchOffline($query, $entityName = null, $fields = null, $options = null): array
    {
        return self::ormSearch($query, $entityName, $fields, $options);
    }

    /**
     * Adobe ORMIndex — Lucene rebuild. With DB-backed search this is a no-op success
     * (the database is the index). Still accepts entity name / list / instance for API compat.
     * @param mixed $entityNameOrObject
     */
    public static function ormIndex($entityNameOrObject = null): bool
    {
        self::em(); // ensure ORM bootstrapped
        return true;
    }

    /** @param mixed $entityName */
    public static function ormIndexPurge($entityName = null): bool
    {
        self::em();
        return true;
    }

    /**
     * DB-backed search for one entity type.
     * @param list<string>|null $fields
     * @param array<string,mixed> $opts
     * @return list<array{entity:object,score:float}>
     */
    private static function searchEntityDb(string $entityName, string $qtext, ?array $fields, array $opts): array
    {
        $class = self::resolveClass($entityName);
        $em = self::em();
        $meta = $em->getClassMetadata($class);

        // Parse simple Lucene: Field:term  /  term  /  term*
        $clauses = self::parseSearchQuery($qtext, $fields, $meta);
        if ($clauses === []) {
            return [];
        }

        $dqlParts = [];
        $params = [];
        $i = 0;
        foreach ($clauses as $cl) {
            $i++;
            $pname = 'q' . $i;
            $path = 'e.' . $cl['field'];
            // LIKE with wildcards; * → % for Lucene-ish prefix/suffix
            $dqlParts[] = 'LOWER(' . $path . ') LIKE :' . $pname;
            $params[$pname] = \strtolower($cl['like']);
        }
        $where = \implode(' OR ', $dqlParts);
        $dql = 'SELECT e FROM ' . $class . ' e WHERE ' . $where;

        $sort = (string) ($opts['sort'] ?? '');
        if ($sort !== '' && \preg_match('/^[A-Za-z_]\\w*$/', $sort) && $meta->hasField($sort)) {
            $dql .= ' ORDER BY e.' . $sort;
        }

        $q = $em->createQuery($dql);
        foreach ($params as $k => $v) {
            $q->setParameter($k, $v);
        }
        // Fetch a bit extra for scoring/paging at caller; cap runaway
        $fetchMax = (int) ($opts['maxresults'] ?? $opts['maxResults'] ?? 200);
        $q->setMaxResults(\max(200, $fetchMax + (int) ($opts['offset'] ?? 0)));

        $out = [];
        foreach ($q->getResult() as $entity) {
            $out[] = [
                'entity' => $entity,
                'score' => self::scoreSearchHit($entity, $clauses),
            ];
        }
        return $out;
    }

    /**
     * @param list<string>|null $fields
     * @return list<array{field:string,like:string,term:string}>
     */
    private static function parseSearchQuery(string $qtext, ?array $fields, object $meta): array
    {
        $stringFields = [];
        foreach ($meta->getFieldNames() as $f) {
            $type = $meta->getTypeOfField($f);
            $t = \is_object($type) ? $type::class : (string) $type;
            if (\preg_match('/string|text|ascii|guid/i', $t) || $type === null) {
                // Prefer known string-ish; include unknowns that aren't numeric/date/bool
                if (!\preg_match('/int|bool|float|double|decimal|date|time|json|blob|binary/i', $t)) {
                    $stringFields[] = $f;
                }
            }
        }
        if ($stringFields === []) {
            $stringFields = $meta->getFieldNames();
        }

        $clauses = [];
        // Field:term (Lucene simple) — possibly multiple space-separated
        if (\preg_match_all('/([A-Za-z_]\\w*)\\s*:\\s*(\\S+)/', $qtext, $mm, \PREG_SET_ORDER)) {
            foreach ($mm as $m) {
                $f = $m[1];
                // case-insensitive field match against metadata
                $resolved = null;
                foreach ($meta->getFieldNames() as $fn) {
                    if (\strcasecmp($fn, $f) === 0) {
                        $resolved = $fn;
                        break;
                    }
                }
                if ($resolved === null) {
                    continue;
                }
                $term = \trim($m[2], "\"'");
                $clauses[] = [
                    'field' => $resolved,
                    'like' => self::luceneTermToLike($term),
                    'term' => \rtrim(\ltrim($term, '*'), '*'),
                ];
            }
            if ($clauses !== []) {
                return $clauses;
            }
        }

        $term = \trim($qtext, "\"'");
        $like = self::luceneTermToLike($term);
        $bare = \rtrim(\ltrim($term, '*'), '*');
        $useFields = $fields !== null && $fields !== [] ? $fields : $stringFields;
        foreach ($useFields as $f) {
            $resolved = null;
            foreach ($meta->getFieldNames() as $fn) {
                if (\strcasecmp($fn, (string) $f) === 0) {
                    $resolved = $fn;
                    break;
                }
            }
            if ($resolved === null) {
                continue;
            }
            $clauses[] = ['field' => $resolved, 'like' => $like, 'term' => $bare];
        }
        return $clauses;
    }

    private static function luceneTermToLike(string $term): string
    {
        $term = \str_replace(['%', '_'], ['\\%', '\\_'], $term);
        if (\str_contains($term, '*')) {
            return \str_replace('*', '%', $term);
        }
        // default contains match (useful for CF apps expecting substring search)
        return '%' . $term . '%';
    }

    /**
     * @param list<array{field:string,like:string,term:string}> $clauses
     */
    private static function scoreSearchHit(object $entity, array $clauses): float
    {
        $best = 0.1;
        foreach ($clauses as $cl) {
            $f = $cl['field'];
            $val = null;
            if (\property_exists($entity, $f)) {
                $val = $entity->{$f};
            } else {
                $getter = 'get' . \ucfirst($f);
                if (\method_exists($entity, $getter)) {
                    $val = $entity->{$getter}();
                }
            }
            if ($val === null) {
                continue;
            }
            $s = \strtolower((string) $val);
            $t = \strtolower($cl['term']);
            if ($t !== '' && $s === $t) {
                $best = \max($best, 1.0);
            } elseif ($t !== '' && \str_starts_with($s, $t)) {
                $best = \max($best, 0.75);
            } elseif ($t !== '' && \str_contains($s, $t)) {
                $best = \max($best, 0.5);
            } else {
                $best = \max($best, 0.25);
            }
        }
        return $best;
    }

    /**
     * Evict entity from 1st-level cache (and L2 if configured).
     * @param mixed $primaryKey
     */
    public static function ormEvictEntity(string $entityName, $primaryKey = null): bool
    {
        $class = self::resolveClass($entityName);
        $em = self::em();
        if ($primaryKey === null || $primaryKey === '') {
            // Doctrine 3 clear() is whole-EM; detach matching identity-map entries
            try {
                foreach ($em->getUnitOfWork()->getIdentityMap() as $cls => $entities) {
                    if ($cls === $class || \is_a($cls, $class, true)) {
                        foreach ($entities as $e) {
                            $em->detach($e);
                        }
                    }
                }
            } catch (\Throwable $e) {
                $em->clear();
            }
            try {
                $cache = $em->getCache();
                if ($cache !== null) {
                    $cache->evictEntityRegion($class);
                }
            } catch (\Throwable $e) {
            }
            return true;
        }
        $pk = (\is_array($primaryKey) || $primaryKey instanceof ArrayValue)
            ? as_array($primaryKey)
            : $primaryKey;
        $obj = $em->find($class, $pk);
        if ($obj !== null) {
            $em->detach($obj);
        }
        try {
            $cache = $em->getCache();
            if ($cache !== null) {
                $cache->evictEntity($class, $pk);
            }
        } catch (\Throwable $e) {
        }
        return true;
    }

    /**
     * Evict collection region (L2) / detach owner from session.
     * @param mixed $ownerId
     */
    public static function ormEvictCollection(string $entityName, string $collectionName, $ownerId = null): bool
    {
        $class = self::resolveClass($entityName);
        $em = self::em();
        try {
            $cache = $em->getCache();
            if ($cache !== null) {
                if ($ownerId === null || $ownerId === '') {
                    $cache->evictCollectionRegion($class, $collectionName);
                } else {
                    $pk = (\is_array($ownerId) || $ownerId instanceof ArrayValue)
                        ? as_array($ownerId)
                        : $ownerId;
                    $cache->evictCollection($class, $collectionName, $pk);
                }
            }
        } catch (\Throwable $e) {
        }
        if ($ownerId !== null && $ownerId !== '') {
            $pk = (\is_array($ownerId) || $ownerId instanceof ArrayValue)
                ? as_array($ownerId)
                : $ownerId;
            $obj = $em->find($class, $pk);
            if ($obj !== null) {
                $em->detach($obj);
            }
        }
        return true;
    }

    /**
     * Evict query cache region (no-op if query cache not configured).
     * @param mixed $cacheName
     * @param mixed $datasource
     */
    public static function ormEvictQueries($cacheName = null, $datasource = null): bool
    {
        self::withDatasource($datasource, static function () use ($cacheName): void {
            $em = self::em();
            try {
                $cfg = $em->getConfiguration();
                $qc = \method_exists($cfg, 'getQueryCache') ? $cfg->getQueryCache() : null;
                if ($qc !== null && \method_exists($qc, 'clear')) {
                    $qc->clear();
                    return;
                }
                $cache = $em->getCache();
                if ($cache !== null && \method_exists($cache, 'evictQueryRegion')) {
                    if ($cacheName) {
                        $cache->evictQueryRegion((string) $cacheName);
                    } elseif (\method_exists($cache, 'evictQueryRegions')) {
                        $cache->evictQueryRegions();
                    }
                }
            } catch (\Throwable $e) {
            }
        });
        return true;
    }

    /**
     * EntityToQuery — entity or array of entities → CF query.
     * @param mixed $entityOrArray
     */
    public static function entityToQuery($entityOrArray)
    {
        $list = [];
        if ($entityOrArray === null) {
            return query_from_rows([]);
        }
        if (\is_object($entityOrArray)) {
            $list = [$entityOrArray];
        } elseif (\is_array($entityOrArray) || $entityOrArray instanceof ArrayValue) {
            $list = \array_values(as_array($entityOrArray));
        } else {
            throw new ExpressionException('entityToQuery: expected entity or array of entities');
        }
        $rows = [];
        foreach ($list as $e) {
            if (\is_object($e)) {
                $rows[] = self::entityToFilter($e);
            } elseif (\is_array($e)) {
                $rows[] = as_array($e);
            }
        }
        return query_from_rows($rows);
    }

    /**
     * Run $fn with optional temporary datasource override.
     * @param mixed $datasource
     * @param callable():mixed $fn
     * @return mixed
     */
    private static function withDatasource($datasource, callable $fn)
    {
        if ($datasource === null || $datasource === '') {
            return $fn();
        }
        $prev = self::$settings['datasource'] ?? null;
        self::$settings['datasource'] = $datasource;
        self::$em = null;
        try {
            return $fn();
        } finally {
            if ($prev === null) {
                unset(self::$settings['datasource']);
            } else {
                self::$settings['datasource'] = $prev;
            }
            self::$em = null;
        }
    }

    /**
     * @param mixed $props struct of property values
     */
    public static function entityNew(string $name, $props = null)
    {
        $class = self::resolveClass($name);
        $obj = new $class();
        if ((new \ReflectionClass($class))->getAttributes(MetaAttr::class) !== []) {
            self::initializeEntity($obj);
        }
        if ($props !== null) {
            self::applyProps($obj, $props);
        }
        return $obj;
    }

    /** Initialize a CFC before Doctrine populates its persisted fields. */
    public static function newEntityInstance(string $class): object
    {
        $object = new $class();
        self::initializeEntity($object);
        return $object;
    }

    private static function initializeEntity(object $entity): void
    {
        self::$initializedEntities ??= new \WeakMap();
        self::$initializedEntities[$entity] = true;
        if (\is_callable([$entity, 'init'])) {
            $entity->init();
        }
    }

    public static function initializeLoadedEntity(\Doctrine\ORM\Event\PostLoadEventArgs $event): void
    {
        $entity = $event->getObject();
        if (isset(self::$initializedEntities[$entity])) {
            return;
        }
        $metadata = $event->getObjectManager()->getClassMetadata($entity::class);
        if ($metadata->getReflectionClass()->getAttributes(MetaAttr::class) === []) {
            return;
        }

        // Doctrine can hydrate an existing proxy without calling metadata::newInstance().
        // Preserve its hydrated state while running the CFC's initialization code.
        $values = [];
        foreach ([...$metadata->getFieldNames(), ...$metadata->getAssociationNames()] as $field) {
            $values[$field] = $metadata->getFieldValue($entity, $field);
        }
        try {
            if (\method_exists($entity, '__construct')) {
                $entity->__construct();
            }
            self::initializeEntity($entity);
        } finally {
            foreach ($values as $field => $value) {
                $metadata->setFieldValue($entity, $field, $value);
            }
        }
    }

    /**
     * entityLoad(name, id|filter [, unique|options])
     * @param mixed $idOrFilter
     * @param mixed $uniqueOrOpts
     */
    public static function entityLoad(string $name, $idOrFilter = null, $uniqueOrOpts = null)
    {
        $class = self::resolveClass($name);
        $em = self::em();

        if ($idOrFilter === null || $idOrFilter === '') {
            return self::entityLoadAll($name);
        }

        // PK scalar / list
        if (\is_scalar($idOrFilter) || $idOrFilter instanceof \Stringable) {
            return $em->find($class, $idOrFilter);
        }

        $filter = as_array($idOrFilter);
        $unique = false;
        if (\is_bool($uniqueOrOpts)) {
            $unique = $uniqueOrOpts;
        } elseif (\is_array($uniqueOrOpts) || $uniqueOrOpts instanceof ArrayValue) {
            $opts = as_array($uniqueOrOpts);
            $unique = self::truthy($opts['unique'] ?? $opts['Unique'] ?? false, false);
        } elseif ($uniqueOrOpts !== null && $uniqueOrOpts !== '') {
            $unique = self::truthy($uniqueOrOpts, false);
        }

        $repo = $em->getRepository($class);
        $metadata = $em->getClassMetadata($class);
        $fieldNames = [];
        foreach ([...$metadata->getFieldNames(), ...$metadata->getAssociationNames()] as $field) {
            $fieldNames[\strtolower($field)] = $field;
        }
        $norm = [];
        foreach ($filter as $k => $v) {
            $norm[$fieldNames[\strtolower((string) $k)] ?? (string) $k] = $v;
        }
        $rows = $repo->findBy($norm);
        if ($unique) {
            return $rows[0] ?? null;
        }
        return $rows;
    }

    public static function entityLoadByPK(string $name, $id)
    {
        return self::em()->find(self::resolveClass($name), $id);
    }

    /** @param mixed $example entity or struct */
    public static function entityLoadByExample($example, $unique = false)
    {
        if (\is_object($example)) {
            $class = $example::class;
            $filter = self::entityToFilter($example);
        } else {
            throw new ExpressionException('entityLoadByExample: pass an entity instance');
        }
        return self::entityLoad($class, $filter, $unique);
    }

    public static function entityLoadAll(string $name): array
    {
        return self::em()->getRepository(self::resolveClass($name))->findAll();
    }

    /**
     * EntitySave queues the entity in the ORM session until flush.
     * @param object $entity
     * @param bool $forceInsert
     * @param bool $flush
     */
    public static function entitySave($entity, $forceInsert = false, $flush = false)
    {
        if (!\is_object($entity)) {
            throw new ExpressionException('entitySave: expected entity object');
        }
        $em = self::em();
        self::normalizeEntityCollections($em, $entity, new \WeakMap());
        if (self::truthy($forceInsert, false) || !$em->contains($entity)) {
            $em->persist($entity);
        }
        if (self::truthy($flush, false)) {
            $em->flush();
        }
        return $entity;
    }

    private static function normalizeEntityCollections(\Doctrine\ORM\EntityManagerInterface $em, object $entity, \WeakMap $visited): void
    {
        if (isset($visited[$entity]) || $em->getUnitOfWork()->isUninitializedObject($entity)) {
            return;
        }
        $visited[$entity] = true;
        $metadata = $em->getClassMetadata($entity::class);
        foreach ($metadata->getAssociationNames() as $field) {
            if (!$metadata->isCollectionValuedAssociation($field)) {
                continue;
            }
            $value = $metadata->getFieldValue($entity, $field);
            if (\is_iterable($value) && !($value instanceof \Doctrine\Common\Collections\Collection)) {
                $items = \is_array($value) ? $value : \iterator_to_array($value);
                $value = new \Doctrine\Common\Collections\ArrayCollection($items);
                $metadata->setFieldValue($entity, $field, $value);
            }
            if ($value instanceof \Doctrine\ORM\PersistentCollection && !$value->isInitialized()) {
                continue;
            }
            if (\is_iterable($value) && $metadata->getAssociationMapping($field)->isCascadePersist()) {
                foreach ($value as $child) {
                    if (\is_object($child)) {
                        self::normalizeEntityCollections($em, $child, $visited);
                    }
                }
            }
        }
    }

    public static function entityDelete($entity, $flush = true): bool
    {
        if (!\is_object($entity)) {
            throw new ExpressionException('entityDelete: expected entity object');
        }
        $em = self::em();
        $em->remove($entity);
        if (self::truthy($flush, true)) {
            $em->flush();
        }
        return true;
    }

    public static function entityMerge($entity)
    {
        if (!\is_object($entity)) {
            throw new ExpressionException('entityMerge: expected entity object');
        }
        // Doctrine 3 removed EntityManager::merge — re-load by id or persist copy
        $em = self::em();
        $meta = $em->getClassMetadata($entity::class);
        $ids = $meta->getIdentifierValues($entity);
        if ($ids === []) {
            $em->persist($entity);
            return $entity;
        }
        $managed = $em->find($entity::class, \count($ids) === 1 ? \reset($ids) : $ids);
        if ($managed === null) {
            $em->persist($entity);
            return $entity;
        }
        foreach ($meta->getFieldNames() as $field) {
            if ($meta->isIdentifier($field)) {
                continue;
            }
            $meta->setFieldValue($managed, $field, $meta->getFieldValue($entity, $field));
        }
        return $managed;
    }

    public static function entityReload($entity)
    {
        if (!\is_object($entity)) {
            throw new ExpressionException('entityReload: expected entity object');
        }
        self::em()->refresh($entity);
        return $entity;
    }

    public static function entityName($entity): string
    {
        if (\is_string($entity)) {
            return self::shortName(self::resolveClass($entity));
        }
        if (!\is_object($entity)) {
            throw new ExpressionException('entityName: expected entity');
        }
        return self::shortName($entity::class);
    }

    /**
     * ormExecuteQuery(hql [, params|unique] [, unique|options] [, options])
     *
     * CF overloads:
     *   (hql)
     *   (hql, unique)
     *   (hql, params)
     *   (hql, params, unique)
     *   (hql, unique, options)
     *   (hql, params, unique, options)
     *
     * @param mixed $arg2
     * @param mixed $arg3
     * @param mixed $arg4
     */
    public static function ormExecuteQuery(string $hql, $arg2 = null, $arg3 = null, $arg4 = null)
    {
        [$params, $unique, $options] = self::parseExecuteArgs($arg2, $arg3, $arg4);

        // Optional per-query datasource (Adobe queryOptions.datasource)
        $switchedDs = false;
        $prevDs = self::$settings['datasource'] ?? null;
        if (isset($options['datasource']) && $options['datasource'] !== '' && $options['datasource'] !== null) {
            self::$settings['datasource'] = $options['datasource'];
            self::$em = null;
            $switchedDs = true;
        }

        try {
            // Native SQL path (Hibernate createSQLQuery equivalent) — not a blocker.
            // options.native / options.sql / dbtype=sql, or SQL-shaped text.
            if (self::wantsNativeSql($hql, $options)) {
                return self::executeNativeSql($hql, $params, $unique, $options);
            }

            try {
                $translated = self::translateHql($hql, $options);
            } catch (ExpressionException $e) {
                // Translator rejected it — if it looks like SQL, pass through to DBAL
                if (self::looksLikeSql($hql)) {
                    return self::executeNativeSql($hql, $params, $unique, $options);
                }
                throw $e;
            }
            $dql = $translated['dql'];
            $meta = $translated['meta'];
            // HQL LIMIT/OFFSET → query options when not already set
            if (!isset($options['maxresults']) && isset($meta['maxresults'])) {
                $options['maxresults'] = $meta['maxresults'];
            }
            if (!isset($options['offset']) && isset($meta['offset'])) {
                $options['offset'] = $meta['offset'];
            }
            try {
                $em = self::em();
                $dql = OrmHql::rewriteAssociationIdentifiers($dql, $em);
                [$dql, $entityColumns] = OrmHql::rewriteMapEntityProjections($dql, $meta['entity_projections'] ?? [], $em);
                $q = $em->createQuery($dql);
                self::bindQueryParams($q, $params);
                self::applyQueryOptions($q, $options, $meta, !empty($meta['fulljoin_right']));

                if (!empty($meta['map'])) {
                    $rows = self::normalizeMapResult($q->getScalarResult(), $meta['keys'] ?? [], $entityColumns, $em);
                } else {
                    $rows = $q->getResult();
                    $rows = self::normalizeQueryResult($rows, $meta);
                }
            } catch (\Doctrine\ORM\Query\QueryException $e) {
                // Doctrine couldn't parse our DQL — last resort: run original as SQL
                if (self::looksLikeSql($hql) || self::truthy($options['nativefallback'] ?? false, false)) {
                    return self::executeNativeSql($hql, $params, $unique, $options);
                }
                throw new ExpressionException('ormExecuteQuery: ' . $e->getMessage(), 0, $e);
            }

            // FULL OUTER JOIN workaround: second LEFT JOIN anti-semi + merge
            if (!empty($meta['fulljoin_right']) && \is_string($meta['fulljoin_right'])) {
                $dql = OrmHql::rewriteAssociationIdentifiers($meta['fulljoin_right'], $em);
                [$dql, $entityColumns] = OrmHql::rewriteMapEntityProjections($dql, $meta['entity_projections'] ?? [], $em);
                $q2 = $em->createQuery($dql);
                self::bindQueryParams($q2, $params);
                self::applyQueryOptions($q2, $options, $meta, true);
                if (!empty($meta['map'])) {
                    $rows2 = self::normalizeMapResult($q2->getScalarResult(), $meta['keys'] ?? [], $entityColumns, $em);
                } else {
                    $rows2 = self::normalizeQueryResult($q2->getResult(), $meta);
                }
                $rows = self::mergeFullJoinRows(
                    \is_array($rows) ? $rows : [$rows],
                    \is_array($rows2) ? $rows2 : [$rows2]
                );
                // Paging applied after merge (skipped on each half)
                if (isset($options['offset']) && $options['offset'] !== '' && $options['offset'] !== null) {
                    $rows = \array_slice($rows, (int) $options['offset']);
                } elseif (isset($meta['offset'])) {
                    $rows = \array_slice($rows, (int) $meta['offset']);
                }
                if (isset($options['maxresults']) && $options['maxresults'] !== '' && $options['maxresults'] !== null) {
                    $rows = \array_slice($rows, 0, (int) $options['maxresults']);
                } elseif (isset($meta['maxresults'])) {
                    $rows = \array_slice($rows, 0, (int) $meta['maxresults']);
                }
            }

            if (self::truthy($unique, false)) {
                if (!\is_array($rows)) {
                    return $rows;
                }
                $first = $rows[0] ?? null;
                if (\is_array($first) && $first !== [] && \array_is_list($first) && \count($first) === 1
                    && empty($meta['map'])) {
                    return $first[0];
                }
                return $first;
            }
            return $rows;
        } finally {
            if ($switchedDs) {
                if ($prevDs === null) {
                    unset(self::$settings['datasource']);
                } else {
                    self::$settings['datasource'] = $prevDs;
                }
                self::$em = null;
            }
        }
    }

    /** Alias used by cfquery dbtype=hql emit. */
    public static function executeQuery(string $hql, $arg2 = null, $arg3 = null, $arg4 = null)
    {
        return self::ormExecuteQuery($hql, $arg2, $arg3, $arg4);
    }

    /**
     * Run HQL and optionally wrap as CF query (for cfquery dbtype=hql).
     * @param mixed $params
     * @return mixed
     */
    public static function queryHql(string $hql, $params = null, string $returnType = 'query')
    {
        // CF order: (hql, params [, unique [, options]])
        $rows = self::ormExecuteQuery($hql, $params, false);
        if (!\is_array($rows)) {
            $rows = $rows === null ? [] : [$rows];
        }
        $rt = \strtolower($returnType);
        if ($rt === 'array') {
            return \array_map(static function ($r) {
                return \is_object($r) ? self::entityToFilter($r) : (\is_array($r) ? $r : as_array($r));
            }, $rows);
        }
        if ($rt === 'struct' || $rt === 'structure') {
            $out = [];
            foreach ($rows as $i => $r) {
                $out[(string) $i] = $r;
            }
            return new Struct($out);
        }
        $data = [];
        foreach ($rows as $r) {
            if (\is_object($r)) {
                $data[] = self::entityToFilter($r);
            } elseif (\is_array($r)) {
                // Multi-select → CF array-of-arrays already; flatten to row for query
                if ($r !== [] && \array_is_list($r)) {
                    $row = [];
                    foreach ($r as $k => $v) {
                        $row['col' . $k] = \is_object($v) ? self::entityToFilter($v) : $v;
                    }
                    $data[] = $row;
                } else {
                    $row = [];
                    foreach ($r as $k => $v) {
                        $row[\is_int($k) ? 'col' . $k : (string) $k] = \is_object($v)
                            ? self::entityToFilter($v)
                            : $v;
                    }
                    $data[] = $row;
                }
            } else {
                $data[] = ['value' => $r];
            }
        }
        return query_from_rows($data);
    }

    /** @return string DQL */
    public static function hqlToDql(string $hql, array $options = []): string
    {
        return self::translateHql($hql, $options)['dql'];
    }

    /**
     * True when the caller wants Hibernate-style native SQL (createSQLQuery).
     * @param array<string,mixed> $options
     */
    public static function wantsNativeSql(string $sql, array $options = []): bool
    {
        if (self::truthy($options['native'] ?? $options['sql'] ?? false, false)) {
            return true;
        }
        $dbtype = \strtolower((string) ($options['dbtype'] ?? ''));
        if ($dbtype === 'sql' || $dbtype === 'native') {
            return true;
        }
        return self::looksLikeSql($sql);
    }

    /**
     * Heuristic: text is SQL rather than HQL/DQL (pass through to DBAL).
     * HQL like `from Product p` must NOT match.
     */
    public static function looksLikeSql(string $sql): bool
    {
        $q = \ltrim($sql);
        if ($q === '') {
            return false;
        }
        // DDL / DML that isn't HQL
        if (\preg_match(
            '/^(INSERT|REPLACE|ALTER|CREATE|DROP|TRUNCATE|CALL|EXPLAIN|WITH)\\b/i',
            $q
        )) {
            return true;
        }
        // UPDATE table SET … (HQL is UPDATE Entity SET with entity name)
        // Keep as HQL unless backticks / schema.table
        if (\preg_match('/^DELETE\\s+FROM\\s+[`]?[a-z][a-z0-9_]*[`]?\\b/i', $q)
            && !\preg_match('/^DELETE\\s+FROM\\s+[A-Z]/', $q)) {
            // lowercase table name → likely SQL; PascalCase → likely entity HQL
            return true;
        }
        // SELECT * FROM … — not valid DQL
        if (\preg_match('/^SELECT\\s+\\*\\s+FROM\\b/i', $q)) {
            return true;
        }
        // MySQL backticks / SQL Server brackets
        if (\str_contains($q, '`') || \preg_match('/\\[[A-Za-z_]\\w*\\]/', $q)) {
            return true;
        }
        return false;
    }

    /**
     * Run native SQL via the ORM connection (scalar/assoc rows, not entity hydration).
     * @param mixed $params
     * @param mixed $unique
     * @param array<string,mixed> $options
     * @return mixed
     */
    public static function executeNativeSql(string $sql, $params = null, $unique = false, array $options = [])
    {
        $conn = self::em()->getConnection();
        $bind = [];
        if ($params !== null) {
            $bag = as_array($params);
            if ($bag !== [] && \array_is_list($bag)) {
                // DBAL positional: 0-based list with ? placeholders
                $bind = $bag;
            } else {
                foreach ($bag as $k => $v) {
                    $bind[\ltrim((string) $k, ':')] = $v;
                }
            }
        }
        $stmt = $conn->executeQuery($sql, $bind);
        // Non-SELECT (DDL/DML): row count
        if (\preg_match('/^(INSERT|UPDATE|DELETE|REPLACE|ALTER|CREATE|DROP|TRUNCATE)\\b/i', \ltrim($sql))) {
            $n = $stmt->rowCount();
            return self::truthy($unique, false) ? $n : [$n];
        }
        $rows = $stmt->fetchAllAssociative();
        if (isset($options['offset']) && $options['offset'] !== '' && $options['offset'] !== null) {
            $rows = \array_slice($rows, (int) $options['offset']);
        }
        if (isset($options['maxresults']) && $options['maxresults'] !== '' && $options['maxresults'] !== null) {
            $rows = \array_slice($rows, 0, (int) $options['maxresults']);
        }
        if (self::truthy($unique, false)) {
            $first = $rows[0] ?? null;
            if (\is_array($first) && \count($first) === 1) {
                return \reset($first);
            }
            return $first;
        }
        return $rows;
    }

    /** @param mixed $params */
    private static function bindQueryParams(object $q, $params): void
    {
        if ($params === null) {
            return;
        }
        $bag = as_array($params);
        if ($bag !== [] && \array_is_list($bag)) {
            foreach ($bag as $i => $v) {
                $q->setParameter($i + 1, $v);
            }
            return;
        }
        foreach ($bag as $k => $v) {
            $q->setParameter(\strtolower(\ltrim((string) $k, ':')), $v);
        }
    }

    /**
     * @param array<string,mixed> $options
     * @param array<string,mixed> $meta
     */
    private static function applyQueryOptions(object $q, array $options, array $meta, bool $skipPage): void
    {
        if (!$skipPage) {
            if (isset($options['maxresults']) && $options['maxresults'] !== '' && $options['maxresults'] !== null) {
                $q->setMaxResults((int) $options['maxresults']);
            }
            if (isset($options['offset']) && $options['offset'] !== '' && $options['offset'] !== null) {
                $q->setFirstResult((int) $options['offset']);
            }
        }
        if (isset($options['timeout']) && $options['timeout'] !== '' && $options['timeout'] !== null) {
            $q->setHint('query_timeout', (int) $options['timeout']);
        }
        if (self::truthy($options['cacheable'] ?? false, false)) {
            if (\method_exists($q, 'enableResultCache')) {
                $q->enableResultCache();
            } elseif (\defined(\Doctrine\ORM\Query::class . '::HINT_CACHEABLE')) {
                $q->setHint(\Doctrine\ORM\Query::HINT_CACHEABLE, true);
            }
            if (!empty($options['cachename']) && \method_exists($q, 'setResultCacheId')) {
                $q->setResultCacheId((string) $options['cachename']);
            }
        }
    }

    /**
     * Merge FULL JOIN halves; dedupe by entity identity / scalar fingerprint.
     * @param list<mixed> $left
     * @param list<mixed> $right
     * @return list<mixed>
     */
    private static function mergeFullJoinRows(array $left, array $right): array
    {
        $seen = [];
        $out = [];
        foreach (\array_merge($left, $right) as $row) {
            $key = self::fullJoinRowKey($row);
            if (isset($seen[$key])) {
                continue;
            }
            $seen[$key] = true;
            $out[] = $row;
        }
        return $out;
    }

    /** @param mixed $row */
    private static function fullJoinRowKey($row): string
    {
        if (\is_object($row)) {
            return 'o:' . \spl_object_id($row);
        }
        if (!\is_array($row)) {
            return 's:' . \serialize($row);
        }
        $parts = [];
        foreach ($row as $v) {
            if (\is_object($v)) {
                $parts[] = \spl_object_id($v);
            } elseif ($v === null) {
                $parts[] = 'n';
            } else {
                $parts[] = \serialize($v);
            }
        }
        return 'a:' . \implode('|', $parts);
    }

    /**
     * @param array<string,mixed> $options
     * @return array{dql:string,meta:array{positional:int,selectless:bool,aggregate:bool}}
     */
    public static function translateHql(string $hql, array $options = []): array
    {
        if (!\class_exists(OrmHql::class, false)) {
            $path = __DIR__ . '/orm_hql.php';
            if (\is_file($path)) {
                require_once $path;
            }
        }
        if (!\class_exists(OrmHql::class, false)) {
            throw new ExpressionException('orm: OrmHql translator missing (orm_hql.php)');
        }
        return OrmHql::toDql($hql, self::entityAliasMap(), $options);
    }

    /** @return array<string,class-string|string> */
    private static function entityAliasMap(): array
    {
        $aliases = self::$aliases;
        try {
            if (self::$em !== null) {
                foreach (self::$em->getMetadataFactory()->getAllMetadata() as $meta) {
                    $aliases[\strtolower($meta->getName())] = $meta->getName();
                    $aliases[\strtolower(self::shortName($meta->getName()))] = $meta->getName();
                }
            }
        } catch (\Throwable $e) {
        }
        return $aliases;
    }

    /**
     * @param mixed $arg2
     * @param mixed $arg3
     * @param mixed $arg4
     * @return array{0:?array,1:mixed,2:array<string,mixed>}
     */
    private static function parseExecuteArgs($arg2, $arg3, $arg4): array
    {
        $params = null;
        $unique = false;
        $options = [];

        if ($arg2 === null && $arg3 === null && $arg4 === null) {
            return [$params, $unique, $options];
        }

        if (self::isBoolish($arg2)) {
            // (hql, unique [, options])
            $unique = $arg2;
            if (self::isOptionsBag($arg3)) {
                $options = self::normalizeOptions($arg3);
            } elseif (\is_iterable($arg3)) {
                $options = self::normalizeOptions($arg3);
            }
            return [$params, $unique, $options];
        }

        if (\is_iterable($arg2)) {
            if (self::isOptionsBag($arg2) && $arg3 === null && $arg4 === null) {
                // Nonstandard (hql, options)
                return [null, false, self::normalizeOptions($arg2)];
            }
            // (hql, params [, unique [, options]] | [, options])
            $params = as_array($arg2);
            if (self::isBoolish($arg3)) {
                $unique = $arg3;
                if ($arg4 !== null) {
                    $options = self::normalizeOptions($arg4);
                }
            } elseif (self::isOptionsBag($arg3)) {
                $options = self::normalizeOptions($arg3);
            } elseif (\is_iterable($arg3)) {
                $options = self::normalizeOptions($arg3);
            }
            return [$params, $unique, $options];
        }

        // Scalar 2nd arg treated as unique
        if ($arg2 !== null) {
            $unique = $arg2;
            if ($arg3 !== null) {
                $options = self::normalizeOptions($arg3);
            }
        }
        return [$params, $unique, $options];
    }

    /** @param mixed $v */
    private static function isBoolish($v): bool
    {
        if (\is_bool($v)) {
            return true;
        }
        if (\is_int($v) && ($v === 0 || $v === 1)) {
            return true;
        }
        if (\is_string($v)) {
            $l = \strtolower(\trim($v));
            return \in_array($l, ['true', 'false', 'yes', 'no', '0', '1'], true);
        }
        return false;
    }

    /** @param mixed $v */
    private static function isOptionsBag($v): bool
    {
        if (!\is_iterable($v)) {
            return false;
        }
        $bag = as_array($v);
        if ($bag === [] || \array_is_list($bag)) {
            return false;
        }
        $opt = ['ignorecase', 'maxresults', 'offset', 'cacheable', 'cachename', 'timeout', 'datasource'];
        foreach (\array_keys($bag) as $k) {
            if (!\in_array(\strtolower((string) $k), $opt, true)) {
                return false;
            }
        }
        return true;
    }

    /**
     * @param mixed $opts
     * @return array<string,mixed>
     */
    private static function normalizeOptions($opts): array
    {
        if (!\is_iterable($opts)) {
            return [];
        }
        $out = [];
        foreach (as_array($opts) as $k => $v) {
            $out[\strtolower((string) $k)] = $v;
        }
        return $out;
    }

    /**
     * CF-friendly result shaping: scalars unwrap; multi-column rows → list arrays.
     * @param mixed $rows
     * @param array{positional?:int,selectless?:bool,aggregate?:bool,map?:bool} $meta
     * @return mixed
     */
    private static function normalizeQueryResult($rows, array $meta)
    {
        if (!\is_array($rows)) {
            return $rows;
        }
        $out = [];
        foreach ($rows as $r) {
            if (\is_array($r)) {
                $values = \array_values($r);
                $out[] = \count($values) === 1 && !empty($meta['aggregate']) ? $values[0] : $values;
            } else {
                $out[] = $r;
            }
        }
        return $out;
    }

    /**
     * NEW Map / scalar SELECT → array of CF structs (key => value).
     * @param list<array<string,mixed>> $rows
     * @param list<string> $keys preferred alias order from translator
     * @return list<array<string,mixed>|\Cf\Struct>
     */
    private static function normalizeMapResult(
        array $rows,
        array $keys,
        array $entityColumns,
        \Doctrine\ORM\EntityManagerInterface $em
    ): array
    {
        $out = [];
        foreach ($rows as $r) {
            if (!\is_array($r)) {
                $out[] = ['value' => $r];
                continue;
            }
            $struct = [];
            if ($keys !== []) {
                $vals = \array_values($r);
                foreach ($keys as $i => $k) {
                    if (isset($entityColumns[$k])) {
                        [$class, $fields] = $entityColumns[$k];
                        $identity = [];
                        foreach ($fields as $field => $column) {
                            if (!isset($r[$column])) {
                                $identity = [];
                                break;
                            }
                            $identity[$field] = $r[$column];
                        }
                        $struct[$k] = $identity === [] ? null : $em->getReference($class, $identity);
                    } elseif (\array_key_exists($k, $r)) {
                        $struct[$k] = $r[$k];
                    } elseif (\array_key_exists($i, $vals)) {
                        $struct[$k] = $vals[$i];
                    } else {
                        // Doctrine sometimes prefixes aliases
                        $found = null;
                        foreach ($r as $rk => $rv) {
                            if (\strcasecmp((string) $rk, $k) === 0
                                || \str_ends_with(\strtolower((string) $rk), '_' . \strtolower($k))
                                || \str_ends_with(\strtolower((string) $rk), \strtolower($k))) {
                                $found = $rv;
                                break;
                            }
                        }
                        $struct[$k] = $found;
                    }
                }
            } else {
                foreach ($r as $k => $v) {
                    $struct[(string) $k] = $v;
                }
            }
            $out[] = new Struct($struct);
        }
        return $out;
    }

    // ── internals ───────────────────────────────────────────────────────

    private static function requireLib(): void
    {
        if (\class_exists(\Doctrine\ORM\EntityManager::class, true)) {
            return;
        }
        throw new ExpressionException(
            'ORM requires doctrine/orm — enable "orm" in composer.libs.json and run composer install'
        );
    }

    /** Best-effort SQL logging for ormsettings.logsql. */
    private static function enableSqlLogging(object $connection): void
    {
        $logger = new class () {
            public function startQuery($sql, ?array $params = null, ?array $types = null): void
            {
                $msg = '[CF ORM SQL] ' . $sql;
                if ($params) {
                    $msg .= ' ' . \json_encode($params);
                }
                \error_log($msg);
            }
            public function stopQuery(): void
            {
            }
        };
        try {
            if (\method_exists($connection, 'getConfiguration')) {
                $cfg = $connection->getConfiguration();
                if (\method_exists($cfg, 'setMiddlewares')
                    && \class_exists(\Doctrine\DBAL\Logging\Middleware::class)) {
                    // DBAL 3+/4: Middleware wraps driver — skip if already complex
                }
                if (\method_exists($cfg, 'setSQLLogger')) {
                    /** @psalm-suppress UndefinedInterfaceMethod */
                    $cfg->setSQLLogger($logger);
                }
            }
        } catch (\Throwable $e) {
        }
    }

    private static function createEm(): \Doctrine\ORM\EntityManagerInterface
    {
        self::requireLib();
        $paths = self::$entityPaths;
        $root = self::appRoot();
        $locations = self::$settings['cfclocation'] ?? [];
        if (\is_string($locations)) {
            $locations = \preg_split('/\s*,\s*/', $locations, -1, \PREG_SPLIT_NO_EMPTY) ?: [];
        }
        foreach (as_array($locations) as $location) {
            $location = \trim((string) $location);
            if ($location === '') {
                continue;
            }
            $paths[] = mapping_resolve($location) ?? (\is_dir($location)
                ? $location : $root . DIRECTORY_SEPARATOR . \ltrim($location, '/\\'));
        }
        // Defaults: app Entities/ + registered class dirs
        foreach (['Entities', 'entities', 'App/Entities', 'src/Entities'] as $rel) {
            $p = $root . DIRECTORY_SEPARATOR . \str_replace('/', DIRECTORY_SEPARATOR, $rel);
            if (\is_dir($p)) {
                $paths[] = $p;
            }
        }
        foreach (self::$aliases as $class) {
            try {
                $dir = \dirname((new \ReflectionClass($class))->getFileName() ?: '');
                if ($dir !== '' && \is_dir($dir)) {
                    $paths[] = $dir;
                }
            } catch (\Throwable $e) {
            }
        }
        // Deduplicate by realpath — macOS/Windows treat Entities vs entities as one dir
        $paths = self::uniqueEntityPaths($paths);
        if ($paths === []) {
            // Empty driver still boots — registerEntity before use
            $tmp = \sys_get_temp_dir() . '/cf_orm_empty_' . \getmypid();
            if (!\is_dir($tmp)) {
                @\mkdir($tmp, 0775, true);
            }
            $paths[] = $tmp;
        }

        $isDev = self::truthy(self::$settings['isdevmode'] ?? self::$settings['dev'] ?? true, true);
        $proxyDir = $root . DIRECTORY_SEPARATOR . '.phusion' . DIRECTORY_SEPARATOR . 'doctrine_proxies';
        if (!\is_dir($proxyDir)) {
            @\mkdir($proxyDir, 0775, true);
        }

        // Doctrine ORM 3: ORMSetup; ORM 2.x fallback
        if (\class_exists(\Doctrine\ORM\ORMSetup::class)) {
            $config = \Doctrine\ORM\ORMSetup::createAttributeMetadataConfiguration(
                $paths,
                $isDev,
                $proxyDir
            );
        } else {
            $config = new \Doctrine\ORM\Configuration();
            $config->setProxyDir($proxyDir);
            $config->setProxyNamespace('CfDoctrineProxies');
            $config->setAutoGenerateProxyClasses(true);
        }
        // A CF entity location can contain templates as well as components.
        // Doctrine's directory locator requires every PHP file in a directory.
        $driver = new class($paths, self::loadClassesInEntityPaths($paths)) extends \Doctrine\ORM\Mapping\Driver\AttributeDriver {
            public function __construct(array $paths, private array $candidates)
            {
                parent::__construct($paths);
            }

            public function getAllClassNames(): array
            {
                return \array_values(\array_filter($this->candidates, fn ($class) => !$this->isTransient($class)));
            }
        };
        $config->setMetadataDriverImpl($driver);
        $config->setClassMetadataFactoryName(OrmClassMetadataFactory::class);
        if (\class_exists(OrmHql::class, false)) {
            OrmHql::registerDoctrineFunctions($config);
        }

        $params = self::dbalParams();
        if (\class_exists(\Doctrine\DBAL\DriverManager::class)) {
            $connection = \Doctrine\DBAL\DriverManager::getConnection($params, $config);
            if (self::truthy(self::$settings['logsql'] ?? self::$settings['logSQL'] ?? false, false)) {
                self::enableSqlLogging($connection);
            }
            $em = new \Doctrine\ORM\EntityManager($connection, $config);
        } elseif (\method_exists(\Doctrine\ORM\EntityManager::class, 'create')) {
            /** @psalm-suppress UndefinedMethod */
            $em = \Doctrine\ORM\EntityManager::create($params, $config);
            if (self::truthy(self::$settings['logsql'] ?? self::$settings['logSQL'] ?? false, false)) {
                try {
                    self::enableSqlLogging($em->getConnection());
                } catch (\Throwable $e) {
                }
            }
        } else {
            throw new ExpressionException('orm: cannot bootstrap EntityManager (Doctrine API mismatch)');
        }

        $em->getEventManager()->addEventListener([\Doctrine\ORM\Events::postLoad], new class {
            public function postLoad(\Doctrine\ORM\Event\PostLoadEventArgs $event): void
            {
                Orm::initializeLoadedEntity($event);
            }
        });

        // dbcreate
        $dbcreate = \strtolower((string) (self::$settings['dbcreate'] ?? 'none'));
        if (\in_array($dbcreate, ['update', 'dropcreate', 'create'], true)) {
            self::schemaTool($em, $dbcreate);
        }

        // Refresh aliases from metadata
        foreach ($em->getMetadataFactory()->getAllMetadata() as $meta) {
            self::$aliases[\strtolower($meta->getName())] = $meta->getName();
            self::$aliases[\strtolower(self::shortName($meta->getName()))] = $meta->getName();
        }

        return $em;
    }

    /** @return list<class-string> */
    private static function loadClassesInEntityPaths(array $paths): array
    {
        $files = [];
        foreach ($paths as $path) {
            $entries = new \RecursiveIteratorIterator(new \RecursiveDirectoryIterator($path, \FilesystemIterator::SKIP_DOTS));
            foreach ($entries as $entry) {
                if (!$entry->isFile() || \strcasecmp($entry->getExtension(), 'php') !== 0) {
                    continue;
                }
                $file = $entry->getRealPath();
                if ($file === false || isset($files[$file])) {
                    continue;
                }
                $source = \file_get_contents($file);
                if ($source === false || !\str_contains($source, '#[')) {
                    continue;
                }
                $tokens = \PhpToken::tokenize($source);
                foreach ($tokens as $index => $token) {
                    if (!$token->is(\T_CLASS)) {
                        continue;
                    }
                    do {
                        $next = $tokens[++$index] ?? null;
                    } while ($next !== null && $next->isIgnorable());
                    if ($next !== null && $next->is(\T_STRING)) {
                        $files[$file] = true;
                        require_once $file;
                        break;
                    }
                }
            }
        }
        return \array_values(\array_filter(\get_declared_classes(), static function ($class) use ($files) {
            $file = (new \ReflectionClass($class))->getFileName();
            return $file !== false && isset($files[$file]);
        }));
    }

    /** @return array<string,mixed>|\Doctrine\DBAL\Connection */
    private static function dbalParams()
    {
        $dsName = self::$settings['datasource'] ?? null;
        $cfg = null;
        if ($dsName !== null && $dsName !== '') {
            if (\is_iterable($dsName)) {
                $cfg = resolve_app_dsn($dsName);
            } else {
                $cfg = Datasources::config((string) $dsName);
            }
        }
        if ($cfg === null) {
            // fall back to default datasource or sqlite memory
            try {
                $def = $GLOBALS['default_datasource'] ?? null;
                if ($def) {
                    $cfg = Datasources::config((string) $def);
                }
            } catch (\Throwable $e) {
            }
        }
        if ($cfg === null || $cfg === []) {
            return ['driver' => 'pdo_sqlite', 'memory' => true];
        }
        if ($cfg instanceof \PDO) {
            return ['driver' => 'pdo_sqlite', 'pdo' => $cfg];
        }
        $driver = \strtolower((string) cfg_get($cfg, ['driver', 'type', 'dbtype', 'class'], 'sqlite'));
        $driver = \preg_replace('/^jdbc:/', '', $driver) ?? $driver;
        if (\str_contains($driver, 'mysql') || $driver === 'mariadb') {
            return [
                'driver' => 'pdo_mysql',
                'host' => (string) cfg_get($cfg, ['host', 'server'], '127.0.0.1'),
                'port' => (int) cfg_get($cfg, ['port'], 3306),
                'dbname' => (string) cfg_get($cfg, ['database', 'dbname'], ''),
                'user' => (string) cfg_get($cfg, ['username', 'user'], ''),
                'password' => (string) cfg_get($cfg, ['password', 'pass'], ''),
                'charset' => (string) cfg_get($cfg, ['charset'], 'utf8mb4'),
            ];
        }
        if (\str_contains($driver, 'postgres') || $driver === 'pgsql') {
            return [
                'driver' => 'pdo_pgsql',
                'host' => (string) cfg_get($cfg, ['host', 'server'], '127.0.0.1'),
                'port' => (int) cfg_get($cfg, ['port'], 5432),
                'dbname' => (string) cfg_get($cfg, ['database', 'dbname'], ''),
                'user' => (string) cfg_get($cfg, ['username', 'user'], ''),
                'password' => (string) cfg_get($cfg, ['password', 'pass'], ''),
            ];
        }
        if (\str_contains($driver, 'sqlserver') || \str_contains($driver, 'mssql') || $driver === 'sqlsrv') {
            return [
                'driver' => 'pdo_sqlsrv',
                'host' => (string) cfg_get($cfg, ['host', 'server'], '127.0.0.1'),
                'port' => (int) cfg_get($cfg, ['port'], 1433),
                'dbname' => (string) cfg_get($cfg, ['database', 'dbname'], ''),
                'user' => (string) cfg_get($cfg, ['username', 'user'], ''),
                'password' => (string) cfg_get($cfg, ['password', 'pass'], ''),
            ];
        }
        $path = (string) cfg_get($cfg, ['path', 'file', 'database', 'dbname', 'dsn'], ':memory:');
        if ($path === ':memory:' || \strcasecmp($path, 'memory') === 0 || $path === '') {
            return ['driver' => 'pdo_sqlite', 'memory' => true];
        }
        if (\str_starts_with($path, 'sqlite:')) {
            $path = \substr($path, 7);
        }
        return ['driver' => 'pdo_sqlite', 'path' => $path];
    }

    private static function schemaTool(\Doctrine\ORM\EntityManagerInterface $em, string $mode): void
    {
        $meta = self::schemaMetadata($em->getMetadataFactory()->getAllMetadata());
        if ($meta === []) {
            return;
        }
        $tool = new \Doctrine\ORM\Tools\SchemaTool($em);
        if ($mode === 'dropcreate') {
            $allow = self::truthy(
                self::$settings['allowdropcreate']
                    ?? self::$settings['allowDropcreate']
                    ?? \getenv('CF_ORM_ALLOW_DROPCREATE')
                    ?? false,
                false
            );
            if (!$allow) {
                throw new ExpressionException(
                    'ormsettings dbcreate=dropcreate requires allowDropcreate=true or CF_ORM_ALLOW_DROPCREATE=1'
                );
            }
            $tool->dropSchema($meta);
            $tool->createSchema($meta);
            return;
        }
        if ($mode === 'create') {
            try {
                $tool->createSchema($meta);
            } catch (\Throwable $e) {
                $tool->updateSchema($meta);
            }
            return;
        }
        // update
        $tool->updateSchema($meta);
    }

    /** Equivalent CF collection aliases share a physical join table. */
    private static function schemaMetadata(array $metadata): array
    {
        $tables = [];
        foreach ($metadata as $index => $class) {
            foreach ($class->associationMappings as $field => $relation) {
                if (!$relation instanceof \Doctrine\ORM\Mapping\ManyToManyOwningSideMapping) {
                    continue;
                }
                $table = $relation->joinTable;
                $key = [$relation->sourceEntity, $relation->targetEntity, $table];
                if (isset($tables[$table->name]) && $tables[$table->name] == $key) {
                    if ($metadata[$index] === $class) {
                        $metadata[$index] = clone $class;
                    }
                    unset($metadata[$index]->associationMappings[$field]);
                } else {
                    $tables[$table->name] = $key;
                }
            }
        }
        return $metadata;
    }

    /** @param class-string $name */
    private static function resolveClass(string $name): string
    {
        $name = \trim($name);
        if ($name === '') {
            throw new ExpressionException('orm: empty entity name');
        }
        $key = \strtolower($name);
        if (($registered = self::registeredEntityClass($name)) !== null) {
            return $registered;
        }
        $candidates = [
            $name,
            \str_replace('.', '\\', $name),
            'App\\' . \str_replace('.', '\\', $name),
            'App\\Entities\\' . self::shortName(\str_replace('.', '\\', $name)),
            'Entities\\' . self::shortName($name),
        ];
        foreach ($candidates as $c) {
            if (\class_exists($c)) {
                self::$aliases[$key] = $c;
                self::$aliases[\strtolower($c)] = $c;
                return $c;
            }
        }
        // Try EM metadata after boot
        try {
            $em = self::em();
            foreach ($em->getMetadataFactory()->getAllMetadata() as $meta) {
                if (\strcasecmp(self::shortName($meta->getName()), self::shortName($name)) === 0
                    || \strcasecmp($meta->getName(), $name) === 0) {
                    self::$aliases[$key] = $meta->getName();
                    return $meta->getName();
                }
            }
        } catch (\Throwable $e) {
            if (\str_contains($e->getMessage(), 'doctrine/orm')) {
                throw $e;
            }
        }
        throw new ExpressionException('orm: unknown entity "' . $name . '"');
    }

    private static function shortName(string $class): string
    {
        if (\stripos($class, 'App\\') === 0) {
            $class = logical_component_class($class);
        }
        $p = \strrpos($class, '\\');
        return $p === false ? $class : \substr($class, $p + 1);
    }

    /** @param list<string> $paths @return list<string> */
    private static function uniqueEntityPaths(array $paths): array
    {
        $seen = [];
        $out = [];
        foreach ($paths as $p) {
            if (!\is_string($p) || $p === '' || !\is_dir($p)) {
                continue;
            }
            $real = \realpath($p) ?: $p;
            $key = \strtolower(\str_replace('\\', '/', $real));
            if (isset($seen[$key])) {
                continue;
            }
            $seen[$key] = true;
            $out[] = $real;
        }
        return $out;
    }

    /** @param object $obj @param mixed $props */
    private static function applyProps(object $obj, $props): void
    {
        foreach (as_array($props) as $k => $v) {
            $name = (string) $k;
            $setter = 'set' . \ucfirst($name);
            if (\method_exists($obj, $setter)) {
                $obj->{$setter}($v);
                continue;
            }
            if (\property_exists($obj, $name)) {
                $obj->{$name} = $v;
                continue;
            }
            // case-insensitive property
            foreach ((new \ReflectionObject($obj))->getProperties() as $prop) {
                if (\strcasecmp($prop->getName(), $name) === 0) {
                    $prop->setAccessible(true);
                    $prop->setValue($obj, $v);
                    break;
                }
            }
        }
    }

    /** @return array<string,mixed> */
    private static function entityToFilter(object $entity): array
    {
        $out = [];
        try {
            $em = self::$em;
            if ($em !== null) {
                $meta = $em->getClassMetadata($entity::class);
                foreach ($meta->getFieldNames() as $f) {
                    $out[$f] = $meta->getFieldValue($entity, $f);
                }
                return $out;
            }
        } catch (\Throwable $e) {
        }
        foreach ((new \ReflectionObject($entity))->getProperties() as $prop) {
            $prop->setAccessible(true);
            $out[$prop->getName()] = $prop->isInitialized($entity) ? $prop->getValue($entity) : null;
        }
        return $out;
    }

    private static function maybeRegisterFlush(): void
    {
        if (self::$flushRegistered || !self::$autoFlush) {
            return;
        }
        self::$flushRegistered = true;
        \register_shutdown_function(static function (): void {
            try {
                if (self::$em !== null && self::$em->isOpen() && self::$autoFlush) {
                    self::$em->flush();
                }
            } catch (\Throwable $e) {
                // don't break request teardown
            }
        });
    }

    private static function appRoot(): string
    {
        if (\class_exists(Kernel::class, false) && \method_exists(Kernel::class, 'appRoot')) {
            $r = Kernel::appRoot();
            if ($r) {
                return (string) $r;
            }
        }
        if (!empty($GLOBALS['app_root'])) {
            return (string) $GLOBALS['app_root'];
        }
        if (\defined('__CF_APP_ROOT__')) {
            return (string) __CF_APP_ROOT__;
        }
        return (string) (\getcwd() ?: \sys_get_temp_dir());
    }
}

/* ─── CF builtin wrappers (fn_map targets) ───────────────────────────────── */

function entityNew($name, $props = null)
{
    return Orm::entityNew((string) $name, $props);
}
function entityLoad($name, $idOrFilter = null, $unique = null)
{
    return Orm::entityLoad((string) $name, $idOrFilter, $unique);
}
function entityLoadByPK($name, $id)
{
    return Orm::entityLoadByPK((string) $name, $id);
}
function entityLoadByExample($example, $unique = false)
{
    return Orm::entityLoadByExample($example, $unique);
}
function entityLoadAll($name)
{
    return Orm::entityLoadAll((string) $name);
}
function entitySave($entity, $forceInsert = false, $flush = false)
{
    return Orm::entitySave($entity, $forceInsert, $flush);
}
function entityDelete($entity, $flush = true)
{
    return Orm::entityDelete($entity, $flush);
}
function entityMerge($entity)
{
    return Orm::entityMerge($entity);
}
function entityReload($entity)
{
    return Orm::entityReload($entity);
}
function entityName($entity)
{
    return Orm::entityName($entity);
}

/** Adobe entityNameArray() — registered entity short names. */
function entity_name_array(): ArrayValue
{
    return new ArrayValue(Orm::entityNameList());
}

/** entityNameArrayById — same list without a separate id index. */
function entity_name_array_by_id(): ArrayValue
{
    return entity_name_array();
}
function entityToQuery($entityOrArray)
{
    return Orm::entityToQuery($entityOrArray);
}
function ormExecuteQuery($hql, $arg2 = null, $arg3 = null, $arg4 = null)
{
    return Orm::ormExecuteQuery((string) $hql, $arg2, $arg3, $arg4);
}
function ormFlush($datasource = null)
{
    return Orm::ormFlush($datasource);
}
function ormFlushAll()
{
    return Orm::ormFlushAll();
}
function ormClearSession($datasource = null)
{
    return Orm::ormClearSession($datasource);
}
function ormCloseSession($datasource = null)
{
    return Orm::ormCloseSession($datasource);
}
function ormCloseAllSessions()
{
    return Orm::ormCloseAllSessions();
}
function ormReload()
{
    return Orm::ormReload();
}
function ormGetSession($datasource = null)
{
    return Orm::ormGetSession($datasource);
}
function ormGetSessionFactory($datasource = null)
{
    return Orm::ormGetSessionFactory($datasource);
}
function ormEvictEntity($entityName, $primaryKey = null)
{
    return Orm::ormEvictEntity((string) $entityName, $primaryKey);
}
function ormEvictCollection($entityName, $collectionName, $ownerId = null)
{
    return Orm::ormEvictCollection((string) $entityName, (string) $collectionName, $ownerId);
}
function ormEvictQueries($cacheName = null, $datasource = null)
{
    return Orm::ormEvictQueries($cacheName, $datasource);
}
/** Adobe ORMSearch/Index — DB-backed approx (no Lucene required). */
function ormIndex($entityName = null)
{
    return Orm::ormIndex($entityName);
}
function ormIndexPurge($entityName = null)
{
    return Orm::ormIndexPurge($entityName);
}
function ormSearch($query, $entityName = null, $fields = null, $options = null)
{
    return Orm::ormSearch($query, $entityName, $fields, $options);
}
function ormSearchOffline($query, $entityName = null, $fields = null, $options = null)
{
    return Orm::ormSearchOffline($query, $entityName, $fields, $options);
}
